#!/usr/bin/env bash
# Proves that scripts/sync-docker-hub-metadata.sh validates inputs, enforces
# HTTPS outside loopback, fails closed on auth/update/redirect/malformed-token
# errors without leaking secrets, and syncs description + README cleanly.
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
script="$root/scripts/sync-docker-hub-metadata.sh"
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

cat >"$work/server.py" <<'PY'
import http.server
import json
import os
import sys

state_dir = sys.argv[1]
port_file = os.path.join(state_dir, "port")
log_file = os.path.join(state_dir, "requests.jsonl")
mode_file = os.path.join(state_dir, "mode")


def current_mode():
    with open(mode_file, "r", encoding="utf-8") as fh:
        return fh.read().strip()


class Handler(http.server.BaseHTTPRequestHandler):
    def log_message(self, format, *args):
        pass

    def _record(self, method, body_text):
        entry = {
            "method": method,
            "path": self.path,
            "authorization": self.headers.get("Authorization", ""),
            "content_type": self.headers.get("Content-Type", ""),
            "body": body_text,
        }
        with open(log_file, "a", encoding="utf-8") as fh:
            fh.write(json.dumps(entry) + "\n")

    def _send(self, status, payload, extra_headers=None):
        raw = payload.encode("utf-8")
        self.send_response(status)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(raw)))
        for k, v in (extra_headers or {}).items():
            self.send_header(k, v)
        self.end_headers()
        self.wfile.write(raw)

    def do_POST(self):
        length = int(self.headers.get("Content-Length", "0"))
        body_text = self.rfile.read(length).decode("utf-8")
        self._record("POST", body_text)
        mode = current_mode()
        if self.path != "/v2/auth/token":
            self._send(404, '{"detail":"not found"}')
            return
        if mode == "auth_401":
            self._send(401, '{"detail":"echoed secret ' + body_text.replace('"', "") + '"}')
            return
        if mode == "auth_no_token":
            self._send(200, '{"detail":"ok"}')
            return
        if mode == "auth_bad_token":
            self._send(200, json.dumps({"access_token": 'bad"\nurl = "http://127.0.0.1/evil'}))
            return
        self._send(200, json.dumps({"access_token": "stub_jwt_token_for_loopback_test_999"}))

    def do_PATCH(self):
        length = int(self.headers.get("Content-Length", "0"))
        body_text = self.rfile.read(length).decode("utf-8")
        self._record("PATCH", body_text)
        mode = current_mode()
        if mode == "patch_403":
            auth = self.headers.get("Authorization", "")
            self._send(403, json.dumps({"detail": "forbidden " + auth}))
            return
        if mode == "patch_redirect":
            self._send(302, "", {"Location": "http://127.0.0.1:9/redirected"})
            return
        if mode == "patch_mismatch":
            self._send(200, json.dumps({"description": "wrong", "full_description": "wrong"}))
            return
        payload = json.loads(body_text)
        self._send(200, json.dumps({
            "namespace": "logbrew",
            "name": "cli",
            "description": payload.get("description"),
            "full_description": payload.get("full_description"),
        }))


server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Handler)
with open(port_file, "w", encoding="utf-8") as fh:
    fh.write(str(server.server_port))
server.serve_forever()
PY

printf 'ok\n' >"$work/mode"
python3 "$work/server.py" "$work" &
server_pid=$!

for _ in $(seq 1 50); do
  [[ -s "$work/port" ]] && break
  sleep 0.05
done
[[ -s "$work/port" ]] || { printf 'test-sync-docker-hub-metadata: stub server did not start\n' >&2; exit 1; }
port="$(cat "$work/port")"
api_url="http://127.0.0.1:${port}"

secret_token="synthetic_docker_pat_value_never_print_42"
jwt_token="stub_jwt_token_for_loopback_test_999"
short_desc="LogBrew CLI for error tracking, logs, traces, metrics, local OTLP collection, and MCP."
readme="$root/docker/README.md"

run_sync() { # MODE API_URL REPO DESC README [USER] [TOKEN]
  local mode="$1" url="$2" repo="$3" desc="$4" path="$5"
  local user="${6-logbrew}" token="${7-$secret_token}"
  printf '%s\n' "$mode" >"$work/mode"
  : >"$work/requests.jsonl"
  DOCKERHUB_USERNAME="$user" \
    DOCKERHUB_TOKEN="$token" \
    DOCKERHUB_API_URL="$url" \
    bash "$script" "$repo" "$desc" "$path" >"$work/stdout" 2>"$work/stderr"
}

