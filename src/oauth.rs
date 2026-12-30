//! OAuth 2.0 authorization code flow against the user's own Bitbucket OAuth
//! client: browser login with a localhost callback, and token refresh.

use crate::bitbucket;
use base64::Engine;
use percent_encoding::{NON_ALPHANUMERIC, percent_decode_str, utf8_percent_encode};
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const BASE_URL: &str = "https://bitbucket.org/site/oauth2";
const LOGIN_TIMEOUT: Duration = Duration::from_secs(300);
/// Refresh this many seconds before the access token really expires.
const EXPIRY_MARGIN: u64 = 60;

#[derive(Clone)]
pub struct Tokens {
    pub client_id: String,
    pub client_secret: String,
    pub access_token: String,
    pub refresh_token: String,
    /// Unix timestamp.
    pub expires_at: u64,
    /// Random, set by each login: tells one saved login from another.
    pub session_id: String,
}

impl Tokens {
    pub fn from_json(data: &Value) -> Option<Self> {
        let field = |k: &str| {
            data.get(k)
                .and_then(Value::as_str)
                .filter(|v| !v.is_empty())
                .map(str::to_string)
        };
        Some(Self {
            client_id: field("client_id")?,
            client_secret: field("client_secret")?,
            access_token: field("access_token")?,
            refresh_token: field("refresh_token")?,
            expires_at: data.get("expires_at").and_then(Value::as_u64).unwrap_or(0),
            session_id: field("session_id").unwrap_or_default(),
        })
    }

    pub fn to_json(&self) -> Value {
        json!({
            "client_id": self.client_id,
            "client_secret": self.client_secret,
            "access_token": self.access_token,
            "refresh_token": self.refresh_token,
            "expires_at": self.expires_at,
            "session_id": self.session_id,
        })
    }

    pub fn is_fresh(&self) -> bool {
        now() + EXPIRY_MARGIN < self.expires_at
    }

    /// This same login as it is in the config file now.
    fn saved(&self) -> Option<Self> {
        bitbucket::load_oauth().filter(|t| t.session_id == self.session_id)
    }

    /// Exchange the refresh token for a new access token and save it.
    pub fn refresh(&self) -> Result<Self, String> {
        // Start from the file: another bb process may have refreshed already,
        // which also replaced the refresh token.
        let current = self
            .saved()
            .ok_or("The saved login changed while this command was running. Run it again.")?;
        if current.is_fresh() {
            return Ok(current);
        }
        let form = [
            ("grant_type", "refresh_token"),
            ("refresh_token", current.refresh_token.as_str()),
        ];
        match request_tokens(&current.client_id, &current.client_secret, &form, &current.refresh_token) {
            Ok(tokens) => {
                let tokens = Self {
                    session_id: current.session_id.clone(),
                    ..tokens
                };
                // Leave the file alone when auth:login or auth:save replaced
                // the session meanwhile.
                // ponytail: check then write, so a save in that same instant
                // can still lose; a file lock if it ever matters.
                if self
                    .saved()
                    .is_some_and(|t| t.refresh_token == current.refresh_token)
                {
                    bitbucket::save_oauth(&tokens)?;
                }
                Ok(tokens)
            }
            // Lost a race against another refresh.
            Err(e) => self.saved().filter(Self::is_fresh).ok_or_else(|| {
                format!("Could not renew the Bitbucket session ({e}). If this persists, run \"bb auth:login\" again.")
            }),
        }
    }
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

fn base_url() -> String {
    std::env::var("BITBUCKET_OAUTH_BASE_URL")
        .ok()
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| BASE_URL.into())
        .trim_end_matches('/')
        .to_string()
}

fn request_tokens(
    client_id: &str,
    client_secret: &str,
    form: &[(&str, &str)],
    old_refresh_token: &str,
) -> Result<Tokens, String> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .http_status_as_error(false)
        .timeout_global(Some(Duration::from_secs(30)))
        .build()
        .into();
    let basic =
        base64::engine::general_purpose::STANDARD.encode(format!("{client_id}:{client_secret}"));
    let mut response = agent
        .post(format!("{}/access_token", base_url()))
        .header("Accept", "application/json")
        .header("Authorization", format!("Basic {basic}"))
        .send_form(form.iter().copied())
        .map_err(|e| format!("HTTP request failed: {e}"))?;
    let status = response.status().as_u16();
    let text = response
        .body_mut()
        .read_to_string()
        .map_err(|e| format!("HTTP request failed: {e}"))?;
    let body: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
    let field = |k: &str| {
        body.get(k)
            .and_then(Value::as_str)
            .filter(|v| !v.is_empty())
    };
    if status >= 400 {
        return Err(field("error_description")
            .or_else(|| field("error"))
            .map_or_else(|| format!("HTTP {status}"), str::to_string));
    }
    let refresh_token = field("refresh_token").unwrap_or(old_refresh_token);
    match field("access_token") {
        Some(access_token) if !refresh_token.is_empty() => Ok(Tokens {
            client_id: client_id.into(),
            client_secret: client_secret.into(),
            access_token: access_token.into(),
            refresh_token: refresh_token.into(),
            expires_at: now()
                + body
                    .get("expires_in")
                    .and_then(Value::as_u64)
                    .unwrap_or(7200),
            session_id: String::new(),
        }),
        _ => Err("Bitbucket returned no tokens".into()),
    }
}

