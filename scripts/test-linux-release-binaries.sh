#!/usr/bin/env bash
# Proves that scripts/linux-release-binaries.sh unpacks only an archive whose
# build provenance verifies, refuses a draft release or a symlinked binary, and
# writes the version, commit, and date of the release it unpacked.
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

commit=0123456789abcdef0123456789abcdef01234567
mkdir -p "$work/bin" "$work/assets" "$work/payload/logbrew-cli-x86_64-unknown-linux-gnu"
printf '#!/bin/sh\necho logbrew 1.2.3\n' >"$work/payload/logbrew-cli-x86_64-unknown-linux-gnu/logbrew"
chmod 755 "$work/payload/logbrew-cli-x86_64-unknown-linux-gnu/logbrew"
tar -cJf "$work/assets/good.tar.xz" -C "$work/payload" logbrew-cli-x86_64-unknown-linux-gnu
rm "$work/payload/logbrew-cli-x86_64-unknown-linux-gnu/logbrew"
ln -s /bin/sh "$work/payload/logbrew-cli-x86_64-unknown-linux-gnu/logbrew"
tar -cJf "$work/assets/symlink.tar.xz" -C "$work/payload" logbrew-cli-x86_64-unknown-linux-gnu

# The fake gh serves FAKE_ARCHIVE, reports FAKE_DRAFT, and passes attestation
# only when FAKE_ATTESTED is 1.
cat >"$work/bin/gh" <<'EOF'
#!/usr/bin/env bash
case "$1 $2" in
  "release view")
    if [[ "$*" == *tagName* ]]; then printf 'v1.2.3\n'; exit 0; fi
    printf '{"isDraft":%s,"targetCommitish":"%s","publishedAt":"2026-01-02T03:04:05Z"}\n' "$FAKE_DRAFT" "$FAKE_COMMIT" ;;
  "release download")
    while [[ $# -gt 0 && "$1" != --dir ]]; do shift; done
    cp "$FAKE_ARCHIVE" "$2/logbrew-cli-x86_64-unknown-linux-gnu.tar.xz" ;;
  "attestation verify") [[ "$FAKE_ATTESTED" == 1 ]] ;;
  *) exit 3 ;;
esac
EOF
chmod 755 "$work/bin/gh"

run() { # ARCHIVE DRAFT ATTESTED OUT
  PATH="$work/bin:$PATH" FAKE_ARCHIVE="$work/assets/$1" FAKE_DRAFT="$2" FAKE_ATTESTED="$3" FAKE_COMMIT="$commit" \
    bash "$root/scripts/linux-release-binaries.sh" "" "$work/$4" amd64 >/dev/null 2>"$work/error"
}
refused() { # NAME ARCHIVE DRAFT ATTESTED MESSAGE
  if run "$2" "$3" "$4" "$1"; then
    printf 'test-linux-release-binaries: accepted %s\n' "$1" >&2
    exit 1
  fi
  grep -q "$5" "$work/error" || { cat "$work/error" >&2; exit 1; }
}

refused unattested good.tar.xz false 0 'no build provenance'
[[ ! -e "$work/unattested/amd64/logbrew" ]] || { printf 'test-linux-release-binaries: an unattested binary was unpacked\n' >&2; exit 1; }
refused draft good.tar.xz true 1 'draft'
refused symlink symlink.tar.xz false 1 'does not hold an executable'

run good.tar.xz false 1 good || { cat "$work/error" >&2; exit 1; }
[[ "$("$work/good/amd64/logbrew")" == "logbrew 1.2.3" ]]
[[ "$(cat "$work/good/release.env")" == "VERSION=1.2.3
REVISION=$commit
CREATED=2026-01-02T03:04:05Z" ]] || { cat "$work/good/release.env" >&2; exit 1; }
printf 'test-linux-release-binaries: ok\n'
