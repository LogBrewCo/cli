//! CLI error types and output rendering.

use crate::{ASSIGNEE_NEXT_STEP, ISSUE_STATUS_VALUES_NEXT_STEP};
use std::borrow::Cow;

/// CLI parsing error.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum CliError {
    /// Command is missing or unsupported.
    #[error("unknown or missing command")]
    UnknownCommand,
    /// Command name is unsupported.
    #[error("unknown command: {command}")]
    UnknownCommandName {
        /// Unsupported command name.
        command: String,
        /// Suggested next step.
        next: &'static str,
    },
    /// Required command argument is missing.
    #[error("missing argument: {argument}")]
    MissingArgument {
        /// Missing argument name.
        argument: &'static str,
        /// Argument-specific next step.
        next: &'static str,
    },
    /// Required flag value is missing.
    #[error("missing value for {flag}")]
    MissingFlagValue {
        /// Flag missing a value.
        flag: &'static str,
        /// Flag-specific next step.
        next: &'static str,
    },
    /// Flag is present more than once.
    #[error("duplicate flag: {flag}")]
    DuplicateFlag {
        /// Duplicate flag value.
        flag: &'static str,
        /// Flag-specific next step.
        next: &'static str,
    },
    /// Positional argument is unsupported for the selected command.
    #[error("unexpected argument for {command}: {argument}")]
    UnexpectedArgument {
        /// Unexpected argument value.
        argument: String,
        /// Command name.
        command: &'static str,
        /// Command-specific next step.
        next: &'static str,
    },
    /// Flag is unknown for the selected command.
    #[error("unknown flag: {flag}")]
    UnknownFlag {
        /// Unknown flag value.
        flag: String,
        /// Command-specific next step.
        next: &'static str,
    },
    /// Flag is known globally but unsupported for the selected command.
    #[error("unsupported flag for {command}: {flag}")]
    UnsupportedFlag {
        /// Unsupported flag value.
        flag: String,
        /// Command name.
        command: &'static str,
        /// Command-specific next step.
        next: &'static str,
    },
    /// Resource is unsupported for the selected command.
    #[error("unknown resource: {resource}")]
    UnknownResource {
        /// Unsupported resource value.
        resource: String,
        /// Command-specific next step.
        next: &'static str,
    },
    /// Issue status is unsupported.
    #[error("unknown issue status: {0}")]
    UnknownStatus(String),
    /// Trace status is unsupported.
    #[error("unknown trace status: {0}")]
    UnknownTraceStatus(String),
    /// Issue priority is unsupported.
    #[error("unknown issue priority: {0}")]
    UnknownPriority(String),
    /// Issue assignee filter is not `me`, `none`, or a user ID.
    #[error("invalid issue assignee: {0}")]
    InvalidAssignee(String),
    /// Log level is unsupported.
    #[error("unknown log level: {0}")]
    UnknownLogLevel(String),
    /// Row limit is malformed.
    #[error("invalid limit: {0}")]
    InvalidLimit(String),
    /// Minimum trace duration is malformed.
    #[error("invalid minimum duration: {0}")]
    InvalidMinDuration(String),
    /// Pagination mode is unsupported.
    #[error("unknown pagination mode")]
    UnknownPagination,
    /// Action cursor fields are inconsistent.
    #[error("invalid action cursor: {0}")]
    InvalidActionCursor(String),
    /// Log cursor fields are inconsistent.
    #[error("invalid log cursor: {0}")]
    InvalidLogCursor(String),
    /// Issue cursor fields are inconsistent.
    #[error("invalid issue cursor: {0}")]
    InvalidIssueCursor(String),
    /// Metric cursor fields are inconsistent.
    #[error("invalid metric cursor: {0}")]
    InvalidMetricCursor(String),
    /// Trace cursor fields are inconsistent.
    #[error("invalid trace cursor: {0}")]
    InvalidTraceCursor(String),
    /// Support-ticket cursor fields are inconsistent.
    #[error("invalid support cursor: {0}")]
    InvalidSupportCursor(String),
    /// Support-ticket category is unsupported.
    #[error("unknown support category")]
    UnknownSupportCategory,
    /// Support-ticket identifier is not in the public `sup_` form.
    #[error("invalid support ticket id")]
    InvalidSupportTicketId,
    /// Support context retry key cannot be sent as an HTTP header value.
    #[error("invalid support retry key")]
    InvalidSupportRetryKey,
    /// Support context reply syntax is malformed.
    #[error("invalid support context reply")]
    InvalidSupportContextReply,
    /// Support context history syntax is malformed.
    #[error("invalid support context command")]
    InvalidSupportContextCommand,
    /// Support context text is blank or exceeds the public limit.
    #[error("invalid support context")]
    InvalidSupportContext,
    /// Issue investigation syntax is malformed.
    #[error("invalid issue investigation command")]
    InvalidInvestigationCommand,
    /// Project-scoped doctor syntax is malformed.
    #[error("invalid project doctor command")]
    InvalidDoctorCommand,
    /// Secure project creation syntax is malformed.
    #[error("invalid project create command")]
    InvalidProjectCreateCommand,
    /// Secure existing-project ingest-key creation syntax is malformed.
    #[error("invalid project ingest key create command")]
    InvalidProjectIngestKeyCreateCommand,
    /// A non-interactive coding agent omitted a required confirmation.
    #[error("confirmation required before making changes")]
    ConfirmationRequired {
        /// Retry command built from validated arguments.
        next: String,
    },
    /// Confirmed project archival syntax is malformed.
    #[error("invalid project archive command")]
    InvalidProjectArchiveCommand,
    /// MCP grant list or confirmed revocation syntax is malformed.
    #[error("invalid mcp command")]
    InvalidMcpCommand,
    /// Local collector syntax is malformed.
    #[error("invalid local command")]
    InvalidLocalCommand,
    /// Operations view syntax is malformed.
    #[error("invalid operations command")]
    InvalidOperationsCommand,
    /// An operation id is not lowercase letters, digits, dots, and hyphens.
    #[error("invalid operation id")]
    InvalidOperationId,
    /// Plan checkout or billing management syntax is malformed.
    #[error("invalid billing command")]
    InvalidBillingCommand,
    /// Issue archive, resolve, reopen, priority, or assignment syntax is malformed.
    #[error("invalid issue command")]
    InvalidIssueTriageCommand,
    /// Issue owner, activity, or ownership syntax is malformed.
    #[error("invalid ownership command")]
    InvalidOwnershipCommand,
    /// An ownership file cannot be read, is not UTF-8 text, or is larger than 128 KiB.
    #[error("invalid ownership file")]
    InvalidOwnershipFile,
    /// Inbox syntax is malformed.
    #[error("invalid inbox command")]
    InvalidInboxCommand,
    /// Issue or log severity rule syntax is malformed.
    #[error("invalid severity rule command")]
    InvalidSeverityRuleCommand,
    /// Permanently deleted project syntax or exact confirmation is malformed.
    #[error("invalid project deletion command")]
    InvalidProjectDeletionCommand,
    /// Completed deployment capture syntax or values are malformed.
    #[error("invalid deployment command")]
    InvalidDeploymentCommand,
    /// Authenticated project catalog syntax is malformed.
    #[error("invalid projects command")]
    InvalidProjectsCommand,
    /// Native browser login provider is unsupported.
    #[error("invalid login provider")]
    InvalidLoginProvider,
    /// Account usage read syntax is malformed.
    #[error("invalid usage command")]
    InvalidUsageCommand,
    /// Native debug-artifact command syntax is malformed.
    #[error("invalid native debug-artifact command")]
    InvalidNativeDebugCommand,
    /// Native debug-artifact identity is not canonical.
    #[error("invalid native debug-artifact identity")]
    InvalidNativeDebugIdentity,
    /// Project setup source is malformed.
    #[error("invalid setup source: {0}")]
    InvalidSetupSource(String),
    /// Project ID filter is not a valid UUID.
    #[error("invalid project id")]
    InvalidProjectId,
    /// Default project ID from environment or repository env file is not a valid UUID.
    #[error("invalid default project id")]
    InvalidDefaultProject,
    /// Both `LOGBREW_PROJECT_ID` and `LOGBREW_PROJECT` are set to different values in one scope.
    #[error("conflicting default project ids")]
    ConflictingDefaultProject,
}

