#!/usr/bin/env bash
# Installs the pinned native gate linters (actionlint, shellcheck, tombi,
# cargo-deny) from their official GitHub release archives, verifies every
# archive's SHA-256 digest, caches them under XDG_CACHE_HOME, and prints the
# directory holding the executables.
# Usage: bash scripts/install-gate-tools.sh
set -euo pipefail

ACTIONLINT_VERSION="1.7.12"
SHELLCHECK_VERSION="0.12.0"
TOMBI_VERSION="1.12.0"
CARGO_DENY_VERSION="0.22.3"

case "$(uname -s)-$(uname -m)" in
  Darwin-arm64)
    actionlint_target="darwin_arm64"
    actionlint_sha="aba9ced2dee8d27fecca3dc7feb1a7f9a52caefa1eb46f3271ea66b6e0e6953f"
    shellcheck_target="darwin.aarch64"
    shellcheck_sha="c014f7e5f766d68c9ce6f2cd322f8c2b7e531dc7ad7f008b30ec76b6d606a307"
    tombi_target="aarch64-apple-darwin"
    tombi_sha="84b81a11b2ad176496d8e244aab65cc92643ca873d500d8e6a83052250e0c15a"
    deny_target="aarch64-apple-darwin"
    deny_sha="be9bf38764d7b87998a27cd1897e507161bd6ac18fca12609cb292b6853ba4c9"
    ;;
  Linux-aarch64)
    actionlint_target="linux_arm64"
    actionlint_sha="325e971b6ba9bfa504672e29be93c24981eeb1c07576d730e9f7c8805afff0c6"
    shellcheck_target="linux.aarch64"
    shellcheck_sha="67c620344c90f87fe229844d537bc45499c9e6bb93efeb136d0ccf05b6f51aed"
    tombi_target="aarch64-unknown-linux-musl"
    tombi_sha="cddbe3a4cf0ca32e1ad92041d5db28f27feb4403c784aca53e25bae5245179b3"
    deny_target="aarch64-unknown-linux-musl"
    deny_sha="7058ed596d0c395c793f8b9da2a5f9c1701bcf80988bead0e3774b30fc15b68d"
    ;;
  Linux-x86_64)
    actionlint_target="linux_amd64"
    actionlint_sha="8aca8db96f1b94770f1b0d72b6dddcb1ebb8123cb3712530b08cc387b349a3d8"
    shellcheck_target="linux.x86_64"
    shellcheck_sha="11b3672390576d2dc9d7172d52d51a90f917100b07e0f840a1a96bcc6bc9294e"
    tombi_target="x86_64-unknown-linux-musl"
    tombi_sha="54dc0e8041b5e0cf4e8ad51687789a88c251cc478f299899bf0d2a2a7dc9b474"
    deny_target="x86_64-unknown-linux-musl"
    deny_sha="f035cdae94653ba549241b4ef9e442b35649e9f7f5c1ee462381571763a9ff8c"
    ;;
  *)
    printf 'install-gate-tools: unsupported platform %s-%s\n' "$(uname -s)" "$(uname -m)" >&2
    exit 1
    ;;
esac

tools_dir="${XDG_CACHE_HOME:-$HOME/.cache}/logbrew-cli/gate-tools/actionlint-${ACTIONLINT_VERSION}-shellcheck-${SHELLCHECK_VERSION}-tombi-${TOMBI_VERSION}-deny-${CARGO_DENY_VERSION}"

sha256_file() {
  if command -v sha256sum >/dev/null 2>&1; then
    sha256sum "$1" | cut -d ' ' -f 1
  else
    shasum -a 256 "$1" | cut -d ' ' -f 1
  fi
}

fetch() {
  local url="$1" sha="$2" out="$3" actual
  curl --proto '=https' --tlsv1.2 --fail --silent --show-error --location \
    --retry 8 --retry-delay 5 --retry-all-errors --output "$out" "$url"
  actual="$(sha256_file "$out")"
  if [[ "$actual" != "$sha" ]]; then
    printf 'install-gate-tools: %s has sha256 %s, expected %s\n' "$url" "$actual" "$sha" >&2
    exit 1
  fi
}

if [[ ! -x "$tools_dir/actionlint" || ! -x "$tools_dir/shellcheck" || ! -x "$tools_dir/tombi" || ! -x "$tools_dir/cargo-deny" ]]; then
  work="$(mktemp -d)"
  trap 'rm -rf "$work"' EXIT
  fetch "https://github.com/rhysd/actionlint/releases/download/v${ACTIONLINT_VERSION}/actionlint_${ACTIONLINT_VERSION}_${actionlint_target}.tar.gz" \
    "$actionlint_sha" "$work/actionlint.tar.gz"
  fetch "https://github.com/koalaman/shellcheck/releases/download/v${SHELLCHECK_VERSION}/shellcheck-v${SHELLCHECK_VERSION}.${shellcheck_target}.tar.gz" \
    "$shellcheck_sha" "$work/shellcheck.tar.gz"
  fetch "https://github.com/tombi-toml/tombi/releases/download/v${TOMBI_VERSION}/tombi-cli-${TOMBI_VERSION}-${tombi_target}.tar.gz" \
    "$tombi_sha" "$work/tombi.tar.gz"
  fetch "https://github.com/EmbarkStudios/cargo-deny/releases/download/${CARGO_DENY_VERSION}/cargo-deny-${CARGO_DENY_VERSION}-${deny_target}.tar.gz" \
    "$deny_sha" "$work/cargo-deny.tar.gz"

  tar -xzf "$work/actionlint.tar.gz" -C "$work" actionlint
  tar -xzf "$work/shellcheck.tar.gz" -C "$work" "shellcheck-v${SHELLCHECK_VERSION}/shellcheck"
  tar -xzf "$work/tombi.tar.gz" -C "$work" "tombi-cli-${TOMBI_VERSION}-${tombi_target}/tombi"
  tar -xzf "$work/cargo-deny.tar.gz" -C "$work" "cargo-deny-${CARGO_DENY_VERSION}-${deny_target}/cargo-deny"

  mkdir -p "$tools_dir"
  install -m 755 "$work/actionlint" "$tools_dir/actionlint"
  install -m 755 "$work/shellcheck-v${SHELLCHECK_VERSION}/shellcheck" "$tools_dir/shellcheck"
  install -m 755 "$work/tombi-cli-${TOMBI_VERSION}-${tombi_target}/tombi" "$tools_dir/tombi"
  install -m 755 "$work/cargo-deny-${CARGO_DENY_VERSION}-${deny_target}/cargo-deny" "$tools_dir/cargo-deny"
fi

printf '%s\n' "$tools_dir"
