use mockito::{Matcher, Server, ServerGuard};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};

const PROJECT: &str = "--project=testworkspace/testrepo";
const REPO: &str = "/repositories/testworkspace/testrepo";
// base64("testuser:myapppassword1234")
const AUTH: &str = "Basic dGVzdHVzZXI6bXlhcHBwYXNzd29yZDEyMzQ=";

/// A fresh, empty home dir per test.
fn home() -> PathBuf {
    static COUNTER: AtomicUsize = AtomicUsize::new(0);
    let dir = std::env::temp_dir().join(format!(
        "bb-rust-test-{}-{}",
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::SeqCst)
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// A home with saved credentials.
fn logged_in() -> PathBuf {
    let home = home();
    std::fs::create_dir_all(home.join(".bb-cli")).unwrap();
    std::fs::write(
        home.join(".bb-cli").join("config.json"),
        r#"{"username": "testuser", "api_token": "myapppassword1234"}"#,
    )
    .unwrap();
    home
}

fn fixture(name: &str) -> String {
    std::fs::read_to_string(Path::new("tests/fixtures").join(name)).unwrap()
}

fn command(server: &Server, home: &Path, args: &[&str]) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_bb"));
    cmd.args(args)
        .env("BITBUCKET_API_BASE_URL", server.url())
        .env("BITBUCKET_OAUTH_BASE_URL", server.url())
        .env("BITBUCKET_PIPELINE_WAIT_INTERVAL", "0")
        .env("HOME", home)
        .env("COLUMNS", "80")
        .env_remove("NO_COLOR")
        .env_remove("BITBUCKET_PROFILE")
        .stdin(Stdio::null());
    cmd
}

fn bb(server: &Server, home: &Path, args: &[&str]) -> (i32, String) {
    let out = command(server, home, args).output().unwrap();
    (
        out.status.code().unwrap(),
        String::from_utf8_lossy(&out.stdout).into_owned(),
    )
}

fn get(server: &mut ServerGuard, path: &str, body: &str) -> mockito::Mock {
    server
        .mock("GET", format!("{REPO}/{path}").as_str())
        .match_query(Matcher::Any)
        .match_header("authorization", AUTH)
        .with_body(body)
        .create()
}

/// `  label ....... value` at COLUMNS=80.
fn line(label: &str, value: &str) -> String {
    let dots = 76 - label.len() - value.len() - 2;
    format!("  {label} {} {value}\n", ".".repeat(dots))
}

#[test]
fn saves_and_shows_credentials() {
    let server = Server::new();
    let home = home();

    let (code, out) = bb(&server, &home, &["auth:show"]);
    assert_eq!(code, 1);
    assert!(
        out.contains(
            "  ERROR  Not authenticated. Run \"bb auth:login\" or \"bb auth:save\" first."
        ),
        "{out}"
    );

    let (code, out) = bb(&server, &home, &["auth:save"]);
    assert_eq!(code, 1);
    assert!(
        out.contains("Missing --email (or pass --interactive to be prompted)."),
        "{out}"
    );

    let (code, out) = bb(
        &server,
        &home,
        &["auth:save", "--email=testuser", "--token=myapppassword1234"],
    );
    assert_eq!(code, 0);
    let path = home.join(".bb-cli").join("config.json");
    assert!(
        out.contains(&format!("  INFO  Credentials saved to {}.", path.display())),
        "{out}"
    );
    assert_eq!(
        std::fs::read_to_string(&path).unwrap(),
        "{\n    \"username\": \"testuser\",\n    \"api_token\": \"myapppassword1234\"\n}"
    );

    let (code, out) = bb(&server, &home, &["auth:show"]);
    assert_eq!(code, 0);
    assert!(out.contains(&line("Email", "testuser")), "{out}");
    assert!(out.contains(&line("API Token", "********1234")), "{out}");
    assert!(!out.contains("myapppassword"), "{out}");
}

/// A home with an OAuth session (and an API token it must win over).
fn oauth_home(expires_at: u64) -> PathBuf {
    let home = logged_in();
    std::fs::write(
        home.join(".bb-cli").join("config.json"),
        json!({
            "username": "testuser",
            "api_token": "myapppassword1234",
            "oauth": {
                "client_id": "key",
                "client_secret": "secret",
                "access_token": "old-access",
                "refresh_token": "old-refresh",
                "expires_at": expires_at,
            },
        })
        .to_string(),
    )
    .unwrap();
    home
}

fn config(home: &Path) -> Value {
    let path = home.join(".bb-cli").join("config.json");
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

// base64("key:secret")
const CLIENT: &str = "Basic a2V5OnNlY3JldA==";

#[test]
fn logs_in_through_the_browser_callback() {
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::{TcpListener, TcpStream};

    let mut server = Server::new();
    let home = logged_in();
    let exchange = server
        .mock("POST", "/access_token")
        .match_header("authorization", CLIENT)
        .match_body(Matcher::AllOf(vec![
            Matcher::UrlEncoded("grant_type".into(), "authorization_code".into()),
            Matcher::UrlEncoded("code".into(), "the/code".into()),
        ]))
        .with_body(r#"{"access_token": "acc", "refresh_token": "ref", "expires_in": 7200}"#)
        .create();
    let port = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let port_arg = format!("--port={port}");
    let mut child = command(
        &server,
        &home,
        &[
            "auth:login",
            "--client-id=key",
            "--client-secret=secret",
            "--no-browser",
            &port_arg,
        ],
    )
    .stdout(Stdio::piped())
    .spawn()
    .unwrap();
    let mut stdout = BufReader::new(child.stdout.take().unwrap());
    let mut url = String::new();
    while !url.contains("/authorize?") {
        url.clear();
        assert!(stdout.read_line(&mut url).unwrap() > 0, "no URL printed");
    }
    assert!(url.contains("client_id=key&response_type=code"), "{url}");
    let state = url.trim().split_once("state=").unwrap().1;

    let visit = |query: &str| {
        let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
        write!(stream, "GET /?{query} HTTP/1.1\r\nHost: localhost\r\n\r\n").unwrap();
        let mut response = String::new();
        stream.read_to_string(&mut response).unwrap();
        response
    };
    assert!(visit("code=evil&state=wrong").starts_with("HTTP/1.1 404"));
    assert!(visit(&format!("state={state}&code=the%2Fcode")).starts_with("HTTP/1.1 200"));

    let mut rest = String::new();
    stdout.read_to_string(&mut rest).unwrap();
    assert!(child.wait().unwrap().success(), "{rest}");
    exchange.assert();
    let saved = config(&home);
    assert_eq!(saved["oauth"]["access_token"], "acc");
    assert_eq!(saved["oauth"]["refresh_token"], "ref");
    assert_eq!(saved["api_token"], "myapppassword1234");

    let (code, out) = bb(&server, &home, &["auth:show"]);
    assert_eq!(code, 0);
    assert!(out.contains(&line("Client ID", "key")), "{out}");
    assert!(!out.contains("secret"), "{out}");
}

#[test]
fn refreshes_an_expired_oauth_session_once() {
    let mut server = Server::new();
    let home = oauth_home(0);
    let refresh = server
        .mock("POST", "/access_token")
        .match_header("authorization", CLIENT)
        .match_body(Matcher::AllOf(vec![
            Matcher::UrlEncoded("grant_type".into(), "refresh_token".into()),
            Matcher::UrlEncoded("refresh_token".into(), "old-refresh".into()),
        ]))
        .with_body(r#"{"access_token": "new-access", "expires_in": 7200}"#)
        .expect(1)
        .create();
    let list = server
        .mock("GET", format!("{REPO}/pullrequests").as_str())
        .match_query(Matcher::Any)
        .match_header("authorization", "Bearer new-access")
        .with_body(r#"{"values": []}"#)
        .expect(2)
        .create();
    for _ in 0..2 {
        let (code, out) = bb(&server, &home, &["pr:list", PROJECT]);
        assert_eq!(code, 0, "{out}");
    }
    refresh.assert();
    list.assert();
    let saved = config(&home);
    assert_eq!(saved["oauth"]["access_token"], "new-access");
    // No new refresh token in the response: the old one stays.
    assert_eq!(saved["oauth"]["refresh_token"], "old-refresh");
}

#[test]
fn saves_a_rotated_refresh_token_unless_the_login_was_replaced() {
    let list = |server: &mut ServerGuard| {
        server
            .mock("GET", format!("{REPO}/pullrequests").as_str())
            .match_query(Matcher::Any)
            .match_header("authorization", "Bearer new-access")
            .with_body(r#"{"values": []}"#)
            .create()
    };
    let tokens =
        r#"{"access_token": "new-access", "refresh_token": "new-refresh", "expires_in": 7200}"#;

    let mut server = Server::new();
    let home = oauth_home(0);
    server
        .mock("POST", "/access_token")
        .with_body(tokens)
        .create();
    list(&mut server);
    let (code, out) = bb(&server, &home, &["pr:list", PROJECT]);
    assert_eq!(code, 0, "{out}");
    assert_eq!(config(&home)["oauth"]["refresh_token"], "new-refresh");

    // An auth:save lands while the refresh is in flight.
    let mut server = Server::new();
    let home = oauth_home(0);
    let path = home.join(".bb-cli").join("config.json");
    server
        .mock("POST", "/access_token")
        .with_body_from_request(move |_| {
            std::fs::write(&path, r#"{"username": "u", "api_token": "t"}"#).unwrap();
            tokens.into()
        })
        .create();
    list(&mut server);
    let (code, out) = bb(&server, &home, &["pr:list", PROJECT]);
    assert_eq!(code, 0, "{out}");
    assert_eq!(config(&home), json!({"username": "u", "api_token": "t"}));
}

#[test]
fn asks_for_a_new_login_when_the_oauth_session_is_dead() {
    let mut server = Server::new();
    server
        .mock("POST", "/access_token")
        .with_status(400)
        .with_body(r#"{"error": "invalid_grant", "error_description": "Token revoked"}"#)
        .create();
    server
        .mock("GET", format!("{REPO}/pullrequests").as_str())
        .match_query(Matcher::Any)
        .match_header("authorization", "Bearer old-access")
        .with_status(401)
        .create();

    let home = oauth_home(0);
    let (code, out) = bb(&server, &home, &["pr:list", PROJECT]);
    assert_eq!(code, 1);
    assert!(out.contains("Token revoked"), "{out}");
    assert!(out.contains("run \"bb auth:login\" again"), "{out}");
    assert_eq!(config(&home)["oauth"]["refresh_token"], "old-refresh");

    let (code, out) = bb(&server, &oauth_home(u32::MAX.into()), &["pr:list", PROJECT]);
    assert_eq!(code, 1);
    assert!(
        out.contains("Bitbucket rejected the saved session. Run \"bb auth:login\" again."),
        "{out}"
    );
}

fn save_token(server: &Server, home: &Path, email: &str, profile: &[&str]) -> String {
    let email_arg = format!("--email={email}");
    let mut args = vec!["auth:save", &email_arg, "--token=tok"];
    args.extend(profile);
    let (code, out) = bb(server, home, &args);
    assert_eq!(code, 0, "{out}");
    out
}

#[test]
fn switches_between_profiles() {
    let server = Server::new();
    let home = home();
    let who = |args: &[&str], env: Option<&str>| {
        let mut cmd = command(&server, &home, &[&["auth:show"], args].concat());
        if let Some(profile) = env {
            cmd.env("BITBUCKET_PROFILE", profile);
        }
        String::from_utf8_lossy(&cmd.output().unwrap().stdout).into_owned()
    };

    // The first login becomes the active one, whatever its name.
    save_token(&server, &home, "one", &["--profile=one"]);
    assert!(who(&[], None).contains(&line("Email", "one")));
    let out = save_token(&server, &home, "two", &["--profile=two"]);
    assert!(
        out.contains("Profile one stays active. Switch with \"bb auth:use two\""),
        "{out}"
    );
    save_token(&server, &home, "three", &["--profile=default"]);
    assert_eq!(config(&home)["username"], "three");

    // --profile, then BITBUCKET_PROFILE, then auth:use.
    assert!(who(&[], None).contains(&line("Email", "one")));
    assert!(who(&[], Some("two")).contains(&line("Email", "two")));
    assert!(who(&["--profile=default"], Some("two")).contains(&line("Email", "three")));
    let (code, out) = bb(&server, &home, &["auth:use", "two"]);
    assert_eq!(code, 0, "{out}");
    assert!(who(&[], None).contains(&line("Email", "two")));
    let (_, out) = bb(&server, &home, &["auth:list"]);
    assert!(out.contains("|   | default | three | API token |"), "{out}");
    assert!(out.contains("| * | two     | two   | API token |"), "{out}");

    for args in [
        &["auth:use", "nope"][..],
        &["auth:remove", "nope"],
        &["auth:show", "--profile=nope"],
        &["pr:list", PROJECT, "--profile=nope"],
    ] {
        let (code, out) = bb(&server, &home, args);
        assert_eq!(code, 1);
        assert!(
            out.contains("Profile \"nope\" has no saved login."),
            "{out}"
        );
    }
    let (code, out) = bb(&server, &home, &["auth:show", "--profile=a b"]);
    assert_eq!(code, 1);
    assert!(out.contains("Invalid profile name"), "{out}");
    // An unset variable in a script must not fall back to another account.
    let (code, _) = bb(&server, &home, &["auth:show", "--profile="]);
    assert_eq!(code, 1);

    // Removing the active profile hands over to the default one.
    let (code, out) = bb(&server, &home, &["auth:remove", "two"]);
    assert_eq!(code, 0, "{out}");
    assert!(who(&[], None).contains(&line("Email", "three")));
    let (code, _) = bb(&server, &home, &["auth:remove", "default"]);
    assert_eq!(code, 0);
    assert_eq!(
        config(&home),
        json!({"profiles": {"one": {"username": "one", "api_token": "tok"}}})
    );
}

#[test]
fn says_where_a_write_goes_when_there_are_several_profiles() {
    let mut server = Server::new();
    let home = logged_in();
    server
        .mock("POST", format!("{REPO}/pullrequests/1/approve").as_str())
        .with_body("{}")
        .create();
    get(&mut server, "pullrequests", r#"{"values": []}"#);
    let stderr = |args: &[&str]| {
        let out = command(&server, &home, args).output().unwrap();
        assert!(out.status.success());
        String::from_utf8_lossy(&out.stderr).into_owned()
    };
    let approve = ["pr:approve", "1", PROJECT];
    assert_eq!(stderr(&approve), "");
    save_token(&server, &home, "two", &["--profile=two"]);
    assert_eq!(
        stderr(&approve).trim_end(),
        "  [default] testworkspace/testrepo"
    );
    assert_eq!(stderr(&["pr:list", PROJECT]), "");
}

#[test]
fn a_refresh_stays_in_its_own_profile() {
    let mut server = Server::new();
    let home = oauth_home(u32::MAX.into());
    let mut data = config(&home);
    let mut oauth = data["oauth"].clone();
    oauth["expires_at"] = json!(0);
    oauth["refresh_token"] = json!("other-refresh");
    data["profiles"] = json!({"other": {"oauth": oauth}});
    std::fs::write(home.join(".bb-cli").join("config.json"), data.to_string()).unwrap();
    server
        .mock("POST", "/access_token")
        .match_body(Matcher::UrlEncoded(
            "refresh_token".into(),
            "other-refresh".into(),
        ))
        .with_body(
            r#"{"access_token": "new-access", "refresh_token": "new-refresh", "expires_in": 7200}"#,
        )
        .create();
    server
        .mock("GET", format!("{REPO}/pullrequests").as_str())
        .match_query(Matcher::Any)
        .match_header("authorization", "Bearer new-access")
        .with_body(r#"{"values": []}"#)
        .create();
    let (code, out) = bb(&server, &home, &["pr:list", PROJECT, "--profile=other"]);
    assert_eq!(code, 0, "{out}");
    let saved = config(&home);
    assert_eq!(
        saved["profiles"]["other"]["oauth"]["refresh_token"],
        "new-refresh"
    );
    assert_eq!(saved["oauth"], data["oauth"]);
    assert_eq!(saved["username"], "testuser");
}

#[test]
fn does_not_overwrite_a_broken_config() {
    let server = Server::new();
    let home = logged_in();
    let path = home.join(".bb-cli").join("config.json");
    std::fs::write(&path, "{\"profiles\": ").unwrap();
    let (code, out) = bb(&server, &home, &["auth:save", "--email=u", "--token=t"]);
    assert_eq!(code, 1);
    assert!(out.contains("Fix or delete it first."), "{out}");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "{\"profiles\": ");
}

#[test]
fn reads_legacy_app_password_config() {
    let server = Server::new();
    let home = home();
    std::fs::create_dir_all(home.join(".bb-cli")).unwrap();
    std::fs::write(
        home.join(".bb-cli").join("config.json"),
        r#"{"username": "old", "app_password": "secret9876"}"#,
    )
    .unwrap();
    let (code, out) = bb(&server, &home, &["auth:show"]);
    assert_eq!(code, 0);
    assert!(out.contains(&line("API Token", "********9876")), "{out}");
}

#[test]
fn prompts_only_with_interactive() {
    let server = Server::new();
    let home = home();
    let mut child = command(&server, &home, &["auth:save", "--interactive"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    use std::io::Write;
    child
        .stdin
        .take()
        .unwrap()
        .write_all(b"me@example.com\ntok\n")
        .unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success());
    let saved = std::fs::read_to_string(home.join(".bb-cli").join("config.json")).unwrap();
    assert!(saved.contains("me@example.com") && saved.contains("\"tok\""));
}

#[test]
fn lists_pull_requests() {
    let mut server = Server::new();
    let home = logged_in();
    let mock = server
        .mock("GET", format!("{REPO}/pullrequests").as_str())
        .match_query(Matcher::AllOf(vec![
            Matcher::UrlEncoded("state".into(), "OPEN".into()),
            Matcher::UrlEncoded("q".into(), "destination.branch.name = \"main\"".into()),
        ]))
        .match_header("authorization", AUTH)
        .with_body(fixture("pull-requests.json"))
        .create();
    let (code, out) = bb(&server, &home, &["pr:list", "--destination=main", PROJECT]);
    mock.assert();
    assert_eq!(code, 0);
    assert!(
        out.contains("| 1  | OPEN  | Feature branch | John Doe   | feature/test    | main        | 2024-01-02 10:00 |"),
        "{out}"
    );
    assert!(out.contains("Bugfix branch"), "{out}");
}

#[test]
fn shows_no_results() {
    let mut server = Server::new();
    let home = logged_in();
    get(&mut server, "pullrequests", r#"{"values": []}"#);
    let (code, out) = bb(&server, &home, &["pr:l", PROJECT]);
    assert_eq!(code, 0);
    assert!(out.contains("  INFO  No results found."), "{out}");
}

#[test]
fn reports_api_errors() {
    let mut server = Server::new();
    let home = logged_in();
    server
        .mock("GET", format!("{REPO}/pullrequests/9/diffstat").as_str())
        .with_status(404)
        .with_body(r#"{"type": "error", "error": {"message": "Not found"}}"#)
        .create();
    server
        .mock("GET", format!("{REPO}/pullrequests").as_str())
        .match_query(Matcher::Any)
        .with_status(401)
        .create();
    let (code, out) = bb(&server, &home, &["pr:files", "9", PROJECT]);
    assert_eq!(code, 1);
    assert!(
        out.contains("  ERROR  Bitbucket API error: Not found."),
        "{out}"
    );
    let (code, out) = bb(&server, &home, &["pr:list", PROJECT]);
    assert_eq!(code, 1);
    assert!(
        out.contains("API tokens require your Atlassian account email"),
        "{out}"
    );
}

#[test]
fn creates_or_updates_a_pull_request() {
    let mut server = Server::new();
    let home = logged_in();
    let lookup = server
        .mock("GET", format!("{REPO}/pullrequests").as_str())
        .match_query(Matcher::AllOf(vec![
            Matcher::UrlEncoded("state".into(), "OPEN".into()),
            Matcher::UrlEncoded("q".into(), "source.branch.name = \"feature/new\"".into()),
        ]))
        .with_body(r#"{"values": []}"#)
        .create();
    let file = home.join("body.md");
    std::fs::write(&file, "line 1\nline 2").unwrap();
    let create = server
        .mock("POST", format!("{REPO}/pullrequests").as_str())
        .match_body(Matcher::Json(json!({
            "title": "feature/new",
            "summary": {"raw": "line 1\nline 2"},
            "source": {"branch": {"name": "feature/new"}},
            "destination": {"branch": {"name": "main"}},
            "close_source_branch": true,
            "reviewers": [{"uuid": "{a}"}, {"uuid": "{b}"}],
        })))
        .with_body(fixture("pull-request-created.json"))
        .create();
    let file_arg = format!("--description-file={}", file.display());
    let (code, out) = bb(
        &server,
        &home,
        &[
            "pr:create",
            "feature/new",
            &file_arg,
            "--close-source",
            "--reviewers={a}, {b}",
            PROJECT,
        ],
    );
    lookup.assert();
    create.assert();
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("  INFO  PR #3 created: New feature."), "{out}");
    assert!(
        out.contains(&line(
            "URL",
            "https://bitbucket.org/workspace/repo/pull-requests/3"
        )),
        "{out}"
    );

    let mut server = Server::new();
    server
        .mock("GET", format!("{REPO}/pullrequests").as_str())
        .match_query(Matcher::Any)
        .with_body(r#"{"values": [{"id": 3}]}"#)
        .create();
    let update = server
        .mock("PUT", format!("{REPO}/pullrequests/3").as_str())
        .match_body(Matcher::PartialJson(json!({
            "title": "New feature",
            "summary": {"raw": "Description"},
            "destination": {"branch": {"name": "develop"}},
            "close_source_branch": false,
        })))
        .with_body(fixture("pull-request-created.json"))
        .create();
    let (code, out) = bb(
        &server,
        &home,
        &[
            "pr:create",
            "feature/new",
            "develop",
            "--title=New feature",
            "--description=Description",
            PROJECT,
        ],
    );
    update.assert();
    assert_eq!(code, 0);
    assert!(out.contains("  INFO  PR #3 updated: New feature."), "{out}");

    let (code, out) = bb(
        &server,
        &home,
        &["pr:create", "x", "--description-file=missing.md", PROJECT],
    );
    assert_eq!(code, 1);
    assert!(
        out.contains("Unable to read description file: missing.md"),
        "{out}"
    );
}

#[test]
fn approves_all_open_pull_requests() {
    let mut server = Server::new();
    let home = logged_in();
    get(&mut server, "pullrequests", &fixture("pull-requests.json"));
    let one = server
        .mock("POST", format!("{REPO}/pullrequests/1/approve").as_str())
        .match_body(Matcher::Exact(String::new()))
        .with_body(fixture("approve.json"))
        .create();
    let two = server
        .mock("POST", format!("{REPO}/pullrequests/2/approve").as_str())
        .with_body("{}")
        .create();
    let (code, out) = bb(&server, &home, &["pr:approve", "0", PROJECT]);
    one.assert();
    two.assert();
    assert_eq!(code, 0);
    assert!(out.contains("  INFO  PR #1 approved."), "{out}");
    assert!(out.contains("  INFO  PR #2 approved."), "{out}");
}

#[test]
fn reviews_merges_and_declines() {
    let mut server = Server::new();
    let home = logged_in();
    let cases: [(&str, &str, &str, &str); 5] = [
        (
            "pr:unapprove",
            "DELETE",
            "approve",
            "PR #5 approval removed.",
        ),
        (
            "pr:request-changes",
            "POST",
            "request-changes",
            "Changes requested on PR #5.",
        ),
        (
            "pr:unrequest-changes",
            "DELETE",
            "request-changes",
            "Change request removed from PR #5.",
        ),
        ("pr:decline", "POST", "decline", "PR #5 declined."),
        ("pr:merge", "POST", "merge", "PR #5 merged."),
    ];
    for (cmd, method, path, message) in cases {
        let mock = server
            .mock(method, format!("{REPO}/pullrequests/5/{path}").as_str())
            .with_status(if method == "DELETE" { 204 } else { 200 })
            .create();
        let (code, out) = bb(&server, &home, &[cmd, "5", PROJECT]);
        mock.assert();
        assert_eq!(code, 0, "{cmd}: {out}");
        assert!(out.contains(&format!("  INFO  {message}")), "{out}");
    }
    let merge = server
        .mock("POST", format!("{REPO}/pullrequests/6/merge").as_str())
        .match_body(Matcher::Json(
            json!({"merge_strategy": "squash", "close_source_branch": true}),
        ))
        .create();
    let (code, _) = bb(
        &server,
        &home,
        &[
            "pr:merge",
            "6",
            "--strategy=squash",
            "--close-source",
            PROJECT,
        ],
    );
    merge.assert();
    assert_eq!(code, 0);
}

#[test]
fn shows_diff_files_and_commits() {
    let mut server = Server::new();
    let home = logged_in();
    server
        .mock("GET", format!("{REPO}/pullrequests/1/diff").as_str())
        .match_header("accept", "text/plain")
        .with_body("diff --git a/x b/x\n+added")
        .create();
    let (code, out) = bb(&server, &home, &["pr:diff", "1", PROJECT]);
    assert_eq!(code, 0);
    assert_eq!(out, "diff --git a/x b/x\n+added\n");

    get(
        &mut server,
        "pullrequests/1/diffstat",
        &fixture("pull-request-diffstat.json"),
    );
    let (code, out) = bb(&server, &home, &["pr:files", "1", PROJECT]);
    assert_eq!(code, 0);
    assert!(out.contains("Added / Removed"), "{out}");

    // Two pages: the second comes from the absolute `next` URL.
    let page2 = format!("{}{REPO}/pullrequests/1/commits?page=2", server.url());
    server
        .mock("GET", format!("{REPO}/pullrequests/1/commits").as_str())
        .match_query(Matcher::Missing)
        .with_body(
            json!({"values": [{"hash": "aaaaaaaaaaaaaaaa", "author": {"raw": "A <a@x>"}, "message": "first\n", "date": "2024-01-01T10:00:00+00:00"}], "next": page2})
                .to_string(),
        )
        .create();
    server
        .mock("GET", format!("{REPO}/pullrequests/1/commits").as_str())
        .match_query(Matcher::UrlEncoded("page".into(), "2".into()))
        .with_body(
            json!({"values": [{"hash": "bbbbbbbbbbbbbbbb", "author": {"user": {"display_name": "Bea"}}, "message": "second"}]})
                .to_string(),
        )
        .create();
    let (code, out) = bb(&server, &home, &["pr:commits", "1", PROJECT]);
    assert_eq!(code, 0);
    assert!(
        out.contains("| aaaaaaaaaaaa | A <a@x> | first   | 2024-01-01 10:00 |"),
        "{out}"
    );
    assert!(
        out.contains("| bbbbbbbbbbbb | Bea     | second  | -                |"),
        "{out}"
    );
}

#[test]
fn lists_and_filters_branches() {
    let mut server = Server::new();
    let home = logged_in();
    get(&mut server, "refs/branches", &fixture("branches.json"));
    let (code, out) = bb(&server, &home, &["branch:list", PROJECT]);
    assert_eq!(code, 0);
    assert!(
        out.contains("| main         | abc123def456 | John Doe   | 2024-01-01 10:00 |"),
        "{out}"
    );
    let (code, out) = bb(&server, &home, &["branch:user", "jane", PROJECT]);
    assert_eq!(code, 0);
    assert!(
        out.contains("feature/test") && !out.contains("| main"),
        "{out}"
    );

    let mut server = Server::new();
    let mock = server
        .mock("GET", format!("{REPO}/refs/branches").as_str())
        .match_query(Matcher::UrlEncoded("q".into(), "name ~ \"feat\"".into()))
        .with_body(fixture("branches.json"))
        .create();
    let (code, _) = bb(&server, &home, &["branch:name", "feat", PROJECT]);
    mock.assert();
    assert_eq!(code, 0);
}

#[test]
fn manages_environments() {
    let mut server = Server::new();
    let home = logged_in();
    get(&mut server, "environments/", &fixture("environments.json"));
    let (code, out) = bb(&server, &home, &["env:list", PROJECT]);
    assert_eq!(code, 0);
    assert!(
        out.contains("| env-uuid-staging    | Staging    | staging    | Staging    |"),
        "{out}"
    );

    get(
        &mut server,
        "deployments_config/environments/env1/variables",
        &fixture("environment-variables.json"),
    );
    let (code, out) = bb(&server, &home, &["env:variables", "env1", PROJECT]);
    assert_eq!(code, 0);
    assert!(
        out.contains("| var-uuid-1 | APP_ENV    | staging  | No      |"),
        "{out}"
    );
    assert!(
        out.contains("| var-uuid-2 | APP_SECRET | ******** | Yes     |"),
        "{out}"
    );

    let create = server
        .mock(
            "POST",
            format!("{REPO}/deployments_config/environments/env1/variables").as_str(),
        )
        .match_body(Matcher::Json(
            json!({"key": "K", "value": "V", "secured": true}),
        ))
        .with_body(fixture("environment-variable-created.json"))
        .create();
    let (code, out) = bb(
        &server,
        &home,
        &[
            "env:create-variable",
            "env1",
            "--key=K",
            "--value=V",
            "--secured",
            PROJECT,
        ],
    );
    create.assert();
    assert_eq!(code, 0);
    assert!(out.contains("  INFO  Variable 'K' created."), "{out}");

    let update = server
        .mock(
            "PUT",
            format!("{REPO}/deployments_config/environments/env1/variables/v1").as_str(),
        )
        .match_body(Matcher::Json(json!({"value": "V2", "secured": false})))
        .with_body(fixture("environment-variable-updated.json"))
        .create();
    let (code, out) = bb(
        &server,
        &home,
        &[
            "env:update-variable",
            "env1",
            "--variable=v1",
            "--value=V2",
            PROJECT,
        ],
    );
    update.assert();
    assert_eq!(code, 0);
    assert!(out.contains("  INFO  Variable updated."), "{out}");

    let (code, out) = bb(&server, &home, &["env:update-variable", "env1", PROJECT]);
    assert_eq!(code, 1);
    assert!(out.contains("Missing --variable"), "{out}");
}

#[test]
fn shows_and_triggers_pipelines() {
    let mut server = Server::new();
    let home = logged_in();
    get(
        &mut server,
        "pipelines/pipeline-uuid-123",
        &fixture("pipeline.json"),
    );
    let (code, out) = bb(
        &server,
        &home,
        &["pipeline:get", "pipeline-uuid-123", PROJECT],
    );
    assert_eq!(code, 0);
    assert!(out.contains(&line("Build Number", "42")), "{out}");
    assert!(
        out.contains(&line("State", "COMPLETED (SUCCESSFUL)")),
        "{out}"
    );
    assert!(
        out.contains(&line("Completed", "2024-01-01 10:05")),
        "{out}"
    );
    assert!(out.contains(&line("Duration", "300s")), "{out}");

    let latest = server
        .mock("GET", format!("{REPO}/pipelines/").as_str())
        .match_query(Matcher::AllOf(vec![
            Matcher::UrlEncoded("sort".into(), "-created_on".into()),
            Matcher::UrlEncoded("pagelen".into(), "1".into()),
        ]))
        .with_body(fixture("pipelines-list.json"))
        .create();
    let (code, out) = bb(&server, &home, &["pipeline:latest", PROJECT]);
    latest.assert();
    assert_eq!(code, 0);
    assert!(out.contains("Build Number"), "{out}");

    let run = server
        .mock("POST", format!("{REPO}/pipelines/").as_str())
        .match_body(Matcher::Json(json!({"target": {
            "ref_type": "branch", "type": "pipeline_ref_target", "ref_name": "main",
            "selector": {"type": "custom", "pattern": "deploy"}}})))
        .with_body(fixture("pipeline-pending.json"))
        .create();
    let (code, out) = bb(
        &server,
        &home,
        &["pipeline:custom", "main", "deploy", PROJECT],
    );
    run.assert();
    assert_eq!(code, 0);
    assert!(
        out.contains("  INFO  Custom pipeline #43 triggered (pattern: 'deploy') on branch 'main'."),
        "{out}"
    );
    assert!(out.contains(&line("UUID", "pipeline-uuid-456")), "{out}");
    assert!(out.contains(&line("State", "PENDING")), "{out}");
}

#[test]
fn waits_for_a_pipeline() {
    let mut server = Server::new();
    let home = logged_in();
    let pending = server
        .mock("GET", format!("{REPO}/pipelines/p1").as_str())
        .with_body(fixture("pipeline-pending.json"))
        .expect(1)
        .create();
    let (code, out) = {
        let done = server
            .mock("GET", format!("{REPO}/pipelines/p1").as_str())
            .with_body(fixture("pipeline.json"))
            .create();
        let _ = &done;
        bb(&server, &home, &["pipeline:wait", "p1", PROJECT])
    };
    pending.assert();
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("  INFO  Waiting for pipeline p1..."), "{out}");
    assert!(out.contains("\r  PENDING \r  COMPLETED \n"), "{out:?}");
    assert!(out.contains(&line("Result", "SUCCESSFUL")), "{out}");

    let mut server = Server::new();
    let mut failed: Value = serde_json::from_str(&fixture("pipeline.json")).unwrap();
    failed["state"]["result"]["name"] = "FAILED".into();
    get(
        &mut server,
        "pipelines/",
        &json!({"values": [failed]}).to_string(),
    );
    get(
        &mut server,
        "pipelines/pipeline-uuid-123",
        &failed.to_string(),
    );
    let (code, out) = bb(&server, &home, &["pipeline:wait", PROJECT]);
    assert_eq!(code, 1);
    assert!(
        out.contains("Waiting for pipeline pipeline-uuid-123..."),
        "{out}"
    );

    let mut server = Server::new();
    get(&mut server, "pipelines/", r#"{"values": []}"#);
    let (code, out) = bb(&server, &home, &["pipeline:wait", PROJECT]);
    assert_eq!(code, 1);
    assert!(out.contains("  ERROR  No pipelines found."), "{out}");
}

#[test]
fn detects_the_repository_from_git() {
    let server = Server::new();
    let home = home();
    let repo = home.join("repo");
    std::fs::create_dir_all(&repo).unwrap();
    let git = |args: &[&str]| {
        assert!(
            Command::new("git")
                .args(args)
                .current_dir(&repo)
                .output()
                .unwrap()
                .status
                .success()
        );
    };
    git(&["init", "-q"]);
    let out = command(&server, &home, &["browse:show"])
        .current_dir(&repo)
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&out.stdout).contains("no origin remote found"));

    git(&[
        "remote",
        "add",
        "origin",
        "git@bitbucket.org:myws/myrepo.git",
    ]);
    let out = command(&server, &home, &["browse:show"])
        .current_dir(&repo)
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "https://bitbucket.org/myws/myrepo\n"
    );

    let (code, out) = bb(&server, &home, &["browse:show", "--project=invalid"]);
    assert_eq!(code, 1);
    assert!(
        out.contains("Invalid project format: invalid. Expected owner/repo."),
        "{out}"
    );
}