assert_no_secrets() {
  local label="$1"
  if grep -Fq "$secret_token" "$work/stdout" "$work/stderr"; then
    printf 'test-sync-docker-hub-metadata: leaked DOCKERHUB_TOKEN on %s\n' "$label" >&2
    exit 1
  fi
  if grep -Fq "$jwt_token" "$work/stdout" "$work/stderr"; then
    printf 'test-sync-docker-hub-metadata: leaked JWT access_token on %s\n' "$label" >&2
    exit 1
  fi
}

expect_fail() { # LABEL EXPECTED_ERR MODE API_URL REPO DESC README [USER] [TOKEN]
  local label="$1" expected="$2"
  shift 2
  if run_sync "$@"; then
    printf 'test-sync-docker-hub-metadata: unexpectedly succeeded on %s\n' "$label" >&2
    exit 1
  fi
  assert_no_secrets "$label"
  if ! grep -Fq "$expected" "$work/stderr"; then
    printf 'test-sync-docker-hub-metadata: %s stderr missing %s\n' "$label" "$expected" >&2
    cat "$work/stderr" >&2
    exit 1
  fi
}

# Input and transport boundary checks (fail before any network call).
expect_fail missing_creds "DOCKERHUB_USERNAME and DOCKERHUB_TOKEN" ok "$api_url" logbrew/cli "$short_desc" "$readme" "" ""
expect_fail bad_repo "invalid Docker Hub repository" ok "$api_url" "../evil" "$short_desc" "$readme"
expect_fail plaintext_remote "DOCKERHUB_API_URL must use https://" ok "http://hub.docker.com" logbrew/cli "$short_desc" "$readme"
expect_fail long_desc "exceeds 100 bytes" ok "$api_url" logbrew/cli "$(printf 'a%.0s' $(seq 1 101))" "$readme"

ln -s "$readme" "$work/readme-link.md"
expect_fail symlink_readme "must be a regular non-symlink file" ok "$api_url" logbrew/cli "$short_desc" "$work/readme-link.md"

python3 -c 'import sys; open(sys.argv[1], "wb").write(b"x" * 25001)' "$work/huge.md"
expect_fail huge_readme "exceeds 25000 bytes" ok "$api_url" logbrew/cli "$short_desc" "$work/huge.md"

# Hostile / failing Docker Hub API responses (fail closed, never leak secrets).
expect_fail auth_401 "auth failed with HTTP 401" auth_401 "$api_url" logbrew/cli "$short_desc" "$readme"
expect_fail auth_no_token "missing access_token" auth_no_token "$api_url" logbrew/cli "$short_desc" "$readme"
expect_fail auth_bad_token "invalid access_token" auth_bad_token "$api_url" logbrew/cli "$short_desc" "$readme"
expect_fail patch_403 "metadata update failed with HTTP 403" patch_403 "$api_url" logbrew/cli "$short_desc" "$readme"
expect_fail patch_redirect "metadata update failed with HTTP 302" patch_redirect "$api_url" logbrew/cli "$short_desc" "$readme"
expect_fail patch_mismatch "did not confirm updated description" patch_mismatch "$api_url" logbrew/cli "$short_desc" "$readme"

# Happy path: verifies exact auth + PATCH payloads, Bearer auth, and zero secret echo.
run_sync ok "$api_url" logbrew/cli "$short_desc" "$readme" || { cat "$work/stderr" >&2; exit 1; }
assert_no_secrets happy_path
grep -Fq "Updated Docker Hub metadata for logbrew/cli" "$work/stdout"

python3 - "$work/requests.jsonl" "$short_desc" "$readme" "$secret_token" "$jwt_token" <<'PY'
import json
import sys

log_path, desc, readme_path, secret_token, jwt_token = sys.argv[1:6]
with open(log_path, "r", encoding="utf-8") as fh:
    entries = [json.loads(line) for line in fh if line.strip()]
assert len(entries) == 2, f"expected 2 requests, got {len(entries)}"

auth_req, patch_req = entries
assert auth_req["method"] == "POST", auth_req
assert auth_req["path"] == "/v2/auth/token", auth_req
assert json.loads(auth_req["body"]) == {
    "identifier": "logbrew",
    "secret": secret_token,
}

assert patch_req["method"] == "PATCH", patch_req
assert patch_req["path"] == "/v2/repositories/logbrew/cli/", patch_req
assert patch_req["authorization"] == f"Bearer {jwt_token}", patch_req
with open(readme_path, "r", encoding="utf-8") as fh:
    expected_readme = fh.read()
assert json.loads(patch_req["body"]) == {
    "description": desc,
    "full_description": expected_readme,
}
PY

printf 'test-sync-docker-hub-metadata: ok\n'
