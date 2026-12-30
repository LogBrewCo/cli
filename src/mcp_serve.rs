//! Local stdio MCP server reusing stored `logbrew` CLI credentials.

mod catalog;
mod prompts;

use crate::auth::{
    AuthCredential, parse_read_key_scope, send_authenticated_with_refresh,
    token_is_project_ingest_key, token_is_project_read_key, verify_mcp_serve_credential,
};
use crate::{CliEnvironment, McpServeOptions, RuntimeError};
use catalog::{HttpVerb, OpMeta, PrepareError, PreparedRequest};
use serde_json::{Map, Value, json};
use sha2::Digest as _;
use std::collections::BTreeMap;
use std::time::{Duration, Instant};

/// Maximum JSON-RPC request frame accepted on stdin (1 MiB).
const MAX_FRAME_BYTES: usize = 1024 * 1024;
/// Maximum API response body accepted from `LogBrew` (2 MiB).
const MAX_RESPONSE_BYTES: usize = 2 * 1024 * 1024;
/// Confirmation token lifetime for destructive write operations.
const CONFIRMATION_TTL: Duration = Duration::from_secs(300);
/// Maximum pending destructive-write confirmations retained in memory.
const MAX_CONFIRMATIONS: usize = 64;
/// Maximum retry delay surfaced to callers (1 hour in milliseconds).
const MAX_RETRY_AFTER_MS: u64 = 3_600_000;
/// Supported MCP protocol versions, newest first.
const SUPPORTED_VERSIONS: &[&str] = &[
    "2026-07-28",
    "2025-11-25",
    "2025-06-18",
    "2025-03-26",
    "2024-11-05",
];
/// Latest supported MCP protocol version.
const LATEST_VERSION: &str = "2026-07-28";
/// JSON-RPC 2.0 parse error code.
const ERR_PARSE: i32 = -32_700;
/// JSON-RPC 2.0 invalid request error code.
const ERR_INVALID_REQUEST: i32 = -32_600;
/// JSON-RPC 2.0 method not found error code.
const ERR_METHOD_NOT_FOUND: i32 = -32_601;
/// JSON-RPC 2.0 invalid params error code.
const ERR_INVALID_PARAMS: i32 = -32_602;
/// JSON-RPC 2.0 internal error code.
const ERR_INTERNAL: i32 = -32_603;
/// Server instructions returned by `initialize`.
const SERVER_INSTRUCTIONS: &str = "Local LogBrew MCP server using your stored CLI sign-in. \
Call projects_list first to find project_id values, or use search and execute.";

/// One line read from the stdio JSON-RPC stream.
enum Frame {
    /// Clean end of stream.
    Eof,
    /// Complete line bytes without trailing newline.
    Line(Vec<u8>),
    /// Line exceeded [`MAX_FRAME_BYTES`] and was drained without buffering.
    Oversized,
}

/// Bounded per-process store of single-use destructive-write confirmation tokens.
struct ConfirmationStore {
    /// Per-process secret used to derive opaque confirmation tokens.
    key: [u8; 32],
    /// Token -> `(request_digest, expiry)`.
    entries: BTreeMap<String, ([u8; 32], Instant)>,
}

impl ConfirmationStore {
    /// Initializes the store with random key material.
    fn new() -> Result<Self, RuntimeError> {
        let mut key = [0_u8; 32];
        getrandom::fill(&mut key).map_err(|_| RuntimeError::Unavailable {
            message: "random number generator was unavailable",
            next: "retry logbrew mcp serve",
        })?;
        Ok(Self {
            key,
            entries: BTreeMap::new(),
        })
    }

