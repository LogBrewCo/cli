# LogBrew CLI

LogBrew puts error tracking, log management, and application performance
monitoring in one tool. It groups errors into issues and links each one to its
logs, trace, release, and affected users. This image runs the `logbrew`
command, so a CI job or an AI coding agent can read that data, record deploys,
and upload debug files with no install step.

Every feature is on every plan. The generous free tier includes 100k errors and
50 GB of logs a month with unlimited team members, and needs no card. Sign up
at [logbrew.co](https://logbrew.co).

## Run it

```sh
docker run --rm logbrew/cli --version
```

Put a project key in `LOGBREW_TOKEN` and mount your project at `/work`, the
working directory of the image. A read key lets the CLI read that project:

```sh
docker run --rm -e LOGBREW_TOKEN logbrew/cli read issues --status unresolved --json
```

An artifact key uploads iOS dSYM and Android debug files and records deploys:

```sh
docker run --rm -e LOGBREW_TOKEN -v "$PWD:/work" logbrew/cli \
  debug-artifacts upload build/symbols --project <project_id> --release 1.4.0 \
  --environment production --service api
```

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

- `latest` is the newest CLI release.
- `MAJOR.MINOR.PATCH` is one CLI release.

Each tag holds images for `linux/amd64` and `linux/arm64`. Each image runs the
release binary from the GitHub release of its tag, after a build provenance
check, and its OCI labels give the version and the source commit.

## More

- Docs: [docs.logbrew.co/guides/cli](https://docs.logbrew.co/guides/cli)
- Other installs (npm, Homebrew, Cargo, shell, MSI) and the source:
  [github.com/LogBrewCo/cli](https://github.com/LogBrewCo/cli)
- License: MIT
