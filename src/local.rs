//! Local no-account development observability collector (`logbrew local`).

use flate2::read::GzDecoder;
use serde_json::{Map, Value, json};
use std::fmt::Write as _;
use std::io::Read as _;
use std::net::Ipv4Addr;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::{TcpListener, TcpStream};

use crate::{LocalOptions, RuntimeError};

/// Maximum HTTP request header block size (16 KiB).
const MAX_HEADER_BYTES: usize = 16 * 1024;
/// Maximum HTTP request body size, raw or decompressed (1 MiB).
const MAX_BODY_BYTES: usize = 1024 * 1024;
/// Maximum signals emitted from one HTTP request.
const MAX_SIGNALS_PER_REQUEST: usize = 2_000;
/// Maximum time allowed to read one HTTP request.
const READ_TIMEOUT: Duration = Duration::from_secs(5);
/// Placeholder ingest key shown in startup instructions.
const LOCAL_DEV_KEY: &str = "local-dev";

/// Supported local collector HTTP routes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Route {
    /// `POST /v1/events` (`LogBrew` SDK batches).
    Events,
    /// `POST /v1/errors` (error and issue payloads).
    Errors,
    /// `POST /v1/logs` (`LogBrew` or OTLP/HTTP JSON logs).
    Logs,
    /// `POST /v1/traces` (`LogBrew` or OTLP/HTTP JSON spans).
    Traces,
    /// `POST /v1/metrics` (`LogBrew` or OTLP/HTTP JSON metrics).
    Metrics,
    /// `POST /v1/telemetry` (native `LogBrew` envelopes).
    Telemetry,
}

impl Route {
    /// Matches a normalized URL path to a supported ingest route.
    fn from_path(path: &str) -> Option<Self> {
        match path {
            "/v1/events" => Some(Self::Events),
            "/v1/errors" => Some(Self::Errors),
            "/v1/logs" => Some(Self::Logs),
            "/v1/traces" => Some(Self::Traces),
            "/v1/metrics" => Some(Self::Metrics),
            "/v1/telemetry" => Some(Self::Telemetry),
            _ => None,
        }
    }

    /// Returns `(canonical_path, default_signal_kind)`.
    const fn info(self) -> (&'static str, Kind) {
        match self {
            Self::Events => ("/v1/events", Kind::Event),
            Self::Errors => ("/v1/errors", Kind::Error),
            Self::Logs => ("/v1/logs", Kind::Log),
            Self::Traces => ("/v1/traces", Kind::Trace),
            Self::Metrics => ("/v1/metrics", Kind::Metric),
            Self::Telemetry => ("/v1/telemetry", Kind::Event),
        }
    }
}

/// Normalized signal category rendered by `logbrew local`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// Error, exception, or grouped issue.
    Error,
    /// Structured log record.
    Log,
    /// Distributed trace span.
    Trace,
    /// Product action, release marker, or generic event.
    Event,
    /// Numeric metric sample.
    Metric,
}

impl Kind {
    /// Returns `(json_label, human_tag, count_slot)`.
    const fn meta(self) -> (&'static str, &'static str, usize) {
        match self {
            Self::Error => ("error", "ERROR ", 0),
            Self::Log => ("log", "LOG   ", 1),
            Self::Trace => ("trace", "TRACE ", 2),
            Self::Event => ("event", "EVENT ", 3),
            Self::Metric => ("metric", "METRIC", 4),
        }
    }
}

/// One normalized, bounded, terminal-safe signal emitted by the collector.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
struct LocalSignal {
    /// Event discriminator for NDJSON streams.
    #[serde(rename = "type")]
    event_type: &'static str,
    /// UTC RFC 3339 timestamp.
    timestamp: String,
    /// Normalized signal category.
    signal: &'static str,
    /// Optional severity or span status.
    #[serde(skip_serializing_if = "Option::is_none")]
    level: Option<String>,
    /// Optional logical service name.
    #[serde(skip_serializing_if = "Option::is_none")]
    service: Option<String>,
    /// Bounded, secret-redacted display message or title.
    message: String,
    /// Optional trace identifier.
    #[serde(skip_serializing_if = "Option::is_none")]
    trace_id: Option<String>,
    /// Ingest route that accepted this signal.
    route: &'static str,
    /// Human tag kept off the JSON wire format.
    #[serde(skip)]
    tag: &'static str,
}

/// Collects signals and `[issues, logs, spans, actions, metrics]` counts for one request.
#[derive(Debug)]
struct Batch<'a> {
    /// Target ingest route.
    route: Route,
    /// Fallback UTC RFC 3339 timestamp.
    now: &'a str,
    /// Emitted signals capped at [`MAX_SIGNALS_PER_REQUEST`].
    signals: Vec<LocalSignal>,
    /// Accepted counts in `[issues, logs, trace_spans, actions, metrics]` order.
    counts: [usize; 5],
}

