mod bitbucket;
mod oauth;
mod out;

use bitbucket::{Client, Credentials};
use clap::{ArgAction, CommandFactory, Parser, Subcommand};
use out::Out;
use serde_json::{Value, json};
use std::io::{BufRead, IsTerminal, Read, Write};
use std::process::ExitCode;

const REPO_OWNER: &str = "jeffersongoncalves";
const REPO_NAME: &str = "bb-rust";

/// A modern Bitbucket Cloud CLI: pull requests, pipelines, branches and environments.
#[derive(Parser)]
#[command(name = "bb", version)]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,
    /// Do not ask any interactive question
    #[arg(short = 'n', long, global = true)]
    no_interaction: bool,
    /// Increase the verbosity of messages
    #[arg(short = 'v', action = ArgAction::Count, global = true, hide = true)]
    verbose: u8,
    /// Force ANSI output
    #[arg(long, global = true, hide = true)]
    ansi: bool,
    /// Disable ANSI output
    #[arg(long, global = true, hide = true)]
    no_ansi: bool,
    /// Saved login to use (default: $BITBUCKET_PROFILE, else the one from auth:use)
    #[arg(
        long,
        global = true,
        value_name = "NAME",
        value_parser = clap::builder::NonEmptyStringValueParser::new()
    )]
    profile: Option<String>,
}

#[derive(clap::Args)]
struct Project {
    /// The repository (owner/repo)
    #[arg(long)]
    project: Option<String>,
}

#[derive(clap::Args)]
struct PrId {
    /// Pull request ID
    id: String,
    #[command(flatten)]
    project: Project,
}

#[derive(Subcommand)]
enum Command {
    /// Open repository in browser
    Browse(Project),
    /// Update the bb CLI to the latest version
    SelfUpdate {
        /// Only check for updates without installing
        #[arg(long)]
        check: bool,
    },
    /// List the saved logins
    #[command(name = "auth:list")]
    AuthList,
    /// Choose the login commands use by default
    #[command(name = "auth:use")]
    AuthUse {
        /// Profile name (see auth:list)
        name: String,
    },
    /// Delete a saved login from this computer
    #[command(name = "auth:remove")]
    AuthRemove {
        /// Profile name (see auth:list)
        name: String,
    },
    /// Log in through the browser with your own Bitbucket OAuth client
    #[command(name = "auth:login")]
    AuthLogin {
        /// OAuth client ID (default: the saved one)
        #[arg(long)]
        client_id: Option<String>,
        /// OAuth client secret (default: the saved one)
        #[arg(long)]
        client_secret: Option<String>,
        /// Local port of the client's callback URL
        #[arg(long, default_value_t = 8976)]
        port: u16,
        /// Only print the authorization URL
        #[arg(long)]
        no_browser: bool,
        /// Prompt for missing client ID and secret
        #[arg(long)]
        interactive: bool,
    },
    /// Save Bitbucket credentials (email and API token)
    #[command(name = "auth:save")]
    AuthSave {
        /// Bitbucket account email
        #[arg(long)]
        email: Option<String>,
        /// Bitbucket API token
        #[arg(long)]
        token: Option<String>,
        /// Prompt for missing email and token
        #[arg(long)]
        interactive: bool,
    },
    /// Show saved Bitbucket credentials
    #[command(name = "auth:show")]
    AuthShow,
    /// List repository branches
    #[command(name = "branch:list")]
    BranchList(Project),
    /// List branches matching a name pattern
    #[command(name = "branch:name")]
    BranchName {
        /// Pattern to filter branch names
        pattern: String,
        #[command(flatten)]
        project: Project,
    },
    /// List branches by a specific user
    #[command(name = "branch:user")]
    BranchUser {
        /// Username to filter by
        name: String,
        #[command(flatten)]
        project: Project,
    },
    /// Show repository URL without opening browser
    #[command(name = "browse:show")]
    BrowseShow(Project),
    /// Create an environment variable
    #[command(name = "env:create-variable")]
    EnvCreateVariable {
        /// Environment UUID
        environment: String,
        /// Variable key
        #[arg(long)]
        key: Option<String>,
        /// Variable value
        #[arg(long)]
        value: Option<String>,
        /// Mark as secured
        #[arg(long)]
        secured: bool,
        /// Prompt for missing key, value and secured flag
        #[arg(long)]
        interactive: bool,
        #[command(flatten)]
        project: Project,
    },
    /// List deployment environments
    #[command(name = "env:list")]
    EnvList(Project),
    /// Update an environment variable
    #[command(name = "env:update-variable")]
    EnvUpdateVariable {
        /// Environment UUID
        environment: String,
        /// Variable UUID
        #[arg(long)]
        variable: Option<String>,
        /// New variable value
        #[arg(long)]
        value: Option<String>,
        /// Mark as secured
        #[arg(long)]
        secured: bool,
        /// Prompt for missing variable, value and secured flag
        #[arg(long)]
        interactive: bool,
        #[command(flatten)]
        project: Project,
    },
    /// List environment variables
    #[command(name = "env:variables")]
    EnvVariables {
        /// Environment UUID
        environment: String,
        #[command(flatten)]
        project: Project,
    },
    /// Trigger a custom pipeline
    #[command(name = "pipeline:custom")]
    PipelineCustom {
        /// Branch to run the pipeline on
        branch: String,
        /// Custom pipeline pattern name
        pattern: String,
        #[command(flatten)]
        project: Project,
    },
    /// Get pipeline details
    #[command(name = "pipeline:get")]
    PipelineGet {
        /// Pipeline UUID or build number
        id: String,
        #[command(flatten)]
        project: Project,
    },
    /// Get the latest pipeline
    #[command(name = "pipeline:latest")]
    PipelineLatest(Project),
    /// Trigger a pipeline for a branch
    #[command(name = "pipeline:run")]
    PipelineRun {
        /// Branch to run the pipeline on
        branch: String,
        #[command(flatten)]
        project: Project,
    },
    /// Wait for a pipeline to complete
    #[command(name = "pipeline:wait")]
    PipelineWait {
        /// Pipeline UUID (defaults to latest)
        id: Option<String>,
        #[command(flatten)]
        project: Project,
    },
    /// Approve pull request(s)
    #[command(name = "pr:approve")]
    PrApprove {
        /// Pull request ID(s), use 0 to approve all open PRs
        #[arg(required = true)]
        id: Vec<String>,
        #[command(flatten)]
        project: Project,
    },
    /// List commits in a pull request
    #[command(name = "pr:commits")]
    PrCommits(PrId),
    /// Create a pull request, or update it if one is already open for the source branch
    #[command(name = "pr:create")]
    PrCreate {
        /// Source branch
        source: String,
        /// Destination branch (defaults to main)
        destination: Option<String>,
        /// Pull request title (defaults to the source branch)
        #[arg(long)]
        title: Option<String>,
        /// Pull request description (defaults to empty)
        #[arg(long)]
        description: Option<String>,
        /// Read the description from a file (use - for stdin)
        #[arg(long)]
        description_file: Option<String>,
        /// Prompt for missing title and description
        #[arg(long)]
        interactive: bool,
        /// Comma-separated list of reviewer UUIDs
        #[arg(long)]
        reviewers: Option<String>,
        /// Close source branch after merge
        #[arg(long)]
        close_source: bool,
        #[command(flatten)]
        project: Project,
    },
    /// Decline a pull request
    #[command(name = "pr:decline")]
    PrDecline(PrId),
    /// Show pull request diff
    #[command(name = "pr:diff")]
    PrDiff(PrId),
    /// List files changed in a pull request
    #[command(name = "pr:files")]
    PrFiles(PrId),
    /// List pull requests
    #[command(name = "pr:list")]
    PrList {
        /// Filter by state (OPEN, MERGED, DECLINED, SUPERSEDED)
        #[arg(long, default_value = "OPEN")]
        state: String,
        /// Filter by destination branch
        #[arg(long)]
        destination: Option<String>,
        #[command(flatten)]
        project: Project,
    },
    /// Merge a pull request
    #[command(name = "pr:merge")]
    PrMerge {
        /// Pull request ID
        id: String,
        /// Merge strategy (merge_commit, squash, fast_forward)
        #[arg(long)]
        strategy: Option<String>,
        /// Close source branch after merge
        #[arg(long)]
        close_source: bool,
        #[command(flatten)]
        project: Project,
    },
    /// Request changes on a pull request
    #[command(name = "pr:request-changes")]
    PrRequestChanges(PrId),
    /// Remove approval from a pull request
    #[command(name = "pr:unapprove")]
    PrUnapprove(PrId),
    /// Remove change request from a pull request
    #[command(name = "pr:unrequest-changes")]
    PrUnrequestChanges(PrId),
}

