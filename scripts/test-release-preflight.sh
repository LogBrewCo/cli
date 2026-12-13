#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

tmp_dir="$(mktemp -d)"
output_file="$(mktemp)"
missing_audit_dir=""
trap 'rm -rf "$tmp_dir" "$missing_audit_dir" "$output_file"' EXIT

cat >"$tmp_dir/cargo" <<'STUB'
#!/usr/bin/env bash
set -euo pipefail

if [[ "${1:-}" == "metadata" ]]; then
  printf '{"packages":[{"name":"logbrew-cli","version":"0.1.0"}]}\n'
  exit 0
fi

if [[ "${1:-}" == "audit" ]]; then
  if [[ "${LOGBREW_TEST_AUDIT:-pass}" == "fail" ]]; then
    printf 'test advisory found\n' >&2
    exit 1
  fi
  exit 0
fi

printf 'unexpected cargo args: %s\n' "$*" >&2
exit 1
STUB

cat >"$tmp_dir/curl" <<'STUB'
#!/usr/bin/env bash
set -euo pipefail

output_file=""
url=""

while (( $# > 0 )); do
  case "$1" in
    --output)
      output_file="$2"
      shift 2
      ;;
    --write-out | --header)
      shift 2
      ;;
    --silent | --show-error | --location)
      shift
      ;;
    *)
      url="$1"
      shift
      ;;
  esac
done

case "$url" in
  https://crates.io/api/v1/crates/logbrew-cli)
    if [[ "${LOGBREW_TEST_CRATES_PACKAGE:-exists}" == "missing" ]]; then
      printf '{}\n' >"$output_file"
      printf '404'
    else
      printf '{"versions":[]}\n' >"$output_file"
      printf '200'
    fi
    ;;
  https://registry.npmjs.org/logbrew-cli | https://registry.npmjs.org/@logbrew%2fcli-*)
    if [[ "${url##*/}" == "${LOGBREW_TEST_NPM_PACKAGE:-}" ]]; then
      printf '{}\n' >"$output_file"
      printf '404'
    else
      printf '{"versions":{}}\n' >"$output_file"
      printf '200'
    fi
    ;;
  *)
    printf 'unexpected curl url: %s\n' "$url" >&2
    exit 1
    ;;
esac
STUB

cat >"$tmp_dir/cargo-audit" <<'STUB'
#!/usr/bin/env bash
set -euo pipefail

exit 0
STUB

cat >"$tmp_dir/gh" <<'STUB'
#!/usr/bin/env bash
set -euo pipefail