/// Log in through the browser. `show_url` gets the authorization URL once the
/// callback listener is ready.
pub fn login(
    client_id: &str,
    client_secret: &str,
    port: u16,
    show_url: impl FnOnce(&str),
) -> Result<Tokens, String> {
    let listener = TcpListener::bind(("127.0.0.1", port))
        .map_err(|e| format!("Could not listen on port {port}: {e}. Pick another one with --port and update the client's callback URL."))?;
    let mut random = [0u8; 32];
    getrandom::fill(&mut random).map_err(|e| e.to_string())?;
    let state = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(random);
    // No redirect_uri: Bitbucket then uses the client's own callback URL.
    show_url(&format!(
        "{}/authorize?client_id={}&response_type=code&state={state}",
        base_url(),
        utf8_percent_encode(client_id, NON_ALPHANUMERIC)
    ));
    let code = wait_for_code(&listener, &state)?;
    let form = [
        ("grant_type", "authorization_code"),
        ("code", code.as_str()),
    ];
    let tokens = request_tokens(client_id, client_secret, &form, "")
        .map_err(|e| format!("Bitbucket login failed: {e}"))?;
    Ok(Tokens {
        session_id: state,
        ..tokens
    })
}

fn wait_for_code(listener: &TcpListener, state: &str) -> Result<String, String> {
    listener.set_nonblocking(true).map_err(|e| e.to_string())?;
    let start = Instant::now();
    while start.elapsed() < LOGIN_TIMEOUT {
        let Ok((stream, _)) = listener.accept() else {
            std::thread::sleep(Duration::from_millis(100));
            continue;
        };
        if let Some(result) = handle_callback(stream, state) {
            return result;
        }
    }
    Err("Timed out waiting for the Bitbucket authorization. Check that the client's callback URL matches the one shown above.".into())
}

/// None for anything that is not our callback (favicon, idle preconnects, a wrong state).
fn handle_callback(mut stream: TcpStream, state: &str) -> Option<Result<String, String>> {
    stream.set_nonblocking(false).ok()?;
    let timeout = Some(Duration::from_secs(2));
    stream.set_read_timeout(timeout).ok()?;
    stream.set_write_timeout(timeout).ok()?;
    let mut reader = BufReader::new(stream.try_clone().ok()?.take(16 * 1024));
    let mut request = String::new();
    reader.read_line(&mut request).ok()?;
    // Drain the headers: closing with unread data resets the connection.
    let mut header = String::new();
    while reader.read_line(&mut header).is_ok_and(|n| n > 2) {
        header.clear();
    }
    let result = parse_callback(&request, state);
    let (status, message) = match &result {
        Some(Ok(_)) => (
            "200 OK",
            "Authorization received. You can close this tab and return to the terminal.",
        ),
        Some(Err(_)) => (
            "200 OK",
            "Authorization failed. Return to the terminal for details.",
        ),
        None => ("404 Not Found", "Not found."),
    };
    let _ = write!(
        stream,
        "HTTP/1.1 {status}\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{message}",
        message.len()
    );
    result
}

/// The `code` (or the error) in a `GET /?code=...&state=... HTTP/1.1` line,
/// only when it carries the state we generated.
fn parse_callback(request: &str, state: &str) -> Option<Result<String, String>> {
    let (_, query) = request
        .strip_prefix("GET ")?
        .split_whitespace()
        .next()?
        .split_once('?')?;
    let param = |name: &str| {
        query
            .split('&')
            .filter_map(|pair| pair.split_once('='))
            .find(|(k, v)| *k == name && !v.is_empty())
            .map(|(_, v)| {
                percent_decode_str(&v.replace('+', " "))
                    .decode_utf8_lossy()
                    .into_owned()
            })
    };
    if param("state").as_deref() != Some(state) {
        return None;
    }
    if let Some(code) = param("code") {
        return Some(Ok(code));
    }
    let error = param("error_description").or_else(|| param("error"))?;
    Some(Err(format!("Bitbucket login failed: {error}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_only_our_callback() {
        let parse = |target: &str| parse_callback(&format!("GET {target} HTTP/1.1\r\n"), "s1");
        assert_eq!(parse("/?state=s1&code=a%2Fb"), Some(Ok("a/b".into())));
        assert_eq!(parse("/callback?code=x&state=s1"), Some(Ok("x".into())));
        assert_eq!(parse("/?code=x&state=other"), None);
        assert_eq!(parse("/?code=x"), None);
        assert_eq!(parse("/favicon.ico"), None);
        assert_eq!(
            parse("/?state=s1&error=access_denied&error_description=User+said+no"),
            Some(Err("Bitbucket login failed: User said no".into()))
        );
    }
}