/// Ok(false) is a handled failure (message already printed); Err is a
/// message printed as an ERROR line (HandlesApiErrors).
type Outcome = Result<bool, String>;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    let cli = match Cli::try_parse_from(expand_command(args)) {
        Ok(cli) => cli,
        Err(e) => {
            let _ = e.print();
            // Like Symfony Console: usage errors exit 1, help/version exit 0.
            return ExitCode::from(u8::from(e.use_stderr()));
        }
    };
    let force_color = match (cli.ansi, cli.no_ansi) {
        (_, true) => Some(false),
        (true, _) => Some(true),
        _ => None,
    };
    let out = Out::new(force_color);
    let Some(command) = cli.command else {
        let _ = Cli::command().print_help();
        return ExitCode::SUCCESS;
    };
    match bitbucket::select_profile(cli.profile)
        .and_then(|()| run(&out, command, !cli.no_interaction))
    {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(e) => {
            out.error(&e);
            ExitCode::FAILURE
        }
    }
}

/// Symfony-style command abbreviations: `bb pr:l`, `bb pip:lat`, ...
fn expand_command(mut args: Vec<String>) -> Vec<String> {
    let Some(given) = args.get(1).filter(|a| !a.starts_with('-')).cloned() else {
        return args;
    };
    let names: Vec<String> = Cli::command()
        .get_subcommands()
        .map(|c| c.get_name().to_string())
        .collect();
    if names.contains(&given) {
        return args;
    }
    let parts: Vec<String> = given.to_lowercase().split(':').map(String::from).collect();
    let matches: Vec<&String> = names
        .iter()
        .filter(|name| {
            let segments: Vec<&str> = name.split(':').collect();
            segments.len() == parts.len()
                && segments
                    .iter()
                    .zip(&parts)
                    .all(|(s, p)| s.starts_with(p.as_str()))
        })
        .collect();
    if let [only] = matches[..] {
        args[1] = only.clone();
    }
    args
}

/// Credentials, then the repository: the order the PHP version failed in.
fn client(project: &Project) -> Result<Client, String> {
    let credentials = bitbucket::load_credentials().ok_or_else(bitbucket::not_authenticated)?;
    let (workspace, repo_slug) = bitbucket::resolve_repository(project.project.as_deref())?;
    Ok(Client::new(credentials, &workspace, &repo_slug))
}

/// A first login becomes the active profile; a later one says how to switch.
fn after_login(out: &Out) -> Result<(), String> {
    let (name, active) = (bitbucket::profile(), bitbucket::active_profile());
    if name == active {
        return Ok(());
    }
    if bitbucket::profiles().iter().any(|(n, _)| *n == active) {
        out.info(&format!(
            "Profile {active} stays active. Switch with \"bb auth:use {name}\", or pass --profile={name}"
        ));
        return Ok(());
    }
    bitbucket::activate_profile(name)
}

fn require_profile(name: &str) -> Result<(), String> {
    if bitbucket::profiles().iter().any(|(n, _)| n == name) {
        return Ok(());
    }
    Err(bitbucket::no_such_profile(name))
}