    /// Mints one single-use confirmation token bound to `digest` and returns `(token, expires_at)`.
    fn issue(&mut self, digest: [u8; 32]) -> Result<(String, String), &'static str> {
        let now = Instant::now();
        self.entries.retain(|_, (_, exp)| *exp > now);
        if self.entries.len() >= MAX_CONFIRMATIONS {
            return Err("too many pending confirmations; retry after confirming or waiting");
        }
        let mut nonce = [0_u8; 16];
        getrandom::fill(&mut nonce).map_err(|_| "random number generator was unavailable")?;
        let tag = sha2::Sha256::new()
            .chain_update(self.key)
            .chain_update(nonce)
            .chain_update(digest)
            .finalize();
        let token = hex_encode(tag.as_slice());
        let expires = now
            .checked_add(CONFIRMATION_TTL)
            .ok_or("confirmation timer overflowed")?;
        let expires_at = std::time::SystemTime::now()
            .checked_add(CONFIRMATION_TTL)
            .and_then(|instant| instant.duration_since(std::time::UNIX_EPOCH).ok())
            .and_then(|elapsed| i64::try_from(elapsed.as_millis()).ok())
            .and_then(crate::time::format_utc_millis)
            .ok_or("system clock was unavailable")?;
        let _previous = self.entries.insert(token.clone(), (digest, expires));
        Ok((token, expires_at))
    }

    /// Consumes a valid, unexpired confirmation token matching `digest`.
    fn consume(&mut self, token: &str, digest: [u8; 32]) -> bool {
        let now = Instant::now();
        self.entries.retain(|_, (_, exp)| *exp > now);
        self.entries
            .remove(token)
            .is_some_and(|(expected, exp)| exp > now && constant_time_eq(&expected, &digest))
    }
}

/// Stable error descriptor inside a tool call result envelope.
#[derive(Clone, Copy)]
struct ToolError {
    /// Machine-readable error category matching the `LogBrew` MCP schema.
    code: &'static str,
    /// Actionable recovery code.
    next_action: &'static str,
    /// Plain-language message without leaked secrets or upstream prose.
    message: &'static str,
    /// Optional retry delay in milliseconds for rate-limited calls.
    retry_after_ms: Option<u64>,
}

/// Builds a non-throttled [`ToolError`].
const fn tool_err(
    code: &'static str,
    next_action: &'static str,
    message: &'static str,
) -> ToolError {
    ToolError {
        code,
        next_action,
        message,
        retry_after_ms: None,
    }
}

/// Runtime state for one `logbrew mcp serve` process.
struct Server {
    /// Effective CLI environment (with optional `--url` override applied).
    env: CliEnvironment,
    /// Validated HTTP(S) API origin without trailing slash.
    origin: String,
    /// Redirect-refusing HTTP client for `LogBrew` API calls.
    client: reqwest::Client,
    /// Project allowlist and write permission options.
    options: McpServeOptions,
    /// Pending destructive-write confirmations.
    confirmations: ConfirmationStore,
    /// Stable catalog provenance included in every tool result envelope.
    provenance: Value,
}

/// Runs `logbrew mcp serve` over process stdin and stdout.
pub(crate) async fn execute<W: std::io::Write>(
    env: &CliEnvironment,
    options: &McpServeOptions,
    output: &mut W,
) -> Result<(), RuntimeError> {
    let mut input = std::io::BufReader::new(std::io::stdin());
    serve_io(env, options, &mut input, output).await
}

/// Runs the stdio MCP loop over arbitrary reader and writer streams.
pub(crate) async fn serve_io<R: std::io::BufRead, W: std::io::Write>(
    env: &CliEnvironment,
    options: &McpServeOptions,
    input: &mut R,
    output: &mut W,
) -> Result<(), RuntimeError> {
    let mut effective_env = env.clone();
    if let Some(url) = &options.api_url {
        effective_env.base_url.clone_from(url);
    }
    let origin = crate::http::normalized_origin(effective_env.base_url.as_str()).ok_or(
        RuntimeError::Unavailable {
            message: "the configured API URL is invalid",
            next: "set LOGBREW_API_URL or --url to an http or https origin and retry",
        },
    )?;
    verify_mcp_serve_credential(&effective_env, options.allow_write)?;
    let mut server = Server {
        env: effective_env,
        origin,
        client: crate::http::api_client()?,
        options: options.clone(),
        confirmations: ConfirmationStore::new()?,
        provenance: catalog::provenance(),
    };
    loop {
        let response = match read_bounded_line(input)? {
            Frame::Eof => return Ok(()),
            Frame::Oversized => Some(rpc_err(
                &Value::Null,
                ERR_INVALID_REQUEST,
                "request exceeds maximum frame size",
            )),
            Frame::Line(bytes) => {
                let trimmed = bytes.trim_ascii();
                if trimmed.is_empty() {
                    continue;
                }
                match std::str::from_utf8(trimmed) {
                    Ok(text) => server.handle_line(text).await,
                    Err(_) => Some(rpc_err(
                        &Value::Null,
                        ERR_PARSE,
                        "invalid UTF-8 in JSON request",
                    )),
                }
            }
        };
        if let Some(value) = response
            && !write_json_line(output, &value)?
        {
            return Ok(());
        }
    }
}

