//! Operation catalog, schema generation, and REST request mapping for `logbrew mcp serve`.

use crate::api_path::encode_component;
use crate::ids::is_uuid;
use serde_json::{Map, Value, json};

/// HTTP verb for one `LogBrew` REST operation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum HttpVerb {
    /// `GET` request with query parameters.
    Get,
    /// `POST` request with a JSON object body.
    Post,
    /// `PATCH` request with a JSON object body.
    Patch,
    /// `DELETE` request with an empty body.
    Delete,
}

/// Write safety and idempotency classification for one catalog operation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum WritePolicy {
    /// Read-only operation.
    ReadOnly,
    /// Idempotent state update.
    IdempotentWrite,
    /// Non-idempotent state update without an `idempotency_key`.
    NonIdempotentWrite,
    /// Keyed creation accepting an `idempotency_key` header.
    KeyedCreate,
    /// Destructive update requiring two-step single-use confirmation.
    Destructive,
}

impl WritePolicy {
    /// Returns whether the operation mutates state.
    pub(super) const fn is_write(self) -> bool {
        !matches!(self, Self::ReadOnly)
    }

    /// Returns whether the operation requires two-step confirmation.
    pub(super) const fn is_destructive(self) -> bool {
        matches!(self, Self::Destructive)
    }

    /// Returns whether repeating the call has no extra effect.
    pub(super) const fn is_idempotent(self) -> bool {
        matches!(
            self,
            Self::ReadOnly | Self::IdempotentWrite | Self::Destructive
        )
    }

    /// Returns whether `idempotency_key` maps to an HTTP header.
    pub(super) const fn is_keyed(self) -> bool {
        matches!(self, Self::KeyedCreate)
    }
}

/// Parsed route, contract pin, and write policy of one catalog operation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct OpMeta {
    /// Versioned operation identifier (for example `issues.list.v8`).
    pub(super) id: &'static str,
    /// HTTP verb.
    pub(super) method: HttpVerb,
    /// Route template starting with `/`.
    pub(super) route: &'static str,
    /// Pinned `response_version`, when required.
    pub(super) version: Option<u8>,
    /// Whether `pagination=cursor` is pinned.
    pub(super) cursor: bool,
    /// Optional fixed JSON body key/value injected on write.
    pub(super) fixed: Option<(&'static str, &'static str)>,
    /// Write safety and idempotency policy.
    pub(super) policy: WritePolicy,
    /// Compact comma-separated parameter descriptor string.
    params: &'static str,
    /// Plain-language description.
    summary: &'static str,
}