fn run(out: &Out, command: Command, can_prompt: bool) -> Outcome {
    match command {
        Command::Browse(project) => {
            let (workspace, repo) = bitbucket::resolve_repository(project.project.as_deref())?;
            let url = format!("https://bitbucket.org/{workspace}/{repo}");
            open_browser(&url);
            out.info(&format!("Opening {url}"));
            Ok(true)
        }
        Command::BrowseShow(project) => {
            let (workspace, repo) = bitbucket::resolve_repository(project.project.as_deref())?;
            println!("https://bitbucket.org/{workspace}/{repo}");
            Ok(true)
        }
        Command::SelfUpdate { check } => Ok(self_update(out, check)),
        Command::AuthList => {
            let rows: Vec<_> = bitbucket::profiles()
                .into_iter()
                .map(|(name, credentials)| {
                    let mark = if name == bitbucket::profile() {
                        "*"
                    } else {
                        ""
                    };
                    let (login, method) = match credentials {
                        Credentials::ApiToken { username, .. } => (username, "API token"),
                        Credentials::OAuth(tokens) => {
                            (format!("client {}", tokens.client_id), "OAuth")
                        }
                    };
                    vec![mark.into(), name, login, method.into()]
                })
                .collect();
            render_table(out, &["", "Profile", "Login", "Method"], &rows);
            Ok(true)
        }
        Command::AuthUse { name } => {
            require_profile(&name)?;
            bitbucket::activate_profile(&name)?;
            out.info(&format!("Now using profile {name}"));
            if let Some(other) = std::env::var("BITBUCKET_PROFILE")
                .ok()
                .filter(|p| !p.is_empty() && *p != name)
            {
                out.info(&format!(
                    "BITBUCKET_PROFILE={other} still wins in this terminal"
                ));
            }
            Ok(true)
        }
        Command::AuthRemove { name } => {
            require_profile(&name)?;
            bitbucket::remove_profile(&name)?;
            out.info(&format!("Profile {name} deleted"));
            Ok(true)
        }
        Command::AuthLogin {
            client_id,
            client_secret,
            port,
            no_browser,
            interactive,
        } => {
            let interactive = interactive && can_prompt;
            let saved = bitbucket::load_oauth();
            let client_id = option_or_prompt(
                "client-id",
                client_id.or_else(|| saved.as_ref().map(|t| t.client_id.clone())),
                interactive,
                || ask("OAuth client ID", None, false),
            )?;
            // A saved secret only belongs to its own client.
            let saved_secret = saved
                .filter(|t| t.client_id == client_id)
                .map(|t| t.client_secret);
            let client_secret = option_or_prompt(
                "client-secret",
                client_secret.or(saved_secret),
                interactive,
                || ask("OAuth client secret", None, true),
            )?;
            let tokens = oauth::login(&client_id, &client_secret, port, |url| {
                out.two_column("Callback URL", &format!("http://localhost:{port}"));
                println!("\n  Authorize bb in your browser:\n\n  {url}\n");
                if !no_browser {
                    open_browser(url);
                }
            })?;
            bitbucket::save_oauth(&tokens)?;
            out.info(&format!(
                "Logged in. Session saved to {}",
                bitbucket::config_path().display()
            ));
            after_login(out)?;
            Ok(true)
        }
        Command::AuthSave {
            email,
            token,
            interactive,
        } => {
            let interactive = interactive && can_prompt;
            let username = option_or_prompt("email", email, interactive, || {
                ask("Bitbucket account email", None, false)
            })?;
            let api_token = option_or_prompt("token", token, interactive, || {
                ask("Bitbucket API token", None, true)
            })?;
            let path = bitbucket::config_path().display().to_string();
            bitbucket::save_credentials(&username, &api_token)?;
            out.info(&format!("Credentials saved to {path}"));
            after_login(out)?;
            Ok(true)
        }
        Command::AuthShow => {
            let credentials =
                bitbucket::load_credentials().ok_or_else(bitbucket::not_authenticated)?;
            out.two_column("Profile", bitbucket::profile());
            match credentials {
                Credentials::ApiToken {
                    username,
                    api_token,
                } => {
                    out.two_column("Email", &username);
                    out.two_column(
                        "API Token",
                        &format!("********{}", last_chars(&api_token, 4)),
                    );
                }
                Credentials::OAuth(tokens) => {
                    out.two_column("Method", "OAuth");
                    out.two_column("Client ID", &tokens.client_id);
                }
            }
            out.two_column(
                "Config Path",
                &bitbucket::config_path().display().to_string(),
            );
            Ok(true)
        }
        Command::BranchList(project) => {
            let response = client(&project)?.get("refs/branches", &[])?;
            branches_table(out, &values(&response));
            Ok(true)
        }
        Command::BranchName { pattern, project } => {
            let branches = client(&project)?
                .paginate("refs/branches", &[("q", format!("name ~ \"{pattern}\""))])?;
            branches_table(out, &branches);
            Ok(true)
        }
        Command::BranchUser { name, project } => {
            let needle = name.to_ascii_lowercase();
            let branches: Vec<Value> = client(&project)?
                .paginate("refs/branches", &[])?
                .into_iter()
                .filter(|b| {
                    branch_author(b)
                        .unwrap_or_default()
                        .to_ascii_lowercase()
                        .contains(&needle)
                })
                .collect();
            branches_table(out, &branches);
            Ok(true)
        }
        Command::EnvCreateVariable {
            environment,
            key,
            value,
            secured,
            interactive,
            project,
        } => {
            let client = client(&project)?;
            let interactive = interactive && can_prompt;
            let key =
                option_or_prompt("key", key, interactive, || ask("Variable key", None, false))?;
            let value = option_or_prompt("value", value, interactive, || {
                ask("Variable value", None, false)
            })?;
            let secured = secured || (interactive && confirm("Secured?"));
            client.post(
                &format!("deployments_config/environments/{environment}/variables"),
                &json!({"key": key, "value": value, "secured": secured}),
            )?;
            out.info(&format!("Variable '{key}' created."));
            Ok(true)
        }
        Command::EnvList(project) => {
            let response = client(&project)?.get("environments/", &[])?;
            let rows: Vec<Vec<String>> = values(&response)
                .iter()
                .map(|env| {
                    vec![
                        uuid(env),
                        field(env, &["name"]).unwrap_or_default(),
                        field(env, &["slug"]).unwrap_or_default(),
                        field(env, &["environment_type", "name"])
                            .unwrap_or_else(|| "Unknown".into()),
                    ]
                })
                .collect();
            render_table(out, &["UUID", "Name", "Slug", "Type"], &rows);
            Ok(true)
        }
        Command::EnvUpdateVariable {
            environment,
            variable,
            value,
            secured,
            interactive,
            project,
        } => {
            let client = client(&project)?;
            let interactive = interactive && can_prompt;
            let variable = option_or_prompt("variable", variable, interactive, || {
                ask("Variable UUID", None, false)
            })?;
            let value = option_or_prompt("value", value, interactive, || {
                ask("New value", None, false)
            })?;
            let secured = secured || (interactive && confirm("Secured?"));
            client.put(
                &format!("deployments_config/environments/{environment}/variables/{variable}"),
                &json!({"value": value, "secured": secured}),
            )?;
            out.info("Variable updated.");
            Ok(true)
        }
        Command::EnvVariables {
            environment,
            project,
        } => {
            let variables = client(&project)?.paginate(
                &format!("deployments_config/environments/{environment}/variables"),
                &[],
            )?;
            let rows: Vec<Vec<String>> = variables
                .iter()
                .map(|var| {
                    let secured = var.get("secured").is_some_and(|v| !php_empty(v));
                    vec![
                        uuid(var),
                        field(var, &["key"]).unwrap_or_default(),
                        if secured {
                            "********".into()
                        } else {
                            field(var, &["value"]).unwrap_or_default()
                        },
                        if secured { "Yes" } else { "No" }.into(),
                    ]
                })
                .collect();
            render_table(out, &["UUID", "Key", "Value", "Secured"], &rows);
            Ok(true)
        }
        Command::PipelineCustom {
            branch,
            pattern,
            project,
        } => {
            let data = client(&project)?.post(
                "pipelines/",
                &json!({"target": {
                    "ref_type": "branch",
                    "type": "pipeline_ref_target",
                    "ref_name": branch,
                    "selector": {"type": "custom", "pattern": pattern},
                }}),
            )?;
            let pipeline = Pipeline::from(&data);
            out.info(&format!(
                "Custom pipeline #{} triggered (pattern: '{pattern}') on branch '{branch}'.",
                pipeline.build_number
            ));
            out.two_column("UUID", &pipeline.uuid);
            out.two_column("State", &pipeline.colored_state(false));
            Ok(true)
        }
        Command::PipelineGet { id, project } => {
            let data = client(&project)?.get(&format!("pipelines/{id}"), &[])?;
            let p = Pipeline::from(&data);
            out.two_column("Build Number", &p.build_number.to_string());
            out.two_column("State", &p.colored_state(true));
            out.two_column("Target", p.target.as_deref().unwrap_or("-"));
            out.two_column("Trigger", p.trigger.as_deref().unwrap_or("-"));
            out.two_column("Created", &format_date(p.created_on.as_deref()));
            out.two_column("Completed", &format_date(p.completed_on.as_deref()));
            out.two_column("Duration", &p.duration());
            Ok(true)
        }
        Command::PipelineLatest(project) => {
            let Some(data) = latest_pipeline(&client(&project)?)? else {
                out.info("No pipelines found.");
                return Ok(true);
            };
            let p = Pipeline::from(&data);
            out.two_column("Build Number", &p.build_number.to_string());
            out.two_column("State", &p.colored_state(true));
            out.two_column("Target", p.target.as_deref().unwrap_or("-"));
            out.two_column("Created", &format_date(p.created_on.as_deref()));
            out.two_column("Duration", &p.duration());
            Ok(true)
        }
        Command::PipelineRun { branch, project } => {
            let data = client(&project)?.post(
                "pipelines/",
                &json!({"target": {
                    "ref_type": "branch",
                    "type": "pipeline_ref_target",
                    "ref_name": branch,
                }}),
            )?;
            let pipeline = Pipeline::from(&data);
            out.info(&format!(
                "Pipeline #{} triggered on branch '{branch}'.",
                pipeline.build_number
            ));
            out.two_column("UUID", &pipeline.uuid);
            out.two_column("State", &pipeline.colored_state(false));
            Ok(true)
        }
        Command::PipelineWait { id, project } => pipeline_wait(out, &client(&project)?, id),
        Command::PrApprove { id, project } => {
            let client = client(&project)?;
            let mut ids = id;
            if ids.iter().any(|i| i.trim().parse::<f64>() == Ok(0.0)) {
                let response = client.get("pullrequests", &[("state", "OPEN".into())])?;
                ids = values(&response)
                    .iter()
                    .map(|pr| field(pr, &["id"]).unwrap_or_default())
                    .collect();
                if ids.is_empty() {
                    out.info("No open pull requests found.");
                    return Ok(true);
                }
            }
            for id in ids {
                client.post(
                    &format!("pullrequests/{}/approve", php_int(&id)),
                    &json!({}),
                )?;
                out.info(&format!("PR #{id} approved."));
            }
            Ok(true)
        }
        Command::PrCommits(pr) => {
            let commits = client(&pr.project)?
                .paginate(&format!("pullrequests/{}/commits", php_int(&pr.id)), &[])?;
            let rows: Vec<Vec<String>> = commits
                .iter()
                .map(|c| {
                    vec![
                        field(c, &["hash"])
                            .unwrap_or_default()
                            .chars()
                            .take(12)
                            .collect(),
                        field(c, &["author", "user", "display_name"])
                            .or_else(|| field(c, &["author", "raw"]))
                            .unwrap_or_default(),
                        php_trim(&field(c, &["message"]).unwrap_or_default())
                            .chars()
                            .take(60)
                            .collect(),
                        format_date(field(c, &["date"]).as_deref()),
                    ]
                })
                .collect();
            render_table(out, &["Hash", "Author", "Message", "Date"], &rows);
            Ok(true)
        }
        Command::PrCreate {
            source,
            destination,
            title,
            description,
            description_file,
            interactive,
            reviewers,
            close_source,
            project,
        } => {
            let client = client(&project)?;
            let interactive = interactive && can_prompt;
            let destination = destination.unwrap_or_else(|| "main".into());
            let title = match title {
                Some(t) => t,
                None if interactive => ask("Pull request title", Some(&source), false)?,
                None => source.clone(),
            };
            let description = match read_description_file(description_file.as_deref())? {
                Some(d) => d,
                None => match description {
                    Some(d) => d,
                    None if interactive => ask_multiline("Pull request description")?,
                    None => String::new(),
                },
            };
            // Bitbucket rejects summary.markup ("extra keys not allowed"); raw is rendered as markdown.
            let mut data = json!({
                "title": title,
                "summary": {"raw": description},
                "source": {"branch": {"name": source}},
                "destination": {"branch": {"name": destination}},
                "close_source_branch": close_source,
            });
            if let Some(reviewers) = reviewers.filter(|r| php_truthy(r)) {
                data["reviewers"] = reviewers
                    .split(',')
                    .map(|r| json!({"uuid": php_trim(r)}))
                    .collect();
            }
            let existing = client.get(
                "pullrequests",
                &[
                    ("state", "OPEN".into()),
                    ("q", format!("source.branch.name = \"{source}\"")),
                ],
            )?;
            let existing_id = values(&existing)
                .first()
                .map(|pr| field(pr, &["id"]).unwrap_or_default());
            let (result, verb) = match existing_id {
                Some(id) => (client.put(&format!("pullrequests/{id}"), &data)?, "updated"),
                None => (client.post("pullrequests", &data)?, "created"),
            };
            out.info(&format!(
                "PR #{} {verb}: {}",
                field(&result, &["id"]).unwrap_or_default(),
                field(&result, &["title"]).unwrap_or_default()
            ));
            out.two_column(
                "URL",
                &field(&result, &["links", "html", "href"]).unwrap_or_default(),
            );
            Ok(true)
        }
        Command::PrDecline(pr) => {
            let id = php_int(&pr.id);
            client(&pr.project)?.post(&format!("pullrequests/{id}/decline"), &json!({}))?;
            out.info(&format!("PR #{id} declined."));
            Ok(true)
        }
        Command::PrDiff(pr) => {
            let diff =
                client(&pr.project)?.get_raw(&format!("pullrequests/{}/diff", php_int(&pr.id)))?;
            println!("{diff}");
            Ok(true)
        }
        Command::PrFiles(pr) => {
            let files = client(&pr.project)?
                .paginate(&format!("pullrequests/{}/diffstat", php_int(&pr.id)), &[])?;
            let rows: Vec<Vec<String>> = files
                .iter()
                .map(|f| {
                    let count = |k| field(f, &[k]).unwrap_or_else(|| "0".into());
                    vec![
                        field(f, &["status"]).unwrap_or_default(),
                        field(f, &["new", "path"])
                            .or_else(|| field(f, &["old", "path"]))
                            .unwrap_or_default(),
                        format!("{} / {}", count("lines_added"), count("lines_removed")),
                    ]
                })
                .collect();
            render_table(out, &["Status", "File", "Added / Removed"], &rows);
            Ok(true)
        }
        Command::PrList {
            state,
            destination,
            project,
        } => {
            let mut query = vec![("state", state)];
            if let Some(d) = destination.filter(|d| php_truthy(d)) {
                query.push(("q", format!("destination.branch.name = \"{d}\"")));
            }
            let response = client(&project)?.get("pullrequests", &query)?;
            let rows: Vec<Vec<String>> = values(&response)
                .iter()
                .map(|pr| {
                    let state = field(pr, &["state"]).unwrap_or_default();
                    vec![
                        field(pr, &["id"]).unwrap_or_default(),
                        colorize(&state, state_color(&state)),
                        field(pr, &["title"])
                            .unwrap_or_default()
                            .chars()
                            .take(50)
                            .collect(),
                        field(pr, &["author", "display_name"]).unwrap_or_else(|| "Unknown".into()),
                        field(pr, &["source", "branch", "name"]).unwrap_or_default(),
                        field(pr, &["destination", "branch", "name"]).unwrap_or_default(),
                        format_date(field(pr, &["updated_on"]).as_deref()),
                    ]
                })
                .collect();
            render_table(
                out,
                &[
                    "ID",
                    "State",
                    "Title",
                    "Author",
                    "Source",
                    "Destination",
                    "Updated",
                ],
                &rows,
            );
            Ok(true)
        }
        Command::PrMerge {
            id,
            strategy,
            close_source,
            project,
        } => {
            let id = php_int(&id);
            let mut options = serde_json::Map::new();
            if let Some(s) = strategy.filter(|s| php_truthy(s)) {
                options.insert("merge_strategy".into(), s.into());
            }
            if close_source {
                options.insert("close_source_branch".into(), true.into());
            }
            client(&project)?.post(&format!("pullrequests/{id}/merge"), &Value::Object(options))?;
            out.info(&format!("PR #{id} merged."));
            Ok(true)
        }
        Command::PrRequestChanges(pr) => {
            let id = php_int(&pr.id);
            client(&pr.project)?.post(&format!("pullrequests/{id}/request-changes"), &json!({}))?;
            out.info(&format!("Changes requested on PR #{id}."));
            Ok(true)
        }
        Command::PrUnapprove(pr) => {
            let id = php_int(&pr.id);
            client(&pr.project)?.delete(&format!("pullrequests/{id}/approve"))?;
            out.info(&format!("PR #{id} approval removed."));
            Ok(true)
        }
        Command::PrUnrequestChanges(pr) => {
            let id = php_int(&pr.id);
            client(&pr.project)?.delete(&format!("pullrequests/{id}/request-changes"))?;
            out.info(&format!("Change request removed from PR #{id}."));
            Ok(true)
        }
    }
}