/// Reads one newline-delimited frame bounded to [`MAX_FRAME_BYTES`].
fn read_bounded_line<R: std::io::BufRead>(reader: &mut R) -> Result<Frame, RuntimeError> {
    let (mut buffer, mut oversized) = (Vec::new(), false);
    loop {
        let chunk = match reader.fill_buf() {
            Ok(chunk) => chunk,
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(RuntimeError::Io(error)),
        };
        if chunk.is_empty() {
            return Ok(if oversized {
                Frame::Oversized
            } else if buffer.is_empty() {
                Frame::Eof
            } else {
                Frame::Line(buffer)
            });
        }
        if let Some(pos) = chunk.iter().position(|b| *b == b'\n') {
            if !oversized && buffer.len().saturating_add(pos) <= MAX_FRAME_BYTES {
                buffer.extend_from_slice(&chunk[..pos]);
            } else {
                oversized = true;
            }
            reader.consume(pos + 1);
            return Ok(if oversized {
                Frame::Oversized
            } else {
                Frame::Line(buffer)
            });
        }
        let len = chunk.len();
        if !oversized {
            if buffer.len().saturating_add(len) <= MAX_FRAME_BYTES {
                buffer.extend_from_slice(chunk);
            } else {
                buffer.clear();
                oversized = true;
            }
        }
        reader.consume(len);
    }
}

/// Writes one compact JSON-RPC message line and flushes stdout. Returns `false` on broken pipe.
fn write_json_line<W: std::io::Write>(output: &mut W, value: &Value) -> Result<bool, RuntimeError> {
    let encoded = serde_json::to_string(value).unwrap_or_else(|_| {
        rpc_err(&Value::Null, ERR_INTERNAL, "internal server error").to_string()
    });
    match output
        .write_all(encoded.as_bytes())
        .and_then(|()| output.write_all(b"\n"))
        .and_then(|()| output.flush())
    {
        Ok(()) => Ok(true),
        Err(error) if error.kind() == std::io::ErrorKind::BrokenPipe => Ok(false),
        Err(error) => Err(RuntimeError::Io(error)),
    }
}

