#!/usr/bin/env bash
set -euo pipefail

fail() {
  printf 'sync-docker-hub-metadata: %s\n' "$1" >&2
  exit 1
}

if [[ $# -ne 3 ]]; then
  fail "usage: scripts/sync-docker-hub-metadata.sh <namespace/repository> <short-description> <readme-path>"
fi

repository="$1"
description="$2"
readme_path="$3"
api_url="${DOCKERHUB_API_URL:-https://hub.docker.com}"
api_url="${api_url%/}"

if [[ -z "${DOCKERHUB_USERNAME:-}" || -z "${DOCKERHUB_TOKEN:-}" ]]; then
  fail "DOCKERHUB_USERNAME and DOCKERHUB_TOKEN must be set"
fi

if [[ ! "$repository" =~ ^[a-z0-9]+([._-][a-z0-9]+)*/[a-z0-9]+([._-][a-z0-9]+)*$ ]]; then
  fail "invalid Docker Hub repository: $repository"
fi

if [[ ! "$api_url" =~ ^https:// && ! "$api_url" =~ ^http://127\.0\.0\.1(:[0-9]+)?$ ]]; then
  fail "DOCKERHUB_API_URL must use https://"
fi

desc_bytes="$(LC_ALL=C printf '%s' "$description" | wc -c | tr -d ' ')"
if (( desc_bytes == 0 )); then
  fail "short description must not be empty"
fi
if (( desc_bytes > 100 )); then
  fail "short description exceeds 100 bytes ($desc_bytes)"
fi

if [[ ! -f "$readme_path" || -L "$readme_path" ]]; then
  fail "README path must be a regular non-symlink file: $readme_path"
fi

readme_bytes="$(wc -c <"$readme_path" | tr -d ' ')"
if (( readme_bytes == 0 )); then
  fail "README file must not be empty: $readme_path"
fi
if (( readme_bytes > 25000 )); then
  fail "README exceeds 25000 bytes ($readme_bytes)"
fi

umask 077
work="$(mktemp -d)"
chmod 700 "$work"
trap 'rm -rf "$work"' EXIT

jq -n '{identifier: env.DOCKERHUB_USERNAME, secret: env.DOCKERHUB_TOKEN}' >"${work}/auth-request.json"

auth_status="$(
  curl --silent --show-error --max-redirs 0 \
    --connect-timeout 15 --max-time 60 \
    --request POST \
    --header 'Content-Type: application/json' \
    --data-binary "@${work}/auth-request.json" \
    --output "${work}/auth-response.json" \
    --write-out '%{http_code}' \
    "${api_url}/v2/auth/token"
)" || fail "Docker Hub auth request failed"

if [[ "$auth_status" != "200" ]]; then
  fail "Docker Hub auth failed with HTTP ${auth_status}"
fi

access_token="$(
  jq -er '.access_token | select(type == "string" and length > 0)' "${work}/auth-response.json" 2>/dev/null
)" || fail "Docker Hub auth response missing access_token"

if [[ ! "$access_token" =~ ^[A-Za-z0-9._~+/-]+=*$ ]]; then
  unset access_token
  fail "Docker Hub auth response returned invalid access_token"
fi

printf 'header = "Authorization: Bearer %s"\n' "$access_token" >"${work}/patch.curl"
unset access_token
rm -f "${work}/auth-request.json" "${work}/auth-response.json"

jq -n \
  --arg description "$description" \
  --rawfile full_description "$readme_path" \
  '{description: $description, full_description: $full_description}' \
  >"${work}/patch-request.json"

patch_status="$(
  curl --silent --show-error --max-redirs 0 \
    --connect-timeout 15 --max-time 60 \
    --config "${work}/patch.curl" \
    --request PATCH \
    --header 'Content-Type: application/json' \
    --data-binary "@${work}/patch-request.json" \
    --output "${work}/patch-response.json" \
    --write-out '%{http_code}' \
    "${api_url}/v2/repositories/${repository}/"
)" || fail "Docker Hub metadata update request failed"

if [[ "$patch_status" != "200" ]]; then
  fail "Docker Hub metadata update failed with HTTP ${patch_status}"
fi

if ! jq -e --arg description "$description" \
  '.description == $description and (.full_description | type == "string" and length > 0)' \
  "${work}/patch-response.json" >/dev/null 2>&1; then
  fail "Docker Hub response did not confirm updated description and README"
fi

printf 'Updated Docker Hub metadata for %s\n' "$repository"