impl Batch<'_> {
    /// Appends one sanitized, bounded signal if under [`MAX_SIGNALS_PER_REQUEST`].
    fn push(
        &mut self,
        kind: Kind,
        ts: &str,
        level: Option<&str>,
        service: Option<&str>,
        msg: &str,
        trace_id: Option<&str>,
    ) {
        if self.signals.len() >= MAX_SIGNALS_PER_REQUEST {
            return;
        }
        let (label, tag, slot) = kind.meta();
        self.counts[slot] += 1;
        let opt = |v: Option<&str>| v.map(|s| sanitize(s, 64)).filter(|s| !s.is_empty());
        self.signals.push(LocalSignal {
            event_type: "signal",
            timestamp: sanitize(ts, 64),
            signal: label,
            level: opt(level),
            service: opt(service),
            message: sanitize(msg, 240),
            trace_id: opt(trace_id),
            route: self.route.info().0,
            tag,
        });
    }
}

/// Completed HTTP response to write back to the local client.
#[derive(Debug)]
struct HttpResponse {
    /// HTTP status code.
    status: u16,
    /// Standard HTTP reason phrase.
    reason: &'static str,
    /// Optional `Allow` header value (for `405`).
    allow: Option<&'static str>,
    /// JSON response body.
    body: String,
}

/// Builds a clean JSON HTTP error response.
fn err_resp(
    status: u16,
    reason: &'static str,
    code: &'static str,
    message: &'static str,
) -> HttpResponse {
    HttpResponse {
        status,
        reason,
        allow: (status == 405).then_some("POST"),
        body: json!({"ok": false, "error": code, "message": message}).to_string(),
    }
}

/// Runs `logbrew local` on loopback `127.0.0.1` until Ctrl-C or `SIGTERM`.
pub(crate) async fn execute<W: std::io::Write>(
    options: LocalOptions,
    json_mode: bool,
    output: &mut W,
) -> Result<(), RuntimeError> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, options.port)).await?;
    let port = listener.local_addr()?.port();
    if !options.quiet {
        write_banner(port, json_mode, output)?;
    }
    let mut shutdown = std::pin::pin!(shutdown_signal());
    loop {
        let accept = std::pin::pin!(listener.accept());
        match futures_util::future::select(accept, shutdown.as_mut()).await {
            futures_util::future::Either::Left((accepted, _)) => {
                let (mut stream, _) = accepted?;
                handle_connection(&mut stream, json_mode, output).await?;
            }
            futures_util::future::Either::Right(((), _)) => break,
        }
    }
    output.flush()?;
    Ok(())
}

/// Waits for Ctrl-C on all platforms or `SIGTERM` on Unix.
async fn shutdown_signal() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};
        let ctrl_c = std::pin::pin!(tokio::signal::ctrl_c());
        if let Ok(mut terminate) = signal(SignalKind::terminate()) {
            let _done =
                futures_util::future::select(ctrl_c, std::pin::pin!(terminate.recv())).await;
        } else {
            let _done = ctrl_c.await;
        }
    }
    #[cfg(not(unix))]
    {
        let _done = tokio::signal::ctrl_c().await;
    }
}

/// Emits the startup instructions or NDJSON ready record and flushes immediately.
fn write_banner<W: std::io::Write>(
    port: u16,
    json_mode: bool,
    out: &mut W,
) -> Result<(), RuntimeError> {
    let endpoint = format!("http://127.0.0.1:{port}");
    let events = format!("{endpoint}/v1/events");
    if json_mode {
        writeln!(
            out,
            "{}",
            json!({
                "type": "ready", "address": format!("127.0.0.1:{port}"), "endpoint": endpoint,
                "events_endpoint": events, "env": {
                    "LOGBREW_SERVER_API_KEY": LOCAL_DEV_KEY,
                    "OTEL_EXPORTER_OTLP_ENDPOINT": endpoint,
                    "OTEL_EXPORTER_OTLP_PROTOCOL": "http/json",
                },
            })
        )?;
    } else {
        writeln!(
            out,
            "LogBrew local collector listening on {endpoint}\n\
             No account or login required. Loopback only (127.0.0.1).\n\
             LogBrew server SDKs (set the SDK endpoint option to {events}):\n\
             \x20 export LOGBREW_SERVER_API_KEY={LOCAL_DEV_KEY}\n\
             OpenTelemetry OTLP/HTTP JSON exporters:\n\
             \x20 export OTEL_EXPORTER_OTLP_ENDPOINT={endpoint}\n\
             \x20 export OTEL_EXPORTER_OTLP_PROTOCOL=http/json\n\
             Routes: POST /v1/events, /v1/errors, /v1/logs, /v1/traces, /v1/metrics, /v1/telemetry\n\
             Waiting for signals (press Ctrl-C to stop)..."
        )?;
    }
    out.flush()?;
    Ok(())
}

