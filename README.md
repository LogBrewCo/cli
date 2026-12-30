<p align="center">
  <img src="https://raw.githubusercontent.com/LogBrewCo/sdk/895b55798587a9eca5cabf8ebc2bbe8b4d55bd12/assets/brand/logbrew-logo-transparent-512.png" alt="LogBrew" width="128">
</p>

# LogBrew CLI

Public command-line interface for LogBrew. The npm package is `logbrew-cli`,
the crates.io crate is `logbrew-cli`, and the installed command is `logbrew`.

The CLI is built for humans and coding agents: stable JSON output, readable
human output, clear `Next:` recovery steps, and token-safe diagnostics.

[LogBrew](https://logbrew.co) collects errors, logs, traces, metrics, and
product analytics for developers and AI agents. Every account starts with a
generous free tier, no card needed: 100,000 errors, 50 GB of logs and actions,
50 GB of app metrics, 50 million trace spans per month, 30-day retention, and
unlimited team members and projects. See the
[CLI guide](https://docs.logbrew.co/guides/cli) for full command walkthroughs,
the [LogBrew MCP server](https://logbrew.co/en/mcp-server) to connect any AI
coding agent, and [LogBrew pricing](https://logbrew.co/en/pricing) for current
plan limits.

## Install or update

For a new package-manager installation:

```bash
cargo install logbrew-cli
npm install -g logbrew-cli@latest
brew tap LogBrewCo/tap
brew trust --formula LogBrewCo/tap/logbrew
brew install LogBrewCo/tap/logbrew
sudo snap install logbrew
scoop bucket add logbrew https://github.com/LogBrewCo/scoop-bucket && scoop install logbrew
mise use -g github:LogBrewCo/cli
choco install logbrew-cli
nix profile install github:LogBrewCo/cli
```

The snap runs on Linux amd64 and arm64 with strict confinement. In the snap,
`logbrew setup` cannot run your project's package manager. It writes the key
and the init code, then its install step fails and shows the install command.
Run that command, then run `logbrew setup` again.

To run the CLI once without a global install, use the exact npm package name or Nix flakes:

```bash
npx logbrew-cli@latest --version
nix run github:LogBrewCo/cli -- --version
```

The npm package has no install scripts, so it works when npm blocks install
scripts or runs with `--ignore-scripts`. npm installs the native binary from one
optional platform package: `@logbrew/cli-darwin-arm64`,
`@logbrew/cli-darwin-x64`, `@logbrew/cli-linux-arm64`, `@logbrew/cli-linux-x64`
(glibc), or `@logbrew/cli-win32-x64`. Do not install with `--omit=optional`.

Snapd updates the snap on its own. Other installations do not update
themselves. Refresh through the same package manager before relying on a newly
documented setup capability:

```bash
cargo install --locked logbrew-cli
npm install -g logbrew-cli@latest
brew update && brew upgrade LogBrewCo/tap/logbrew
sudo snap refresh logbrew
scoop update logbrew
mise upgrade github:LogBrewCo/cli
choco upgrade logbrew-cli
```

The native GitHub Release installers can be run again to replace their prior
binary:

```bash
curl --proto '=https' --tlsv1.2 -LsSf https://github.com/LogBrewCo/cli/releases/latest/download/logbrew-cli-installer.sh | sh
powershell -ExecutionPolicy Bypass -c "irm https://github.com/LogBrewCo/cli/releases/latest/download/logbrew-cli-installer.ps1 | iex"
```

Windows users can also install the latest MSI from the GitHub Release assets.

### Verify a download

GitHub Release assets published after CLI 0.1.79 have a signed
build-provenance attestation. The attestation proves that the release workflow
of this repository built the file. To verify a downloaded asset before you run
it, use the [GitHub CLI](https://cli.github.com/):

```bash
gh attestation verify logbrew-cli-x86_64-unknown-linux-gnu.tar.xz --repo LogBrewCo/cli
```

Releases after CLI 0.1.99 also include the attestation as the
`logbrew-cli.intoto.jsonl` asset. This file covers every other asset of its
release. To verify an asset with the file, download both:

```bash
gh attestation verify logbrew-cli-x86_64-unknown-linux-gnu.tar.xz --repo LogBrewCo/cli --bundle logbrew-cli.intoto.jsonl
```

Each archive also has a `.sha256` file. Use it to detect a damaged download.
A checksum does not prove who built the file:

```bash
sha256sum --check logbrew-cli-x86_64-unknown-linux-gnu.tar.xz.sha256
```

After any update, compare `logbrew version --json` with the
[latest public release](https://github.com/LogBrewCo/cli/releases/latest).

Cargo installs and source builds require Rust 1.87 or newer. Nix builds from
source with its pinned toolchain. The npm, Homebrew, snap, Scoop, Mise,
Chocolatey, shell, PowerShell, and MSI installers use native release artifacts
and do not require a local Rust toolchain.

For development from this public repository:

```bash
cargo install --git https://github.com/LogBrewCo/cli logbrew-cli
```

## Distribution

LogBrew CLI is a Rust native binary. Cargo builds a platform-native `logbrew`
executable for the selected target. The npm platform packages, Homebrew, snap,
shell, PowerShell, and MSI installers ship those native release binaries.

Release publishing is handled by GitHub Actions:

- GitHub Releases: native archives for Linux x64/ARM64, macOS x64/ARM64, and
  Windows x64 on GitHub-hosted runners.
- Installers: shell, PowerShell, Homebrew formula, and Windows MSI.
- npm: `logbrew-cli`, a launcher with no install scripts, and five
  `@logbrew/cli-<os>-<cpu>` packages that each hold one native binary. The
  release packs them with `scripts/npm-packages.sh` and publishes the platform
  packages before `logbrew-cli`.
- Package managers: crates.io and npm via trusted publishing/OIDC, Homebrew
  via `LogBrewCo/homebrew-tap`, Scoop via `LogBrewCo/scoop-bucket`, Chocolatey
  (`logbrew-cli`), Mise via `github:LogBrewCo/cli`, and Nix flakes via
  `github:LogBrewCo/cli`.
- Snap Store: the `logbrew` snap for Linux amd64 and arm64. The release workflow
  verifies the build provenance of the Linux release binaries, packs them into
  the snap, and uploads it to the stable channel.

The CLI package surface is intentionally separate from the language and
framework SDK packages in `LogBrewCo/sdk`. SDK packages such as JavaScript
framework integrations, Python framework middleware, Swift, .NET, Go, Java,
Kotlin, Ruby, Rust SDK crates, and Unity packages remain SDK-owned. This repo
only publishes the `logbrew` CLI binary and its install wrappers.

## Basic Usage

```bash
logbrew examples
logbrew status
logbrew login
logbrew login --provider gitlab
logbrew login --device
logbrew whoami
logbrew logout
logbrew projects repositories --json
logbrew projects repositories discover --provider github --repository <repository_id> --json
logbrew logs --release checkout@1 --environment production
logbrew issues open --json
logbrew read issues --severity error --json
logbrew explain issue issue_123
logbrew deploy ci-run-42 --project <project_id> --release checkout@1 --environment production --service checkout-api --status succeeded --started-at "$(date -u +%Y-%m-%dT%H:%M:%SZ)" --finished-at "$(date -u +%Y-%m-%dT%H:%M:%SZ)" --json
logbrew explain release checkout@1 --project <project_id> --environment production --service checkout-api
logbrew watch --json
logbrew watch --severity error,critical --json
logbrew local
```

Run `logbrew examples` for a compact first-run, troubleshooting, live watch, and
agent JSON workflow guide.

Filter grouped issues by severity with
`logbrew read issues --severity <info|warning|error|critical>`, or with an
issue shortcut such as `logbrew issues open --severity critical --json`. Pass
one case-insensitive value: `info`, `warning`, `error`, or `critical`. You can
also pass `--level` as an alias for `--severity`.

The default API URL is `https://api.logbrew.co`. Override it with
`LOGBREW_API_URL` when testing against another LogBrew API.

When you omit `--project` (or `--project-id`), the CLI resolves a default
project for `analytics`, `doctor`, `issues ownership`, `issues assignees`, bulk
issue updates, `debug-artifacts`, `deploy`, `explain span|release|metric`, and
telemetry reads (`logs`, `issues`, `actions`, `releases`, `metrics`, `traces`,
and `trace`). Resolution follows this order:

1. Explicit `--project` or `--project-id` flag.
2. Process environment variable `LOGBREW_PROJECT_ID` or `LOGBREW_PROJECT`.
3. Repository `.env.local` or `.env` (written by `logbrew setup`), searching
   from the current directory up to the Git repository root.

Invalid UUIDs and conflicting `LOGBREW_PROJECT_ID` and `LOGBREW_PROJECT` values
in the same scope fail before any network request. With a project read key in
`LOGBREW_TOKEN`, optional telemetry reads keep the read key's single-project
scope unchanged.

Authentication uses either `LOGBREW_TOKEN` or the secured local access/refresh
pair created by `logbrew login`. Interactive login uses a sign-in provider
your LogBrew server offers: GitHub by default, or another one through
`logbrew login --provider <name>`. When the server does not offer the one you
pick, login stops and names the ones it offers. Login receives the result on a
loopback-only callback and stores the pair under `~/.logbrew`. `logbrew
whoami` and `logbrew me` return the authenticated account identity.
Authenticated commands rotate local credentials once after an expired-token
response; environment tokens are never persisted or refreshed.

Where no browser can open, such as in a container, a CI job, or a remote shell,
`logbrew login` signs you in from another device: it prints one link and one
code, and waits while you open the link anywhere, check the code, and approve.
Run `logbrew login --device` to choose this yourself. `logbrew login --json`
does the same for agents, printing the link and code as one JSON line and the
result as a second line. Device sign-in stores the same pair as browser login.
CLI output never prints token material. `logbrew logout` attempts to revoke the stored refresh-backed server
session and always removes local credentials; `LOGBREW_TOKEN` must be unset
separately.

### Choose text or JSON output

Use `--json` before or after a command to get JSON results and errors.
The flag takes precedence over `LOGBREW_OUTPUT=json` or `LOGBREW_OUTPUT=text`.
The CLI ignores other values of `LOGBREW_OUTPUT`.

Terminals and ordinary shell scripts default to text. When stdout is a pipe
or file, the CLI defaults to JSON if a coding agent sets `CLAUDECODE`,
`CODEX_CI`, `CURSOR_AGENT`, `GEMINI_CLI`, `OPENCODE`, or `OPENCODE_CLIENT`.
Blank values, `0`, `false`, `no`, and `off` do not enable detection.

In these agent sessions, `projects archive`, `projects keys revoke`,
`mcp revoke`, and `mcp install` require `--yes` even if you choose text.
Without it, the CLI exits with code 2. The JSON error is
`confirmation_required`, and `next` shows the command to run after approval.
Use `mcp install --dry-run` or `setup` without `--yes` to preview changes.

### Set up a project with one command

Run this from your project directory:

```bash
npx logbrew-cli@latest setup
```

Setup detects the framework, signs you in if necessary, and lets you select or
create a project. It installs the SDK with the project's package manager,
writes `LOGBREW_SERVER_API_KEY` to the framework's env file (`.env`, or
`.env.local` for Symfony) without replacing existing values, and adds the init
code where the framework expects it. If the system `python3` blocks
`pip install`, setup installs the Python SDK into a new `.venv`. Then it sends a
test event with the project's ingest key, LogBrew reads it back, and setup
prints the command that reads it again:

```bash
logbrew read logs --project <project_id> --trace <trace_id>
```

Setup shows each file change as a diff and asks before it applies them.
It changes only files in the project directory and adds the env file to
`.gitignore`. You can run it again at any time; it keeps what is already set up.

Coding agents and scripts use `logbrew setup --yes --json`. It applies the same
steps without questions and lists every step and file change. When the CLI is
not signed in and `LOGBREW_SERVER_API_KEY` plus a project ID (`--project`,
`LOGBREW_PROJECT_ID`, or `LOGBREW_PROJECT`) already exist in the process
environment, `.env.local`, or `.env`, setup skips browser sign-in, installs the
SDK, writes the init code, and verifies the key directly through SDK ingest. Add
`--mcp` to add the hosted MCP server to the project config of detected agent
clients (Claude Code, Cursor / Grok Build, VS Code / GitHub Copilot, Codex,
OpenCode, and Gemini CLI),
`--project <project_id>` to use an
existing project, and `--sample-data` to load a removable sample trace, logs,
actions, and issue into a project that has no events yet. Sample data is never
billed.

### Plan SDK installation without changing files

Without `--yes`, `logbrew setup --json` detects nearby manifests and returns a
stable, non-mutating installation plan. SwiftPM and XcodeGen
projects receive the released Swift package declaration. Python projects
receive a package-index plan for the core SDK or the detected Django, Flask, or
FastAPI integration, including the pip, uv, poetry, or pipenv command. Bundler
projects receive the released Ruby package plan, and Rails applications are
identified from `config/application.rb` without reading application source.
SvelteKit projects receive the public core, browser, and Svelte integration
packages with the detected npm, pnpm, yarn, or bun command. Detection requires
an exact `@sveltejs/kit` dependency in a standard `package.json` dependency map.
An Express server receives the Node and Express packages, and setup adds the
Express middleware where the app is created. React and Express dependencies
receive the released browser/React or Node/Express packages. Mixed projects
receive one deduplicated install command plus separate browser and server key
scopes and explicit service, environment, and release requirements on both
surfaces.

Python plans report the public package compatibility requirements separately.
Review them before running the command, especially when a library supports
older Python or framework versions. The CLI reads only bounded local metadata,
does not install a package, does not change a manifest, and does not require
authentication for this plan.

### Create a project without dashboard sign-in

After `logbrew login`, the same authenticated CLI session can create an
account-owned project and its first project-scoped ingest key. No additional
dashboard or browser sign-in is required.

For a connected source-control provider, list repository candidates and run
bounded component discovery only for the repository you select:

```bash
logbrew projects repositories --json
logbrew projects repositories discover \
  --provider github --repository <repository_id> --json
```

Discovery reports its separate read-only contents authorization state and
never grants permission silently. A complete response supplies one expiring
discovery ID and component IDs. Repeat `--component` to create the selected
services under one project:

```bash
logbrew projects create "Checkout Platform" \
  --provider github --repository <repository_id> \
  --discovery <discovery_id> --component <component_id> \
  --ingest-key-file "$HOME/.logbrew/checkout-platform.key" --json
```

Choose a new file inside an existing owner-only directory. On macOS and Linux,
the owner-only directory created by CLI login is a suitable destination:

```bash
logbrew projects create "FastAPI Template" \
  --kind server \
  --runtime python \
  --environment development \
  --ingest-key-file "$HOME/.logbrew/fastapi-template.key" \
  --json
```

The command writes the one-time ingest key to that file before reporting
success. It never prints the key or its path. Its JSON response contains the
new project ID and name, and its `next` step is the `logbrew doctor` command
for that project. Run `logbrew projects create --help` for every option and
`logbrew projects --help` for the complete security and retry contract.

`--kind server` makes the first key a `server` key for server code. Select
another kind with `--kind browser` or `--kind sdk`. Without `--kind`, the first
key is a `cli` key. A web app with server and browser code, such as a Next.js
app, also needs a browser key for `clientKey`:

```bash
logbrew projects keys create <project_id> \
  --kind browser \
  --ingest-key-file "$HOME/.logbrew/checkout-browser.key" \
  --json
```

### Create an ingest key for an existing project

Use the authenticated CLI when a new app or service needs its own key but the
LogBrew project already exists:

```bash
logbrew projects keys create <project_id> \
  --kind sdk \
  --label "Mobile SDK key" \
  --ingest-key-file "$HOME/.logbrew/mobile-sdk.key" \
  --json
```

The default kind is `sdk`; supported kinds are `sdk`, `browser`, `server`,
`cli`, `artifact`, and `read`. An artifact key is project-scoped and
write-only. It can upload release source maps and native debug files but
cannot read artifact metadata or submit telemetry. A read key is
project-scoped and read-only: set `LOGBREW_TOKEN` to it to read that project's
issues, traces, logs, and other telemetry, for example from a coding agent or
a CI job. It cannot submit telemetry, change issues, manage projects, or read
another project. The command sends one idempotent
account-authenticated request and
stores the one-time key in a new owner-only file before reporting success. It
never prints the key or its path and does not create a duplicate project. An
ambiguous retry reuses the same request and idempotency key. Use
`--abandon-retry` only to intentionally discard that pending attempt.

### Revoke a project key

```bash
logbrew projects keys revoke <project_id> <key_id> --yes --json
```

The key stops working at its next request. Use the key ID from
`logbrew projects keys list <project_id>` or from the JSON output of
`logbrew projects keys create`.

### List a project's keys

```bash
logbrew projects keys list <project_id> --json
```

Shows each key's ID, label, kind, token prefix, status, and creation, expiry,
and revocation times. It never shows a full key.

### Rename a project

```bash
logbrew projects rename <project_id> --name "Checkout Web" --json
```

Changes the display name of an active project the account owns. The service
name that telemetry reports stays the same. A name has 1 to 120 characters.

### Drop unwanted events with inbound filters

```bash
logbrew projects filters <project_id> --json
logbrew projects filters <project_id> --message "*ResizeObserver loop*" --environment staging --bots on
```

Inbound filters drop matching events before they are stored, so they never
count toward your plan or spike protection limits. Without filter flags the
command shows the project's filters and how many events each one dropped this
billing period.

- `--message`, `--release`, and `--environment` take a pattern where `*`
  matches any text and `?` matches one character, case-insensitive. Repeat a
  flag to give several patterns; the new list replaces the old one. A list
  takes at most 50 patterns of 1 to 200 characters.
- `--no-messages`, `--no-releases`, and `--no-environments` clear a list.
- `--localhost on` drops events sent from a local machine, `--browser-extensions
  on` drops errors raised in browser extensions, and `--bots on` drops events
  from crawlers, link previews, uptime checks, and headless browsers.

Filters you leave out keep their value. Anyone who can read the project sees
its filters; changing them needs issue management on the project.

### Archive an inactive project safely

Archive an account-owned project only after reviewing its UUID:

```bash
logbrew projects archive <project_id> --yes --json
```

The command requires explicit `--yes`, sends one account-authenticated archive
request, and reports success only after an empty `204` response. The project
then leaves the active catalog and its project-scoped ingest keys no longer
authorize new ingestion. This is a soft archive, not a deletion.

### Restore an archived project

```bash
logbrew projects archived --json
logbrew projects restore <project_id> --json
```

`archived` lists the newest 100 archived projects with their IDs, names, and
archive times. `restore` returns one to the active project list. A project
scheduled for permanent deletion cannot be restored.

### Upgrade the plan or manage billing

Payment stays with the account owner. These commands return one short-lived
Stripe link to open in a browser:

```bash
logbrew billing upgrade pro --json
logbrew billing upgrade business --json
logbrew billing portal --json
```

`upgrade` opens checkout for the chosen plan. `portal` opens billing
management for an account that already has a paid plan: change the plan, the
payment method, or download invoices. Run `logbrew usage` to see the plan
after paying.

### Inspect SDK telemetry locally without an account

Run the local development collector on `127.0.0.1` to view errors, logs, traces,
metrics, and events in your terminal with no LogBrew account, sign-in, or
network access:

```bash
logbrew local
```

The collector binds strictly to loopback (`127.0.0.1:4318` by default). For
LogBrew server SDKs, export a placeholder server key and pass
`http://127.0.0.1:4318/v1/events` as the SDK `endpoint` option:

```bash
export LOGBREW_SERVER_API_KEY=local-dev
```

For OpenTelemetry OTLP/HTTP JSON exporters, export:

```bash
export OTEL_EXPORTER_OTLP_ENDPOINT=http://127.0.0.1:4318
export OTEL_EXPORTER_OTLP_PROTOCOL=http/json
```

It accepts `POST` requests on `/v1/events`, `/v1/errors`, `/v1/logs`,
`/v1/traces`, `/v1/metrics`, and `/v1/telemetry`, including OTLP/HTTP JSON on
`/v1/logs`, `/v1/traces`, and `/v1/metrics`. Pass `--port <port>` to choose a
port (`--port 0` picks a free port), `--json` for newline-delimited JSON output
for coding agents and scripts, and `--quiet` to omit the startup banner. Request
bodies are limited to 1 MiB. Press Ctrl-C to stop.

### Configure the hosted MCP server

Configure the hosted [LogBrew MCP server](https://logbrew.co/en/mcp-server)
(`https://logbrew.co/mcp`) in project or user client config files without
running SDK setup:

```bash
logbrew mcp install --dry-run
logbrew mcp install --client claude --yes
logbrew mcp install --client cursor --yes
```

`logbrew mcp install` supports 11 AI coding clients:

| Client | `--client` value (aliases) | Config file |
| --- | --- | --- |
| Claude Code | `claude` (`claude-code`) | `.mcp.json` |
| Cursor / Grok Build | `cursor` (`grok`, `grok-build`) | `.cursor/mcp.json` |
| VS Code / GitHub Copilot | `vscode` (`vs-code`, `github-copilot`) | `.vscode/mcp.json` |
| Codex | `codex` | `.codex/config.toml` |
| OpenCode | `opencode` | `opencode.json` |
| Gemini CLI | `gemini-cli` (`gemini`) | `.gemini/settings.json` |
| Antigravity | `antigravity` | `~/.gemini/config/mcp_config.json` |
| Windsurf | `windsurf` | `~/.codeium/windsurf/mcp_config.json` |
| Cline | `cline` | `~/.cline/data/settings/cline_mcp_settings.json` |
| Kiro | `kiro` | `~/.kiro/settings/mcp.json` |
| Zed | `zed` | `~/.config/zed/settings.json` |

Without `--client`, it detects clients in the current or home directory. It
preserves existing servers and settings, and fails closed on symlinks or
malformed config files. For any other MCP-compatible client, point the client
at `https://logbrew.co/mcp` or run `logbrew mcp serve`.

### Connect an AI agent without a second sign-in

If you already signed in with `logbrew login` or set `LOGBREW_TOKEN`, run the
local stdio MCP server so any MCP-compatible AI coding agent, including Claude
Code, Grok Build (formerly Cursor), Codex, and Gemini CLI, reuses your stored
CLI credentials instead of opening a second browser OAuth flow:

```bash
logbrew mcp serve
```

Point your MCP client at the `logbrew` executable. Keep tokens out of project
config files such as `.mcp.json` or `.cursor/mcp.json`:

```json
{
  "mcpServers": {
    "logbrew": {
      "command": "logbrew",
      "args": ["mcp", "serve"]
    }
  }
}
```

For VS Code (`.vscode/mcp.json`), use top-level `"servers"` instead of
`"mcpServers"`:

```json
{
  "servers": {
    "logbrew": {
      "command": "logbrew",
      "args": ["mcp", "serve"]
    }
  }
}
```

The server starts read-only by default and refreshes expired local sessions
automatically. Repeat `--project <project_id>` to restrict the server to
specific projects, pass `--allow-write` to enable issue triage and project
write tools, and pass `--url <api_url>` to override `LOGBREW_API_URL`.

### Review and revoke connected MCP clients

List the AI clients that you connected to the LogBrew MCP server:

```bash
logbrew mcp grants --json
```

Each grant shows its client name (or the client ID when the grant has no
name), the projects that you approved, when it was last used, and when it
expires. A connected client refreshes its access token about once an hour while
you use it. A grant stays active while you use it and ends after 1 year without
use. It also ends when you revoke it, sign out of LogBrew everywhere, or delete
your account. See [Connect an AI agent with MCP](https://docs.logbrew.co/guides/mcp)
for the hosted MCP server (`https://logbrew.co/mcp`). To disconnect a client:

```bash
logbrew mcp revoke <grant_id> --yes
```

The client loses access at its next request. To connect again, it must sign in
again.

Coding agents use fewer tokens when they read on request instead of streaming.
`logbrew watch --json` opens a live WebSocket stream for
the current session, and `logbrew watch --severity error,critical --json`
filters live logs/issues client-side to actionable severities. The watch stream
reconnects after transient disconnects with a fresh feed ticket and backoff.

## GitHub Action

This repository is also a GitHub Action. In a deploy workflow, it uploads
JavaScript source maps and native debug files, then records the deploy, so
LogBrew can map stack frames and compare the release with the one before it.

Create an artifact key for the project and save it as the repository secret
`LOGBREW_ARTIFACT_KEY`:

```bash
logbrew projects keys create <project_id> --kind artifact --label "GitHub deploys" \
  --ingest-key-file ~/.logbrew/github-deploys.artifact
```

Add a step after the deploy step. Pin the action to a release tag; the tag
also selects the CLI version it installs:

```yaml
- uses: LogBrewCo/cli@v<version>
  if: always()
  with:
    token: ${{ secrets.LOGBREW_ARTIFACT_KEY }}
    project: <project_id>
    release: checkout@${{ github.sha }}
    environment: production
    service: checkout-web
    sourcemaps: dist
    debug-files: build/App.dSYM
    status: ${{ job.status == 'success' && 'succeeded' || 'failed' }}
```

| Input | Default | Meaning |
|---|---|---|
| `token` | required | Artifact key for the project |
| `project`, `release`, `environment`, `service` | required | The same values your app sends at runtime |
| `sourcemaps` | empty | Build directory with the manifest from the LogBrew Vite plugin; `@logbrew/sdk` must be installed |
| `sourcemaps-manifest` | `<sourcemaps>/logbrew-release-artifacts.json` | Manifest path |
| `debug-files` | empty | dSYM, ZIP, Mach-O, or Android ELF path |
| `deploy` | `true` | Record a deploy marker |
| `deployment-id` | `github-<run_id>-<run_attempt>` | Deploy ID; the same ID with the same values is safe to send again |
| `status` | `succeeded` | `succeeded` or `failed` |
| `started-at` | when the step started | RFC 3339 start time of the deploy |
| `commit-sha` | `github.sha` | Commit of the deployed build |
| `cli-version` | the tag version, or `latest` | CLI version to install from npm |
| `working-directory` | `.` | Directory to run in |

The action runs on Linux, macOS, and Windows runners with Node.js. It sets the
`deployment-id` output. An artifact key can upload artifacts and record deploys
for its project only. It cannot read data or send telemetry.

## Documentation and related repositories

| Resource | Link |
| --- | --- |
| LogBrew website | [logbrew.co](https://logbrew.co) |
| Pricing and free tier | [logbrew.co/en/pricing](https://logbrew.co/en/pricing) |
| Hosted MCP server overview | [logbrew.co/en/mcp-server](https://logbrew.co/en/mcp-server) |
| CLI installation and usage guide | [docs.logbrew.co/guides/cli](https://docs.logbrew.co/guides/cli) |
| CLI command reference | [docs.logbrew.co/reference/cli](https://docs.logbrew.co/reference/cli) |
| GitHub Action guide | [docs.logbrew.co/guides/github-action](https://docs.logbrew.co/guides/github-action) |
| Hosted MCP server guide | [docs.logbrew.co/guides/mcp](https://docs.logbrew.co/guides/mcp) |
| Documentation index for AI agents | [docs.logbrew.co/llms.txt](https://docs.logbrew.co/llms.txt) |
| Agent skill document | [docs.logbrew.co/skill.md](https://docs.logbrew.co/skill.md) |
| Tessl registry listing | [tessl.io/registry/logbrew/logbrew](https://tessl.io/registry/logbrew/logbrew) |
| Official SDKs | [LogBrewCo/sdk](https://github.com/LogBrewCo/sdk) |
| Hosted MCP server repository | [LogBrewCo/mcp](https://github.com/LogBrewCo/mcp) |
| Product documentation source | [LogBrewCo/docs](https://github.com/LogBrewCo/docs) |
| Agent skills and plugins | [LogBrewCo/observability](https://github.com/LogBrewCo/observability) |
| Homebrew tap | [LogBrewCo/homebrew-tap](https://github.com/LogBrewCo/homebrew-tap) |
| Scoop bucket | [LogBrewCo/scoop-bucket](https://github.com/LogBrewCo/scoop-bucket) |

## Development

```bash
bash scripts/pre-commit.sh
```