impl Server {
    /// Handles one UTF-8 JSON-RPC line and returns an optional JSON-RPC response.
    async fn handle_line(&mut self, line: &str) -> Option<Value> {
        let Ok(value) = serde_json::from_str::<Value>(line) else {
            return Some(rpc_err(&Value::Null, ERR_PARSE, "invalid JSON request"));
        };
        let Some(obj) = value.as_object() else {
            return Some(rpc_err(
                &Value::Null,
                ERR_INVALID_REQUEST,
                "invalid client request",
            ));
        };
        let valid_id = match obj.get("id") {
            None => None,
            Some(id) if is_valid_id(id) => Some(id),
            Some(_) => {
                return Some(rpc_err(
                    &Value::Null,
                    ERR_INVALID_REQUEST,
                    "invalid client request",
                ));
            }
        };
        let method = obj
            .get("method")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty());
        let ok = obj.get("jsonrpc").and_then(Value::as_str) == Some("2.0")
            && !obj.contains_key("result")
            && !obj.contains_key("error");
        let (true, Some(method)) = (ok, method) else {
            return Some(rpc_err(
                valid_id.unwrap_or(&Value::Null),
                ERR_INVALID_REQUEST,
                "invalid client request",
            ));
        };
        // JSON-RPC 2.0 notifications carry no `id` and never receive a reply.
        let id = valid_id?;
        let params = obj.get("params");
        Some(match method {
            "initialize" => handle_initialize(id, params),
            "ping" => handle_ping(id, params),
            "prompts/list" => handle_prompts_list(id, params),
            "prompts/get" => handle_prompts_get(id, params),
            "tools/list" => self.handle_tools_list(id, params),
            "tools/call" => self.handle_tools_call(id, params).await,
            _ => rpc_err(id, ERR_METHOD_NOT_FOUND, "unknown method"),
        })
    }

    /// Handles `tools/list`, rejecting any unsupported pagination cursor.
    fn handle_tools_list(&self, id: &Value, params: Option<&Value>) -> Value {
        if let Some(params) = params {
            let Some(obj) = params.as_object() else {
                return rpc_err(id, ERR_INVALID_PARAMS, "invalid method parameters");
            };
            if obj.contains_key("cursor") {
                return rpc_err(id, ERR_INVALID_PARAMS, "invalid tool cursor");
            }
        }
        rpc_ok(
            id,
            &json!({ "tools": catalog::listed_tools(self.options.allow_write) }),
        )
    }

    /// Handles `tools/call` for operation tools plus `search` and `execute`.
    async fn handle_tools_call(&mut self, id: &Value, params: Option<&Value>) -> Value {
        let Some(obj) = params.and_then(Value::as_object) else {
            return rpc_err(id, ERR_INVALID_PARAMS, "invalid method parameters");
        };
        let Some(name) = obj.get("name").and_then(Value::as_str) else {
            return rpc_err(id, ERR_INVALID_PARAMS, "invalid method parameters");
        };
        let arguments = match obj.get("arguments") {
            None => Map::new(),
            Some(value) => match value.as_object() {
                Some(map) => map.clone(),
                None => return rpc_err(id, ERR_INVALID_PARAMS, "invalid method parameters"),
            },
        };
        match name {
            "search" => {
                let res = match catalog::search(&arguments) {
                    Ok(data) => call_tool_ok(&data, &self.provenance),
                    Err(msg) => call_tool_error(
                        tool_err("invalid_input", "fix_input", msg),
                        &self.provenance,
                    ),
                };
                rpc_ok(id, &res)
            }
            "execute" => {
                let res = self.handle_execute_tool(arguments).await;
                rpc_ok(id, &res)
            }
            other => match catalog::find_by_tool(other) {
                Some(op) => {
                    let res = self.execute_operation(op, arguments).await;
                    rpc_ok(id, &res)
                }
                None => rpc_err(id, ERR_INVALID_PARAMS, "unknown tool"),
            },
        }
    }

    /// Runs the `execute` compatibility tool (`{operation, input}`).
    async fn handle_execute_tool(&mut self, mut arguments: Map<String, Value>) -> Value {
        let (Some(op_id), Some(Value::Object(input))) = (
            (arguments.len() == 2)
                .then(|| arguments.remove("operation"))
                .flatten()
                .and_then(|v| v.as_str().map(str::to_owned)),
            arguments.remove("input"),
        ) else {
            return call_tool_error(
                tool_err(
                    "invalid_input",
                    "fix_input",
                    "execute requires string operation and object input fields",
                ),
                &self.provenance,
            );
        };
        let Some(op) =
            catalog::find_by_id(op_id.as_str()).or_else(|| catalog::find_by_tool(&op_id))
        else {
            return call_tool_error(
                tool_err(
                    "unknown_operation",
                    "search_operations",
                    "unknown operation; call search to list available operations",
                ),
                &self.provenance,
            );
        };
        self.execute_operation(op, input).await
    }

    /// Enforces write policy, confirmation, project scope, and executes one REST call.
    async fn execute_operation(&mut self, op: OpMeta, mut input: Map<String, Value>) -> Value {
        if op.policy.is_write() && !self.options.allow_write {
            return call_tool_error(
                tool_err(
                    "permission_denied",
                    "enable_write_access",
                    "write operations are disabled; restart logbrew mcp serve with --allow-write",
                ),
                &self.provenance,
            );
        }
        let confirmation = if op.policy.is_destructive() {
            match input.remove("confirmation").filter(|v| !v.is_null()) {
                None => None,
                Some(value) => match value.as_str().filter(|tok| !tok.trim().is_empty()) {
                    Some(tok) => Some(tok.to_owned()),
                    None => {
                        return call_tool_error(
                            tool_err(
                                "invalid_input",
                                "fix_input",
                                "confirmation must be a non-empty string",
                            ),
                            &self.provenance,
                        );
                    }
                },
            }
        } else {
            None
        };
        let prepared =
            match catalog::prepare_request(op, input, self.options.project_ids.as_slice()) {
                Ok(p) => p,
                Err(PrepareError::InvalidInput(m)) => {
                    return call_tool_error(
                        tool_err("invalid_input", "fix_input", m),
                        &self.provenance,
                    );
                }
                Err(PrepareError::PermissionDenied(m)) => {
                    return call_tool_error(
                        tool_err("permission_denied", "check_project_scope", m),
                        &self.provenance,
                    );
                }
            };
        if op.policy.is_destructive() {
            let digest = confirmation_digest(op.id, &prepared);
            match confirmation {
                None => {
                    return match self.confirmations.issue(digest) {
                        Ok((token, expires_at)) => call_tool_ok(
                            &json!({
                                "confirmation_required": true,
                                "confirmation": token,
                                "expires_at": expires_at,
                                "next": format!(
                                    "Nothing changed yet. Call {} again within 5 minutes with the same input and this confirmation.",
                                    catalog::tool_name(op.id)
                                ),
                            }),
                            &self.provenance,
                        ),
                        Err(msg) => call_tool_error(
                            tool_err("unavailable", "retry_later", msg),
                            &self.provenance,
                        ),
                    };
                }
                Some(tok) if !self.confirmations.consume(tok.as_str(), digest) => {
                    return call_tool_error(
                        tool_err(
                            "invalid_input",
                            "request_confirmation",
                            "confirmation is invalid, expired, or does not match this call",
                        ),
                        &self.provenance,
                    );
                }
                Some(_) => {}
            }
        }
        if op.policy.is_write()
            && !self.options.project_ids.is_empty()
            && let Some(issue_id) = prepared.issue_id.as_deref()
            && let Err(error) = self.verify_issue_project_scope(issue_id).await
        {
            return call_tool_error(error, &self.provenance);
        }
        match self.send_operation(op, &prepared).await {
            Ok(data) => call_tool_ok(&data, &self.provenance),
            Err(error) => call_tool_error(error, &self.provenance),
        }
    }

    /// Checks that an issue belongs to one of the configured `--project` IDs before a write.
    async fn verify_issue_project_scope(&self, issue_id: &str) -> Result<(), ToolError> {
        let url = format!(
            "{}/api/telemetry/issues/{issue_id}?response_version=4",
            self.origin
        );
        let (status, body, retry_after_ms, _) = self
            .send_raw(HttpVerb::Get, url.as_str(), None, None, false)
            .await?;
        if status != 200 {
            return Err(map_http_error(status, retry_after_ms));
        }
        let value = serde_json::from_str::<Value>(body.as_str()).map_err(|_| invalid_upstream())?;
        let allowed = value
            .get("project_id")
            .and_then(Value::as_str)
            .is_some_and(|id| {
                self.options
                    .project_ids
                    .iter()
                    .any(|allowed| allowed.eq_ignore_ascii_case(id))
            });
        if allowed {
            Ok(())
        } else {
            Err(tool_err(
                "permission_denied",
                "check_project_scope",
                "issue belongs to a project outside the configured --project scope",
            ))
        }
    }

    /// Sends one prepared operation to the `LogBrew` API using the canonical CLI auth layer.
    async fn send_operation(
        &self,
        op: OpMeta,
        prepared: &PreparedRequest,
    ) -> Result<Value, ToolError> {
        if op.id == "projects.list.v2"
            && self
                .env
                .token
                .as_deref()
                .is_some_and(token_is_project_read_key)
        {
            return self.send_read_key_projects().await;
        }
        let url = format!("{}{}", self.origin, prepared.path_and_query);
        let (status, body, retry_after_ms, cred) = self
            .send_raw(
                prepared.method,
                url.as_str(),
                prepared.body.as_deref(),
                prepared.idempotency_key.as_deref(),
                op.policy.is_write(),
            )
            .await?;
        if status == 204 {
            return Ok(json!({}));
        }
        if !(200..300).contains(&status) {
            return Err(map_http_error(status, retry_after_ms));
        }
        let mut parsed =
            serde_json::from_str::<Value>(cred.redact_response_body(body.as_str()).as_str())
                .map_err(|_| invalid_upstream())?;
        if op.id == "projects.list.v2" {
            filter_projects(&mut parsed, self.options.project_ids.as_slice())?;
        } else if !self.options.project_ids.is_empty()
            && !matches_project_scope(&parsed, self.options.project_ids.as_slice())
        {
            return Err(tool_err(
                "permission_denied",
                "check_project_scope",
                "resource belongs to a project outside the configured --project scope",
            ));
        }
        Ok(parsed)
    }

    /// Resolves the single project for a `lbw_read_` key via `GET /api/auth/read-key`.
    async fn send_read_key_projects(&self) -> Result<Value, ToolError> {
        let url = format!("{}/api/auth/read-key", self.origin);
        let (status, body, retry_after_ms, cred) = self
            .send_raw(HttpVerb::Get, url.as_str(), None, None, false)
            .await?;
        if status != 200 {
            return Err(map_http_error(status, retry_after_ms));
        }
        let scope = parse_read_key_scope(&cred, body.as_str()).ok_or_else(invalid_upstream)?;
        let allowed = self.options.project_ids.is_empty()
            || self
                .options
                .project_ids
                .iter()
                .any(|id| id.eq_ignore_ascii_case(scope.project_id.as_str()));
        let projects = if allowed {
            vec![json!({ "id": scope.project_id, "name": scope.project_name })]
        } else {
            Vec::new()
        };
        Ok(json!({ "projects": projects }))
    }

    /// Executes one authenticated HTTP call with single local 401 refresh.
    async fn send_raw(
        &self,
        method: HttpVerb,
        url: &str,
        body: Option<&str>,
        idempotency_key: Option<&str>,
        require_write: bool,
    ) -> Result<(u16, String, Option<u64>, AuthCredential), ToolError> {
        if verify_mcp_serve_credential(&self.env, require_write).is_err() {
            return Err(if require_write {
                tool_err(
                    "permission_denied",
                    "sign_in",
                    "write operations require account sign-in via logbrew login",
                )
            } else {
                tool_err(
                    "unauthorized",
                    "sign_in",
                    "authentication is missing or invalid; run logbrew login or set LOGBREW_TOKEN",
                )
            });
        }
        let (response, cred) =
            send_authenticated_with_refresh(&self.client, &self.env, |client, cred| {
                let mut builder = match method {
                    HttpVerb::Get => client.get(url),
                    HttpVerb::Post => client.post(url),
                    HttpVerb::Patch => client.patch(url),
                    HttpVerb::Delete => client.delete(url),
                }
                .bearer_auth(cred.token());
                if let Some(payload) = body {
                    builder = builder
                        .header(reqwest::header::CONTENT_TYPE, "application/json")
                        .body(payload.to_owned());
                }
                if let Some(key) = idempotency_key {
                    builder = builder.header("idempotency-key", key);
                }
                builder
            })
            .await
            .map_err(|error| map_runtime_error(&error))?;
        if token_is_project_ingest_key(Some(cred.token()))
            || (require_write && token_is_project_read_key(cred.token()))
        {
            return Err(tool_err(
                "permission_denied",
                "sign_in",
                "current credential cannot perform this operation",
            ));
        }
        let status = response.status().as_u16();
        let retry_after_ms = response
            .headers()
            .get(reqwest::header::RETRY_AFTER)
            .and_then(|v| v.to_str().ok())
            .and_then(|s| s.trim().parse::<u64>().ok())
            .map(|s| s.saturating_mul(1_000).min(MAX_RETRY_AFTER_MS));
        let text = crate::http::bounded_body(response, MAX_RESPONSE_BYTES)
            .await
            .map_err(|e| match e {
                crate::http::BodyError::Invalid => invalid_upstream(),
                crate::http::BodyError::Transport => tool_err(
                    "unavailable",
                    "retry_later",
                    "the LogBrew API connection failed",
                ),
            })?;
        Ok((status, text, retry_after_ms, cred))
    }
}