/// Runtime error for command execution.
#[derive(Debug, thiserror::Error)]
pub enum RuntimeError {
    /// Command-line parsing failed.
    #[error(transparent)]
    Cli(#[from] CliError),
    /// Filesystem or process I/O failed.
    #[error(transparent)]
    Io(#[from] std::io::Error),
    /// HTTP request failed.
    #[error(transparent)]
    Http(#[from] reqwest::Error),
    /// Auth token was missing for an authenticated API call.
    #[error("not logged in: run logbrew login")]
    MissingToken,
    /// API returned a non-success status.
    #[error("api returned status {status}: {body}")]
    Api {
        /// HTTP status code.
        status: u16,
        /// Response body.
        body: String,
        /// Stable machine-readable auth source key.
        auth_source: &'static str,
        /// Concise human auth label.
        auth_label: &'static str,
    },
    /// Status check could not prove API reachability.
    #[error("LogBrew API unreachable: {message}")]
    StatusUnavailable {
        /// Base API URL checked by the CLI.
        api_url: String,
        /// Optional HTTP status code returned by `/health`.
        status_code: Option<u16>,
        /// Optional response body returned by `/health`.
        body: Option<String>,
        /// Whether a local credential is configured.
        authenticated: bool,
        /// Stable machine-readable auth source key.
        auth_source: &'static str,
        /// Concise human auth label.
        auth_label: &'static str,
        /// Human-readable reachability reason.
        message: String,
    },
    /// Command is recognized but not available yet.
    #[error("{message}")]
    Unavailable {
        /// Human-readable unavailable reason.
        message: &'static str,
        /// Suggested fallback action.
        next: &'static str,
    },
    /// An MCP client configuration file could not be safely updated.
    #[error("{message}")]
    McpConfig {
        /// Human-readable reason naming the client and config path.
        message: String,
        /// Suggested recovery step.
        next: String,
    },
    /// A successful investigation response violated the public contract.
    #[error("issue investigation returned an invalid response")]
    InvestigationResponseInvalid,
    /// A successful explanation response violated its versioned public contract.
    #[error("explanation response is invalid")]
    ExplainResponseInvalid,
    /// A successful product-analytics overview violated its versioned public contract.
    #[error("product analytics overview response is invalid")]
    AnalyticsOverviewResponseInvalid,
    /// A successful product-analytics property catalog violated its versioned public contract.
    #[error("product analytics property response is invalid")]
    AnalyticsPropertiesResponseInvalid,
    /// A successful product-analytics path response violated its versioned public contract.
    #[error("product analytics path response is invalid")]
    AnalyticsResponseInvalid,
    /// A successful product-analytics funnel response violated its versioned public contract.
    #[error("product analytics funnel response is invalid")]
    AnalyticsFunnelResponseInvalid,
    /// A successful product-analytics retention response violated its versioned public contract.
    #[error("product analytics retention response is invalid")]
    AnalyticsRetentionResponseInvalid,
    /// A successful product-analytics lifecycle response violated its versioned public contract.
    #[error("product analytics lifecycle response is invalid")]
    AnalyticsLifecycleResponseInvalid,
    /// A successful product-analytics segment comparison violated its public contract.
    #[error("product analytics segment comparison response is invalid")]
    AnalyticsSegmentResponseInvalid,
    /// A local Apple native debug artifact failed validation.
    #[error("native debug artifact is invalid")]
    NativeDebugArtifactInvalid,
    /// A native debug-artifact response violated the public contract.
    #[error("native debug-artifact response is invalid")]
    NativeDebugResponseInvalid,
    /// Exact post-upload lookup verification did not match.
    #[error("native debug-artifact verification failed")]
    NativeDebugVerificationFailed,
}

impl RuntimeError {
    /// Preserves actionable authentication or typed local recovery and replaces every other error.
    pub(crate) fn auth_or(self, fallback: Self) -> Self {
        if matches!(&self, Self::MissingToken | Self::Unavailable { .. }) {
            self
        } else {
            fallback
        }
    }
}

/// Writes a command-line parsing error for humans or agents.
///
/// # Errors
///
/// Returns an I/O error if writing to the output stream fails.
pub fn write_cli_error<W: std::io::Write>(
    error: &CliError,
    json: bool,
    output: &mut W,
) -> Result<(), std::io::Error> {
    if json {
        let body = serde_json::json!({
            "ok": false,
            "error": cli_error_code(error),
            "message": error.to_string(),
            "next": cli_error_next_step(error),
        });
        writeln!(output, "{body}")
    } else {
        writeln!(output, "{error}")?;
        writeln!(output, "Next: {}", cli_error_next_step(error))
    }
}

/// Writes a runtime error for humans or agents.
///
/// # Errors
///
/// Returns an I/O error if writing to the output stream fails.
pub fn write_runtime_error<W: std::io::Write>(
    error: &RuntimeError,
    json: bool,
    output: &mut W,
) -> Result<(), std::io::Error> {
    if json {
        let body = runtime_error_json(error);
        writeln!(output, "{body}")
    } else {
        write_human_runtime_error(error, output)
    }
}

/// Writes one body-free native debug-artifact JSON error for agents.
///
/// # Errors
///
/// Returns an I/O error if writing to the output stream fails.
pub fn write_native_debug_runtime_error<W: std::io::Write>(
    error: &RuntimeError,
    output: &mut W,
) -> Result<(), std::io::Error> {
    let body = if let RuntimeError::Api { status, body, .. } = error {
        let details = ApiErrorDetails::parse(body);
        let (code, fallback_next) = native_debug_api_recovery(*status);
        let next = details
            .next
            .as_deref()
            .and_then(|value| allowed_native_debug_next(*status, value))
            .unwrap_or(fallback_next);
        serde_json::json!({
            "ok": false,
            "error": code,
            "message": format!("native debug-artifact request failed with status {status}"),
            "status": status,
            "next": next,
        })
    } else {
        let message = if matches!(error, RuntimeError::Http(_)) {
            String::from("native debug-artifact request could not be completed")
        } else {
            error.to_string()
        };
        serde_json::json!({
            "ok": false,
            "error": runtime_error_code(error),
            "message": message,
            "next": fallback_runtime_error_next_step(error),
        })
    };
    writeln!(output, "{body}")
}

/// Returns fixed native debug-artifact recovery derived only from HTTP status.
const fn native_debug_api_recovery(status: u16) -> (&'static str, &'static str) {
    match status {
        400 => (
            "validation_failed",
            "check the artifact identity and request scope, then retry",
        ),
        401 | 403 => (
            "unauthorized",
            "sign in and retry the native debug-artifact command",
        ),
        404 => (
            "not_found",
            "check the exact project, release, environment, service, UUID, and architecture",
        ),
        405 => (
            "method_not_allowed",
            "use the supported native debug-artifact request method",
        ),
        408 => (
            "request_timeout",
            "retry the same native debug-artifact request",
        ),
        413 => (
            "payload_too_large",
            "reduce the native debug-artifact upload below the documented size limits and retry",
        ),
        422 => (
            "validation_failed",
            "check the native debug-artifact request fields and retry",
        ),
        429 => (
            "rate_limited",
            "retry the same native debug-artifact command later",
        ),
        500..=599 => (
            "server_error",
            "retry the same native debug-artifact command later",
        ),
        _ => (
            "unexpected_response",
            "retry the native debug-artifact command",
        ),
    }
}

/// Server recovery steps a native debug-artifact error may carry instead of its status fallback.
const NATIVE_DEBUG_NEXT_STEPS: [(std::ops::RangeInclusive<u16>, &str); 8] = [
    (404..=404, "check the exact project and upload scope"),
    (
        404..=404,
        "start the native debug artifact upload session again with the same manifest",
    ),
    (
        422..=422,
        "check the native debug-artifact manifest and retry",
    ),
    (
        422..=422,
        "retry only the missing native debug artifact chunk with its exact digest",
    ),
    (
        422..=422,
        "wait briefly, then retry the same upload completion or verify the exact artifact lookup",
    ),
    (
        422..=422,
        "check the native debug-artifact manifest and upload session, then retry",
    ),
    (
        429..=429,
        "retry the same native debug-artifact request later",
    ),
    (
        500..=599,
        "retry the same native debug-artifact request later",
    ),
];

/// Allows only fixed native debug-artifact recovery strings for one status.
fn allowed_native_debug_next(status: u16, value: &str) -> Option<&'static str> {
    NATIVE_DEBUG_NEXT_STEPS
        .iter()
        .find(|(statuses, next)| statuses.contains(&status) && *next == value)
        .map(|(_, next)| *next)
}

/// Writes a runtime error for human readers.
fn write_human_runtime_error<W: std::io::Write>(
    error: &RuntimeError,
    output: &mut W,
) -> Result<(), std::io::Error> {
    if let RuntimeError::StatusUnavailable {
        api_url,
        status_code,
        body,
        auth_label,
        message,
        ..
    } = error
    {
        writeln!(output, "LogBrew API unreachable.")?;
        writeln!(output, "API: {api_url}")?;
        writeln!(output, "Auth: {auth_label}")?;
        if let Some(status_code) = status_code {
            writeln!(output, "Status: {status_code}")?;
        }
        if let Some(body) = body.as_ref().filter(|body| !body.is_empty()) {
            writeln!(output, "Body: {body}")?;
        } else {
            writeln!(output, "Reason: {message}")?;
        }
        return writeln!(output, "Next: {STATUS_UNAVAILABLE_NEXT_STEP}");
    }
    writeln!(output, "{error}")?;
    let next = if let RuntimeError::Api {
        status,
        body,
        auth_label,
        ..
    } = error
    {
        let api_details = ApiErrorDetails::parse(body);
        if let Some(code) = api_details.code.as_deref() {
            writeln!(output, "Code: {code}")?;
        }
        writeln!(output, "Auth: {auth_label}")?;
        api_next_step(*status, &api_details)
    } else {
        Cow::Borrowed(fallback_runtime_error_next_step(error))
    };
    writeln!(output, "Next: {next}")
}

/// Builds a JSON runtime error body for agents.
fn runtime_error_json(error: &RuntimeError) -> serde_json::Value {
    if let RuntimeError::Api {
        status,
        body,
        auth_source,
        ..
    } = error
    {
        let api_details = ApiErrorDetails::parse(body);
        let next = api_next_step(*status, &api_details);
        let (action_code, action_target) = api_details.next_action.as_ref().map_or_else(
            || {
                let (code, target) = fallback_api_next_action(*status);
                (code.to_owned(), target.to_owned())
            },
            Clone::clone,
        );
        let mut value = serde_json::json!({
            "ok": false,
            "error": runtime_error_code(error),
            "message": error.to_string(),
            "status": status,
            "body": body,
            "api_error": api_details.error.as_deref(),
            "api_code": api_details.code.as_deref(),
            "api_next": api_details.next.as_deref(),
            "auth_source": auth_source,
            "next": next,
            "next_action": {"code": action_code, "target": action_target},
        });
        if *status == 429 && api_details.code.as_deref() == Some("rate_limited") {
            if let Some(delay) = api_details.retry_after_seconds {
                value["retry_after_seconds"] = serde_json::json!(delay);
            }
        }
        value
    } else if let RuntimeError::StatusUnavailable {
        api_url,
        status_code,
        body,
        authenticated,
        auth_source,
        message,
        ..
    } = error
    {
        serde_json::json!({
            "ok": false,
            "error": runtime_error_code(error),
            "status": "unreachable",
            "status_code": status_code,
            "body": body,
            "api_url": api_url,
            "authenticated": authenticated,
            "auth_source": auth_source,
            "message": message,
            "next": fallback_runtime_error_next_step(error),
        })
    } else {
        serde_json::json!({
            "ok": false,
            "error": runtime_error_code(error),
            "message": error.to_string(),
            "next": fallback_runtime_error_next_step(error),
        })
    }
}

/// Returns a stable machine-readable parse error code.
const fn cli_error_code(error: &CliError) -> &'static str {
    match error {
        CliError::UnknownCommand | CliError::UnknownCommandName { .. } => "unknown_command",
        CliError::MissingArgument { .. } => "missing_argument",
        CliError::MissingFlagValue { .. } => "missing_flag_value",
        CliError::DuplicateFlag { .. } => "duplicate_flag",
        CliError::UnexpectedArgument { .. } => "unexpected_argument",
        CliError::UnknownFlag { .. } => "unknown_flag",
        CliError::UnsupportedFlag { .. } => "unsupported_flag",
        CliError::UnknownResource { .. } => "unknown_resource",
        CliError::UnknownStatus(_) => "unknown_status",
        CliError::UnknownTraceStatus(_) => "unknown_trace_status",
        CliError::UnknownPriority(_) => "unknown_priority",
        CliError::InvalidAssignee(_) => "invalid_assignee",
        CliError::UnknownLogLevel(_) => "unknown_log_level",
        CliError::InvalidLimit(_) => "invalid_limit",
        CliError::InvalidMinDuration(_) => "invalid_min_duration",
        CliError::UnknownPagination => "unknown_pagination",
        CliError::InvalidActionCursor(_) => "invalid_action_cursor",
        CliError::InvalidLogCursor(_) => "invalid_log_cursor",
        CliError::InvalidIssueCursor(_) => "invalid_issue_cursor",
        CliError::InvalidMetricCursor(_) => "invalid_metric_cursor",
        CliError::InvalidTraceCursor(_) => "invalid_trace_cursor",
        CliError::InvalidSupportCursor(_) => "invalid_support_cursor",
        CliError::UnknownSupportCategory => "unknown_support_category",
        CliError::InvalidSupportTicketId => "invalid_support_ticket_id",
        CliError::InvalidSupportRetryKey => "invalid_support_retry_key",
        CliError::InvalidSupportContextReply => "invalid_support_context_reply",
        CliError::InvalidSupportContextCommand => "invalid_support_context_command",
        CliError::InvalidSupportContext => "invalid_support_context",
        CliError::InvalidInvestigationCommand => "invalid_investigation_command",
        CliError::InvalidDoctorCommand => "invalid_doctor_command",
        CliError::InvalidProjectCreateCommand => "invalid_project_create_command",
        CliError::InvalidProjectIngestKeyCreateCommand => {
            "invalid_project_ingest_key_create_command"
        }
        CliError::ConfirmationRequired { .. } => "confirmation_required",
        CliError::InvalidProjectArchiveCommand => "invalid_project_archive_command",
        CliError::InvalidMcpCommand => "invalid_mcp_command",
        CliError::InvalidLocalCommand => "invalid_local_command",
        CliError::InvalidOperationsCommand => "invalid_operations_command",
        CliError::InvalidOperationId => "invalid_operation_id",
        CliError::InvalidBillingCommand => "invalid_billing_command",
        CliError::InvalidIssueTriageCommand => "invalid_issue_command",
        CliError::InvalidOwnershipCommand => "invalid_ownership_command",
        CliError::InvalidOwnershipFile => "invalid_ownership_file",
        CliError::InvalidSeverityRuleCommand => "invalid_severity_rule_command",
        CliError::InvalidInboxCommand => "invalid_inbox_command",
        CliError::InvalidProjectDeletionCommand => "invalid_project_deletion_command",
        CliError::InvalidDeploymentCommand => "invalid_deployment_command",
        CliError::InvalidProjectsCommand => "invalid_projects_command",
        CliError::InvalidLoginProvider => "invalid_login_provider",
        CliError::InvalidUsageCommand => "invalid_usage_command",
        CliError::InvalidNativeDebugCommand | CliError::InvalidNativeDebugIdentity => {
            "invalid_native_debug_command"
        }
        CliError::InvalidSetupSource(_) => "invalid_setup_source",
        CliError::InvalidProjectId => "invalid_project_id",
        CliError::InvalidDefaultProject => "invalid_default_project",
        CliError::ConflictingDefaultProject => "conflicting_default_project",
    }
}

/// Next step for an unknown support ticket category.
const SUPPORT_CATEGORY_NEXT_STEP: &str = "use sdk_install_failure, ingest_failure, auth_failure, project_setup, dashboard_issue, docs_confusion, cli_issue, mobile_issue, billing_question, or other";
/// Next step for an invalid pagination flag combination.
const PAGINATION_NEXT_STEP: &str = "use --pagination cursor alone for the first page, then use --cursor-time and --cursor-id together from next_cursor";
/// Next step for an invalid investigation command.
const INVESTIGATION_NEXT_STEP: &str = "use logbrew investigate issue <issue_id> or logbrew explain issue <issue_id> with optional --occurrence recommended|first|latest|<occurrence_id>, or append verify --baseline-occurrence <occurrence_id> --candidate-deployment <deployment_id>; both forms accept --json";
/// Next step for an invalid `projects create` command.
const PROJECT_CREATE_NEXT_STEP: &str = "use logbrew projects create <name> --ingest-key-file <path> with optional --kind server|browser|sdk|cli, runtime, environment, repository, discovery components, --abandon-retry, and --json";
/// Next step for an invalid `projects keys create` command.
const PROJECT_INGEST_KEY_CREATE_NEXT_STEP: &str = "use logbrew projects keys create <project_id> --ingest-key-file <path> with optional --label, --kind sdk|browser|server|cli|artifact|read, --abandon-retry, and --json";
/// Next step for an invalid `mcp` command.
const MCP_NEXT_STEP: &str = "use logbrew mcp install [--client claude|cursor|vscode|codex|opencode|gemini-cli|antigravity|windsurf|cline|kiro|zed]... [--dry-run] [--yes] [--json], logbrew mcp serve [--project <project_id>]... [--allow-write] [--url <api_url>], logbrew mcp grants, or logbrew mcp revoke <grant_id> --yes";
/// Next step for an invalid `operations` command.
const OPERATIONS_NEXT_STEP: &str = "use logbrew operations list or logbrew operations show <operation_id>, with optional --since, --until, --environment, --release, and --json";
/// Next step for an invalid `issues` triage command.
const ISSUE_TRIAGE_NEXT_STEP: &str = "use logbrew issues archive|resolve|reopen|unassign <issue_id>..., where archive takes one of --until escalating, --for <1m-365d>, --events <count>, or --users <count>, logbrew issues priority high|medium|low <issue_id>..., or logbrew issues assign <user_id|me|team:<team_id>> <issue_id>..., with --project <project_id> for more than one issue (up to 100), or logbrew issues assignees --project <project_id>, each with optional --json";
/// Next step for an invalid `projects` command.
const PROJECTS_NEXT_STEP: &str = "use logbrew projects [--json], logbrew projects repositories [discover --provider <provider> --repository <id>] [--json], or logbrew projects --help";
/// Next step for an invalid `debug-artifacts` command.
const NATIVE_DEBUG_NEXT_STEP: &str = "use logbrew debug-artifacts upload <path> --project <project_id> --release <release> --environment <environment> --service <service> with optional --expect-image-uuid, --dry-run, and --json";
/// Next step for an invalid default project UUID in environment or `.env` files.
const INVALID_DEFAULT_PROJECT_NEXT_STEP: &str = "set LOGBREW_PROJECT_ID or LOGBREW_PROJECT to a project UUID from logbrew projects, or pass --project <project_id>";
/// Next step for conflicting default project environment variables.
const CONFLICTING_DEFAULT_PROJECT_NEXT_STEP: &str =
    "set only one of LOGBREW_PROJECT_ID or LOGBREW_PROJECT, or pass --project <project_id>";

/// Returns the next step for a parse error.
fn cli_error_next_step(error: &CliError) -> &str {
    match error {
        CliError::ConfirmationRequired { next } => next,
        CliError::InvalidLimit(_) => "use --limit with a positive whole number",
        CliError::InvalidMinDuration(_) => "use --min-duration-ms with a non-negative whole number",
        CliError::UnknownPagination
        | CliError::InvalidActionCursor(_)
        | CliError::InvalidLogCursor(_)
        | CliError::InvalidIssueCursor(_)
        | CliError::InvalidMetricCursor(_)
        | CliError::InvalidTraceCursor(_)
        | CliError::InvalidSupportCursor(_) => PAGINATION_NEXT_STEP,
        CliError::UnknownSupportCategory => SUPPORT_CATEGORY_NEXT_STEP,
        CliError::InvalidSupportTicketId => {
            "use the ticket_id returned by logbrew support create or list"
        }
        CliError::InvalidSupportRetryKey => {
            "use --retry-key with 1 to 128 visible ASCII characters and reuse it only for an exact retry"
        }
        CliError::InvalidSupportContextReply => {
            "use support reply <ticket_id> --context <text> --retry-key <key>"
        }
        CliError::InvalidSupportContextCommand => {
            "use support context <ticket_id> with optional --json"
        }
        CliError::InvalidSupportContext => {
            "use --context with 1 to 4000 characters after trimming whitespace"
        }
        CliError::InvalidInvestigationCommand => INVESTIGATION_NEXT_STEP,
        CliError::InvalidDoctorCommand => {
            "use logbrew doctor --project <project_id> with optional --json"
        }
        CliError::InvalidProjectCreateCommand => PROJECT_CREATE_NEXT_STEP,
        CliError::InvalidProjectIngestKeyCreateCommand => PROJECT_INGEST_KEY_CREATE_NEXT_STEP,
        CliError::InvalidProjectArchiveCommand => {
            "use logbrew projects archive <project_id> --yes with optional --json"
        }
        CliError::InvalidMcpCommand => MCP_NEXT_STEP,
        CliError::InvalidLocalCommand => "use logbrew local [--port <port>] [--json] [--quiet]",
        CliError::InvalidOperationsCommand => OPERATIONS_NEXT_STEP,
        CliError::InvalidOperationId => "run logbrew operations list for the ids",
        CliError::InvalidBillingCommand => {
            "use logbrew billing upgrade pro|business or logbrew billing portal, with optional --json"
        }
        CliError::InvalidOwnershipCommand => crate::issue_ownership::OWNERSHIP_NEXT_STEP,
        CliError::InvalidOwnershipFile => {
            "pass a readable UTF-8 text file of at most 128 KiB to --rules or --codeowners"
        }
        CliError::InvalidSeverityRuleCommand => crate::issue_ownership::RULE_NEXT_STEP,
        CliError::InvalidInboxCommand => crate::issue_ownership::INBOX_NEXT_STEP,
        CliError::InvalidIssueTriageCommand => ISSUE_TRIAGE_NEXT_STEP,
        CliError::InvalidProjectDeletionCommand => {
            "use logbrew projects delete <project_id> --confirm <project_id> with optional --json"
        }
        CliError::InvalidDeploymentCommand => crate::deployment::DEPLOYMENT_NEXT_STEP,
        CliError::InvalidProjectsCommand => PROJECTS_NEXT_STEP,
        CliError::InvalidLoginProvider => {
            "use --provider github or another provider your LogBrew server offers"
        }
        CliError::InvalidUsageCommand => "use logbrew usage with optional --json",
        CliError::InvalidNativeDebugCommand => NATIVE_DEBUG_NEXT_STEP,
        CliError::InvalidNativeDebugIdentity => {
            "use a UUID in 8-4-4-4-12 form and architecture arm, arm64, arm64e, x86, or x86_64"
        }
        CliError::InvalidSetupSource(_) => "use --source api, cli, or sdk",
        CliError::InvalidProjectId => "use --project with a project UUID from logbrew projects",
        CliError::InvalidDefaultProject => INVALID_DEFAULT_PROJECT_NEXT_STEP,
        CliError::ConflictingDefaultProject => CONFLICTING_DEFAULT_PROJECT_NEXT_STEP,
        CliError::MissingArgument { next, .. }
        | CliError::MissingFlagValue { next, .. }
        | CliError::DuplicateFlag { next, .. }
        | CliError::UnexpectedArgument { next, .. }
        | CliError::UnsupportedFlag { next, .. }
        | CliError::UnknownFlag { next, .. }
        | CliError::UnknownResource { next, .. }
        | CliError::UnknownCommandName { next, .. } => next,
        CliError::UnknownCommand => "run logbrew --help",
        CliError::UnknownStatus(_) => ISSUE_STATUS_VALUES_NEXT_STEP,
        CliError::UnknownTraceStatus(_) => "use --status error or --status ok",
        CliError::UnknownPriority(_) => "use --priority high, medium, or low",
        CliError::InvalidAssignee(_) => ASSIGNEE_NEXT_STEP,
        CliError::UnknownLogLevel(_) => "use one of info, warning, error, critical",
    }
}

/// Returns a stable machine-readable runtime error code.
const fn runtime_error_code(error: &RuntimeError) -> &'static str {
    match error {
        RuntimeError::Cli(error) => cli_error_code(error),
        RuntimeError::Io(_) => "io_error",
        RuntimeError::Http(_) => "http_error",
        RuntimeError::MissingToken => "not_logged_in",
        RuntimeError::Api { .. } => "api_error",
        RuntimeError::StatusUnavailable { .. } => "status_unreachable",
        RuntimeError::Unavailable { .. } | RuntimeError::McpConfig { .. } => "unavailable",
        RuntimeError::InvestigationResponseInvalid => "investigation_response_invalid",
        RuntimeError::ExplainResponseInvalid => "explain_response_invalid",
        RuntimeError::AnalyticsOverviewResponseInvalid => "analytics_overview_response_invalid",
        RuntimeError::AnalyticsPropertiesResponseInvalid => "analytics_properties_response_invalid",
        RuntimeError::AnalyticsResponseInvalid => "analytics_response_invalid",
        RuntimeError::AnalyticsFunnelResponseInvalid => "analytics_funnel_response_invalid",
        RuntimeError::AnalyticsRetentionResponseInvalid => "analytics_retention_response_invalid",
        RuntimeError::AnalyticsLifecycleResponseInvalid => "analytics_lifecycle_response_invalid",
        RuntimeError::AnalyticsSegmentResponseInvalid => "analytics_segment_response_invalid",
        RuntimeError::NativeDebugArtifactInvalid => "native_debug_artifact_invalid",
        RuntimeError::NativeDebugResponseInvalid => "native_debug_response_invalid",
        RuntimeError::NativeDebugVerificationFailed => "native_debug_verification_failed",
    }
}

