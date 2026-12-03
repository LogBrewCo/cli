#!/usr/bin/env bash
# Downloads the Linux archives of a published CLI release, verifies that the
# release workflow built each one for that tag (GitHub build provenance), and
# unpacks the binary to OUT/<arch>/logbrew. An empty TAG picks the latest
# release. OUT/release.env receives VERSION, REVISION, and CREATED for the
# image labels and the version checks.
# Usage: bash scripts/linux-release-binaries.sh TAG OUT [amd64] [arm64]
set -euo pipefail

[[ $# -ge 2 ]] || { printf 'Usage: %s TAG OUT [amd64] [arm64]\n' "$0" >&2; exit 2; }
repo="${GITHUB_REPOSITORY:-LogBrewCo/cli}"
tag="${1:-$(gh release view --repo "$repo" --json tagName --jq .tagName)}"
out="$2"
shift 2
[[ $# -gt 0 ]] || set -- amd64 arm64
[[ "$tag" =~ ^v[0-9]+\.[0-9]+\.[0-9]+$ ]] || { printf 'Release tag %s is not vMAJOR.MINOR.PATCH.\n' "$tag" >&2; exit 1; }

release="$(gh release view "$tag" --repo "$repo" --json isDraft,targetCommitish,publishedAt)"
jq -e '.isDraft == false and (.targetCommitish | test("^[0-9a-f]{40}$"))' <<<"$release" >/dev/null || {
  printf 'Release %s is a draft or does not name its exact commit.\n' "$tag" >&2
  exit 1
}

downloads="$(mktemp -d)"
trap 'rm -rf "$downloads"' EXIT
for arch in "$@"; do
  case "$arch" in
    amd64) target=x86_64-unknown-linux-gnu ;;
    arm64) target=aarch64-unknown-linux-gnu ;;
    *) printf 'Unknown architecture %s. Use amd64 or arm64.\n' "$arch" >&2; exit 2 ;;
  esac
  archive="logbrew-cli-$target.tar.xz"
  gh release download "$tag" --repo "$repo" --pattern "$archive" --dir "$downloads"
  gh attestation verify "$downloads/$archive" --repo "$repo" \
    --signer-workflow "$repo/.github/workflows/release.yml" --source-ref "refs/tags/$tag" >/dev/null || {
    printf '%s has no build provenance from the release workflow for %s.\n' "$archive" "$tag" >&2
    exit 1
  }
  mkdir -p "$out/$arch"
  tar -xJf "$downloads/$archive" -C "$out/$arch" --strip-components=1 "logbrew-cli-$target/logbrew"
  [[ -f "$out/$arch/logbrew" && ! -L "$out/$arch/logbrew" && -x "$out/$arch/logbrew" ]] || {
    printf '%s does not hold an executable logbrew binary.\n' "$archive" >&2
    exit 1
  }
done

jq -r --arg version "${tag#v}" '"VERSION=\($version)", "REVISION=\(.targetCommitish)", "CREATED=\(.publishedAt)"' <<<"$release" >"$out/release.env"
