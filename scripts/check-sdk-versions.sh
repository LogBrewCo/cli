#!/usr/bin/env bash
# Fails when an SDK version that `logbrew setup` recommends is not the newest published
# release. The versions live only in src/setup.rs (or LOGBREW_SETUP_SOURCE for tests).
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
SOURCE="${LOGBREW_SETUP_SOURCE:-$ROOT_DIR/src/setup.rs}"
SDK_REPOSITORY="${LOGBREW_SDK_REPOSITORY:-https://github.com/LogBrewCo/sdk.git}"
# LOGBREW_REGISTRY_URL points every registry at one server, for tests.
MAVEN_URL="${LOGBREW_REGISTRY_URL:-https://repo1.maven.org}"
MAVEN_SEARCH_URL="${LOGBREW_REGISTRY_URL:-https://central.sonatype.com}"
RUBYGEMS_URL="${LOGBREW_REGISTRY_URL:-https://rubygems.org}"
NUGET_URL="${LOGBREW_REGISTRY_URL:-https://api.nuget.org}"

# Registries answer 429 Too Many Requests under load. curl retries a timeout or
# an HTTP 408, 429, 500, 502, 503, or 504 after the Retry-After time or a
# doubling delay (1 s, 2 s, 4 s ... 128 s), for up to 5 minutes. It does not
# retry a 404, so a package missing from the registry fails at once.
fetch() { curl -fsSL --retry 8 --retry-max-time 300 --retry-connrefused --max-time 30 "$1"; }
# Maven Central limits busy networks for minutes, and retries keep the limit in
# place (https://central.sonatype.org/faq/429-error/). So a failed metadata read
# is not retried: Maven Central search, a separate service, answers instead.
maven_versions() {
  curl -fsSL --max-time 30 "$MAVEN_URL/maven2/co/logbrew/$1/maven-metadata.xml" |
    sed -nE 's#.*<version>([^<]+)</version>.*#\1#p' ||
    fetch "$MAVEN_SEARCH_URL/solrsearch/select?q=g:co.logbrew+AND+a:$1&core=gav&rows=200&wt=json" |
    jq -r '.response.docs[].v'
}
newest() { grep -E '^[0-9]+\.[0-9]+\.[0-9]+$' | sort -V | tail -n 1; }
newest_tag() {
  git ls-remote --tags --refs "$SDK_REPOSITORY" "refs/tags/$1*" | sed -E "s#^.*refs/tags/$1##" | newest
}
pinned() {
  sed -nE "s/^pub const $1: &str = \"([0-9]+\.[0-9]+\.[0-9]+)\";$/\1/p" "$SOURCE"
}

failed=0
check() {
  local name="$1" published="$2" current
  current="$(pinned "$name")"
  if [[ -z "$published" ]]; then
    printf 'SDK version check failed: no published release found for %s\n' "$name" >&2
    failed=1
  elif [[ "$current" != "$published" ]]; then
    printf 'SDK version check failed: %s is "%s"; the newest published release is "%s"\n' \
      "$name" "$current" "$published" >&2
    failed=1
  fi
}

check JAVA_SDK_VERSION "$(maven_versions logbrew-sdk | newest)"
check RUBY_SDK_VERSION "$(fetch "$RUBYGEMS_URL/api/v1/versions/logbrew-sdk.json" |
  jq -r '.[] | select(.prerelease | not) | .number' | newest)"
check ASPNETCORE_VERSION "$(fetch "$NUGET_URL/v3-flatcontainer/logbrew.aspnetcore/index.json" |
  jq -r '.versions[]' | newest)"
check SWIFT_SDK_VERSION "$(newest_tag v)"
check PHP_SDK_VERSION "$(newest_tag v)"
check OBJC_VERSION "$(newest_tag objc/logbrew-objc/v)"
check CPP_VERSION "$(newest_tag cpp/logbrew-cpp/v)"

if ((failed)); then
  printf 'Next: set the version in %s to the newest published release, then rerun the tests.\n' \
    "src/setup.rs" >&2
  exit 1
fi
printf 'SDK versions match the newest published releases.\n'