/// Next step for failed `status` reachability checks.
const STATUS_UNAVAILABLE_NEXT_STEP: &str = "check LOGBREW_API_URL or network";

/// Parsed public API error details.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct ApiErrorDetails {
    /// Human-readable backend error message.
    error: Option<String>,
    /// Stable backend error code.
    code: Option<String>,
    /// Backend-provided recovery step.
    next: Option<String>,
    /// Backend-provided recovery action as a code and target.
    next_action: Option<(String, String)>,
    /// Positive whole-second delay, never used to retry automatically.
    retry_after_seconds: Option<u64>,
}

impl ApiErrorDetails {
    /// Parses additive backend error fields from an API response body.
    fn parse(body: &str) -> Self {
        let Ok(value) = serde_json::from_str::<serde_json::Value>(body) else {
            return Self::default();
        };

        Self {
            error: json_string_field(&value, "error"),
            code: json_string_field(&value, "code"),
            next: json_string_field(&value, "next"),
            next_action: value.get("next_action").and_then(api_next_action),
            retry_after_seconds: value
                .get("retry_after_seconds")
                .and_then(serde_json::Value::as_u64)
                .filter(|delay| *delay > 0),
        }
    }
}

/// Reads a backend recovery action only when its code and target are short snake-case tokens.
fn api_next_action(value: &serde_json::Value) -> Option<(String, String)> {
    let token = |key| json_string_field(value, key).filter(|text| is_action_token(text));
    Some((token("code")?, token("target")?))
}