struct Pipeline {
    uuid: String,
    build_number: i64,
    state: String,
    result: Option<String>,
    trigger: Option<String>,
    target: Option<String>,
    created_on: Option<String>,
    completed_on: Option<String>,
    seconds: Option<String>,
}

impl Pipeline {
    fn from(data: &Value) -> Self {
        // Unknown states (e.g. IN_PROGRESS) read as PENDING, like PipelineState::tryFrom.
        let state = field(data, &["state", "name"])
            .filter(|s| {
                ["COMPLETED", "PENDING", "BUILDING", "PAUSED", "HALTED"].contains(&s.as_str())
            })
            .unwrap_or_else(|| "PENDING".into());
        Self {
            uuid: uuid(data),
            build_number: field(data, &["build_number"]).map_or(0, |n| php_int(&n)),
            state,
            result: field(data, &["state", "result", "name"]),
            trigger: field(data, &["trigger", "name"]),
            target: field(data, &["target", "ref_name"])
                .or_else(|| field(data, &["target", "selector", "pattern"])),
            created_on: field(data, &["created_on"]),
            completed_on: field(data, &["completed_on"]),
            seconds: field(data, &["build_seconds_used"]),
        }
    }

    fn color(&self) -> &'static str {
        match self.state.as_str() {
            "COMPLETED" => "green",
            "BUILDING" => "blue",
            "PAUSED" => "gray",
            "HALTED" => "red",
            _ => "yellow",
        }
    }

    /// `STATE (RESULT)` when `with_result` and there is a result.
    fn colored_state(&self, with_result: bool) -> String {
        let label = match (&self.result, with_result) {
            (Some(r), true) if php_truthy(r) => format!("{} ({r})", self.state),
            _ => self.state.clone(),
        };
        colorize(&label, self.color())
    }

    fn duration(&self) -> String {
        match &self.seconds {
            Some(s) if php_int(s) != 0 => format!("{s}s"),
            _ => "-".into(),
        }
    }
}