/// Handles one bounded HTTP/1.1 request on a loopback connection.
async fn handle_connection<W: std::io::Write>(
    stream: &mut TcpStream,
    json_mode: bool,
    output: &mut W,
) -> Result<(), RuntimeError> {
    let response = match tokio::time::timeout(READ_TIMEOUT, read_and_dispatch(stream)).await {
        Ok(Ok((response, signals))) => {
            for signal in &signals {
                write_signal(signal, json_mode, output)?;
            }
            if !signals.is_empty() {
                output.flush()?;
            }
            response
        }
        Ok(Err(None)) => return Ok(()),
        Ok(Err(Some(response))) => response,
        Err(_) => err_resp(
            408,
            "Request Timeout",
            "request_timeout",
            "request timed out",
        ),
    };
    let _write = write_response(stream, &response).await;
    Ok(())
}

/// Reads one HTTP request, validates route/method/size, and decodes its signals.
async fn read_and_dispatch(
    stream: &mut TcpStream,
) -> Result<(HttpResponse, Vec<LocalSignal>), Option<HttpResponse>> {
    let (method, path, content_length, chunked, gzip, buffered) = read_head(stream).await?;
    let Some(route) = Route::from_path(path.as_str()) else {
        return Err(Some(err_resp(
            404,
            "Not Found",
            "not_found",
            "unknown route",
        )));
    };
    if !method.eq_ignore_ascii_case("POST") {
        return Err(Some(err_resp(
            405,
            "Method Not Allowed",
            "method_not_allowed",
            "only POST requests are accepted",
        )));
    }
    let raw_body = if chunked {
        read_chunked(stream, buffered).await?
    } else {
        read_fixed(stream, content_length.unwrap_or(0), buffered).await?
    };
    let body = if gzip {
        gunzip_bounded(raw_body.as_slice())?
    } else {
        raw_body
    };
    let value = serde_json::from_slice::<Value>(body.as_slice()).map_err(|_| {
        Some(err_resp(
            400,
            "Bad Request",
            "invalid_request",
            "request body must be valid JSON",
        ))
    })?;
    let now = current_utc_rfc3339();
    let mut batch = Batch {
        route,
        now: now.as_str(),
        signals: Vec::new(),
        counts: [0; 5],
    };
    let is_otlp = parse_payload(&mut batch, &value);
    Ok((ack_response(&batch, is_otlp), batch.signals))
}

/// Reads the bounded HTTP header block and extracts non-sensitive framing headers.
async fn read_head(
    stream: &mut TcpStream,
) -> Result<(String, String, Option<usize>, bool, bool, Vec<u8>), Option<HttpResponse>> {
    let mut buf = Vec::with_capacity(1024);
    let header_end = loop {
        if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            if pos > MAX_HEADER_BYTES {
                return Err(Some(err_resp(
                    431,
                    "Request Header Fields Too Large",
                    "headers_too_large",
                    "request headers exceed 16 KiB limit",
                )));
            }
            break pos;
        }
        if buf.len() > MAX_HEADER_BYTES {
            return Err(Some(err_resp(
                431,
                "Request Header Fields Too Large",
                "headers_too_large",
                "request headers exceed 16 KiB limit",
            )));
        }
        if read_chunk(stream, &mut buf).await.map_err(|()| None)? == 0 {
            return Err((!buf.is_empty()).then(|| {
                err_resp(
                    400,
                    "Bad Request",
                    "invalid_request",
                    "incomplete HTTP request",
                )
            }));
        }
    };
    let bad = |msg| Some(err_resp(400, "Bad Request", "invalid_request", msg));
    let head = std::str::from_utf8(&buf[..header_end]).map_err(|_| bad("headers must be UTF-8"))?;
    let mut lines = head.split("\r\n");
    let mut parts = lines
        .next()
        .ok_or_else(|| bad("missing request line"))?
        .split_whitespace();
    let (Some(method), Some(target), Some(ver), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return Err(bad("malformed HTTP request line"));
    };
    if !ver.starts_with("HTTP/1.") {
        return Err(bad("unsupported HTTP version"));
    }
    let raw = target.split(['?', '#']).next().unwrap_or(target);
    let path = if raw.len() > 1 {
        raw.trim_end_matches('/').to_owned()
    } else {
        raw.to_owned()
    };
    let (mut content_length, mut chunked, mut gzip) = (None, false, false);
    for line in lines.filter(|line| !line.is_empty()) {
        let Some((name, val)) = line.split_once(':') else {
            return Err(bad("malformed HTTP header"));
        };
        let (name, val) = (name.trim(), val.trim());
        if name.eq_ignore_ascii_case("content-length") {
            let parsed = val
                .parse::<usize>()
                .map_err(|_| bad("invalid Content-Length"))?;
            if content_length.is_some_and(|prev| prev != parsed) {
                return Err(bad("conflicting Content-Length"));
            }
            content_length = Some(parsed);
        } else if name.eq_ignore_ascii_case("transfer-encoding")
            && val.to_ascii_lowercase().contains("chunked")
        {
            chunked = true;
        } else if name.eq_ignore_ascii_case("content-encoding") && val.eq_ignore_ascii_case("gzip")
        {
            gzip = true;
        }
    }
    Ok((
        method.to_owned(),
        path,
        content_length,
        chunked,
        gzip,
        buf[header_end + 4..].to_vec(),
    ))
}