/// Returns whether text is a lowercase snake-case token of at most 48 characters.
fn is_action_token(text: &str) -> bool {
    text.len() <= 48
        && text.starts_with(|first: char| first.is_ascii_lowercase())
        && text
            .chars()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == '_')
}

/// Extracts a non-empty string field from a JSON object.
fn json_string_field(value: &serde_json::Value, key: &str) -> Option<String> {
    value
        .get(key)
        .and_then(serde_json::Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(ToOwned::to_owned)
}

/// Returns the API next step, preferring backend guidance when available.
fn api_next_step(status: u16, api_details: &ApiErrorDetails) -> Cow<'static, str> {
    api_details.next.as_ref().map_or_else(
        || Cow::Borrowed(fallback_api_next_step(status)),
        |next| Cow::Owned(next.clone()),
    )
}

/// Returns the CLI fallback recovery action, as a code and target, for an API status.
const fn fallback_api_next_action(status: u16) -> (&'static str, &'static str) {
    match status {
        401 => ("sign_in", "auth"),
        403 => ("request_access", "auth"),
        404 => ("check_resource", "resource"),
        408 => ("retry_or_narrow_scope", "request"),
        429 => ("retry_with_backoff", "request"),
        500..=599 => ("retry_or_contact_support", "support"),
        _ => ("fix_request", "request"),
    }
}