/// Handles `initialize` and negotiates the MCP protocol version.
fn handle_initialize(id: &Value, params: Option<&Value>) -> Value {
    let requested = match params {
        None => None,
        Some(params) => {
            let Some(obj) = params.as_object() else {
                return rpc_err(id, ERR_INVALID_PARAMS, "invalid method parameters");
            };
            match obj.get("protocolVersion") {
                None => None,
                Some(v) => match v.as_str() {
                    Some(version) => Some(version),
                    None => return rpc_err(id, ERR_INVALID_PARAMS, "invalid method parameters"),
                },
            }
        }
    };
    let negotiated = requested
        .filter(|v| SUPPORTED_VERSIONS.contains(v))
        .unwrap_or(LATEST_VERSION);
    rpc_ok(
        id,
        &json!({
            "protocolVersion": negotiated,
            "capabilities": { "prompts": { "listChanged": false }, "tools": {} },
            "serverInfo": { "name": "logbrew-cli", "title": "LogBrew", "version": env!("CARGO_PKG_VERSION") },
            "instructions": SERVER_INSTRUCTIONS
        }),
    )
}

/// Handles `ping`.
fn handle_ping(id: &Value, params: Option<&Value>) -> Value {
    if let Some(params) = params
        && !params.as_object().is_some_and(Map::is_empty)
    {
        return rpc_err(id, ERR_INVALID_PARAMS, "invalid method parameters");
    }
    rpc_ok(id, &json!({}))
}