/// Reads a bounded fixed-length HTTP body.
async fn read_fixed(
    stream: &mut TcpStream,
    expected: usize,
    buffered: Vec<u8>,
) -> Result<Vec<u8>, Option<HttpResponse>> {
    if expected > MAX_BODY_BYTES || buffered.len() > MAX_BODY_BYTES {
        return Err(Some(err_resp(
            413,
            "Payload Too Large",
            "payload_too_large",
            "request body exceeds 1 MiB limit",
        )));
    }
    let mut body = Vec::with_capacity(expected);
    body.extend_from_slice(&buffered[..buffered.len().min(expected)]);
    let mut chunk = [0_u8; 8192];
    while body.len() < expected {
        let to_read = (expected - body.len()).min(chunk.len());
        let read = stream.read(&mut chunk[..to_read]).await.unwrap_or(0);
        if read == 0 {
            return Err(Some(err_resp(
                400,
                "Bad Request",
                "invalid_request",
                "truncated request body",
            )));
        }
        body.extend_from_slice(&chunk[..read]);
    }
    Ok(body)
}

/// Reads a bounded `Transfer-Encoding: chunked` body.
async fn read_chunked(
    stream: &mut TcpStream,
    mut raw: Vec<u8>,
) -> Result<Vec<u8>, Option<HttpResponse>> {
    let (mut cursor, mut decoded) = (0_usize, Vec::new());
    let bad = |msg| Some(err_resp(400, "Bad Request", "invalid_request", msg));
    loop {
        let line_end = loop {
            if let Some(rel) = raw[cursor..].windows(2).position(|w| w == b"\r\n") {
                break cursor + rel;
            }
            if raw.len().saturating_sub(cursor) > 128 {
                return Err(bad("invalid chunk header"));
            }
            if read_chunk(stream, &mut raw)
                .await
                .map_err(|()| bad("truncated chunked body"))?
                == 0
            {
                return Err(bad("truncated chunked body"));
            }
        };
        let size_str =
            std::str::from_utf8(&raw[cursor..line_end]).map_err(|_| bad("invalid chunk size"))?;
        let len = usize::from_str_radix(size_str.split(';').next().unwrap_or_default().trim(), 16)
            .map_err(|_| bad("invalid chunk size"))?;
        cursor = line_end + 2;
        if len == 0 {
            return Ok(decoded);
        }
        if decoded.len().saturating_add(len) > MAX_BODY_BYTES {
            return Err(Some(err_resp(
                413,
                "Payload Too Large",
                "payload_too_large",
                "request body exceeds 1 MiB limit",
            )));
        }
        let needed = cursor.saturating_add(len).saturating_add(2);
        while raw.len() < needed {
            if read_chunk(stream, &mut raw)
                .await
                .map_err(|()| bad("truncated chunk payload"))?
                == 0
            {
                return Err(bad("truncated chunk payload"));
            }
        }
        if &raw[cursor + len..cursor + len + 2] != b"\r\n" {
            return Err(bad("missing chunk terminator"));
        }
        decoded.extend_from_slice(&raw[cursor..cursor + len]);
        cursor += len + 2;
    }
}

/// Appends one TCP read into `dst`.
async fn read_chunk(stream: &mut TcpStream, dst: &mut Vec<u8>) -> Result<usize, ()> {
    let mut chunk = [0_u8; 4096];
    let read = stream.read(&mut chunk).await.map_err(|_| ())?;
    dst.extend_from_slice(&chunk[..read]);
    Ok(read)
}