/// Compact static operation table: `(id, method_and_route_spec, params, summary)`.
///
/// Method suffix encodes write semantics: none = read, `+` = idempotent write, `-` = non-idempotent
/// write, `*` = keyed create write, `!` = destructive write requiring confirmation.
/// Optional `?` pins in `route_spec` encode `cursor`, `v=<N>`, and `fixed:<k>=<v>`.
const OPERATIONS: &[(&str, &str, &str, &str)] = &[
    (
        "actions.investigate.v1",
        "GET /api/telemetry/actions/{action_id}/investigation",
        "*action_id",
        "Inspect one product action by action_id with properties, user, session, and linked trace.",
    ),
    (
        "actions.list.v1",
        "GET /api/telemetry/actions?cursor",
        "cursor_id,cursor_time,distinct_id,environment,i:limit,name,project_id,project_ids,release,service_name,session_id,since,until",
        "List product actions, newest first.",
    ),
    (
        "analytics.funnel.v2",
        "POST /api/telemetry/analytics/funnel?v=2",
        "analysis_unit,breakdown_property,i:conversion_window_seconds,environment,*project_id,release,service_name,*since,*a:steps,until",
        "Measure step conversion across ordered funnel steps for one project.",
    ),
    (
        "analytics.lifecycle.v3",
        "POST /api/telemetry/analytics/lifecycle?v=3",
        "analysis_unit,environment,o:event,i:history_period_count,interval,*project_id,release,service_name,*since,until",
        "Measure new, returning, resurrecting, and dormant user cohorts for one project.",
    ),
    (
        "analytics.overview.v4",
        "GET /api/telemetry/analytics/overview?v=4",
        "environment,interval,*project_id,release,service_name,*since,i:top_limit,until",
        "Summarize product activity and traffic sources for one project.",
    ),
    (
        "analytics.paths.v2",
        "POST /api/telemetry/analytics/paths?v=2",
        "*o:anchor,b:collapse_repeated,i:depth,*direction,environment,i:path_limit,*project_id,a:property_filters,release,service_name,*since,until",
        "Explore user paths before or after a page view or action for one project.",
    ),
    (
        "analytics.properties.v3",
        "GET /api/telemetry/analytics/properties?v=3",
        "environment,i:limit,*project_id,release,service_name,*since,until",
        "List captured analytics property keys and top values for one project.",
    ),
    (
        "analytics.retention.v4",
        "POST /api/telemetry/analytics/retention?v=4",
        "analysis_unit,cohort_mode,environment,interval,i:interval_count,mode,*project_id,release,o:return_event,service_name,*since,o:start_event,until",
        "Measure cohort retention for users or sessions in one project.",
    ),
    (
        "analytics.segments.compare.v3",
        "POST /api/telemetry/analytics/segments/compare?v=3",
        "analysis_unit,interval,*project_id,*a:segments,*since,*o:target,until",
        "Compare conversion of one outcome across user or traffic segments.",
    ),
    (
        "issues.activity.v3",
        "GET /api/telemetry/issues/{issue_id}/activity?v=3",
        "cursor_id,cursor_time,*issue_id,i:limit",
        "Read one issue's triage and status history by issue_id, newest first.",
    ),
    (
        "issues.archive.v1",
        "PATCH! /api/telemetry/issues/{issue_id}?v=5&fixed:status=archived",
        "o:archive,confirmation,*issue_id",
        "Archive one issue until reopened or until a condition triggers. Needs confirmation.",
    ),
    (
        "issues.assign.v1",
        "PATCH+ /api/telemetry/issues/{issue_id}?v=5",
        "*assignee,*issue_id",
        "Assign one issue to me, a user ID, or team:<team_id>.",
    ),
    (
        "issues.investigate.v18",
        "GET /api/telemetry/issues/{issue_id}/investigation?v=18",
        "*issue_id,occurrence_id,selection",
        "Inspect one issue by issue_id with stack frames, exception chain, breadcrumbs, and linked telemetry.",
    ),
    (
        "issues.list.v8",
        "GET /api/telemetry/issues?cursor&v=8",
        "assignee,cursor_id,cursor_time,environment,i:limit,priority,project_id,project_ids,release,service_name,severity,since,status,until",
        "List grouped issues as triage rows.",
    ),
    (
        "issues.owners.v2",
        "GET /api/telemetry/issues/{issue_id}/owners?v=2",
        "*issue_id",
        "Find suggested owners for one issue by issue_id.",
    ),
    (
        "issues.ownership.v2",
        "GET /api/telemetry/issues/ownership?v=2",
        "*project_id",
        "Read project ownership rules, CODEOWNERS, unresolved owners, and auto-assign setting. For one issue, use issues_owners.",
    ),
    (
        "issues.reopen.v1",
        "PATCH+ /api/telemetry/issues/{issue_id}?v=5&fixed:status=unresolved",
        "*issue_id",
        "Mark one resolved or archived issue unresolved again by issue_id.",
    ),
    (
        "issues.resolve.v1",
        "PATCH+ /api/telemetry/issues/{issue_id}?v=5&fixed:status=resolved",
        "*issue_id",
        "Mark one issue resolved by issue_id.",
    ),
    (
        "issues.set_priority.v1",
        "PATCH+ /api/telemetry/issues/{issue_id}?v=5",
        "*issue_id,*priority",
        "Set one issue's priority to high, medium, or low.",
    ),
    (
        "issues.similar_events.v1",
        "GET /api/telemetry/issues/{issue_id}/similar-events",
        "*issue_id,pattern",
        "Preview a message filter pattern and matching event counts for one issue.",
    ),
    (
        "issues.unassign.v1",
        "PATCH+ /api/telemetry/issues/{issue_id}?v=5&fixed:assignee=none",
        "*issue_id",
        "Remove the assignee from one issue by issue_id.",
    ),
    (
        "logs.investigate.v1",
        "GET /api/logs/{log_id}/investigation",
        "*log_id",
        "Inspect one log record by log_id with message, severity, attributes, and linked trace.",
    ),
    (
        "logs.list.v1",
        "GET /api/logs?cursor",
        "attribute_filters,cursor_id,cursor_time,environment,level,i:limit,project_id,project_ids,release,search,service_name,severity,since,status,trace_id,until",
        "List structured log entries, newest first.",
    ),
    (
        "metrics.investigate.v2",
        "GET /api/telemetry/metrics/investigation?v=2",
        "environment,group_by,interval,*name,*project_id,release,i:series_limit,service_name,*since,until",
        "Explain one metric by name, including series breakdowns and anomalous buckets.",
    ),
    (
        "metrics.list.v1",
        "GET /api/telemetry/metrics?cursor",
        "cursor_id,cursor_time,environment,i:limit,name,project_id,project_ids,release,service_name,since,until",
        "List individual metric samples, newest first.",
    ),
    (
        "metrics.series.v1",
        "GET /api/telemetry/metrics/series",
        "environment,group_by,interval,*name,*project_id,release,i:series_limit,service_name,*since,until",
        "Read one metric as aggregated time buckets for one project.",
    ),
    (
        "projects.create.v1",
        "POST* /api/projects",
        "environment,idempotency_key,*name,*runtime,*source",
        "Create a LogBrew project owned by the signed-in account.",
    ),
    (
        "projects.keys.create.v1",
        "POST* /api/projects/{project_id}/ingest-keys",
        "expires_at,idempotency_key,*kind,*label,*project_id",
        "Create a project key (sdk, browser, server, cli, artifact, or read).",
    ),
    (
        "projects.keys.revoke.v1",
        "DELETE! /api/projects/{project_id}/ingest-keys/{key_id}",
        "confirmation,*key_id,*project_id",
        "Revoke one project key by project_id and key_id. Needs confirmation.",
    ),
    (
        "projects.list.v2",
        "GET /api/projects?v=2",
        "",
        "List the LogBrew projects accessible with the current CLI login.",
    ),
    (
        "projects.sample_data.v1",
        "GET /api/projects/{project_id}/sample-data",
        "*project_id",
        "Check whether a project currently contains removable sample data.",
    ),
    (
        "projects.sample_data.load.v1",
        "POST+ /api/projects/{project_id}/sample-data",
        "*project_id",
        "Load removable sample telemetry into one project.",
    ),
    (
        "projects.sample_data.remove.v1",
        "DELETE! /api/projects/{project_id}/sample-data",
        "confirmation,*project_id",
        "Remove sample telemetry from one project; real events stay. Needs confirmation.",
    ),
    (
        "projects.test_event.send.v1",
        "POST- /api/projects/{project_id}/test-event",
        "ingest_key,*project_id",
        "Record one verification event in a project and read it back to confirm setup or an ingest key.",
    ),
    (
        "releases.investigate.v5",
        "GET /api/telemetry/releases/investigation?v=5",
        "*environment,*project_id,*release,*service_name",
        "Inspect one release of a service with new issues, regressions, and error rate comparison.",
    ),
    (
        "releases.list.v1",
        "GET /api/telemetry/releases?cursor",
        "cursor_environment,cursor_project_id,cursor_release,cursor_service_name,cursor_time,environment,i:limit,project_id,project_ids,release,service_name,since,until",
        "List releases per project, environment, and service, newest first.",
    ),
    (
        "spans.investigate.v1",
        "GET /api/telemetry/traces/{trace_id}/spans/{span_id}/investigation",
        "*environment,*project_id,*release,*span_id,*trace_id",
        "Inspect one span by trace_id and span_id with attributes and linked logs.",
    ),
    (
        "summary.volume.v1",
        "GET /api/telemetry/summary/volume?v=1",
        "environment,interval,*project_id,release,service_name,*since,until",
        "Count one project's issues, logs, traces, actions, and metrics across time buckets.",
    ),
    (
        "traces.investigate.v3",
        "GET /api/telemetry/traces/{trace_id}/investigation?v=3",
        "environment,project_id,release,*trace_id",
        "Inspect one trace by trace_id with span tree, slow spans, errors, and linked logs.",
    ),
    (
        "traces.list.v1",
        "GET /api/telemetry/traces?cursor",
        "cursor_time,cursor_trace_id,environment,i:limit,i:min_duration_ms,project_id,project_ids,release,service_name,since,status,until",
        "List traces, newest first.",
    ),
];

