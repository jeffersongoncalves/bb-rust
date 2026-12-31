![bb-rust](banners/bb-rust.png)

# bb-rust

[Bitbucket Cloud](https://bitbucket.org) from the terminal: pull requests, pipelines, branches, deployment environments and variables. One native `bb` binary.

```console
> bb pr:list --project=acme/shop
+----+-------+----------------+------------+-----------------+-------------+------------------+
| ID | State | Title          | Author     | Source          | Destination | Updated          |
+----+-------+----------------+------------+-----------------+-------------+------------------+
| 12 | OPEN  | Feature branch | John Doe   | feature/test    | main        | 2024-01-02 10:00 |
| 11 | OPEN  | Bugfix branch  | Jane Smith | bugfix/issue-42 | main        | 2024-01-04 10:00 |
+----+-------+----------------+------------+-----------------+-------------+------------------+
```

It replaces [bb-cli](https://github.com/jeffersongoncalves/bb-cli), the PHP version: same command, same options, same saved credentials, no runtime to install.

## Install

**Scoop**

```console
scoop bucket add bb-rust https://github.com/jeffersongoncalves/bb-rust
scoop install bb-rust
```

**winget**

```console
winget install JeffersonGoncalves.BbRust
```

**Cargo**

```console
cargo install jeffersongoncalves-bb-rust
```

**Download**: grab the archive for your machine from [Releases](https://github.com/jeffersongoncalves/bb-rust/releases) (`x86_64-pc-windows-msvc` for most PCs, `aarch64-pc-windows-msvc` for ARM) and put `bb.exe` in a folder on your `PATH`. Linux (static musl) and macOS builds are there too.

Coming from bb-cli? Run `composer global remove jeffersongoncalves/bb-cli` first so the two `bb` commands don't clash. Your saved credentials keep working.

## Authentication

Two ways in: a browser login that renews itself, or an API token that you replace when it expires (better for CI).

### Browser login (OAuth)

Create an OAuth client once, at `https://bitbucket.org/<workspace>/workspace/settings/oauth-clients`. Any workspace you administer works, even a personal one: the login acts as you, so it reaches the repositories you can already access.

- **Grant types**: Authorization code and Refresh token
- **Callback URL**: `http://localhost:8976`
- **Scopes**: Repositories *Read*, Pull requests *Write*, Pipelines *Write*, plus Pipelines *Edit variables* for the variable commands

Then log in with its client ID and secret:

```console
bb auth:login --interactive     # prompts for the ID and secret, then opens the browser
bb auth:login                   # log in again with the saved client
```

Access tokens last two hours and `bb` renews them on its own. Port taken? Pass `--port=<port>` and use the same one in the callback URL. `--no-browser` only prints the authorization URL. For scripts, `--client-id` and `--client-secret` replace the prompts, but a secret typed there ends up in your shell history.

The browser login wins over a saved API token; `bb auth:save` switches back to the token and removes the login and its client ID and secret from the config file.

### API token

Create an API token in Bitbucket under **Personal settings > Security > [API tokens](https://support.atlassian.com/bitbucket-cloud/docs/api-tokens/)** (*Create API token with scopes*, app **Bitbucket**). Write does not imply Read, so grant each scope you need:

| Scope | Permission | Scope ID | Used by |
|-------|-----------|----------|---------|
| Repositories | Read | `read:repository:bitbucket` | branches |
| Pull Requests | Read | `read:pullrequest:bitbucket` | `pr:list`, `pr:diff`, `pr:files`, `pr:commits` |
| Pull Requests | Write | `write:pullrequest:bitbucket` | `pr:create`, `pr:approve`, `pr:merge`, `pr:decline`... |
| Pipelines | Read | `read:pipeline:bitbucket` | `pipeline:get`, `pipeline:latest`, `pipeline:wait`, `env:list` |
| Pipelines | Write | `write:pipeline:bitbucket` | `pipeline:run`, `pipeline:custom` |
| Pipelines | Admin | `admin:pipeline:bitbucket` | `env:*-variable`, `env:variables` |

```console
bb auth:save --email=you@example.com --token=ATATT...   # for scripts
bb auth:save --interactive                              # or get prompted
bb auth:show                                            # what is saved, token masked, and the config path
```

API tokens authenticate with your **Atlassian account email**, not your Bitbucket username.

### Several accounts

One login already reaches every workspace that account can access. For more than one account, save each login under a profile name; both `auth:login` and `auth:save` take `--profile`:

```console
bb auth:login --profile=work --interactive
bb auth:save --profile=client --email=you@client.com --token=ATATT...
bb auth:list                       # * marks the one in use
bb auth:use client                 # switch
bb pr:list --profile=work          # only for this command
bb auth:remove client              # delete the saved login
```

`--profile` wins over the `BITBUCKET_PROFILE` environment variable, which wins over `auth:use`. A login saved without `--profile` goes to the profile in use, `default` at first. With several profiles, commands that change something in Bitbucket print the profile and repository they write to on stderr.

The browser login uses whichever account is signed in to Bitbucket in your browser. For another account, sign in to it first or open the printed URL in a private window.

### Where it is saved

Credentials (API token or OAuth session) live unencrypted in `~/.bb-cli/config.json` (`HOME`, then `USERPROFILE`), the same file the PHP version used, with `0600` permissions on Linux and macOS. Old files with an `app_password` key still work.

## Usage

Commands never prompt unless you pass `--interactive`, so scripts, CI and AI agents can't hang on a question: missing options fall back to defaults or fail with an error.

Every repository command detects `workspace/repo` from the `origin` remote of the current git repository (`git@bitbucket.org:...`, `git@ssh.bitbucket.org:...` or `https://bitbucket.org/...`). Pass `--project=workspace/repo` to pick another one.

### Pull requests

| Command | Description |
|---------|-------------|
| `pr:list` | List pull requests (`--state=OPEN\|MERGED\|DECLINED\|SUPERSEDED`, `--destination=<branch>`) |
| `pr:create <source> [destination]` | Create a pull request, or update the one already open for `<source>`. Destination defaults to `main`, `--title` to the source branch, `--description` to empty; `--description-file=<path>` (`-` for stdin) for multiline bodies, `--reviewers=<uuid>,<uuid>`, `--close-source` |
| `pr:approve <id>...` | Approve one or more pull requests (`0` approves every open one) |
| `pr:unapprove <id>` | Remove your approval |
| `pr:request-changes <id>` | Request changes |
| `pr:unrequest-changes <id>` | Remove your change request |
| `pr:merge <id>` | Merge (`--strategy=merge_commit\|squash\|fast_forward`, `--close-source`) |
| `pr:decline <id>` | Decline |
| `pr:commits <id>` | List the commits |
| `pr:diff <id>` | Print the diff |
| `pr:files <id>` | List the changed files with added / removed lines |

### Pipelines

| Command | Description |
|---------|-------------|
| `pipeline:latest` | Show the latest pipeline |
| `pipeline:get <id>` | Show a pipeline by UUID or build number |
| `pipeline:run <branch>` | Trigger the pipeline for a branch |
| `pipeline:custom <branch> <pattern>` | Trigger a custom pipeline |
| `pipeline:wait [id]` | Poll a pipeline (default: the latest) every 2 seconds until it completes |

### Branches

| Command | Description |
|---------|-------------|
| `branch:list` | List branches (first page) |
| `branch:name <pattern>` | Branches whose name contains `<pattern>` |
| `branch:user <name>` | Branches whose last commit author contains `<name>` (case-insensitive) |

### Environments

| Command | Description |
|---------|-------------|
| `env:list` | List deployment environments |
| `env:variables <environment>` | List an environment's variables (secured values masked) |
| `env:create-variable <environment>` | Create a variable (`--key`, `--value`, `--secured`) |
| `env:update-variable <environment>` | Update a variable (`--variable=<uuid>`, `--value`, `--secured`) |

### Browse and update

| Command | Description |
|---------|-------------|
| `browse` | Open the repository in your browser |
| `browse:show` | Print the repository URL |
| `self-update` | Replace `bb` with the latest release (`--check` only reports) |

Commands can be abbreviated as long as they stay unambiguous: `bb pr:l`, `bb pip:lat`, `bb b:s`.

## Configuration

| Variable | Default | Purpose |
|----------|---------|---------|
| `BITBUCKET_API_BASE_URL` | `https://api.bitbucket.org/2.0` | API endpoint |
| `BITBUCKET_OAUTH_BASE_URL` | `https://bitbucket.org/site/oauth2` | OAuth endpoint |
| `BITBUCKET_PROFILE` | | Saved login to use, see [Several accounts](#several-accounts) |
| `BITBUCKET_PIPELINE_WAIT_INTERVAL` | `2` | Seconds between `pipeline:wait` polls |
| `NO_COLOR` | | Disable colours (`--ansi` / `--no-ansi` force them on or off) |

## Exit codes

`0` on success, `1` on any error (API error, missing credentials, unknown repository, bad arguments) and when `pipeline:wait` ends with a result other than `SUCCESSFUL`.

## License

MIT. See [LICENSE.md](LICENSE.md).
