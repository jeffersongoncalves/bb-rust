//! Bitbucket Cloud API client, saved credentials and repository detection.

use base64::Engine;
use serde_json::{Map, Value};
use std::path::PathBuf;

const BASE_URL: &str = "https://api.bitbucket.org/2.0";

pub const NOT_AUTHENTICATED: &str = "Not authenticated. Run \"bb auth:save\" first.";
const INVALID_CREDENTIALS: &str = "Invalid credentials. Check your email and API token. API tokens require your Atlassian account email, not your Bitbucket username.";

/// Home directory the way the PHP version resolved it: HOME, then USERPROFILE,
/// then HOMEDRIVE+HOMEPATH, then `~`.
fn home() -> String {
    let var = |k: &str| std::env::var(k).ok();
    var("HOME")
        .or_else(|| var("USERPROFILE"))
        .or_else(|| Some(format!("{}{}", var("HOMEDRIVE")?, var("HOMEPATH")?)))
        .unwrap_or_else(|| "~".into())
}

/// `~/.bb-cli/config.json`, the same file the PHP version wrote.
pub fn config_path() -> PathBuf {
    let sep = std::path::MAIN_SEPARATOR;
    PathBuf::from(format!("{}{sep}.bb-cli{sep}config.json", home()))
}

pub struct Credentials {
    pub username: String,
    pub api_token: String,
}

/// Saved credentials; None when the file is missing, malformed or incomplete.
/// `app_password` is the pre-API-token key, still accepted.
pub fn load_credentials() -> Option<Credentials> {
    let data: Value = serde_json::from_str(&std::fs::read_to_string(config_path()).ok()?).ok()?;
    if !(data.is_object() || data.is_array()) {
        return None;
    }
    let field = |k: &str| data.get(k).filter(|v| !v.is_null()).map(crate::text);
    let username = field("username").unwrap_or_default();
    let api_token = field("api_token")
        .or_else(|| field("app_password"))
        .unwrap_or_default();
    (!username.is_empty() && !api_token.is_empty()).then_some(Credentials {
        username,
        api_token,
    })
}

pub fn save_credentials(username: &str, api_token: &str) -> std::io::Result<()> {
    let path = config_path();
    if let Some(dir) = path.parent().filter(|d| !d.is_dir()) {
        let mut builder = std::fs::DirBuilder::new();
        builder.recursive(true);
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
        builder.create(dir)?;
    }
    let mut data = Map::new();
    data.insert("username".into(), username.into());
    data.insert("api_token".into(), api_token.into());
    std::fs::write(&path, crate::php_json_pretty(&Value::Object(data)))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
    }
    Ok(())
}

/// Message from a Bitbucket error body: `error.message` / `error` prefixed
/// with "Bitbucket API error:", a bare `message`, else `HTTP <status>`.
pub fn error_message(status: u16, body: &Value) -> String {
    if status == 401 {
        return INVALID_CREDENTIALS.into();
    }
    let string = |v: Option<&Value>| v.and_then(Value::as_str).map(str::to_string);
    string(body.get("error").and_then(|e| e.get("message")))
        .or_else(|| string(body.get("error")))
        .map(|m| format!("Bitbucket API error: {m}"))
        .or_else(|| string(body.get("message")))
        .filter(|m| !m.is_empty())
        .unwrap_or_else(|| format!("HTTP {status}"))
}

pub struct Client {
    base: String,
    agent: ureq::Agent,
    auth: String,
    workspace: String,
    repo_slug: String,
}

impl Client {
    pub fn new(credentials: &Credentials, workspace: &str, repo_slug: &str) -> Self {
        let config = ureq::Agent::config_builder()
            .http_status_as_error(false)
            .redirect_auth_headers(ureq::config::RedirectAuthHeaders::SameHost)
            .build();
        let token = base64::engine::general_purpose::STANDARD.encode(format!(
            "{}:{}",
            credentials.username, credentials.api_token
        ));
        Self {
            base: std::env::var("BITBUCKET_API_BASE_URL")
                .ok()
                .filter(|v| !v.is_empty())
                .unwrap_or_else(|| BASE_URL.into())
                .trim_end_matches('/')
                .to_string(),
            agent: config.into(),
            auth: format!("Basic {token}"),
            workspace: workspace.into(),
            repo_slug: repo_slug.into(),
        }
    }