/// Parses one static table row into [`OpMeta`].
fn parse_row(row: &(&'static str, &'static str, &'static str, &'static str)) -> OpMeta {
    let (id, spec, params, summary) = *row;
    let (verb_tok, rest) = spec.split_once(' ').unwrap_or(("GET", spec));
    let (verb_base, suffix) = verb_tok
        .chars()
        .next_back()
        .filter(|ch| matches!(ch, '!' | '+' | '*' | '-'))
        .map_or((verb_tok, '\0'), |ch| {
            (verb_tok.strip_suffix(ch).unwrap_or(verb_tok), ch)
        });
    let policy = match suffix {
        '!' => WritePolicy::Destructive,
        '+' => WritePolicy::IdempotentWrite,
        '*' => WritePolicy::KeyedCreate,
        '-' => WritePolicy::NonIdempotentWrite,
        _ => WritePolicy::ReadOnly,
    };
    let method = match verb_base {
        "POST" => HttpVerb::Post,
        "PATCH" => HttpVerb::Patch,
        "DELETE" => HttpVerb::Delete,
        _ => HttpVerb::Get,
    };
    let (route, pins) = rest.split_once('?').unwrap_or((rest, ""));
    let (mut version, mut cursor, mut fixed) = (None, false, None);
    for token in pins.split('&').filter(|t| !t.is_empty()) {
        match token.split_once('=') {
            None if token == "cursor" => cursor = true,
            Some(("v", v)) => version = v.parse::<u8>().ok(),
            Some((key, val)) => {
                if let Some(name) = key.strip_prefix("fixed:") {
                    fixed = Some((name, val));
                }
            }
            None => {}
        }
    }
    OpMeta {
        id,
        method,
        route,
        version,
        cursor,
        fixed,
        policy,
        params,
        summary,
    }
}

/// Derives the MCP tool name from a versioned operation ID (`issues.list.v8` -> `issues_list`).
pub(super) fn tool_name(id: &str) -> String {
    id.rsplit_once(".v")
        .map_or(id, |(family, _)| family)
        .replace('.', "_")
}