/// Decompresses a gzip body while enforcing [`MAX_BODY_BYTES`] on the expanded bytes.
fn gunzip_bounded(input: &[u8]) -> Result<Vec<u8>, Option<HttpResponse>> {
    let mut expanded = Vec::new();
    let limit = u64::try_from(MAX_BODY_BYTES + 1).unwrap_or(u64::MAX);
    let _read = GzDecoder::new(input)
        .take(limit)
        .read_to_end(&mut expanded)
        .map_err(|_| {
            Some(err_resp(
                400,
                "Bad Request",
                "invalid_request",
                "invalid gzip request body",
            ))
        })?;
    if expanded.len() > MAX_BODY_BYTES {
        return Err(Some(err_resp(
            413,
            "Payload Too Large",
            "payload_too_large",
            "request body exceeds 1 MiB limit",
        )));
    }
    Ok(expanded)
}

/// Writes an HTTP/1.1 response, half-closes the write side, and briefly drains unread input
/// so oversized `413` rejections do not trigger TCP `RST` before the client reads the reply.
async fn write_response(stream: &mut TcpStream, response: &HttpResponse) -> std::io::Result<()> {
    let mut head = String::with_capacity(160);
    let _write = write!(
        head,
        "HTTP/1.1 {} {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n",
        response.status,
        response.reason,
        response.body.len()
    );
    if let Some(allow) = response.allow {
        let _write = write!(head, "Allow: {allow}\r\n");
    }
    head.push_str("\r\n");
    stream.write_all(head.as_bytes()).await?;
    stream.write_all(response.body.as_bytes()).await?;
    stream.flush().await?;
    let _shutdown = stream.shutdown().await;
    let (mut drain, mut drained) = ([0_u8; 4096], 0_usize);
    while drained < MAX_BODY_BYTES * 2 {
        match tokio::time::timeout(Duration::from_millis(50), stream.read(&mut drain)).await {
            Ok(Ok(0) | Err(_)) | Err(_) => break,
            Ok(Ok(read)) => drained = drained.saturating_add(read),
        }
    }
    Ok(())
}

/// Builds the JSON acknowledgement response for an accepted ingest request.
fn ack_response(batch: &Batch<'_>, is_otlp: bool) -> HttpResponse {
    if is_otlp {
        return HttpResponse {
            status: 200,
            reason: "OK",
            allow: None,
            body: String::from("{}"),
        };
    }
    let [issues, logs, trace_spans, actions, metrics] = batch.counts;
    let accepted = issues + logs + trace_spans + actions + metrics;
    let body = match batch.route {
        Route::Events => json!({
            "ok": true, "accepted": accepted, "issues": issues, "logs": logs, "trace_spans": trace_spans,
            "actions": actions, "metrics": metrics, "already_accepted": 0, "context_updated": false,
            "next": "inspect accepted signals in logbrew local output",
            "next_action": {"code": "review_telemetry", "target": "local"},
        }),
        Route::Telemetry => json!({
            "ok": true, "accepted": accepted, "issues": issues, "logs": logs,
            "trace_spans": trace_spans, "actions": actions, "metrics": metrics,
        }),
        Route::Errors | Route::Logs | Route::Traces | Route::Metrics => {
            json!({"ok": true, "accepted": accepted, "signal": batch.route.info().1.meta().0})
        }
    };
    HttpResponse {
        status: 202,
        reason: "Accepted",
        allow: None,
        body: body.to_string(),
    }
}

/// Parses an incoming JSON payload into `batch`; returns whether it was OTLP/HTTP JSON.
fn parse_payload(batch: &mut Batch<'_>, value: &Value) -> bool {
    let default_kind = batch.route.info().1;
    if let Some(obj) = value.as_object() {
        let otlp = match batch.route {
            Route::Logs => obj
                .get("resourceLogs")
                .and_then(Value::as_array)
                .map(|r| (r, "scopeLogs", "logRecords")),
            Route::Traces => obj
                .get("resourceSpans")
                .and_then(Value::as_array)
                .map(|r| (r, "scopeSpans", "spans")),
            Route::Metrics => obj
                .get("resourceMetrics")
                .and_then(Value::as_array)
                .map(|r| (r, "scopeMetrics", "metrics")),
            Route::Events | Route::Errors | Route::Telemetry => None,
        };
        if let Some((resources, scope_key, item_key)) = otlp {
            parse_otlp(batch, resources, scope_key, item_key);
            return true;
        }
    }
    match value {
        Value::Array(items) => {
            for item in items.iter().take(MAX_SIGNALS_PER_REQUEST) {
                push_item(batch, default_kind, item, None);
            }
        }
        Value::Object(obj) => {
            let service = batch_service(obj);
            let mut matched = false;
            for (key, kind) in [
                ("events", default_kind),
                ("errors", Kind::Error),
                ("issues", Kind::Error),
                ("logs", Kind::Log),
                ("spans", Kind::Trace),
                ("traces", Kind::Trace),
                ("actions", Kind::Event),
                ("metrics", Kind::Metric),
            ] {
                if let Some(items) = obj.get(key).and_then(Value::as_array) {
                    matched = true;
                    for item in items {
                        push_item(batch, kind, item, service.as_deref());
                    }
                }
            }
            if !matched {
                push_item(batch, default_kind, value, service.as_deref());
            }
        }
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => {
            batch.push(
                default_kind,
                batch.now,
                None,
                None,
                value.to_string().as_str(),
                None,
            );
        }
    }
    false
}

