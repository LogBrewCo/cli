# LogBrew CLI

Official multi-architecture container image (`linux/amd64` and `linux/arm64`) for
the [LogBrew CLI](https://github.com/LogBrewCo/cli).

[LogBrew](https://logbrew.co) collects errors, logs, traces, metrics, and
product analytics for developers and AI agents. Every account starts with a
generous free tier, no card needed: 100,000 errors, 50 GB of logs and actions,
50 GB of app metrics, 50 million trace spans per month, 30-day retention, and
unlimited team members and projects. See
[LogBrew pricing](https://logbrew.co/en/pricing).

## Run it

Check the installed version:

```sh
docker run --rm logbrew/cli --version
```

Put a project read key in `LOGBREW_TOKEN` to query open issues or logs in CI
with stable JSON output:

```sh
docker run --rm -e LOGBREW_TOKEN logbrew/cli issues open --project <project_id> --json
```

Use an artifact key to upload iOS dSYM and Android debug files or record
deploys from CI:

```sh
docker run --rm -e LOGBREW_TOKEN -v "$PWD:/work" logbrew/cli \
  debug-artifacts upload build/symbols --project <project_id> --release 1.4.0 \
  --environment production --service api
```

Run the local stdio MCP server (`logbrew mcp serve`) so any AI coding agent can
query LogBrew over stdin/stdout, or connect directly to the
[hosted MCP server](https://logbrew.co/en/mcp-server) at
`https://logbrew.co/mcp`:

```sh
docker run --rm -i -e LOGBREW_TOKEN logbrew/cli mcp serve
```

The CLI also includes `logbrew local` for inspecting SDK and OTLP/HTTP JSON
telemetry on loopback without a LogBrew account.

## Use it as a CI job image

The image is Debian slim with a shell, so GitLab CI, Bitbucket Pipelines, and
other CI services can run job scripts in it. Clear the entrypoint first:

```yaml
upload-debug-files:
  image:
    name: logbrew/cli:latest
    entrypoint: [""]
  script:
    - logbrew debug-artifacts upload build/symbols --project "$LOGBREW_PROJECT" --release "$CI_COMMIT_TAG" --environment production --service api
```

## Tags

- `latest` is the newest stable CLI release.
- `MAJOR.MINOR.PATCH` is a pinned CLI release.

Each tag holds images for `linux/amd64` and `linux/arm64`. Each image runs the
attested Linux release binary from the GitHub release of its tag, and its OCI
labels record the version and source commit.

## Links

- Website: [logbrew.co](https://logbrew.co)
- CLI guide: [docs.logbrew.co/guides/cli](https://docs.logbrew.co/guides/cli)
- CLI reference: [docs.logbrew.co/reference/cli](https://docs.logbrew.co/reference/cli)
- Hosted MCP server overview: [logbrew.co/en/mcp-server](https://logbrew.co/en/mcp-server)
- Hosted MCP server endpoint: `https://logbrew.co/mcp`
- Source code and other installs (npm, Homebrew, Cargo, Snap, shell, MSI):
  [github.com/LogBrewCo/cli](https://github.com/LogBrewCo/cli)
- License: MIT