case "${1:-} ${2:-}" in
  "auth status")
    if [[ "${3:-}" != "--active" ]]; then
      printf 'release preflight must validate only the active GitHub account\n' >&2
      exit 1
    fi
    exit 0
    ;;
  "release view")
    exit 1
    ;;
  "repo view")
    printf '{"defaultBranchRef":{"name":"main"},"isPrivate":false,"nameWithOwner":"LogBrewCo/homebrew-tap","url":"https://github.com/LogBrewCo/homebrew-tap"}\n'
    ;;
  "api repos/LogBrewCo/cli/rules/branches/main")
    reviews=0
    last_push=false
    conversations=true
    force_pushes=false
    deletions=false
    linear_history=true
    checks='[{"context":"check","integration_id":15368},{"context":"plan","integration_id":15368}]'
    case "${LOGBREW_TEST_PROTECTION:-ok}" in
      human-review)
        reviews=1
        last_push=true
        ;;
      missing-conversations)
        conversations=false
        ;;
      force-pushes)
        force_pushes=true
        ;;
      deletions)
        deletions=true
        ;;
      nonlinear)
        linear_history=false
        ;;
      missing-plan)
        checks='[{"context":"check","integration_id":15368}]'
        ;;
    esac
    rules="[{\"type\":\"pull_request\",\"ruleset_id\":1,\"parameters\":{\"required_approving_review_count\":${reviews},\"require_last_push_approval\":${last_push},\"required_review_thread_resolution\":${conversations}}},{\"type\":\"required_status_checks\",\"ruleset_id\":1,\"parameters\":{\"strict_required_status_checks_policy\":true,\"required_status_checks\":${checks}}}"
    [[ "$force_pushes" == true ]] || rules+=',{"type":"non_fast_forward","ruleset_id":1}'
    [[ "$deletions" == true ]] || rules+=',{"type":"deletion","ruleset_id":1}'
    [[ "$linear_history" == false ]] || rules+=',{"type":"required_linear_history","ruleset_id":1}'
    printf '%s]\n' "$rules"
    ;;
  "api repos/LogBrewCo/cli/rulesets/1")
    if [[ "${LOGBREW_TEST_PROTECTION:-ok}" == admin-bypass ]]; then
      printf '{"id":1,"current_user_can_bypass":"always"}\n'
    else
      printf '{"id":1,"current_user_can_bypass":"never"}\n'
    fi
    ;;
  "api repos/LogBrewCo/cli/actions/workflows")
    case "${LOGBREW_TEST_WORKFLOWS:-active}" in
      active)
        printf '{"workflows":[{"name":"CI","state":"active"},{"name":"Release","state":"active"},{"name":"Publish crates.io","state":"active"}]}\n'
        ;;
      missing-release)
        printf '{"workflows":[{"name":"CI","state":"active"},{"name":"Publish crates.io","state":"active"}]}\n'
        ;;
      disabled-crates)
        printf '{"workflows":[{"name":"CI","state":"active"},{"name":"Release","state":"active"},{"name":"Publish crates.io","state":"disabled_manually"}]}\n'
        ;;
      *)
        printf 'unexpected LOGBREW_TEST_WORKFLOWS: %s\n' "${LOGBREW_TEST_WORKFLOWS}" >&2
        exit 1
        ;;
    esac
    ;;
  "api repos/LogBrewCo/cli/environments/release")
    case "${LOGBREW_TEST_RELEASE_ENV:-restricted}" in
      restricted)
        printf '{"name":"release","deployment_branch_policy":{"protected_branches":false,"custom_branch_policies":true}}\n'
        ;;
      unrestricted)
        printf '{"name":"release","deployment_branch_policy":null}\n'
        ;;
      missing)
        exit 1
        ;;
      *)
        printf 'unexpected LOGBREW_TEST_RELEASE_ENV: %s\n' "${LOGBREW_TEST_RELEASE_ENV}" >&2
        exit 1
        ;;
    esac
    ;;
  "secret list")
    if [[ "$*" == *"--env release"* ]]; then
      if [[ "${LOGBREW_TEST_SECRETS:-partial}" == "all" || "${LOGBREW_TEST_SECRETS:-partial}" == "env" ]]; then
        printf 'HOMEBREW_TAP_TOKEN\n'
      fi
    elif [[ "${LOGBREW_TEST_SECRETS:-partial}" == "repo" ]]; then
      printf 'HOMEBREW_TAP_TOKEN\n'
    fi
    ;;
  "run list")
    if [[ "$*" == *"--event workflow_dispatch"* ]]; then
      [[ "${LOGBREW_TEST_PREBUILD:-present}" == present ]] && printf '12345\n'
      exit 0
    fi
    case "${LOGBREW_TEST_CI:-green}" in
      missing)
        ;;
      stale)
        printf '{"conclusion":"success","headSha":"old123","status":"completed","url":"https://github.com/LogBrewCo/cli/actions/runs/1"}\n'
        ;;
      running)
        printf '{"conclusion":"","headSha":"abc123","status":"in_progress","url":"https://github.com/LogBrewCo/cli/actions/runs/1"}\n'
        ;;
      failed)
        printf '{"conclusion":"failure","headSha":"abc123","status":"completed","url":"https://github.com/LogBrewCo/cli/actions/runs/1"}\n'
        ;;
      green)
        printf '{"conclusion":"success","headSha":"abc123","status":"completed","url":"https://github.com/LogBrewCo/cli/actions/runs/1"}\n'
        ;;
      *)
        printf 'unexpected LOGBREW_TEST_CI: %s\n' "${LOGBREW_TEST_CI}" >&2
        exit 1
        ;;
    esac
    ;;
  *)
    printf 'unexpected gh args: %s\n' "$*" >&2
    exit 1
    ;;
esac
STUB

