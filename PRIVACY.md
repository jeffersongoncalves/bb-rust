# Privacy Policy

Last updated: January 1, 2027

This policy covers bb-rust (the `bb` command), a command-line tool for Bitbucket Cloud published by Jefferson Gonçalves at <https://github.com/jeffersongoncalves/bb-rust>.

**In short:** `bb` runs on your computer and talks to Bitbucket. It has no server of its own, no telemetry, no analytics and no ads. The developer does not receive your data.

## What is stored on your computer

| Data | Where |
|------|-------|
| Browser login: OAuth client ID and secret, access token, refresh token and expiry time | The config file |
| API token login: your Atlassian account email and API token | The config file |
| Names of your saved profiles, and which one is active | The config file |

The config file is `%USERPROFILE%\.bb-cli\config.json` on Windows, `~/.bb-cli/config.json` on macOS and Linux.

**It is plain text, not encrypted.** On macOS and Linux its permissions let only your user read it. On Windows it has the permissions of your user folder. Anyone who can read it can use the saved login.

## What is sent, and to whom

All connections use HTTPS, unless you configure a different address yourself.

- **Bitbucket** (`api.bitbucket.org` and `bitbucket.org`): your sign-in, and the repository data each command reads or changes, such as pull requests, comments, pipelines, branches and deployment variables. These requests carry your access token, or your email and API token.
- **GitHub**, only when you run `bb self-update`: a request for the latest release, and its download.

As with any connection, each service also sees your IP address. Atlassian handles this data under the [Atlassian Privacy Policy](https://www.atlassian.com/legal/privacy-policy).

`bb` runs your local `git` to find the repository and branch, and opens your browser when you sign in or use `bb browse`.

`bb` does not send your data to the developer, and the developer does not sell or share it.

## How to delete your data

- **One login:** run `bb auth:remove <profile>`. `bb auth:list` shows the names.
- **Everything:** delete the `.bb-cli` folder in your home folder.

Uninstalling `bb` does not delete the config file. Deleting a saved login does not cancel it at Bitbucket. To do that, revoke the API token in your [Atlassian account](https://id.atlassian.com/manage-profile/security/api-tokens), or remove the OAuth client in your Bitbucket workspace settings.

Data stays on your computer until you delete it.

## Changes and contact

Changes to this policy are published in this file, and its history is public in the repository. For privacy questions, write to the contact address in the [security policy](.github/SECURITY.md).