/// Handles `prompts/list`, rejecting any unsupported pagination cursor.
fn handle_prompts_list(id: &Value, params: Option<&Value>) -> Value {
    if let Some(params) = params {
        let Some(obj) = params.as_object() else {
            return rpc_err(id, ERR_INVALID_PARAMS, "invalid method parameters");
        };
        if obj.contains_key("cursor") {
            return rpc_err(id, ERR_INVALID_PARAMS, "invalid prompt cursor");
        }
    }
    rpc_ok(id, &json!({ "prompts": prompts::list() }))
}

/// Handles `prompts/get` for the static read-only `LogBrew` prompt set.
fn handle_prompts_get(id: &Value, params: Option<&Value>) -> Value {
    let Some(obj) = params.and_then(Value::as_object) else {
        return rpc_err(id, ERR_INVALID_PARAMS, "invalid method parameters");
    };
    let Some(name) = obj.get("name").and_then(Value::as_str) else {
        return rpc_err(id, ERR_INVALID_PARAMS, "invalid method parameters");
    };
    let arguments = match obj.get("arguments") {
        None | Some(Value::Null) => None,
        Some(Value::Object(map)) => Some(map),
        Some(_) => return rpc_err(id, ERR_INVALID_PARAMS, "invalid method parameters"),
    };
    match prompts::get(name, arguments) {
        Ok(result) => rpc_ok(id, &result),
        Err(msg) => rpc_err(id, ERR_INVALID_PARAMS, msg),
    }
}