/// Derives a title-cased display label from a tool name.
fn tool_title(tool: &str) -> String {
    if tool == "projects_test_event_send" {
        return String::from("Verify Project Setup");
    }
    tool.split('_')
        .map(|word| {
            let mut chars = word.chars();
            chars.next().map_or_else(String::new, |first| {
                let mut out = first.to_uppercase().to_string();
                out.push_str(chars.as_str());
                out
            })
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Iterates parsed `(name, json_type, required)` descriptors for `op`.
fn params_of(op: OpMeta) -> impl Iterator<Item = (&'static str, Option<&'static str>, bool)> {
    op.params.split(',').filter(|t| !t.is_empty()).map(|token| {
        let (rest, required) = token
            .strip_prefix('*')
            .map_or((token, false), |s| (s, true));
        let (name, kind) = match rest.split_once(':') {
            Some(("i", s)) => (s, Some("integer")),
            Some(("b", s)) => (s, Some("boolean")),
            Some(("a", s)) => (s, Some("array")),
            Some(("o", s)) => (s, Some("object")),
            Some(("?", s)) => (s, None),
            Some(_) | None => (rest, Some("string")),
        };
        (name, kind, required)
    })
}

/// Looks up an operation by exposed tool name (for example `issues_list`).
pub(super) fn find_by_tool(name: &str) -> Option<OpMeta> {
    OPERATIONS
        .iter()
        .find(|r| tool_name(r.0) == name)
        .map(parse_row)
}

/// Looks up an operation by versioned ID (for example `issues.list.v8`).
pub(super) fn find_by_id(id: &str) -> Option<OpMeta> {
    OPERATIONS.iter().find(|r| r.0 == id).map(parse_row)
}

/// Returns stable provenance metadata for this CLI build's static MCP catalog.
pub(super) fn provenance() -> Value {
    use sha2::Digest as _;
    let mut hasher = sha2::Sha256::new();
    for op in OPERATIONS.iter().map(parse_row) {
        hasher.update(op.id.as_bytes());
        hasher.update([0]);
        hasher.update(op.summary.as_bytes());
        hasher.update([0]);
        hasher.update(input_schema(op).to_string().as_bytes());
        hasher.update([0]);
    }
    let digest = hasher.finalize();
    json!({ "definition_sha256": super::hex_encode(digest.as_slice()) })
}

/// Builds the JSON Schema `inputSchema` object for one operation.
fn input_schema(op: OpMeta) -> Value {
    let (mut properties, mut required) = (Map::new(), Vec::new());
    for (name, kind, is_required) in params_of(op) {
        let mut schema = param_schema(op.id, name, kind);
        if let Some(obj) = schema.as_object_mut()
            && let Some(desc) = param_description(op.id, name)
        {
            drop(obj.insert(String::from("description"), json!(desc)));
        }
        drop(properties.insert(name.to_owned(), schema));
        if is_required {
            required.push(Value::String(name.to_owned()));
        }
    }
    let mut root = Map::new();
    drop(root.insert(String::from("type"), json!("object")));
    drop(root.insert(String::from("additionalProperties"), json!(false)));
    drop(root.insert(String::from("properties"), Value::Object(properties)));
    if !required.is_empty() {
        drop(root.insert(String::from("required"), Value::Array(required)));
    }
    Value::Object(root)
}

/// Shared classified product-event selector schema (`{kind, event_name}`).
fn event_selector_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "event_name": { "type": "string", "description": "Route, screen, or action" },
            "kind": {
                "type": "string",
                "enum": ["page_view", "screen_view", "interaction"],
                "description": "Event kind"
            }
        },
        "required": ["kind", "event_name"]
    })
}

/// Shared analytics property filter schema (`{key, value}`).
fn property_filter_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "key": { "type": "string", "description": "Standard or tag.*" },
            "value": { "type": "string", "description": "Value" }
        },
        "required": ["key", "value"]
    })
}

/// Shared analytics comparison segment schema (`{key, label, ...}`).
fn segment_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "environment": { "type": "string", "description": "Environment" },
            "key": { "type": "string", "description": "Segment key" },
            "label": { "type": "string", "description": "Segment label" },
            "property_filters": {
                "type": "array",
                "items": property_filter_schema(),
                "description": "Up to 4 filters (AND)"
            },
            "release": { "type": "string", "description": "Release" },
            "service_name": { "type": "string", "description": "Service" }
        },
        "required": ["key", "label"]
    })
}

/// Issue archive reopen condition schema (`{until, duration, count}`).
fn archive_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "count": {
                "type": "integer",
                "minimum": 1,
                "maximum": 1_000_000,
                "description": "Reopen event/user count"
            },
            "duration": { "type": "string", "description": "Duration for until=time (24h)" },
            "until": {
                "type": "string",
                "enum": ["forever", "escalating", "time", "events", "users"],
                "description": "Reopen trigger"
            }
        },
        "required": ["until"]
    })
}

/// Builds the parameter JSON Schema for `(op_id, name)`, preserving nested objects,
/// array item schemas, and closed-set enums.
fn param_schema(op_id: &str, name: &str, kind: Option<&str>) -> Value {
    match (op_id, name) {
        (_, "analysis_unit") => {
            json!({ "type": "string", "enum": ["session", "identified_user", "anonymous_subject"] })
        }
        ("analytics.paths.v2", "direction") => {
            json!({ "type": "string", "enum": ["following", "preceding"] })
        }
        ("analytics.lifecycle.v3" | "analytics.retention.v4", "interval") => {
            json!({ "type": "string", "enum": ["hour", "day", "week", "thirty_day"] })
        }
        ("analytics.segments.compare.v3", "interval") => {
            json!({ "anyOf": [bucket_schema(), { "type": "null" }] })
        }
        (
            "analytics.overview.v4"
            | "metrics.investigate.v2"
            | "metrics.series.v1"
            | "summary.volume.v1",
            "interval",
        ) => bucket_schema(),
        ("metrics.investigate.v2" | "metrics.series.v1", "group_by") => {
            json!({ "type": "string", "enum": ["none", "service_name", "release", "environment"] })
        }
        ("analytics.retention.v4", "cohort_mode") => {
            json!({ "type": "string", "enum": ["first_in_range"] })
        }
        ("analytics.retention.v4", "mode") => {
            json!({ "type": "string", "enum": ["return_on", "return_on_or_after"] })
        }
        ("issues.investigate.v18", "selection") => {
            json!({ "type": "string", "enum": ["recommended", "first", "latest"] })
        }
        ("issues.list.v8", "status") => {
            json!({ "type": "string", "enum": ["unresolved", "resolved", "archived"] })
        }
        ("logs.list.v1", "status") => {
            json!({ "type": "string", "enum": ["active", "ignored", "all"] })
        }
        ("traces.list.v1", "status") => {
            json!({ "type": "string", "enum": ["error", "ok"] })
        }
        ("issues.list.v8", "severity") | ("logs.list.v1", "severity" | "level") => {
            json!({ "type": "string", "enum": ["info", "warning", "error", "critical"] })
        }
        ("issues.list.v8" | "issues.set_priority.v1", "priority") => {
            json!({ "type": "string", "enum": ["high", "medium", "low"] })
        }
        ("projects.create.v1", "source") => {
            json!({ "type": "string", "enum": ["sdk", "api", "cli"] })
        }
        ("projects.keys.create.v1", "kind") => {
            json!({ "type": "string", "enum": ["sdk", "browser", "server", "cli", "artifact", "read"] })
        }
        (_, "anchor" | "target" | "event" | "start_event" | "return_event") => {
            event_selector_schema()
        }
        ("analytics.funnel.v2", "steps") => {
            json!({ "type": "array", "items": event_selector_schema() })
        }
        ("analytics.paths.v2", "property_filters") => {
            json!({ "type": "array", "items": property_filter_schema() })
        }
        ("analytics.segments.compare.v3", "segments") => {
            json!({ "type": "array", "items": segment_schema() })
        }
        ("issues.archive.v1", "archive") => archive_schema(),
        _ => kind.map_or_else(|| json!({}), |ty| json!({ "type": ty })),
    }
}