    /// `repositories/{workspace}/{repo}/{endpoint}`, or an absolute `next` URL as is.
    fn url(&self, endpoint: &str) -> String {
        if endpoint.contains("://") {
            return endpoint.into();
        }
        format!(
            "{}/repositories/{}/{}/{endpoint}",
            self.base, self.workspace, self.repo_slug
        )
    }

    fn send(
        &self,
        method: &str,
        endpoint: &str,
        query: &[(&str, String)],
        body: Option<&Value>,
        accept: &str,
    ) -> Result<String, String> {
        let url = self.url(endpoint);
        let query = query.iter().map(|(k, v)| (*k, v.as_str()));
        macro_rules! with_headers {
            ($req:expr) => {
                $req.header("Accept", accept)
                    .header("Content-Type", "application/json")
                    .header("Authorization", &self.auth)
                    .query_pairs(query)
            };
        }
        let body = body.map(Value::to_string);
        let response = match (method, body) {
            ("POST", Some(b)) => with_headers!(self.agent.post(&url)).send(b),
            ("POST", None) => with_headers!(self.agent.post(&url)).send_empty(),
            ("PUT", Some(b)) => with_headers!(self.agent.put(&url)).send(b),
            ("PUT", None) => with_headers!(self.agent.put(&url)).send_empty(),
            ("DELETE", _) => with_headers!(self.agent.delete(&url)).call(),
            _ => with_headers!(self.agent.get(&url)).call(),
        };
        let mut response = response.map_err(|e| format!("HTTP request failed: {e}"))?;
        let status = response.status().as_u16();
        let text = response
            .body_mut()
            .with_config()
            .limit(256 * 1024 * 1024)
            .read_to_string()
            .map_err(|e| format!("HTTP request failed: {e}"))?;
        if status >= 400 {
            let body = serde_json::from_str(&text).unwrap_or(Value::Null);
            return Err(error_message(status, &body));
        }
        Ok(text)
    }

    /// Decoded JSON body; an empty or non-JSON one is an empty object.
    fn json(
        &self,
        method: &str,
        endpoint: &str,
        query: &[(&str, String)],
        body: Option<&Value>,
    ) -> Result<Value, String> {
        // Guzzle sends no body at all for an empty payload.
        let body = body.filter(|b| b.as_object().is_none_or(|o| !o.is_empty()));
        let text = self.send(method, endpoint, query, body, "application/json")?;
        Ok(match serde_json::from_str(&text) {
            Ok(v @ (Value::Object(_) | Value::Array(_))) => v,
            _ => Value::Object(Map::new()),
        })
    }

    pub fn get(&self, endpoint: &str, query: &[(&str, String)]) -> Result<Value, String> {
        self.json("GET", endpoint, query, None)
    }

    pub fn post(&self, endpoint: &str, body: &Value) -> Result<Value, String> {
        self.json("POST", endpoint, &[], Some(body))
    }

    pub fn put(&self, endpoint: &str, body: &Value) -> Result<Value, String> {
        self.json("PUT", endpoint, &[], Some(body))
    }

    pub fn delete(&self, endpoint: &str) -> Result<Value, String> {
        self.json("DELETE", endpoint, &[], None)
    }

    /// Plain-text endpoint (the pull request diff).
    pub fn get_raw(&self, endpoint: &str) -> Result<String, String> {
        self.send("GET", endpoint, &[], None, "text/plain")
    }

