# logbrew-cli

The official [LogBrew](https://logbrew.co) command-line interface. The npm
package is `logbrew-cli`, and it installs the `logbrew` command.

Read errors, logs, distributed traces, metrics, releases, and product analytics
from your terminal, run a local OpenTelemetry OTLP collector (`logbrew local`),
or start a local stdio MCP server (`logbrew mcp serve`) with `--json` output for
scripts and AI coding agents.

Every account starts with a generous free tier, no card needed: 100,000 errors,
50 GB of logs and actions, 50 GB of app metrics, 50 million trace spans per
month, 30-day retention, and unlimited team members and projects. Sign up at
<https://logbrew.co>.

## Install

```bash
npm install -g logbrew-cli
logbrew --version
```

Run it once without a global install:

```bash
npx logbrew-cli@latest --version
```

The package has no install scripts. npm installs one native binary for your
platform from an `@logbrew/cli-<platform>` package: macOS arm64 and x64, Linux
arm64 and x64 (glibc), and Windows x64. Do not use `--omit=optional`, because
it skips the binary.

## Get started

Set up LogBrew in your project with one command:

```bash
npx logbrew-cli@latest setup
```

Setup finds your framework and signs you in. It lets you select or create a
project, installs the SDK, and adds the init code. It shows each file change
as a diff and asks before it applies the change. Then it sends a test event
and reads it back.

Scripts and coding agents run `logbrew setup --yes --json`. It does the same
steps without questions and lists each step and file change.

## Sign in

```bash
logbrew login
logbrew login --device
logbrew whoami
logbrew logout
```

`logbrew login` opens your browser. Where no browser can open, such as in a
container or a CI job, `logbrew login --device` prints a link and a code that
you approve on another device. In CI, set `LOGBREW_TOKEN` instead. The CLI
never prints token material.

## Read your data

```bash
logbrew logs --severity error --since 24h
logbrew search checkout --environment production
logbrew issues open
logbrew explain issue <issue_id>
logbrew traces --status error --since 24h
logbrew trace <trace_id>
logbrew read releases --environment production
logbrew read metrics --name http.server.duration
logbrew watch --severity error,critical --json
```

## Work on issues

```bash
logbrew resolve <issue_id>
logbrew reopen <issue_id>
logbrew issues assign me <issue_id>
logbrew issues priority high <issue_id>
```

## Manage projects and keys

```bash
logbrew projects
logbrew projects create <name> --ingest-key-file <path>
logbrew projects keys create <project_id> --ingest-key-file <path>
logbrew projects keys list <project_id>
logbrew projects keys revoke <project_id> <key_id> --yes
```

Name a new file in a directory that only you can read. The CLI writes the
new ingest key to that file and never prints it.

## Record deploys

```bash
logbrew deploy <deployment_id> --project <project_id> --release <release> \
  --environment production --service <service_name> --status succeeded \
  --started-at <rfc3339> --finished-at <rfc3339>
logbrew explain release <release> --project <project_id> \
  --environment production --service <service_name>
```

LogBrew then compares the release with the one before it.

## JSON output

Add `--json` to any command. The output stays stable between releases, so
scripts and coding agents can parse it:

```bash
logbrew issues open --json
logbrew status --json
```

When stdout is a pipe or file, coding agents that set `CLAUDECODE`,
`CODEX_CI`, `CURSOR_AGENT`, `GEMINI_CLI`, `OPENCODE`, or `OPENCODE_CLIENT`
default to JSON automatically. Set `LOGBREW_OUTPUT=json` or
`LOGBREW_OUTPUT=text` to override the default (`--json` wins). In those agent
sessions, `projects archive`, `projects keys revoke`, `mcp revoke`, and
`mcp install` require `--yes` and otherwise exit with code 2 and
`confirmation_required`.

When a command fails, the output names the problem and the next step to fix
it.

## Local collector and MCP

Inspect SDK and OpenTelemetry OTLP/HTTP telemetry locally without an account,
install the hosted MCP server (`https://logbrew.co/mcp`) into your AI coding
agent config, or run a local stdio MCP server for Claude Code, Grok Build
(formerly Cursor), Codex, Gemini CLI, and other MCP-compatible agents:

```bash
logbrew local
logbrew mcp install --dry-run
logbrew mcp install --client cursor --yes
logbrew mcp serve
logbrew mcp grants --json
logbrew mcp revoke <grant_id> --yes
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

Without `--client`, it detects clients in the current or home directory. For
any other MCP-compatible client, point the client at `https://logbrew.co/mcp`
or run `logbrew mcp serve`. Run `logbrew mcp grants` to review connected hosted
MCP clients and `logbrew mcp revoke <grant_id> --yes` to disconnect one.

## More commands

```bash
logbrew examples
logbrew status
logbrew usage
logbrew --help
```

`logbrew examples` shows short guides for the first run, troubleshooting, live
watch, and agent workflows. `logbrew help <topic>` explains one command.

## Links

- Documentation: <https://docs.logbrew.co/introduction>
- CLI guide: <https://docs.logbrew.co/guides/cli>
- Hosted MCP server: <https://logbrew.co/en/mcp-server>
- Pricing and free tier: <https://logbrew.co/en/pricing>
- Source code and issues: <https://github.com/LogBrewCo/cli>
- LogBrew: <https://logbrew.co>