fn bucket_schema() -> Value {
    json!({ "type": "string", "enum": ["auto", "1m", "5m", "15m", "1h", "6h", "1d"] })
}

/// Returns the concise parameter description matching the hosted MCP catalog.
fn param_description(op_id: &str, name: &str) -> Option<&'static str> {
    Some(match name {
        "action_id" => "Action UUID",
        "analysis_unit" => match op_id {
            "analytics.lifecycle.v3" | "analytics.retention.v4" => {
                "Subject (default identified_user)"
            }
            _ => "Unit (default session)",
        },
        "anchor" => "Anchor event",
        "archive" => "Reopen rule (optional)",
        "assignee" => match op_id {
            "issues.assign.v1" => "me, user ID, team:<team_id>",
            _ => "me, none, user ID, team:<id>, my_teams",
        },
        "attribute_filters" => "Up to 4 filters (JSON array)",
        "breakdown_property" => "Split property (tag.utm_source)",
        "cohort_mode" => "Cohort anchor",
        "collapse_repeated" => "Collapse repeats",
        "confirmation" => "Confirm token (5m TTL)",
        "conversion_window_seconds" => "Max conversion seconds",
        "cursor_environment" => "Cursor env",
        "cursor_id" => "Cursor ID",
        "cursor_project_id" => "Cursor project ID",
        "cursor_release" => "Cursor release",
        "cursor_service_name" => "Cursor service",
        "cursor_time" => "Cursor time",
        "cursor_trace_id" => "Cursor trace ID",
        "depth" => "Max steps",
        "direction" => "Before or after anchor",
        "distinct_id" => "Distinct ID",
        "environment" => match op_id {
            "projects.create.v1" => "Initial environment",
            "spans.investigate.v1" => "Span env",
            _ => "Environment",
        },
        "event" => "Event (optional)",
        "expires_at" => "RFC 3339 expiry",
        "group_by" => "Group by",
        "history_period_count" => "Prior periods",
        "idempotency_key" => "Idempotency key (24h)",
        "ingest_key" => "Ingest key",
        "interval" => match op_id {
            "analytics.lifecycle.v3" | "analytics.retention.v4" => "Period width",
            _ => "Bucket",
        },
        "interval_count" => "Periods",
        "issue_id" => "Issue UUID",
        "key_id" => "Key UUID",
        "kind" => "read for queries; others ingest",
        "label" => "Key label",
        "level" => "Severity alias",
        "limit" => match op_id {
            "analytics.properties.v3" => "Max keys (default 20)",
            "traces.list.v1" => "Max traces",
            "logs.list.v1" => "Max entries",
            _ => "Max rows",
        },
        "log_id" => "Log UUID",
        "min_duration_ms" => "Min ms",
        "mode" => "Exact or rolling",
        "name" => match op_id {
            "actions.list.v1" => "Action name",
            "projects.create.v1" => "Project name",
            _ => "Metric name",
        },
        "occurrence_id" => "Occurrence ID",
        "path_limit" => "Max paths",
        "pattern" => "Wildcard (* any, ? one); omit to suggest",
        "priority" => "Priority",
        "project_id" => match op_id {
            "spans.investigate.v1" => "Span project UUID",
            _ => "Project UUID",
        },
        "project_ids" => "2-50 project UUIDs",
        "property_filters" => "0-4 anchor filters (AND)",
        "release" => match op_id {
            "spans.investigate.v1" => "Span release",
            _ => "Release",
        },
        "return_event" => "Return event",
        "runtime" => "Runtime (node, python, swift)",
        "search" => "Message filter",
        "segments" => "2-4 segments (first baseline)",
        "selection" => "Occurrence mode",
        "series_limit" => "Max series",
        "service_name" => match op_id {
            "spans.investigate.v1" => "Span service",
            _ => "Service",
        },
        "session_id" => "Session ID",
        "severity" => "Severity",
        "since" => "24h, 7d, or RFC 3339",
        "source" => "Ingest source",
        "span_id" => "Span ID",
        "start_event" => "Start event",
        "status" => "Status",
        "steps" => "2-8 ordered steps",
        "target" => "Target event",
        "top_limit" => "Max top names",
        "trace_id" => "Trace ID",
        "until" => "End RFC 3339",
        _ => return None,
    })
}