cat >"$tmp_dir/git" <<'STUB'
#!/usr/bin/env bash
set -euo pipefail

case "${1:-}" in
  fetch | diff)
    exit 0
    ;;
  branch)
    if [[ "${2:-}" == "--show-current" ]]; then
      printf 'main\n'
      exit 0
    fi
    ;;
  rev-parse)
    if [[ "${2:-}" == "HEAD" || "${2:-}" == "origin/main" ]]; then
      printf 'abc123\n'
      exit 0
    fi
    if [[ "${2:-}" == "-q" && "${3:-}" == "--verify" ]]; then
      exit 1
    fi
    ;;
  ls-remote)
    exit 2
    ;;
esac

printf 'unexpected git args: %s\n' "$*" >&2
exit 1
STUB

chmod +x "$tmp_dir/cargo" "$tmp_dir/cargo-audit" "$tmp_dir/curl" "$tmp_dir/gh" "$tmp_dir/git"

missing_audit_dir="$(mktemp -d)"
cp "$tmp_dir/cargo" "$tmp_dir/curl" "$tmp_dir/gh" "$tmp_dir/git" "$missing_audit_dir"
cargo_audit_version="$(bash scripts/cargo-audit-version.sh)"

: >"$output_file"
if PATH="$missing_audit_dir:/usr/bin:/bin" bash scripts/release-preflight.sh v0.1.0 >"$output_file" 2>&1; then
  printf 'expected release preflight to fail when cargo-audit is missing\n' >&2
  cat "$output_file" >&2
  exit 1
fi

expected_missing_audit_lines=(
  "Release preflight failed: missing required command 'cargo-audit'"
  "Next: install cargo-audit with:"
  "  cargo install cargo-audit --version ${cargo_audit_version} --locked"
  "Then rerun scripts/release-preflight.sh v0.1.0 before pushing a release tag."
)

for line in "${expected_missing_audit_lines[@]}"; do
  if ! grep -Fq "$line" "$output_file"; then
    printf 'expected missing cargo-audit output to contain: %s\n' "$line" >&2
    printf 'actual output:\n' >&2
    cat "$output_file" >&2
    exit 1
  fi
done

if PATH="$tmp_dir:$PATH" bash scripts/release-preflight.sh v0.1.0 >"$output_file" 2>&1; then
  printf 'expected release preflight to fail with missing secrets\n' >&2
  cat "$output_file" >&2
  exit 1
fi

expected_lines=(
  "Release preflight failed: missing GitHub Actions secret names: HOMEBREW_TAP_TOKEN"
  "Next: add the missing release environment secret names in GitHub Actions before tagging:"
  "gh secret set HOMEBREW_TAP_TOKEN --repo LogBrewCo/cli --env release --body '<token-value>'"
)

for line in "${expected_lines[@]}"; do
  if ! grep -Fq "$line" "$output_file"; then
    printf 'expected release preflight output to contain: %s\n' "$line" >&2
    printf 'actual output:\n' >&2
    cat "$output_file" >&2
    exit 1
  fi
done

: >"$output_file"
if LOGBREW_TEST_SECRETS=all LOGBREW_TEST_CRATES_PACKAGE=missing PATH="$tmp_dir:$PATH" bash scripts/release-preflight.sh v0.1.0 >"$output_file" 2>&1; then
  printf 'expected release preflight to fail when trusted crates.io bootstrap is missing\n' >&2
  cat "$output_file" >&2
  exit 1
fi

if ! grep -Fq "Release preflight failed: crates.io package logbrew-cli does not exist yet; trusted publishing requires a first manual crate publish before CI release tags" "$output_file"; then
  printf 'expected release preflight to explain missing crates.io trusted bootstrap\n' >&2
  printf 'actual output:\n' >&2
  cat "$output_file" >&2
  exit 1
fi

: >"$output_file"
if LOGBREW_TEST_SECRETS=all LOGBREW_TEST_NPM_PACKAGE=logbrew-cli PATH="$tmp_dir:$PATH" bash scripts/release-preflight.sh v0.1.0 >"$output_file" 2>&1; then
  printf 'expected release preflight to fail when trusted npm bootstrap is missing\n' >&2
  cat "$output_file" >&2
  exit 1
fi

