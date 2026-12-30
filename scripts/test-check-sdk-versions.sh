#!/usr/bin/env bash
# Proves check-sdk-versions.sh reads Maven Central search once when Maven
# Central answers 429 Too Many Requests, waits out a registry that sends
# Retry-After, fails at once on a package the registry does not have (404),
# passes on the current source, and catches a seeded stale version.
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
work="$(mktemp -d)"
server_pid=""
cleanup() {
  if [[ -n "$server_pid" ]]; then
    kill "$server_pid" 2>/dev/null || true
    wait "$server_pid" 2>/dev/null || true
  fi
  rm -rf "$work"
}
trap cleanup EXIT

fail() {
  printf 'test-check-sdk-versions failed: %s\n' "$1" >&2
  exit 1
}

# Every SDK is at 1.2.3 in the source, the registries, and the SDK repository tags.
for name in JAVA_SDK_VERSION RUBY_SDK_VERSION ASPNETCORE_VERSION SWIFT_SDK_VERSION PHP_SDK_VERSION OBJC_VERSION CPP_VERSION; do
  printf 'pub const %s: &str = "1.2.3";\n' "$name"
done >"$work/setup.rs"
git init -q "$work/sdk"
git -C "$work/sdk" -c user.name=test -c user.email=test@example.com commit -q --allow-empty -m test
for tag in v1.2.3 objc/logbrew-objc/v1.2.3 cpp/logbrew-cpp/v1.2.3; do
  git -C "$work/sdk" tag "$tag"
done

# Maven Central answers every request with 429 and its search answers at once,
# RubyGems answers 429 with Retry-After: 3 once, and NuGet does not have the
# package.
python3 - "$work/port" "$work/requests.log" <<'PY' &
import http.server
import os
import sys
import time

port_file, log_file = sys.argv[1:]
routes = {
    "/maven2/co/logbrew/logbrew-sdk/maven-metadata.xml": (float("inf"), None, ""),
    "/solrsearch/select?q=g:co.logbrew+AND+a:logbrew-sdk&core=gav&rows=200&wt=json": (0, None, '{"response":{"docs":[{"v":"1.2.2"},{"v":"1.2.3"}]}}'),
    "/api/v1/versions/logbrew-sdk.json": (1, "3", '[{"number":"1.2.3","prerelease":false}]'),
}
seen = {}


class Handler(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        with open(log_file, "a") as log:
            log.write(f"{time.monotonic():.3f} {self.path}\n")
        seen[self.path] = seen.get(self.path, 0) + 1
        if self.path not in routes:
            self.send_response(404)
            self.end_headers()
            return
        limited, retry_after, body = routes[self.path]
        if seen[self.path] <= limited:
            self.send_response(429)
            if retry_after:
                self.send_header("Retry-After", retry_after)
            self.end_headers()
            return
        data = body.encode()
        self.send_response(200)
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def log_message(self, *args):
        pass


server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Handler)
with open(port_file + ".tmp", "w") as port:
    port.write(str(server.server_address[1]))
os.rename(port_file + ".tmp", port_file)
server.serve_forever()
PY
server_pid=$!
for _ in $(seq 50); do
  [[ -f "$work/port" ]] && break
  sleep 0.1
done
[[ -f "$work/port" ]] || fail "the local registry did not start"

if output="$(LOGBREW_REGISTRY_URL="http://127.0.0.1:$(<"$work/port")" LOGBREW_SDK_REPOSITORY="$work/sdk" \
  LOGBREW_SETUP_SOURCE="$work/setup.rs" bash "$ROOT_DIR/scripts/check-sdk-versions.sh" 2>&1)"; then
  fail "a package missing from NuGet passed"
fi
[[ "$output" == *'no published release found for ASPNETCORE_VERSION'* ]] ||
  fail "the missing NuGet package was not reported:"$'\n'"$output"
[[ "$output" != *JAVA_SDK_VERSION* && "$output" != *RUBY_SDK_VERSION* ]] ||
  fail "a rate-limited registry failed the check:"$'\n'"$output"
requests() { grep -c " $1\$" "$work/requests.log" || true; }
[[ "$(requests /maven2/co/logbrew/logbrew-sdk/maven-metadata.xml)" == 1 ]] ||
  fail "a rate-limited Maven Central was retried"
[[ "$(requests '/solrsearch/select?q=g:co.logbrew+AND+a:logbrew-sdk&core=gav&rows=200&wt=json')" == 1 ]] ||
  fail "expected 1 Maven Central search request"
[[ "$(requests /api/v1/versions/logbrew-sdk.json)" == 2 ]] ||
  fail "expected 2 RubyGems requests (1 limited, 1 served)"
[[ "$(requests /v3-flatcontainer/logbrew.aspnetcore/index.json)" == 1 ]] ||
  fail "a 404 from NuGet was retried"
awk '$2 == "/api/v1/versions/logbrew-sdk.json" { t[++n] = $1 } END { exit !(n == 2 && t[2] - t[1] >= 3) }' \
  "$work/requests.log" || fail "RubyGems was retried before its Retry-After time"

bash "$ROOT_DIR/scripts/check-sdk-versions.sh" >/dev/null
sed -E 's/^(pub const JAVA_SDK_VERSION: &str = )"[^"]+";$/\1"0.0.1";/' "$ROOT_DIR/src/setup.rs" >"$work/seeded.rs"
if output="$(LOGBREW_SETUP_SOURCE="$work/seeded.rs" bash "$ROOT_DIR/scripts/check-sdk-versions.sh" 2>&1)"; then
  fail "a stale Java version passed"
fi
[[ "$output" == *'JAVA_SDK_VERSION is "0.0.1"'* ]] || fail "unexpected output:"$'\n'"$output"
printf 'test-check-sdk-versions: ok\n'