/// Returns the CLI fallback next step for an API status.
const fn fallback_api_next_step(status: u16) -> &'static str {
    match status {
        401 | 403 => "run logbrew login",
        400 | 422 => "check command arguments or filters",
        404 => "check the resource id or filters",
        429 => "retry later",
        500..=599 => "check LOGBREW_API_URL or retry later",
        _ => "check command arguments or retry later",
    }
}

/// Returns a useful fallback next step for runtime errors when one is known.
fn fallback_runtime_error_next_step(error: &RuntimeError) -> &str {
    match error {
        RuntimeError::Cli(error) => cli_error_next_step(error),
        RuntimeError::MissingToken => "run logbrew login",
        RuntimeError::Api { status, .. } => fallback_api_next_step(*status),
        RuntimeError::StatusUnavailable { .. } | RuntimeError::Http(_) => {
            STATUS_UNAVAILABLE_NEXT_STEP
        }
        RuntimeError::Unavailable { next, .. } => next,
        RuntimeError::McpConfig { next, .. } => next.as_str(),
        RuntimeError::InvestigationResponseInvalid => {
            "retry the issue investigation; if it repeats, report the public response contract"
        }
        RuntimeError::ExplainResponseInvalid => {
            "retry the same explanation; if it repeats, report the public response contract"
        }
        RuntimeError::AnalyticsOverviewResponseInvalid => {
            "retry the same analytics overview query; if it repeats, report the public response contract"
        }
        RuntimeError::AnalyticsPropertiesResponseInvalid => {
            "retry the same analytics property query; if it repeats, report the public response contract"
        }
        RuntimeError::AnalyticsResponseInvalid => {
            "retry the same analytics path query; if it repeats, report the public response contract"
        }
        RuntimeError::AnalyticsFunnelResponseInvalid => {
            "retry the same analytics funnel query; if it repeats, report the public response contract"
        }
        RuntimeError::AnalyticsRetentionResponseInvalid => {
            "retry the same analytics retention query; if it repeats, report the public response contract"
        }
        RuntimeError::AnalyticsLifecycleResponseInvalid => {
            "retry the same analytics lifecycle query; if it repeats, report the public response contract"
        }
        RuntimeError::AnalyticsSegmentResponseInvalid => {
            "retry the same analytics segment comparison; if it repeats, report the public response contract"
        }
        RuntimeError::NativeDebugArtifactInvalid => {
            "provide one validated Apple dSYM, ZIP, Mach-O object, or Android ELF with debug information matching every --expect-image-uuid value"
        }
        RuntimeError::NativeDebugResponseInvalid => {
            "retry the native debug-artifact request; if it repeats, report the public response contract"
        }
        RuntimeError::NativeDebugVerificationFailed => {
            "retry exact native debug-artifact lookup before using native symbolication"
        }
        RuntimeError::Io(_) => "check local files and permissions",
    }
}