/// Returns whether a JSON-RPC `id` is a string or an exact integer.
fn is_valid_id(value: &Value) -> bool {
    match value {
        Value::String(_) => true,
        Value::Number(n) => n.is_i64() || n.is_u64(),
        Value::Null | Value::Bool(_) | Value::Array(_) | Value::Object(_) => false,
    }
}

/// Builds a JSON-RPC 2.0 success response.
fn rpc_ok(id: &Value, result: &Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "result": result })
}

/// Builds a JSON-RPC 2.0 error response without echoing rejected input.
fn rpc_err(id: &Value, code: i32, message: &str) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } })
}

/// Builds a successful MCP `CallToolResult`.
fn call_tool_ok(data: &Value, provenance: &Value) -> Value {
    let envelope = json!({ "data": data, "error": Value::Null, "provenance": provenance });
    json!({ "content": [{ "type": "text", "text": envelope.to_string() }], "structuredContent": envelope, "isError": false })
}

/// Builds a failed MCP `CallToolResult`.
fn call_tool_error(error: ToolError, provenance: &Value) -> Value {
    let envelope = json!({
        "data": Value::Null,
        "error": {
            "code": error.code,
            "next_action": error.next_action,
            "message": error.message,
            "retry_after_ms": error.retry_after_ms,
        },
        "provenance": provenance,
    });
    json!({ "content": [{ "type": "text", "text": envelope.to_string() }], "structuredContent": envelope, "isError": true })
}