fn latest_pipeline(client: &Client) -> Result<Option<Value>, String> {
    let response = client.get(
        "pipelines/",
        &[("sort", "-created_on".into()), ("pagelen", "1".into())],
    )?;
    Ok(values(&response).into_iter().next())
}

fn pipeline_wait(out: &Out, client: &Client, id: Option<String>) -> Outcome {
    let id = match id.filter(|i| php_truthy(i)) {
        Some(id) => id,
        None => match latest_pipeline(client)? {
            Some(latest) => uuid(&latest),
            None => {
                out.error("No pipelines found.");
                return Ok(false);
            }
        },
    };
    out.info(&format!("Waiting for pipeline {id}..."));
    let interval = std::env::var("BITBUCKET_PIPELINE_WAIT_INTERVAL")
        .map_or(2, |v| php_int(&v))
        .max(0) as u64;
    let pipeline = loop {
        let p = Pipeline::from(&client.get(&format!("pipelines/{id}"), &[])?);
        print!("\r  {} ", out.markup(&colorize(&p.state, p.color())));
        let _ = std::io::stdout().flush();
        if p.state == "COMPLETED" {
            break p;
        }
        std::thread::sleep(std::time::Duration::from_secs(interval));
    };
    println!();
    let result = pipeline.result.clone().unwrap_or_else(|| "UNKNOWN".into());
    let success = result.to_uppercase() == "SUCCESSFUL";
    out.two_column(
        "Result",
        &colorize(&result, if success { "green" } else { "red" }),
    );
    out.two_column("Duration", &pipeline.duration());
    Ok(success)
}