    /// Every item of a cursor-paginated endpoint: `values`, following `next`.
    pub fn paginate(&self, endpoint: &str, query: &[(&str, String)]) -> Result<Vec<Value>, String> {
        let mut items = Vec::new();
        let mut response = self.get(endpoint, query)?;
        loop {
            if let Some(values) = response.get("values").and_then(Value::as_array) {
                items.extend(values.iter().cloned());
            }
            match response.get("next").and_then(Value::as_str) {
                Some(next) => response = self.get(next, &[])?,
                None => return Ok(items),
            }
        }
    }
}

/// `--project=owner/repo`, else the origin remote of the current git repository.
pub fn resolve_repository(project: Option<&str>) -> Result<(String, String), String> {
    if let Some(project) = project.filter(|p| crate::php_truthy(p)) {
        return project
            .split_once('/')
            .map(|(w, r)| (w.to_string(), r.to_string()))
            .ok_or_else(|| format!("Invalid project format: {project}. Expected owner/repo."));
    }
    let output = std::process::Command::new("git")
        .args(["remote", "get-url", "origin"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .filter(|s| !s.is_empty())
        .ok_or("Not a git repository or no origin remote found.")?;
    parse_remote_url(&output)
}

/// Workspace and repo slug from a bitbucket.org SSH or HTTPS remote URL.
pub fn parse_remote_url(url: &str) -> Result<(String, String), String> {
    let patterns = [
        r"^(?:ssh://)?[^@/]+@([^/:]+):([^/]+)/(.+?)(?:\.git)?/?$",
        r"^(?:ssh|https?)://(?:[^@/]+@)?([^/:]+)(?::\d+)?/([^/]+)/(.+?)(?:\.git)?/?$",
    ];
    let trimmed = url.trim();
    patterns
        .iter()
        .find_map(|p| regex::Regex::new(p).ok()?.captures(trimmed))
        // ssh.bitbucket.org is what Bitbucket's SSH clone URLs use now.
        .filter(|c| matches!(&c[1], "bitbucket.org" | "ssh.bitbucket.org"))
        .map(|c| (c[2].to_string(), c[3].to_string()))
        .ok_or_else(|| format!("Not a Bitbucket remote URL: {url}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_remote_urls() {
        let ok = |u| parse_remote_url(u).unwrap();
        let expected = ("myworkspace".to_string(), "myrepo".to_string());
        assert_eq!(ok("git@bitbucket.org:myworkspace/myrepo.git"), expected);
        assert_eq!(ok("git@bitbucket.org:myworkspace/myrepo"), expected);
        assert_eq!(ok("git@ssh.bitbucket.org:myworkspace/myrepo.git"), expected);
        assert_eq!(ok("https://bitbucket.org/myworkspace/myrepo.git"), expected);
        assert_eq!(ok("https://bitbucket.org/myworkspace/myrepo"), expected);
        assert_eq!(
            ok("https://user@bitbucket.org/myworkspace/myrepo.git"),
            expected
        );
        assert_eq!(
            ok("ssh://git@bitbucket.org/myworkspace/myrepo.git"),
            expected
        );
        assert_eq!(
            parse_remote_url("git@github.com:owner/repo.git").unwrap_err(),
            "Not a Bitbucket remote URL: git@github.com:owner/repo.git"
        );
    }

    #[test]
    fn resolves_the_project_option() {
        assert_eq!(
            resolve_repository(Some("ws/repo")).unwrap(),
            ("ws".to_string(), "repo".to_string())
        );
        assert_eq!(
            resolve_repository(Some("invalid-format")).unwrap_err(),
            "Invalid project format: invalid-format. Expected owner/repo."
        );
    }

    #[test]
    fn extracts_error_messages() {
        assert_eq!(
            error_message(404, &json!({"error": {"message": "Not found"}})),
            "Bitbucket API error: Not found"
        );
        assert_eq!(
            error_message(400, &json!({"error": "bad"})),
            "Bitbucket API error: bad"
        );
        assert_eq!(error_message(400, &json!({"message": "m"})), "m");
        assert_eq!(error_message(500, &Value::Null), "HTTP 500");
        assert_eq!(error_message(401, &Value::Null), INVALID_CREDENTIALS);
    }
}