/// Filters `projects_list` output to the `--project` allowlist when configured.
fn filter_projects(parsed: &mut Value, allowed: &[String]) -> Result<(), ToolError> {
    if allowed.is_empty() {
        return Ok(());
    }
    let projects = parsed
        .get_mut("projects")
        .and_then(Value::as_array_mut)
        .ok_or_else(invalid_upstream)?;
    projects.retain(|entry| {
        entry
            .get("id")
            .and_then(Value::as_str)
            .is_some_and(|id| allowed.iter().any(|a| a.eq_ignore_ascii_case(id)))
    });
    Ok(())
}

/// Verifies that a single-resource response with a top-level `project_id` stays in scope.
fn matches_project_scope(value: &Value, allowed: &[String]) -> bool {
    value
        .get("project_id")
        .and_then(Value::as_str)
        .is_none_or(|id| allowed.iter().any(|a| a.eq_ignore_ascii_case(id)))
}

/// Maps a non-2xx HTTP status into a stable MCP tool error without echoing server text.
const fn map_http_error(status: u16, retry_after_ms: Option<u64>) -> ToolError {
    match status {
        401 => tool_err(
            "unauthorized",
            "sign_in",
            "authentication was rejected; run logbrew login or check LOGBREW_TOKEN",
        ),
        403 => tool_err(
            "permission_denied",
            "check_permissions",
            "the signed-in account cannot access this resource or operation",
        ),
        404 => tool_err(
            "not_found",
            "check_resource",
            "the requested LogBrew resource was not found",
        ),
        400 | 422 => tool_err(
            "invalid_input",
            "fix_input",
            "the LogBrew API rejected the operation input",
        ),
        429 => ToolError {
            code: "throttled",
            next_action: "retry_with_backoff",
            message: "the LogBrew API rate limit was reached; retry after backoff",
            retry_after_ms,
        },
        _ => tool_err(
            "unavailable",
            "retry_later",
            "the LogBrew API request failed",
        ),
    }
}

/// Maps a CLI runtime failure during an HTTP call into a stable MCP tool error.
const fn map_runtime_error(error: &RuntimeError) -> ToolError {
    if matches!(error, RuntimeError::MissingToken) {
        tool_err(
            "unauthorized",
            "sign_in",
            "missing authentication token; run logbrew login or set LOGBREW_TOKEN",
        )
    } else {
        tool_err(
            "unavailable",
            "retry_later",
            "the LogBrew API request could not be completed",
        )
    }
}

/// Stable error for malformed or oversized upstream API payloads.
const fn invalid_upstream() -> ToolError {
    tool_err(
        "invalid_output",
        "retry_later",
        "the LogBrew API returned an invalid response",
    )
}

/// Computes a canonical digest binding a destructive confirmation to one exact call.
fn confirmation_digest(operation_id: &str, prepared: &PreparedRequest) -> [u8; 32] {
    let mut hasher = sha2::Sha256::new();
    hasher.update(b"logbrew.mcp-serve.confirm.v1\0");
    hasher.update(operation_id.as_bytes());
    hasher.update([0]);
    hasher.update(prepared.path_and_query.as_bytes());
    hasher.update([0]);
    if let Some(body) = &prepared.body {
        hasher.update(body.as_bytes());
    }
    hasher.finalize().into()
}

/// Constant-time comparison of two 32-byte digests.
fn constant_time_eq(left: &[u8; 32], right: &[u8; 32]) -> bool {
    left.iter()
        .zip(right.iter())
        .fold(0_u8, |acc, (a, b)| acc | (a ^ b))
        == 0
}

/// Encodes bytes as lowercase hexadecimal.
fn hex_encode(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &byte in bytes {
        out.push(char::from(HEX[usize::from(byte >> 4)]));
        out.push(char::from(HEX[usize::from(byte & 0x0f)]));
    }
    out
}