fn branch_author(branch: &Value) -> Option<String> {
    field(branch, &["target", "author", "user", "display_name"])
        .or_else(|| field(branch, &["target", "author", "raw"]))
}

fn branches_table(out: &Out, branches: &[Value]) {
    let rows: Vec<Vec<String>> = branches
        .iter()
        .map(|b| {
            vec![
                field(b, &["name"]).unwrap_or_default(),
                field(b, &["target", "hash"]).map_or("-".into(), |h| h.chars().take(12).collect()),
                branch_author(b).unwrap_or_else(|| "-".into()),
                field(b, &["target", "date"])
                    .filter(|d| php_truthy(d))
                    .map_or("-".into(), |d| format_date(Some(&d))),
            ]
        })
        .collect();
    render_table(out, &["Name", "Hash", "Author", "Date"], &rows);
}

/// A table, or "No results found." when there are no rows.
fn render_table(out: &Out, headers: &[&str], rows: &[Vec<String>]) {
    if rows.is_empty() {
        out.info("No results found.");
    } else {
        out.table(headers, rows);
    }
}

fn colorize(value: &str, color: &str) -> String {
    format!("<fg={color}>{value}</>")
}

fn state_color(state: &str) -> &'static str {
    match state.to_uppercase().as_str() {
        "OPEN" | "BUILDING" => "blue",
        "MERGED" | "COMPLETED" | "SUCCESSFUL" => "green",
        "DECLINED" | "FAILED" | "HALTED" => "red",
        "SUPERSEDED" | "PAUSED" => "gray",
        "STOPPED" | "PENDING" => "yellow",
        _ => "white",
    }
}