/// Derives a fallback service name from a batch envelope.
fn batch_service(obj: &Map<String, Value>) -> Option<String> {
    if let Some(svc) = first_str(obj, &["service", "service_name", "serviceName"]) {
        return Some(svc.to_owned());
    }
    if let Some(events) = obj.get("events").and_then(Value::as_array) {
        for attrs in events
            .iter()
            .filter_map(|e| e.get("attributes").and_then(Value::as_object))
        {
            if let Some(svc) = first_str(attrs, &["service_name", "serviceName", "service"]) {
                return Some(svc.to_owned());
            }
        }
    }
    obj.get("sdk")
        .and_then(Value::as_object)
        .and_then(|s| first_str(s, &["name"]))
        .map(str::to_owned)
}

/// Converts one SDK or generic JSON item into a [`LocalSignal`].
fn push_item(
    batch: &mut Batch<'_>,
    default_kind: Kind,
    item: &Value,
    default_service: Option<&str>,
) {
    let Some(obj) = item.as_object() else {
        batch.push(
            default_kind,
            batch.now,
            None,
            default_service,
            item.to_string().as_str(),
            None,
        );
        return;
    };
    let attrs = obj.get("attributes").and_then(Value::as_object);
    let kind = match first_str(obj, &["type", "signal", "kind"])
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        Some("issue" | "error" | "exception") => Kind::Error,
        Some("log") => Kind::Log,
        Some("span" | "trace") => Kind::Trace,
        Some("metric") => Kind::Metric,
        Some("action" | "event" | "release" | "environment") => Kind::Event,
        _ => default_kind,
    };
    let ts = lookup_str(
        obj,
        attrs,
        &[
            "timestamp",
            "occurred_at",
            "time",
            "created_at",
            "started_at",
            "startedAt",
        ],
    )
    .filter(|ts| crate::time::parse_rfc3339(ts).is_some())
    .unwrap_or(batch.now);
    let service =
        lookup_str(obj, attrs, &["service", "service_name", "serviceName"]).or(default_service);
    let level = lookup_str(obj, attrs, &["level", "severity", "status"])
        .map(str::to_ascii_lowercase)
        .or_else(|| (kind == Kind::Error).then(|| String::from("error")));
    let trace_id = lookup_str(obj, attrs, &["trace_id", "traceId"]);
    let msg = extract_message(obj, attrs, kind);
    batch.push(kind, ts, level.as_deref(), service, msg.as_str(), trace_id);
}

/// Searches `obj`, `attrs`, and nested `context` objects for the first non-blank string.
fn lookup_str<'a>(
    obj: &'a Map<String, Value>,
    attrs: Option<&'a Map<String, Value>>,
    keys: &[&str],
) -> Option<&'a str> {
    let ctx = |m: &'a Map<String, Value>| {
        m.get("context")
            .and_then(Value::as_object)
            .and_then(|c| first_str(c, keys))
    };
    first_str(obj, keys)
        .or_else(|| attrs.and_then(|m| first_str(m, keys)))
        .or_else(|| attrs.and_then(ctx))
        .or_else(|| ctx(obj))
}

/// Extracts the primary human summary text from one event object.
fn extract_message(
    obj: &Map<String, Value>,
    attrs: Option<&Map<String, Value>>,
    kind: Kind,
) -> String {
    if let Some(exc) = obj
        .get("exception")
        .or_else(|| attrs.and_then(|m| m.get("exception")))
        .and_then(Value::as_object)
    {
        match (
            first_str(exc, &["type", "name"]),
            first_str(exc, &["value", "message"]),
        ) {
            (Some(k), Some(d)) => return format!("{k}: {d}"),
            (Some(t), None) | (None, Some(t)) => return t.to_owned(),
            (None, None) => {}
        }
    }
    let keys = match kind {
        Kind::Error => &["title", "message", "error", "name", "type"][..],
        Kind::Trace => &["name", "operation", "op", "message", "title"][..],
        Kind::Metric => &["name", "metric", "message"][..],
        Kind::Log | Kind::Event => &[
            "message",
            "name",
            "event",
            "title",
            "version",
            "environment",
        ][..],
    };
    let base =
        lookup_str(obj, attrs, keys).map_or_else(|| format!("({})", kind.meta().0), str::to_owned);
    if kind == Kind::Trace
        && let Some(ms) = ["duration_ms", "durationMs"].into_iter().find_map(|k| {
            obj.get(k)
                .or_else(|| attrs.and_then(|m| m.get(k)))
                .and_then(Value::as_u64)
        })
    {
        return format!("{base} ({ms}ms)");
    }
    if kind == Kind::Metric
        && let Some(val) = obj
            .get("value")
            .or_else(|| attrs.and_then(|m| m.get("value")))
            .and_then(Value::as_f64)
    {
        return format!("{base}={val}");
    }
    base
}