/// Builds the Draft 2020-12 operation output schema for `search` (`output_schema: true`).
fn operation_output_schema() -> Value {
    json!({
        "$schema": "https://json-schema.org/draft/2020-12/schema",
        "type": "object",
    })
}

/// Builds a compact Draft 2020-12 `outputSchema` for a listed operation tool,
/// wrapping the operation's `output_schema` root type in the server's
/// `{data, error, provenance}` result envelope.
fn compact_output_schema(schema: &Value) -> Value {
    let data = match schema.get("type").and_then(Value::as_str) {
        Some(kind) => json!({ "type": [kind, "null"] }),
        None => json!({}),
    };
    json!({
        "type": "object",
        "properties": {
            "data": data,
            "error": {},
            "provenance": {},
        },
        "required": ["data", "error", "provenance"],
    })
}

/// Lists all MCP tool definitions allowed for the current server mode.
pub(super) fn listed_tools(allow_write: bool) -> Vec<Value> {
    let output_schema = compact_output_schema(&operation_output_schema());
    OPERATIONS
        .iter()
        .map(parse_row)
        .filter(|op| allow_write || !op.policy.is_write())
        .map(|op| {
            let name = tool_name(op.id);
            json!({
                "name": name,
                "title": tool_title(name.as_str()),
                "description": op.summary,
                "inputSchema": input_schema(op),
                "outputSchema": output_schema,
                "annotations": {
                    "readOnlyHint": !op.policy.is_write(),
                    "destructiveHint": op.policy.is_destructive(),
                    "idempotentHint": op.policy.is_idempotent(),
                    "openWorldHint": false
                }
            })
        })
        .collect()
}

/// Public operation metadata returned by the `search` compatibility tool.
fn operation_info(op: OpMeta) -> Value {
    let tool = tool_name(op.id);
    json!({
        "summary": op.summary,
        "permission": if op.policy.is_write() { "write" } else { "read" },
        "safety": if op.policy.is_write() { "write" } else { "read_only" },
        "stability": "stable",
        "title": tool_title(tool.as_str()),
        "hints": {
            "readOnlyHint": !op.policy.is_write(),
            "destructiveHint": op.policy.is_destructive(),
            "idempotentHint": op.policy.is_idempotent()
        }
    })
}

/// Executes the local `search` compatibility tool without network calls.
pub(super) fn search(arguments: &Map<String, Value>) -> Result<Value, &'static str> {
    if let Some(op_value) = arguments.get("operation") {
        if arguments
            .keys()
            .any(|k| !matches!(k.as_str(), "operation" | "output_schema"))
        {
            return Err(
                "invalid search arguments; pass operation with optional boolean output_schema, or query with optional after, limit, and all_versions",
            );
        }
        let with_output = match arguments.get("output_schema") {
            None => false,
            Some(value) => value
                .as_bool()
                .ok_or("output_schema must be a boolean; pass operation with optional boolean output_schema")?,
        };
        let op_id = op_value.as_str().ok_or("operation must be a string")?;
        let op = find_by_id(op_id)
            .or_else(|| find_by_tool(op_id))
            .ok_or("unknown operation")?;
        let mut contract = Map::new();
        drop(contract.insert(String::from("id"), json!(op.id)));
        drop(contract.insert(String::from("tool"), json!(tool_name(op.id))));
        drop(contract.insert(String::from("info"), operation_info(op)));
        drop(contract.insert(String::from("input_schema"), input_schema(op)));
        if with_output {
            drop(contract.insert(String::from("output_schema"), operation_output_schema()));
        }
        return Ok(Value::Object(contract));
    }
    if arguments
        .keys()
        .any(|k| !matches!(k.as_str(), "query" | "after" | "limit" | "all_versions"))
        || arguments
            .get("all_versions")
            .is_some_and(|v| !v.is_boolean())
    {
        return Err(
            "invalid search arguments; pass query with optional after, limit, and all_versions, or pass operation with optional boolean output_schema",
        );
    }
    let query = arguments
        .get("query")
        .map_or(Ok(""), |v| v.as_str().ok_or("query must be a string"))?;
    if query.chars().take(257).count() > 256 {
        return Err("query exceeds maximum length");
    }
    let after = arguments
        .get("after")
        .map_or(Ok(""), |v| v.as_str().ok_or("after must be a string"))?;
    let limit = arguments.get("limit").map_or(Ok(10_usize), |v| {
        v.as_u64()
            .filter(|n| (1..=10).contains(n))
            .and_then(|n| usize::try_from(n).ok())
            .ok_or("limit must be an integer from 1 to 10")
    })?;

    let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
    let (mut name_hits, mut summary_hits) = (Vec::new(), Vec::new());
    for op in OPERATIONS.iter().map(parse_row) {
        let name = format!("{} {}", op.id, tool_name(op.id)).to_ascii_lowercase();
        let summary = op.summary.to_ascii_lowercase();
        if words.iter().all(|w| name.contains(w.as_str())) {
            name_hits.push(op);
        } else if words
            .iter()
            .all(|w| name.contains(w.as_str()) || summary.contains(w.as_str()))
        {
            summary_hits.push(op);
        }
    }
    name_hits.extend(summary_hits);
    let start = if after.is_empty() {
        0
    } else {
        name_hits
            .iter()
            .position(|op| op.id == after)
            .ok_or("unknown search cursor")?
            .saturating_add(1)
    };
    let mut iter = name_hits.into_iter().skip(start);
    let mut items = Vec::with_capacity(limit);
    let mut last_id = "";
    for op in iter.by_ref().take(limit) {
        last_id = op.id;
        items.push(json!({ "id": op.id, "tool": tool_name(op.id), "info": operation_info(op) }));
    }
    Ok(
        json!({ "operations": items, "next_cursor": if iter.next().is_some() { last_id } else { "" } }),
    )
}