/// PHP `DateTime($date)->format('Y-m-d H:i')` for Bitbucket's ISO 8601
/// timestamps (formatted in their own offset); '-' for anything else.
fn format_date(date: Option<&str>) -> String {
    let Some(d) = date.filter(|d| !d.is_empty()) else {
        return "-".into();
    };
    let b = d.as_bytes();
    let digits =
        |r: std::ops::Range<usize>| b.get(r).is_some_and(|s| s.iter().all(u8::is_ascii_digit));
    let date_ok =
        digits(0..4) && b[4] == b'-' && digits(5..7) && b.get(7) == Some(&b'-') && digits(8..10);
    if !date_ok {
        return "-".into();
    }
    if b.len() == 10 {
        return format!("{d} 00:00");
    }
    if matches!(b[10], b'T' | b' ') && digits(11..13) && b.get(13) == Some(&b':') && digits(14..16)
    {
        return format!("{} {}", &d[..10], &d[11..16]);
    }
    "-".into()
}

/// `$data['a']['b'] ?? null` as a string.
fn field(value: &Value, path: &[&str]) -> Option<String> {
    path.iter()
        .try_fold(value, |v, k| v.get(k))
        .filter(|v| !v.is_null())
        .map(text)
}

/// `trim($data['uuid'] ?? '', '{}')`.
fn uuid(value: &Value) -> String {
    field(value, &["uuid"])
        .unwrap_or_default()
        .trim_matches(['{', '}'])
        .to_string()
}