/// Parses an OTLP/HTTP JSON `resourceLogs`, `resourceSpans`, or `resourceMetrics` payload.
fn parse_otlp(batch: &mut Batch<'_>, resources: &[Value], scope_key: &str, item_key: &str) {
    for entry in resources {
        let svc = entry
            .get("resource")
            .and_then(|r| r.get("attributes"))
            .and_then(Value::as_array)
            .and_then(|a| {
                a.iter()
                    .find(|v| v.get("key").and_then(Value::as_str) == Some("service.name"))
            })
            .and_then(|a| otlp_text(a.get("value")));
        for scope in entry
            .get(scope_key)
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            for obj in scope
                .get(item_key)
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(Value::as_object)
            {
                push_otlp(batch, obj, svc.as_deref());
            }
        }
    }
}

/// Maps one OTLP log record, span, or metric entry into `batch`.
fn push_otlp(batch: &mut Batch<'_>, obj: &Map<String, Value>, svc: Option<&str>) {
    let nanos = |k: &str| {
        obj.get(k)
            .and_then(|v| {
                v.as_u64()
                    .or_else(|| v.as_str().and_then(|s| s.parse().ok()))
            })
            .filter(|n| *n > 0)
    };
    let fmt_ns = |ns: u64| crate::time::format_utc_millis(i64::try_from(ns / 1_000_000).ok()?);
    let trace = first_str(obj, &["traceId", "trace_id"]);
    match batch.route {
        Route::Logs => {
            let ts = nanos("timeUnixNano")
                .or_else(|| nanos("observedTimeUnixNano"))
                .and_then(fmt_ns);
            let msg = otlp_text(obj.get("body")).unwrap_or_else(|| String::from("(empty log)"));
            let level = obj
                .get("severityNumber")
                .and_then(Value::as_u64)
                .map_or_else(
                    || match first_str(obj, &["severityText"])
                        .map(str::to_ascii_lowercase)
                        .as_deref()
                    {
                        Some("trace") => "trace",
                        Some("debug") => "debug",
                        Some("warn" | "warning") => "warn",
                        Some("error" | "err") => "error",
                        Some("fatal" | "critical" | "crit") => "fatal",
                        _ => "info",
                    },
                    |n| match n {
                        1..=4 => "trace",
                        5..=8 => "debug",
                        13..=16 => "warn",
                        17..=20 => "error",
                        21..=24 => "fatal",
                        _ => "info",
                    },
                );
            batch.push(
                Kind::Log,
                ts.as_deref().unwrap_or(batch.now),
                Some(level),
                svc,
                msg.as_str(),
                trace,
            );
        }
        Route::Traces => {
            let (start, end) = (nanos("startTimeUnixNano"), nanos("endTimeUnixNano"));
            let ts = start.and_then(fmt_ns);
            let name = first_str(obj, &["name"]).unwrap_or("(span)");
            let msg = match (start, end) {
                (Some(s), Some(e)) if e >= s => format!("{name} ({}ms)", (e - s) / 1_000_000),
                _ => name.to_owned(),
            };
            let status = obj
                .get("status")
                .and_then(Value::as_object)
                .map_or("ok", |st| {
                    st.get("code").and_then(Value::as_u64).map_or_else(
                        || match st
                            .get("code")
                            .and_then(Value::as_str)
                            .map(str::to_ascii_uppercase)
                            .as_deref()
                        {
                            Some("STATUS_CODE_ERROR" | "ERROR") => "error",
                            Some("STATUS_CODE_OK" | "OK") => "ok",
                            _ => "unset",
                        },
                        |code| match code {
                            2 => "error",
                            1 => "ok",
                            _ => "unset",
                        },
                    )
                });
            batch.push(
                Kind::Trace,
                ts.as_deref().unwrap_or(batch.now),
                Some(status),
                svc,
                msg.as_str(),
                trace,
            );
        }
        Route::Metrics | Route::Events | Route::Errors | Route::Telemetry => {
            let name = first_str(obj, &["name"]).unwrap_or("(metric)");
            let msg = first_str(obj, &["unit"])
                .map_or_else(|| name.to_owned(), |u| format!("{name} ({u})"));
            batch.push(Kind::Metric, batch.now, None, svc, msg.as_str(), None);
        }
    }
}