/// Prepared REST request ready to send to the `LogBrew` API origin.
#[derive(Debug)]
pub(super) struct PreparedRequest {
    /// HTTP verb.
    pub(super) method: HttpVerb,
    /// Relative path and optional query string starting with `/`.
    pub(super) path_and_query: String,
    /// Optional JSON body for `POST` or `PATCH`.
    pub(super) body: Option<String>,
    /// Optional `idempotency-key` header value.
    pub(super) idempotency_key: Option<String>,
    /// Extracted issue UUID for project-scoped write ownership verification.
    pub(super) issue_id: Option<String>,
}

/// Failure category when preparing a REST request from tool arguments.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum PrepareError {
    /// Caller input violates the operation contract.
    InvalidInput(&'static str),
    /// Caller targeted a project outside the configured `--project` allowlist.
    PermissionDenied(&'static str),
}

/// Validates tool arguments, applies project scope, and builds the REST request.
pub(super) fn prepare_request(
    op: OpMeta,
    mut input: Map<String, Value>,
    allowed_projects: &[String],
) -> Result<PreparedRequest, PrepareError> {
    validate_known_fields(op, &input)?;
    apply_project_scope(op, &mut input, allowed_projects)?;
    if params_of(op).any(|(name, _, req)| req && input.get(name).is_none_or(Value::is_null)) {
        return Err(PrepareError::InvalidInput("missing required input field"));
    }
    let issue_id = input
        .get("issue_id")
        .and_then(Value::as_str)
        .map(str::to_owned);
    let idempotency_key = op
        .policy
        .is_keyed()
        .then(|| input.remove("idempotency_key"))
        .flatten()
        .filter(|v| !v.is_null())
        .map(|v| {
            v.as_str()
                .filter(|k| (1..=128).contains(&k.len()) && k.bytes().all(|b| b.is_ascii_graphic()))
                .map(str::to_owned)
                .ok_or(PrepareError::InvalidInput(
                    "idempotency_key must be 1 to 128 visible ASCII characters",
                ))
        })
        .transpose()?;
    let path = fill_route(op.route, &mut input)?;
    if let Some((name, value)) = op.fixed {
        drop(input.insert(name.to_owned(), Value::String(value.to_owned())));
    }
    build_http_request(op, path, input, idempotency_key, issue_id)
}

/// Checks allowed parameter names and declared JSON types before scoping defaults.
fn validate_known_fields(op: OpMeta, input: &Map<String, Value>) -> Result<(), PrepareError> {
    for (key, value) in input {
        if key == "response_version" || key == "pagination" {
            let ok = (key == "response_version"
                && op
                    .version
                    .is_some_and(|v| value.as_u64() == Some(u64::from(v))))
                || (key == "pagination" && op.cursor && value.as_str() == Some("cursor"));
            if !ok {
                return Err(PrepareError::InvalidInput(
                    "cannot override pinned operation contract parameters",
                ));
            }
            continue;
        }
        let Some((_, kind, _)) = params_of(op).find(|(name, _, _)| *name == key.as_str()) else {
            return Err(PrepareError::InvalidInput("unknown input field"));
        };
        let type_ok = value.is_null()
            || match kind {
                None => true,
                Some("string") => value.is_string(),
                Some("integer") => value.is_i64() || value.is_u64(),
                Some("boolean") => value.is_boolean(),
                Some("array") => value.is_array(),
                Some("object") => value.is_object(),
                Some(_) => false,
            };
        if !type_ok {
            return Err(PrepareError::InvalidInput(
                "input field has the wrong JSON type",
            ));
        }
    }
    Ok(())
}

/// Enforces `--project` allowlist scoping on project-bearing operations.
fn apply_project_scope(
    op: OpMeta,
    input: &mut Map<String, Value>,
    allowed: &[String],
) -> Result<(), PrepareError> {
    if allowed.is_empty() {
        return Ok(());
    }
    if op.id == "projects.create.v1" {
        return Err(PrepareError::PermissionDenied(
            "creating projects is disabled when logbrew mcp serve is scoped with --project",
        ));
    }
    for key in ["project_id", "project_ids"] {
        if let Some(raw) = input.get(key).and_then(Value::as_str) {
            let parts = if key == "project_ids" {
                raw.split(',').filter(|p| !p.is_empty()).collect::<Vec<_>>()
            } else {
                vec![raw]
            };
            if parts.is_empty() {
                return Err(PrepareError::InvalidInput(
                    "project identifier must be a UUID",
                ));
            }
            for part in parts {
                let lower = part.to_ascii_lowercase();
                if !is_uuid(lower.as_str()) {
                    return Err(PrepareError::InvalidInput(
                        "project identifier must be a UUID",
                    ));
                }
                if !allowed.iter().any(|id| id == &lower) {
                    return Err(PrepareError::PermissionDenied(
                        "requested project is outside the projects allowed for this MCP server",
                    ));
                }
            }
        }
    }
    if input.get("project_id").is_some_and(|v| !v.is_null())
        || input.get("project_ids").is_some_and(|v| !v.is_null())
    {
        return Ok(());
    }
    let single = params_of(op).any(|(n, _, _)| n == "project_id");
    let multi = params_of(op).any(|(n, _, _)| n == "project_ids");
    if allowed.len() == 1 && single {
        drop(input.insert(
            String::from("project_id"),
            Value::String(allowed[0].clone()),
        ));
    } else if multi {
        drop(input.insert(
            String::from("project_ids"),
            Value::String(allowed.join(",")),
        ));
    } else if single {
        return Err(PrepareError::InvalidInput(
            "specify one allowed project_id when multiple --project filters are active",
        ));
    }
    Ok(())
}

/// Substitutes `{name}` route parameters after rejecting unsafe path characters.
fn fill_route(template: &str, input: &mut Map<String, Value>) -> Result<String, PrepareError> {
    let mut path = String::new();
    for segment in template.split('/').skip(1) {
        path.push('/');
        if let Some(name) = segment.strip_prefix('{').and_then(|s| s.strip_suffix('}')) {
            let text = input
                .remove(name)
                .ok_or(PrepareError::InvalidInput(
                    "missing required path parameter",
                ))?
                .as_str()
                .filter(|t| {
                    (1..=128).contains(&t.len())
                        && t.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
                })
                .ok_or(PrepareError::InvalidInput(
                    "path parameter contains invalid characters",
                ))?
                .to_owned();
            path.push_str(text.as_str());
        } else {
            path.push_str(segment);
        }
    }
    Ok(path)
}

/// Builds the final path, query string, and optional JSON body for one operation.
fn build_http_request(
    op: OpMeta,
    path: String,
    mut input: Map<String, Value>,
    idempotency_key: Option<String>,
    issue_id: Option<String>,
) -> Result<PreparedRequest, PrepareError> {
    drop(input.remove("response_version"));
    drop(input.remove("pagination"));
    match op.method {
        HttpVerb::Get => {
            let mut pairs = Vec::new();
            for (key, value) in &input {
                let text = match value {
                    Value::Null => continue,
                    Value::String(s) => s.clone(),
                    Value::Number(n) => n.to_string(),
                    Value::Bool(b) => b.to_string(),
                    Value::Array(_) | Value::Object(_) => {
                        return Err(PrepareError::InvalidInput(
                            "query parameters must be scalar values",
                        ));
                    }
                };
                pairs.push(format!("{key}={}", encode_component(text.as_str())));
            }
            if op.cursor {
                pairs.push(String::from("pagination=cursor"));
            }
            if let Some(v) = op.version {
                pairs.push(format!("response_version={v}"));
            }
            let path_and_query = if pairs.is_empty() {
                path
            } else {
                format!("{path}?{}", pairs.join("&"))
            };
            Ok(PreparedRequest {
                method: HttpVerb::Get,
                path_and_query,
                body: None,
                idempotency_key,
                issue_id,
            })
        }
        HttpVerb::Post => {
            if let Some(v) = op.version {
                drop(input.insert(String::from("response_version"), Value::from(v)));
            }
            Ok(PreparedRequest {
                method: HttpVerb::Post,
                path_and_query: path,
                body: Some(Value::Object(input).to_string()),
                idempotency_key,
                issue_id,
            })
        }
        HttpVerb::Patch => {
            let path_and_query = match op.version {
                Some(v) => format!("{path}?response_version={v}"),
                None => path,
            };
            Ok(PreparedRequest {
                method: HttpVerb::Patch,
                path_and_query,
                body: Some(Value::Object(input).to_string()),
                idempotency_key,
                issue_id,
            })
        }
        HttpVerb::Delete => Ok(PreparedRequest {
            method: HttpVerb::Delete,
            path_and_query: path,
            body: None,
            idempotency_key,
            issue_id,
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::{Map, json, search};

    #[test]
    fn search_exposes_hosted_filter_and_bucket_choices() -> Result<(), &'static str> {
        let severity: &[&str] = &["info", "warning", "error", "critical"];
        let interval: &[&str] = &["auto", "1m", "5m", "15m", "1h", "6h", "1d"];
        let group_by: &[&str] = &["none", "service_name", "release", "environment"];
        let contract = |id: &str| search(&Map::from_iter([("operation".into(), json!(id))]));
        for (id, field, choices) in [
            ("issues.list.v8", "severity", severity),
            (
                "issues.list.v8",
                "status",
                &["unresolved", "resolved", "archived"],
            ),
            ("issues.list.v8", "priority", &["high", "medium", "low"]),
            ("logs.list.v1", "status", &["active", "ignored", "all"]),
            ("logs.list.v1", "severity", severity),
            ("logs.list.v1", "level", severity),
            ("traces.list.v1", "status", &["error", "ok"]),
            ("analytics.overview.v4", "interval", interval),
            ("metrics.investigate.v2", "interval", interval),
            ("metrics.series.v1", "interval", interval),
            ("summary.volume.v1", "interval", interval),
            ("metrics.investigate.v2", "group_by", group_by),
            ("metrics.series.v1", "group_by", group_by),
        ] {
            let schema = &contract(id)?["input_schema"]["properties"][field];
            assert_eq!(schema["type"], "string", "{id}.{field}");
            assert_eq!(schema["enum"], json!(choices), "{id}.{field}");
        }
        let compare = contract("analytics.segments.compare.v3")?;
        assert_eq!(
            compare["input_schema"]["properties"]["interval"]["anyOf"],
            json!([{"type": "string", "enum": interval}, {"type": "null"}])
        );
        Ok(())
    }
}