if ! grep -Fq "Release preflight failed: npm package logbrew-cli does not exist yet; trusted publishing requires a first manual package publish before CI release tags" "$output_file"; then
  printf 'expected release preflight to explain missing npm trusted bootstrap\n' >&2
  printf 'actual output:\n' >&2
  cat "$output_file" >&2
  exit 1
fi

: >"$output_file"
if LOGBREW_TEST_SECRETS=all LOGBREW_TEST_NPM_PACKAGE=@logbrew%2fcli-win32-x64 PATH="$tmp_dir:$PATH" bash scripts/release-preflight.sh v0.1.0 >"$output_file" 2>&1; then
  printf 'expected release preflight to fail when a trusted npm platform package bootstrap is missing\n' >&2
  cat "$output_file" >&2
  exit 1
fi

if ! grep -Fq "Release preflight failed: npm package @logbrew/cli-win32-x64 does not exist yet; trusted publishing requires a first manual package publish before CI release tags" "$output_file"; then
  printf 'expected release preflight to explain missing npm platform package bootstrap\n' >&2
  printf 'actual output:\n' >&2
  cat "$output_file" >&2
  exit 1
fi

: >"$output_file"
if LOGBREW_TEST_PROTECTION=missing-plan PATH="$tmp_dir:$PATH" bash scripts/release-preflight.sh v0.1.0 >"$output_file" 2>&1; then
  printf 'expected release preflight to fail with missing branch protection check\n' >&2
  cat "$output_file" >&2
  exit 1
fi

if ! grep -Fq "Release preflight failed: main branch protection must require status check plan" "$output_file"; then
  printf 'expected release preflight to explain the missing plan protection check\n' >&2
  printf 'actual output:\n' >&2
  cat "$output_file" >&2
  exit 1
fi

for protection_case in human-review missing-conversations force-pushes deletions nonlinear admin-bypass; do
  : >"$output_file"
  if LOGBREW_TEST_PROTECTION="$protection_case" PATH="$tmp_dir:$PATH" bash scripts/release-preflight.sh v0.1.0 >"$output_file" 2>&1; then
    printf 'expected release preflight to reject protection case %s\n' "$protection_case" >&2
    exit 1
  fi
done

: >"$output_file"
if LOGBREW_TEST_WORKFLOWS=missing-release PATH="$tmp_dir:$PATH" bash scripts/release-preflight.sh v0.1.0 >"$output_file" 2>&1; then
  printf 'expected release preflight to fail with missing release workflow\n' >&2
  cat "$output_file" >&2
  exit 1
fi

if ! grep -Fq "Release preflight failed: GitHub Actions workflow Release is missing" "$output_file"; then
  printf 'expected release preflight to explain the missing Release workflow\n' >&2
  printf 'actual output:\n' >&2
  cat "$output_file" >&2
  exit 1
fi

: >"$output_file"
if LOGBREW_TEST_WORKFLOWS=disabled-crates PATH="$tmp_dir:$PATH" bash scripts/release-preflight.sh v0.1.0 >"$output_file" 2>&1; then
  printf 'expected release preflight to fail with disabled crates publishing workflow\n' >&2
  cat "$output_file" >&2
  exit 1
fi

if ! grep -Fq "Release preflight failed: GitHub Actions workflow Publish crates.io is not active" "$output_file"; then
  printf 'expected release preflight to explain the disabled crates publishing workflow\n' >&2
  printf 'actual output:\n' >&2
  cat "$output_file" >&2
  exit 1
fi

: >"$output_file"
if LOGBREW_TEST_AUDIT=fail PATH="$tmp_dir:$PATH" bash scripts/release-preflight.sh v0.1.0 >"$output_file" 2>&1; then
  printf 'expected release preflight to fail when cargo audit fails\n' >&2
  cat "$output_file" >&2
  exit 1
fi

expected_audit_lines=(
  "Release preflight failed: cargo audit found RustSec advisories or could not complete"
  "Next: review cargo audit output, update affected dependencies, then rerun scripts/release-preflight.sh v0.1.0 before tagging."
)