/// `$response['values'] ?? []`.
fn values(response: &Value) -> Vec<Value> {
    response
        .get("values")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

/// Commands never prompt on their own: an option, else a prompt with
/// --interactive, else an error.
fn option_or_prompt(
    name: &str,
    value: Option<String>,
    interactive: bool,
    prompt: impl FnOnce() -> Result<String, String>,
) -> Result<String, String> {
    match value {
        Some(v) => Ok(v),
        None if interactive => prompt(),
        None => Err(format!(
            "Missing --{name} (or pass --interactive to be prompted)."
        )),
    }
}

fn read_line() -> Option<String> {
    let mut line = String::new();
    (std::io::stdin().lock().read_line(&mut line).ok()? > 0)
        .then(|| line.trim_end_matches(['\r', '\n']).to_string())
}

/// Ask until answered (or the default is taken); fails when stdin closes.
fn ask(label: &str, default: Option<&str>, secret: bool) -> Result<String, String> {
    loop {
        let hint = default.map(|d| format!(" [{d}]")).unwrap_or_default();
        let prompt = format!("  {label}{hint}: ");
        let answer = if secret && std::io::stdin().is_terminal() {
            rpassword::prompt_password(&prompt).ok()
        } else {
            print!("{prompt}");
            let _ = std::io::stdout().flush();
            read_line()
        }
        .ok_or("Required.")?;
        let answer = answer.trim().to_string();
        match (answer.is_empty(), default) {
            (false, _) => return Ok(answer),
            (true, Some(d)) => return Ok(d.to_string()),
            (true, None) => println!("  Required."),
        }
    }
}

/// A multi-line answer, ended by EOF (Ctrl+D, or Ctrl+Z then Enter on Windows).
fn ask_multiline(label: &str) -> Result<String, String> {
    println!("  {label} (end with Ctrl+D, or Ctrl+Z then Enter on Windows):");
    let mut text = String::new();
    std::io::stdin()
        .read_to_string(&mut text)
        .map_err(|e| e.to_string())?;
    Ok(text.trim_end().to_string())
}

fn confirm(label: &str) -> bool {
    print!("  {label} (yes/no) [no]: ");
    let _ = std::io::stdout().flush();
    read_line().is_some_and(|a| matches!(a.trim().to_lowercase().as_str(), "y" | "yes"))
}

/// --description-file (`-` = stdin). Multiline bodies can't go through a
/// Windows .bat proxy as an argument.
fn read_description_file(path: Option<&str>) -> Result<Option<String>, String> {
    let Some(path) = path else {
        return Ok(None);
    };
    if path == "-" {
        if std::io::stdin().is_terminal() {
            return Err("--description-file=- expects piped stdin, not a terminal.".into());
        }
        let mut bytes = Vec::new();
        std::io::stdin()
            .read_to_end(&mut bytes)
            .map_err(|_| format!("Unable to read description file: {path}"))?;
        return Ok(Some(String::from_utf8_lossy(&bytes).into_owned()));
    }
    std::fs::read(path)
        .map(|b| Some(String::from_utf8_lossy(&b).into_owned()))
        .map_err(|_| format!("Unable to read description file: {path}"))
}

fn open_browser(url: &str) {
    let mut cmd = if cfg!(windows) {
        // Not `cmd /C start`: cmd would cut the URL at the first `&`.
        let mut c = std::process::Command::new("rundll32");
        c.args(["url.dll,FileProtocolHandler", url]);
        c
    } else if cfg!(target_os = "macos") {
        let mut c = std::process::Command::new("open");
        c.arg(url);
        c
    } else {
        let mut c = std::process::Command::new("xdg-open");
        c.arg(url);
        c
    };
    // Not waited for: xdg-open can stay in the foreground with the browser.
    let _ = cmd.spawn();
}

fn self_update(out: &Out, check: bool) -> bool {
    let current = env!("CARGO_PKG_VERSION");
    out.info(&format!("Current version: <comment>{current}</comment>"));

    let releases = match self_update::backends::github::Update::configure()
        .repo_owner(REPO_OWNER)
        .repo_name(REPO_NAME)
        .bin_name("bb")
        .current_version(current)
        .build()
        .and_then(|u| u.get_latest_release())
    {
        Ok(r) => r,
        Err(e) => {
            out.error(&format!("Failed to fetch latest release from GitHub: {e}"));
            return false;
        }
    };
    let Some(release) = releases.latest() else {
        out.error("Invalid release data from GitHub.");
        return false;
    };
    let latest = release.version().trim_start_matches('v').to_string();

    if !self_update::version::bump_is_greater(current, &latest).unwrap_or(false) {
        out.info("You are already using the latest version.");
        return true;
    }
    out.info(&format!(
        "A new version is available: <comment>{latest}</comment>"
    ));
    if check {
        return true;
    }

    let target = self_update::get_target();
    let ext = if cfg!(windows) { "zip" } else { "tar.gz" };
    let asset_name = format!("{REPO_NAME}-{latest}-{target}.{ext}");
    let Some(asset) = release.assets().iter().find(|a| a.name() == asset_name) else {
        out.error(&format!(
            "Release asset {asset_name} not found in the latest release."
        ));
        return false;
    };

    let result = (|| -> Result<(), String> {
        let tmp = std::env::temp_dir().join(format!("bb_{}", std::process::id()));
        std::fs::create_dir_all(&tmp).map_err(|e| e.to_string())?;
        let archive = tmp.join(&asset_name);
        out.task("Downloading update", || {
            let mut file = std::fs::File::create(&archive).map_err(|e| e.to_string())?;
            self_update::Download::from_url(asset.download_url())
                .request_header("Accept", "application/octet-stream")
                .download_to(&mut file)
                .map_err(|e| format!("Failed to download the update: {e}"))
        })?;
        let bin = format!("bb{}", std::env::consts::EXE_SUFFIX);
        let replaced = out.task("Replacing binary", || {
            self_update::Extract::from_source(&archive)
                .extract_file(&tmp, &bin)
                .map_err(|e| format!("Failed to extract the update: {e}"))?;
            self_replace::self_replace(tmp.join(&bin))
                .map_err(|e| format!("Failed to replace the binary: {e}"))
        });
        let _ = std::fs::remove_dir_all(&tmp);
        replaced
    })();

    if let Err(e) = result {
        out.error(&e);
        return false;
    }
    println!();
    out.info(&format!(
        "Successfully updated to <comment>{latest}</comment>."
    ));
    true
}

/// PHP's `(int)` cast: leading integer, or 0.
fn php_int(s: &str) -> i64 {
    let s = s.trim_start();
    let end = s
        .char_indices()
        .find(|&(i, c)| !(c.is_ascii_digit() || (i == 0 && (c == '-' || c == '+'))))
        .map_or(s.len(), |(i, _)| i);
    s[..end].parse().unwrap_or(0)
}

/// PHP truthiness of a string: "" and "0" are falsy.
fn php_truthy(s: &str) -> bool {
    !matches!(s, "" | "0")
}

/// PHP's `trim()` default character set.
fn php_trim(s: &str) -> &str {
    s.trim_matches([' ', '\t', '\n', '\r', '\0', '\x0B'])
}

/// PHP's `empty()` on a decoded JSON value.
fn php_empty(v: &Value) -> bool {
    match v {
        Value::Null => true,
        Value::Bool(b) => !b,
        Value::Number(n) => n.as_f64() == Some(0.0),
        Value::String(s) => !php_truthy(s),
        Value::Array(a) => a.is_empty(),
        Value::Object(o) => o.is_empty(),
    }
}

/// A scalar the way PHP's `(string)` cast prints it.
pub fn text(value: &Value) -> String {
    match value {
        Value::String(s) => s.clone(),
        Value::Bool(true) => "1".into(),
        Value::Bool(false) | Value::Null => String::new(),
        Value::Number(n) => match n.as_f64() {
            Some(f) if n.is_f64() && f.fract() == 0.0 && f.abs() < 1e15 => (f as i64).to_string(),
            _ => n.to_string(),
        },
        Value::Array(_) | Value::Object(_) => "Array".into(),
    }
}

/// The last `n` characters (`substr($s, -n)`).
fn last_chars(s: &str, n: usize) -> String {
    let count = s.chars().count();
    s.chars().skip(count.saturating_sub(n)).collect()
}

/// `json_encode($v, JSON_PRETTY_PRINT | JSON_UNESCAPED_SLASHES)`: 4-space
/// indent, non-ASCII as `\uXXXX`.
pub fn php_json_pretty(value: &Value) -> String {
    use serde::Serialize;
    let mut buf = Vec::new();
    let formatter = serde_json::ser::PrettyFormatter::with_indent(b"    ");
    let mut ser = serde_json::Serializer::with_formatter(&mut buf, formatter);
    value
        .serialize(&mut ser)
        .expect("JSON values always serialize");
    let mut s = String::with_capacity(buf.len());
    for c in String::from_utf8(buf)
        .expect("serde_json writes UTF-8")
        .chars()
    {
        if c.is_ascii() {
            s.push(c);
        } else {
            let mut units = [0u16; 2];
            for u in c.encode_utf16(&mut units) {
                s.push_str(&format!("\\u{u:04x}"));
            }
        }
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_dates_like_php() {
        assert_eq!(
            format_date(Some("2024-01-02T10:00:00+00:00")),
            "2024-01-02 10:00"
        );
        assert_eq!(
            format_date(Some("2024-01-02T10:05:33.123456+00:00")),
            "2024-01-02 10:05"
        );
        assert_eq!(format_date(Some("2024-01-02")), "2024-01-02 00:00");
        assert_eq!(format_date(Some("")), "-");
        assert_eq!(format_date(None), "-");
        assert_eq!(format_date(Some("garbage")), "-");
    }

    #[test]
    fn reads_pipelines_like_the_dto() {
        let data: Value =
            serde_json::from_str(include_str!("../tests/fixtures/pipeline.json")).unwrap();
        let p = Pipeline::from(&data);
        assert_eq!(p.uuid, "pipeline-uuid-123");
        assert_eq!(p.build_number, 42);
        assert_eq!(p.state, "COMPLETED");
        assert_eq!(p.result.as_deref(), Some("SUCCESSFUL"));
        assert_eq!(p.target.as_deref(), Some("main"));
        assert_eq!(p.duration(), "300s");
        let pending = Pipeline::from(&serde_json::json!({"state": {"name": "IN_PROGRESS"}}));
        assert_eq!(pending.state, "PENDING");
        assert_eq!(pending.duration(), "-");
    }

    #[test]
    fn php_casts() {
        assert_eq!(php_int("7"), 7);
        assert_eq!(php_int("abc"), 0);
        assert_eq!(last_chars("myapppassword1234", 4), "1234");
        assert_eq!(php_trim("\n msg \r\n"), "msg");
    }
}