/// Extracts printable text from an OTLP `AnyValue` JSON object.
fn otlp_text(value: Option<&Value>) -> Option<String> {
    let obj = value?.as_object()?;
    if let Some(s) = obj.get("stringValue").and_then(Value::as_str) {
        return Some(s.to_owned());
    }
    if let Some(i) = obj.get("intValue") {
        return i
            .as_str()
            .map(str::to_owned)
            .or_else(|| i.as_i64().map(|n| format!("{n}")));
    }
    if let Some(d) = obj.get("doubleValue").and_then(Value::as_f64) {
        return Some(d.to_string());
    }
    obj.get("boolValue")
        .and_then(Value::as_bool)
        .map(|b| b.to_string())
}

/// Writes one signal in NDJSON or compact human format.
fn write_signal<W: std::io::Write>(
    sig: &LocalSignal,
    json_mode: bool,
    out: &mut W,
) -> Result<(), RuntimeError> {
    if json_mode {
        let encoded = serde_json::to_string(sig).map_err(|_| RuntimeError::Unavailable {
            message: "failed to encode local signal",
            next: "retry logbrew local",
        })?;
        writeln!(out, "{encoded}")?;
        return Ok(());
    }
    let time = sig
        .timestamp
        .get(11..23)
        .filter(|s| s.is_ascii())
        .or_else(|| sig.timestamp.get(11..19).filter(|s| s.is_ascii()))
        .unwrap_or(sig.timestamp.as_str());
    let mut line = format!("{time} {}", sig.tag);
    if let Some(level) = sig.level.as_deref()
        && level != sig.signal
    {
        let _write = write!(line, " [{level}]");
    }
    if let Some(svc) = sig.service.as_deref() {
        let _write = write!(line, " {svc}");
    }
    let _write = write!(line, "  {}", sig.message);
    if let Some(tid) = sig.trace_id.as_deref() {
        let _write = write!(line, "  trace_id={tid}");
    }
    writeln!(out, "{line}")?;
    Ok(())
}

/// Returns the first non-blank string value for any of `keys`.
fn first_str<'a>(map: &'a Map<String, Value>, keys: &[&str]) -> Option<&'a str> {
    keys.iter().find_map(|k| {
        map.get(*k)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|v| !v.is_empty())
    })
}

/// Formats the current system time as UTC RFC 3339 millisecond precision.
fn current_utc_rfc3339() -> String {
    let ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|d| i64::try_from(d.as_millis()).ok())
        .unwrap_or(0);
    crate::time::format_utc_millis(ms).unwrap_or_else(|| String::from("1970-01-01T00:00:00.000Z"))
}

/// Redacts inline credentials, escapes terminal controls, and bounds character length.
fn sanitize(value: &str, max_chars: usize) -> String {
    let (mut out, mut redact_next) = (Vec::new(), false);
    for token in value.split_whitespace() {
        let trimmed = token.trim_matches(['"', '\'', ',', ';', ')', '(']);
        let lower = trimmed.to_ascii_lowercase();
        if redact_next {
            out.push(String::from("[redacted]"));
            redact_next = false;
        } else if token.eq_ignore_ascii_case("bearer") {
            out.push(String::from("Bearer"));
            redact_next = true;
        } else if lower.starts_with("lbw_")
            || lower.starts_with("ghp_")
            || lower.starts_with("github_pat_")
            || lower.starts_with("sk-")
            || trimmed.starts_with("AKIA")
        {
            out.push(String::from("[redacted]"));
        } else if let Some(pair) = redact_assignment(token) {
            out.push(pair);
        } else {
            out.push(token.to_owned());
        }
    }
    let safe = crate::http::terminal_safe(out.join(" ").trim());
    let mut chars = safe.chars();
    let truncated: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{truncated}...")
    } else {
        truncated
    }
}

/// Redacts `key=value` or `key:value` assignments whose key names a secret field.
fn redact_assignment(token: &str) -> Option<String> {
    let (idx, sep) = token
        .find('=')
        .map(|i| (i, '='))
        .or_else(|| token.find(':').map(|i| (i, ':')))?;
    let (key, rest) = token.split_at(idx);
    if rest.len() <= 1 {
        return None;
    }
    let norm = key
        .rsplit(['?', '&'])
        .next()
        .unwrap_or(key)
        .trim_matches(['"', '\'', '{', '('])
        .to_ascii_lowercase();
    matches!(
        norm.as_str(),
        "password"
            | "passwd"
            | "secret"
            | "token"
            | "api_key"
            | "apikey"
            | "access_token"
            | "refresh_token"
            | "authorization"
            | "private_key"
            | "secret_key"
            | "x-logbrew-key"
    )
    .then(|| format!("{key}{sep}[redacted]"))
}