for line in "${expected_audit_lines[@]}"; do
  if ! grep -Fq "$line" "$output_file"; then
    printf 'expected cargo audit output to contain: %s\n' "$line" >&2
    printf 'actual output:\n' >&2
    cat "$output_file" >&2
    exit 1
  fi
done

: >"$output_file"
if LOGBREW_TEST_SECRETS=all LOGBREW_TEST_CI=stale PATH="$tmp_dir:$PATH" bash scripts/release-preflight.sh v0.1.0 >"$output_file" 2>&1; then
  printf 'expected release preflight to fail with stale main CI\n' >&2
  cat "$output_file" >&2
  exit 1
fi

expected_ci_lines=(
  "Release preflight failed: latest main CI is not green for abc123; latest run: https://github.com/LogBrewCo/cli/actions/runs/1"
  "Next: wait for main CI to pass on abc123, rerun failed checks if needed, then rerun scripts/release-preflight.sh v0.1.0 before tagging."
)

for line in "${expected_ci_lines[@]}"; do
  if ! grep -Fq "$line" "$output_file"; then
    printf 'expected stale CI output to contain: %s\n' "$line" >&2
    printf 'actual output:\n' >&2
    cat "$output_file" >&2
    exit 1
  fi
done

: >"$output_file"
if ! LOGBREW_TEST_SECRETS=all PATH="$tmp_dir:$PATH" bash scripts/release-preflight.sh v0.1.0 >"$output_file" 2>&1; then
  printf 'expected release preflight to pass when all gates are satisfied\n' >&2
  printf 'actual output:\n' >&2
  cat "$output_file" >&2
  exit 1
fi

if ! grep -Fq "Release preflight passed for v0.1.0 (abc123)." "$output_file"; then
  printf 'expected release preflight success output\n' >&2
  printf 'actual output:\n' >&2
  cat "$output_file" >&2
  exit 1
fi

: >"$output_file"
if LOGBREW_TEST_SECRETS=all LOGBREW_TEST_PREBUILD=missing PATH="$tmp_dir:$PATH" bash scripts/release-preflight.sh v0.1.0 >"$output_file" 2>&1; then
  printf 'expected release preflight to fail when the release prebuild is missing\n' >&2
  cat "$output_file" >&2
  exit 1
fi

if ! grep -Fq "Next: run gh workflow run release.yml --repo LogBrewCo/cli --ref main" "$output_file"; then
  printf 'expected release preflight to explain the missing release prebuild\n' >&2
  printf 'actual output:\n' >&2
  cat "$output_file" >&2
  exit 1
fi

: >"$output_file"
if LOGBREW_TEST_SECRETS=all LOGBREW_TEST_RELEASE_ENV=unrestricted PATH="$tmp_dir:$PATH" bash scripts/release-preflight.sh v0.1.0 >"$output_file" 2>&1; then
  printf 'expected release preflight to fail when release environment lacks branch policy\n' >&2
  cat "$output_file" >&2
  exit 1
fi

if ! grep -Fq "Release preflight failed: GitHub Actions environment release must restrict deployment branches or tags" "$output_file"; then
  printf 'expected release preflight to explain missing release environment policy\n' >&2
  cat "$output_file" >&2
  exit 1
fi

bad_workflows="$tmp_dir/workflows"
mkdir -p "$bad_workflows"
cp .github/workflows/publish-homebrew-tap.yml .github/workflows/publish-docker-hub.yml .github/workflows/publish-snap-store.yml "$bad_workflows/"
grep -v '^    environment: release$' .github/workflows/publish-snap-store.yml >"$bad_workflows/publish-snap-store.yml"

: >"$output_file"
if LOGBREW_TEST_SECRETS=all LOGBREW_RELEASE_WORKFLOWS_DIR="$bad_workflows" PATH="$tmp_dir:$PATH" bash scripts/release-preflight.sh v0.1.0 >"$output_file" 2>&1; then
  printf 'expected release preflight to fail when publish workflow lacks environment: release\n' >&2
  cat "$output_file" >&2
  exit 1
fi

if ! grep -Fq "Release preflight failed: publish job in publish-snap-store.yml must target environment: release" "$output_file"; then
  printf 'expected release preflight to explain missing publish workflow release environment\n' >&2
  cat "$output_file" >&2
  exit 1
fi
