//! Human-readable API response rendering.

use crate::ids::{is_support_context_id, is_support_ticket_id, is_uuid};
use crate::time::is_rfc3339_utc;
use crate::{
    Command, ExplainTarget, ReadOptions, ReadTarget, RuntimeError, SetTarget, SupportTarget,
    SupportTicketListOptions,
};

/// Maximum span names shown in concise human trace summaries.
const SPAN_SUMMARY_LIMIT: usize = 5;
/// Maximum support-ticket rows rendered in one human response.
const SUPPORT_HUMAN_ROW_LIMIT: usize = 100;
/// Maximum accepted support timestamp length, including a bounded fraction.
const SUPPORT_TIMESTAMP_LIMIT: usize = 48;
/// Optional validated note appended to one cursor page.
type CursorPageNote = fn(&serde_json::Value, usize, bool) -> Option<String>;

/// One validated optional display field.
enum OptionalDisplayField {
    /// Field is absent or null.
    Missing,
    /// Field contains bounded display text.
    Present(String),
}

/// Valid public support ticket state and next-action combinations.
#[derive(Clone, Copy)]
enum SupportContextState {
    /// The owner must provide more context.
    ProvideContext,
    /// Support owns the next update.
    AwaitOwnerUpdate,
    /// The ticket is no longer active.
    Complete,
}

/// Formats one validated optional fraction as a percentage, preserving absence.
pub(crate) fn percentage(value: Option<f64>) -> String {
    value.map_or_else(
        || "n/a".to_owned(),
        |value| format!("{:.1}%", value * 100.0),
    )
}

/// Returns a terminal-safe exact filter label or wildcard marker.
pub(crate) fn filter_label(value: Option<&str>) -> String {
    value.map_or_else(|| "<any>".to_owned(), crate::http::terminal_safe)
}

/// Writes successful API output for JSON or human command modes.
pub(crate) fn write_api_success<W: std::io::Write>(
    command: &Command,
    body: &str,
    output: &mut W,
) -> Result<(), RuntimeError> {
    if let Command::ProjectRepositories { target, json } = command {
        return crate::repositories::write_success(target, *json, body, output);
    }
    let value = serde_json::from_str::<serde_json::Value>(body);
    if command.wants_json() {
        let validated = value.map_err(|_| RuntimeError::Unavailable {
            message: "API response was invalid",
            next: "retry the command; if it repeats, report the public response contract",
        })?;
        if let Command::Read {
            target: ReadTarget::Issues,
            ..
        } = command
        {
            writeln!(output, "{}", without_null_raw_stacks(validated))?;
        } else {
            writeln!(output, "{body}")?;
        }
        return Ok(());
    }

    let Ok(value) = value else {
        if matches!(command, Command::Support { .. }) {
            write!(output, "{}", invalid_support_response())?;
        } else if let Some(title) = cursor_response_title(command) {
            write!(output, "{}", invalid_cursor_message(title))?;
        } else {
            writeln!(output, "{body}")?;
        }
        return Ok(());
    };
    if let Some(summary) = human_summary(command, &value) {
        write!(output, "{summary}")?;
    } else {
        writeln!(output, "{body}")?;
    }
    Ok(())
}

/// Drops `stack_trace: null` from listed issues: the field holds only raw stack text an SDK
/// sent, while structured frames stay in `attributes` and in `logbrew explain issue`.
fn without_null_raw_stacks(mut value: serde_json::Value) -> serde_json::Value {
    let issues = if value.is_object() {
        value.get_mut("issues")
    } else {
        Some(&mut value)
    };
    if let Some(serde_json::Value::Array(issues)) = issues {
        for issue in issues
            .iter_mut()
            .filter_map(serde_json::Value::as_object_mut)
        {
            if issue
                .get("stack_trace")
                .is_some_and(serde_json::Value::is_null)
            {
                drop(issue.remove("stack_trace"));
            }
        }
    }
    value
}

/// Returns the human title for a cursor-mode collection read.
fn cursor_response_title(command: &Command) -> Option<&'static str> {
    match command {
        Command::Read {
            target, options, ..
        } if options.pagination.as_deref() == Some("cursor") => match target {
            ReadTarget::Logs => Some("Logs"),
            ReadTarget::Actions => Some("Actions"),
            ReadTarget::Issues => Some("Issues"),
            ReadTarget::Metrics => Some("Metrics"),
            ReadTarget::Traces => Some("Traces"),
            ReadTarget::Releases
            | ReadTarget::Trace(_)
            | ReadTarget::Issue(_)
            | ReadTarget::IssueAssignees(_)
            | ReadTarget::IssueOwners(_)
            | ReadTarget::IssueActivity(_)
            | ReadTarget::IssueOwnership(_)
            | ReadTarget::Notifications => None,
        },
        Command::Support {
            target: SupportTarget::List(options),
            ..
        } if options.pagination.as_deref() == Some("cursor") => Some("Support tickets"),
        Command::Read { .. }
        | Command::Help { .. }
        | Command::Login { .. }
        | Command::Logout { .. }
        | Command::Status { .. }
        | Command::WhoAmI { .. }
        | Command::Doctor { .. }
        | Command::ProjectCreate { .. }
        | Command::ProjectIngestKeyCreate { .. }
        | Command::ProjectArchive { .. }
        | Command::ProjectDeletion { .. }
        | Command::ProjectRepositories { .. }
        | Command::Projects { .. }
        | Command::Usage { .. }
        | Command::McpGrants { .. }
        | Command::Operations { .. }
        | Command::Billing { .. }
        | Command::McpRevoke { .. }
        | Command::ProjectKeyRevoke { .. }
        | Command::ProjectKeyList { .. }
        | Command::ProjectRename { .. }
        | Command::ProjectFilters { .. }
        | Command::ProjectRestore { .. }
        | Command::ProjectArchivedList { .. }
        | Command::Version { .. }
        | Command::Watch { .. }
        | Command::Explain { .. }
        | Command::Deploy { .. }
        | Command::AnalyticsOverview { .. }
        | Command::AnalyticsProperties { .. }
        | Command::AnalyticsCompare { .. }
        | Command::AnalyticsPaths { .. }
        | Command::AnalyticsFunnel { .. }
        | Command::AnalyticsRetention { .. }
        | Command::AnalyticsLifecycle { .. }
        | Command::InvestigateIssue { .. }
        | Command::NativeDebugArtifacts { .. }
        | Command::Set { .. }
        | Command::ProjectSetupSeen { .. }
        | Command::Support { .. }
        | Command::McpServe { .. }
        | Command::McpInstall { .. }
        | Command::Local { .. }
        | Command::Setup { .. } => None,
    }
}

/// Returns a bounded support response summary or a value-safe recovery.
fn support_summary(target: &SupportTarget, value: &serde_json::Value) -> String {
    match target {
        SupportTarget::Create(_) => {
            support_created_summary(value).unwrap_or_else(invalid_support_response)
        }
        SupportTarget::List(options) => support_list_summary(options, value),
        SupportTarget::Detail(_) => {
            support_detail_summary(value).unwrap_or_else(invalid_support_response)
        }
        SupportTarget::ContextHistory { ticket_id } => {
            support_context_history_summary(value, ticket_id)
                .unwrap_or_else(invalid_support_response)
        }
        SupportTarget::ReplyContext(options) => {
            support_context_reply_summary(value, options.ticket_id.as_str())
                .unwrap_or_else(invalid_support_response)
        }
        SupportTarget::UpdateStatus { status, .. } => {
            support_lifecycle_summary(value, *status).unwrap_or_else(invalid_support_response)
        }
    }
}

/// Builds privacy-bounded context history without rendering context or diagnostics.
fn support_context_history_summary(
    value: &serde_json::Value,
    expected_ticket_id: &str,
) -> Option<String> {
    if !has_exact_object_keys(
        value,
        &["ticket_id", "status", "contexts", "next", "next_action"],
    ) {
        return None;
    }
    let ticket_id = field(value, "ticket_id")?;
    let status = field(value, "status")?;
    let contexts = value.get("contexts")?.as_array()?;
    let _next = value.get("next")?.as_str()?;
    let state = support_context_state(status, value.get("next_action")?)?;
    if !is_support_ticket_id(ticket_id) || ticket_id != expected_ticket_id {
        return None;
    }

    let mut lines = Vec::with_capacity(contexts.len().min(SUPPORT_HUMAN_ROW_LIMIT));
    for (index, item) in contexts.iter().enumerate() {
        let line = support_context_line(item)?;
        if index < SUPPORT_HUMAN_ROW_LIMIT {
            lines.push(line);
        }
    }
    let mut output = format!("Support context for {ticket_id}\n");
    if contexts.is_empty() {
        output.push_str("No support context has been added.\n");
    } else {
        for line in lines {
            output.push_str("- ");
            output.push_str(line.as_str());
            output.push('\n');
        }
        if contexts.len() > SUPPORT_HUMAN_ROW_LIMIT {
            output.push_str(
                format!(
                    "Showing first {SUPPORT_HUMAN_ROW_LIMIT} of {} context entries.\n",
                    contexts.len()
                )
                .as_str(),
            );
        }
    }
    append_support_context_next(&mut output, state, ticket_id);
    Some(output)
}

/// Validates one complete context item and returns only its safe display metadata.
fn support_context_line(item: &serde_json::Value) -> Option<String> {
    if !has_exact_object_keys(
        item,
        &["context_id", "context", "diagnostics", "created_at"],
    ) {
        return None;
    }
    let object = item.as_object()?;
    let context_id = field(item, "context_id")?;
    let context = field(item, "context")?;
    let created_at = bounded_support_timestamp(field(item, "created_at")?)?;
    if !is_support_context_id(context_id) {
        return None;
    }
    let context_chars = context.chars().count();
    if context.trim() != context || !(1..=4000).contains(&context_chars) {
        return None;
    }
    let diagnostics = match object.get("diagnostics")? {
        serde_json::Value::Object(_) => "yes",
        serde_json::Value::Null => "no",
        serde_json::Value::Bool(_)
        | serde_json::Value::Number(_)
        | serde_json::Value::String(_)
        | serde_json::Value::Array(_) => return None,
    };
    Some(format!(
        "{context_id} created={created_at} context_chars={context_chars} diagnostics={diagnostics}"
    ))
}

/// Builds a privacy-bounded context reply result using only public identifiers.
fn support_context_reply_summary(
    value: &serde_json::Value,
    expected_ticket_id: &str,
) -> Option<String> {
    if !has_exact_object_keys(
        value,
        &[
            "ticket_id",
            "context_id",
            "status",
            "created_at",
            "next",
            "next_action",
        ],
    ) {
        return None;
    }
    let ticket_id = field(value, "ticket_id")?;
    let context_id = field(value, "context_id")?;
    let status = field(value, "status")?;
    let created_at = bounded_support_timestamp(field(value, "created_at")?)?;
    let _next = value.get("next")?.as_str()?;
    let state = support_context_state(status, value.get("next_action")?)?;
    if !is_support_ticket_id(ticket_id)
        || ticket_id != expected_ticket_id
        || !is_support_context_id(context_id)
    {
        return None;
    }
    let mut output =
        format!("Support context {context_id} added to {ticket_id}\nCreated: {created_at}\n");
    append_support_context_next(&mut output, state, ticket_id);
    Some(output)
}

/// Returns whether an object contains exactly the required keys.
fn has_exact_object_keys(value: &serde_json::Value, keys: &[&str]) -> bool {
    value.as_object().is_some_and(|object| {
        object.len() == keys.len() && keys.iter().all(|key| object.contains_key(*key))
    })
}

/// Validates the exact public support state and next-action pair.
fn support_context_state(status: &str, value: &serde_json::Value) -> Option<SupportContextState> {
    has_exact_object_keys(value, &["code", "target"]).then_some(())?;
    let code = field(value, "code")?;
    let target = field(value, "target")?;
    match (status, code, target) {
        ("waiting_on_user", "provide_context", "support_ticket") => {
            Some(SupportContextState::ProvideContext)
        }
        ("open" | "routed" | "in_progress", "await_owner_update", "support_ticket") => {
            Some(SupportContextState::AwaitOwnerUpdate)
        }
        ("resolved" | "closed", "open_new_ticket_if_needed", "support") => {
            Some(SupportContextState::Complete)
        }
        _ => None,
    }
}

/// Adds fixed local recovery for one validated support state.
fn append_support_context_next(output: &mut String, state: SupportContextState, ticket_id: &str) {
    match state {
        SupportContextState::ProvideContext => {
            output.push_str("Next: reply with logbrew support reply ");
            output.push_str(ticket_id);
            output.push_str(" --context <text> --retry-key <key>\n");
        }
        SupportContextState::AwaitOwnerUpdate => {
            output.push_str("Next: wait for a support update; inspect context history with logbrew support context ");
            output.push_str(ticket_id);
            output.push('\n');
        }
        SupportContextState::Complete => {
            output.push_str(
                "Next: open a new support ticket with logbrew support create if more help is needed.\n",
            );
        }
    }
}

/// Builds a concise human summary for a successful API response.
fn human_summary(command: &Command, value: &serde_json::Value) -> Option<String> {
    match command {
        Command::Read {
            target, options, ..
        } => read_summary(target, options, value),
        Command::Explain { target, .. } => explain_summary(target, value),
        Command::Set { target, .. } => set_summary(target, value),
        Command::ProjectSetupSeen { .. } => project_setup_seen_summary(value),
        Command::Support { target, .. } => Some(support_summary(target, value)),
        Command::ProjectCreate { .. }
        | Command::ProjectIngestKeyCreate { .. }
        | Command::ProjectArchive { .. }
        | Command::ProjectDeletion { .. }
        | Command::ProjectRepositories { .. }
        | Command::Projects { .. }
        | Command::Help { .. }
        | Command::Login { .. }
        | Command::Logout { .. }
        | Command::Setup { .. }
        | Command::Status { .. }
        | Command::WhoAmI { .. }
        | Command::Doctor { .. }
        | Command::Usage { .. }
        | Command::McpGrants { .. }
        | Command::Operations { .. }
        | Command::Billing { .. }
        | Command::McpRevoke { .. }
        | Command::ProjectKeyRevoke { .. }
        | Command::ProjectKeyList { .. }
        | Command::ProjectRename { .. }
        | Command::ProjectFilters { .. }
        | Command::ProjectRestore { .. }
        | Command::ProjectArchivedList { .. }
        | Command::Version { .. }
        | Command::Deploy { .. }
        | Command::AnalyticsOverview { .. }
        | Command::AnalyticsProperties { .. }
        | Command::AnalyticsCompare { .. }
        | Command::AnalyticsPaths { .. }
        | Command::AnalyticsFunnel { .. }
        | Command::AnalyticsRetention { .. }
        | Command::AnalyticsLifecycle { .. }
        | Command::InvestigateIssue { .. }
        | Command::NativeDebugArtifacts { .. }
        | Command::McpServe { .. }
        | Command::McpInstall { .. }
        | Command::Local { .. }
        | Command::Watch { .. } => None,
    }
}

/// Builds a human summary for read responses.
fn read_summary(
    target: &ReadTarget,
    options: &ReadOptions,
    value: &serde_json::Value,
) -> Option<String> {
    match target {
        ReadTarget::Logs if options.pagination.as_deref() == Some("cursor") => Some(
            cursor_list_summary("Logs", "log", "logs", "id", value, log_line, None),
        ),
        ReadTarget::Logs => list_summary("Logs", list_items(value, "logs")?, log_line),
        ReadTarget::Issues if options.pagination.as_deref() == Some("cursor") => {
            Some(cursor_list_summary(
                "Issues",
                "issue",
                "issues",
                "id",
                value,
                issue_cursor_line,
                None,
            ))
        }
        ReadTarget::Issues => list_summary("Issues", list_items(value, "issues")?, issue_line),
        ReadTarget::Actions if options.pagination.as_deref() == Some("cursor") => {
            Some(cursor_list_summary(
                "Actions",
                "action",
                "actions",
                "id",
                value,
                action_line,
                None,
            ))
        }
        ReadTarget::Actions => list_summary("Actions", list_items(value, "actions")?, action_line)
            .map(|summary| summary + PAGE_VIEW_NOTE),
        ReadTarget::Releases => {
            list_summary("Releases", list_items(value, "releases")?, release_line)
        }
        ReadTarget::Metrics if options.pagination.as_deref() == Some("cursor") => {
            Some(cursor_list_summary(
                "Metrics",
                "metric",
                "metrics",
                "id",
                value,
                metric_line,
                None,
            ))
        }
        ReadTarget::Metrics => Some(
            list_items(value, "metrics")
                .and_then(|items| list_summary("Metrics", items, metric_line))
                .unwrap_or_else(|| invalid_list_message("Metrics")),
        ),
        ReadTarget::Traces if options.pagination.as_deref() == Some("cursor") => {
            Some(cursor_list_summary(
                "Traces",
                "trace",
                "traces",
                "trace_id",
                value,
                trace_cursor_line,
                Some(trace_naming_quality_line),
            ))
        }
        ReadTarget::Traces => trace_list_summary(list_items(value, "traces")?),
        ReadTarget::Trace(id) => trace_summary(value, id.as_str()),
        ReadTarget::Issue(_) => issue_detail_summary(value),
        ReadTarget::IssueAssignees(_) => crate::issue_triage::assignees_summary(value),
        ReadTarget::IssueOwners(_) => crate::issue_ownership::owners_summary(value),
        ReadTarget::IssueActivity(_) => crate::issue_ownership::activity_summary(value),
        ReadTarget::IssueOwnership(_) => crate::issue_ownership::ownership_summary(value),
        ReadTarget::Notifications => crate::issue_ownership::inbox_summary(value),
    }
}

/// Builds a human summary for explain responses.
fn explain_summary(target: &ExplainTarget, value: &serde_json::Value) -> Option<String> {
    match target {
        ExplainTarget::Issue { .. } => issue_detail_summary(value),
        ExplainTarget::Trace(id) => trace_summary(value, id.as_str()),
        ExplainTarget::IssueCorrection(_)
        | ExplainTarget::Log(_)
        | ExplainTarget::Action(_)
        | ExplainTarget::Span(_)
        | ExplainTarget::Release(_)
        | ExplainTarget::Metric(_) => None,
    }
}

/// Builds a human summary for mutation responses.
fn set_summary(target: &SetTarget, value: &serde_json::Value) -> Option<String> {
    match target {
        SetTarget::IssueBulk(_) => crate::issue_triage::summary(value),
        SetTarget::IssueOwnership { .. } => crate::issue_ownership::ownership_summary(value),
        SetTarget::IssueRule { .. } => crate::issue_ownership::rule_summary("Issue", value),
        SetTarget::LogRule { .. } => crate::issue_ownership::rule_summary("Log", value),
        SetTarget::NotificationsRead => crate::issue_ownership::inbox_read_summary(value),
        SetTarget::IssueStatus { .. }
        | SetTarget::IssueArchive { .. }
        | SetTarget::IssuePriority { .. }
        | SetTarget::IssueAssignee { .. } => {
            let issue = issue_value(value)?;
            let id = field(issue, "id")?;
            let status = field(issue, "status")?;
            let mut output = format!("Issue {id} marked {status}");
            if matches!(target, SetTarget::IssueArchive { .. }) {
                output.push_str(&crate::issue_triage::archive_label(issue.get("archive")?)?);
            }
            if let Some(priority) = field(issue, "priority") {
                output.push_str(", priority ");
                output.push_str(priority);
            }
            if let Some(assignee) = crate::issue_triage::assignee_label(issue) {
                output.push_str(", assignee ");
                output.push_str(&assignee);
            }
            append_labeled_field(&mut output, "trace", issue, "trace_id");
            output.push_str(release_environment_suffix(issue).as_str());
            output.push_str(".\n");
            Some(output)
        }
    }
}

/// Builds a human summary for backend-owned project setup state.
fn project_setup_seen_summary(value: &serde_json::Value) -> Option<String> {
    let status = field(value, "status")?;
    let mut output = format!("Project setup seen: {status}\n");
    if let Some(last_seen_at) = field(value, "last_seen_at") {
        output.push_str("Last seen: ");
        output.push_str(last_seen_at);
        output.push('\n');
    }
    if let Some(next) = field(value, "next") {
        output.push_str("Next: ");
        output.push_str(next);
        output.push('\n');
    } else {
        output.push_str("Next: send telemetry for this project\n");
    }
    Some(output)
}

/// Builds the concise result of support-ticket creation.
fn support_created_summary(value: &serde_json::Value) -> Option<String> {
    let ticket_id = field(value, "ticket_id")?;
    let status = required_support_field(value, "status", 64)?;
    let created_at = bounded_support_timestamp(field(value, "created_at")?)?;
    let next = bounded_display_text(field(value, "next")?, 240)?;
    if !is_support_ticket_id(ticket_id) {
        return None;
    }
    validate_next_action(value.get("next_action")?)?;
    Some(format!(
        "Support ticket {ticket_id} created ({status})\nCreated: {created_at}\nNext: {next}\n"
    ))
}

/// Builds support-ticket history for legacy and cursor envelopes.
fn support_list_summary(options: &SupportTicketListOptions, value: &serde_json::Value) -> String {
    let Some(tickets) = value.get("tickets").and_then(serde_json::Value::as_array) else {
        return invalid_support_response();
    };
    let Some(next) = value
        .get("next")
        .and_then(serde_json::Value::as_str)
        .and_then(|value| bounded_display_text(value, 240))
    else {
        return invalid_support_response();
    };
    if value
        .get("next_action")
        .and_then(validate_next_action)
        .is_none()
    {
        return invalid_support_response();
    }
    let cursor = if options.pagination.as_deref() == Some("cursor") {
        let Some(cursor) = value.get("next_cursor") else {
            return invalid_support_response();
        };
        if cursor.is_null() {
            Some(None)
        } else {
            let Some(time) = field(cursor, "time").and_then(bounded_support_timestamp) else {
                return invalid_support_response();
            };
            let Some(id) = field(cursor, "id") else {
                return invalid_support_response();
            };
            if !is_support_ticket_id(id) {
                return invalid_support_response();
            }
            Some(Some((time, id)))
        }
    } else {
        None
    };

    let mut output = format!("Support tickets ({})\n", tickets.len());
    if tickets.is_empty() {
        output.push_str("No support tickets found.\n");
    } else {
        for ticket in tickets.iter().take(SUPPORT_HUMAN_ROW_LIMIT) {
            let Some(line) = support_ticket_line(ticket) else {
                return invalid_support_response();
            };
            output.push_str("- ");
            output.push_str(line.as_str());
            output.push('\n');
        }
        if tickets.len() > SUPPORT_HUMAN_ROW_LIMIT {
            output.push_str(
                format!(
                    "Showing first {SUPPORT_HUMAN_ROW_LIMIT} of {} tickets. Use filters or a smaller --limit to narrow the page.\n",
                    tickets.len()
                )
                .as_str(),
            );
        }
    }

    match cursor {
        Some(Some((time, id))) => {
            output.push_str("Next page: set --cursor-time ");
            output.push_str(time.as_str());
            output.push_str(" --cursor-id ");
            output.push_str(id);
            output.push_str(
                " on the same command; keep --pagination cursor, --limit, and active filters unchanged.\n",
            );
            output.push_str("Retry: rerun that same command; the rows above remain visible.\n");
        }
        Some(None) => output.push_str("End of support ticket history.\n"),
        None => {}
    }
    output.push_str("Next: ");
    output.push_str(next.as_str());
    output.push('\n');
    output
}

/// Builds one privacy-bounded support-ticket detail summary.
fn support_detail_summary(value: &serde_json::Value) -> Option<String> {
    let ticket_id = field(value, "ticket_id")?;
    let status = required_support_field(value, "status", 64)?;
    let category = required_support_field(value, "category", 64)?;
    let title = bounded_display_text(field(value, "title")?, 120)?;
    let created_at = bounded_support_timestamp(field(value, "created_at")?)?;
    if !is_support_ticket_id(ticket_id) {
        return None;
    }
    let mut output = format!(
        "Support ticket {ticket_id} {status}\nCategory: {category}\nTitle: {title}\nCreated: {created_at}\n"
    );
    if let OptionalDisplayField::Present(project_id) =
        optional_display_field(value, "project_id", 64)?
    {
        output.push_str("Project: ");
        output.push_str(project_id.as_str());
        output.push('\n');
    }
    if let OptionalDisplayField::Present(scope) = support_scope_suffix(value)? {
        output.push_str("Scope: ");
        output.push_str(scope.as_str());
        output.push('\n');
    }
    if let Some(next) = field(value, "next").and_then(|value| bounded_display_text(value, 240)) {
        output.push_str("Next: ");
        output.push_str(next.as_str());
        output.push('\n');
    }
    Some(output)
}

/// Builds one bounded lifecycle result and verifies the requested status won.
fn support_lifecycle_summary(
    value: &serde_json::Value,
    expected: crate::SupportTicketLifecycleStatus,
) -> Option<String> {
    if field(value, "status")? != expected.as_str() {
        return None;
    }
    support_detail_summary(value)
}

/// Formats one support-ticket list row without description or diagnostics.
fn support_ticket_line(value: &serde_json::Value) -> Option<String> {
    let ticket_id = field(value, "ticket_id")?;
    let status = required_support_field(value, "status", 64)?;
    let category = required_support_field(value, "category", 64)?;
    let title = bounded_display_text(field(value, "title")?, 120)?;
    let created_at = bounded_support_timestamp(field(value, "created_at")?)?;
    if !is_support_ticket_id(ticket_id) {
        return None;
    }
    let mut output = format!("{ticket_id} {status} {category} {title} created={created_at}");
    append_optional_support_field(&mut output, "project", value, "project_id", 64)?;
    append_optional_support_field(&mut output, "source", value, "source", 32)?;
    if let OptionalDisplayField::Present(scope) = support_scope_suffix(value)? {
        output.push(' ');
        output.push_str(scope.as_str());
    }
    Some(output)
}

/// Builds release/environment scope only when at least one field is present.
fn support_scope_suffix(value: &serde_json::Value) -> Option<OptionalDisplayField> {
    let release = optional_display_field(value, "release", 120)?;
    let environment = optional_display_field(value, "environment", 120)?;
    match (release, environment) {
        (OptionalDisplayField::Missing, OptionalDisplayField::Missing) => {
            Some(OptionalDisplayField::Missing)
        }
        (release, environment) => Some(OptionalDisplayField::Present(format!(
            "[{} / {}]",
            support_field_or(&release, "unknown release"),
            support_field_or(&environment, "unknown environment")
        ))),
    }
}

/// Returns the present support field or a fixed fallback.
const fn support_field_or<'a>(field: &'a OptionalDisplayField, fallback: &'a str) -> &'a str {
    match field {
        OptionalDisplayField::Missing => fallback,
        OptionalDisplayField::Present(value) => value.as_str(),
    }
}

/// Returns one required bounded, control-safe support field.
fn required_support_field(value: &serde_json::Value, key: &str, limit: usize) -> Option<String> {
    bounded_display_text(field(value, key)?, limit)
}

/// Returns one bounded UTC RFC3339 timestamp for human output.
fn bounded_support_timestamp(value: &str) -> Option<String> {
    if value.chars().count() > SUPPORT_TIMESTAMP_LIMIT || !is_rfc3339_utc(value) {
        None
    } else {
        Some(value.to_owned())
    }
}

/// Returns one optional bounded, control-safe support field.
fn optional_display_field(
    value: &serde_json::Value,
    key: &str,
    limit: usize,
) -> Option<OptionalDisplayField> {
    match value.get(key) {
        None | Some(serde_json::Value::Null) => Some(OptionalDisplayField::Missing),
        Some(serde_json::Value::String(value)) => {
            bounded_display_text(value.as_str(), limit).map(OptionalDisplayField::Present)
        }
        Some(_) => None,
    }
}

/// Appends one optional bounded support field.
fn append_optional_support_field(
    output: &mut String,
    label: &str,
    value: &serde_json::Value,
    key: &str,
    limit: usize,
) -> Option<()> {
    if let OptionalDisplayField::Present(field) = optional_display_field(value, key, limit)? {
        output.push(' ');
        output.push_str(label);
        output.push('=');
        output.push_str(field.as_str());
    }
    Some(())
}

/// Validates one public next-action object without rendering it.
fn validate_next_action(value: &serde_json::Value) -> Option<()> {
    let code = field(value, "code")?;
    let target = field(value, "target")?;
    (!code.is_empty() && !target.is_empty()).then_some(())
}

/// Collapses and bounds one human-facing server string.
fn bounded_display_text(value: &str, limit: usize) -> Option<String> {
    if value.chars().any(char::is_control) {
        return None;
    }
    let normalized = value.split_whitespace().collect::<Vec<_>>().join(" ");
    if normalized.is_empty() {
        return None;
    }
    let mut chars = normalized.chars();
    let mut output = chars.by_ref().take(limit).collect::<String>();
    if chars.next().is_some() {
        output.push_str("...");
    }
    Some(output)
}

/// Returns value-safe recovery for malformed support success responses.
fn invalid_support_response() -> String {
    String::from(
        "Support response could not be rendered safely.\nNext: retry the same command with --json and inspect the public response shape.\n",
    )
}

/// Returns list items from either real bare API arrays or legacy wrapper objects.
fn list_items<'a>(
    value: &'a serde_json::Value,
    wrapper_key: &str,
) -> Option<&'a [serde_json::Value]> {
    if let Some(items) = value.as_array() {
        Some(items.as_slice())
    } else {
        value.get(wrapper_key)?.as_array().map(Vec::as_slice)
    }
}

/// Builds a titled list summary from an array response.
fn list_summary(
    title: &str,
    items: &[serde_json::Value],
    line_builder: fn(&serde_json::Value) -> Option<String>,
) -> Option<String> {
    let mut output = format!("{title} ({})\n", items.len());
    if items.is_empty() {
        output.push_str(empty_list_message(title).as_str());
        return Some(output);
    }
    for item in items {
        output.push_str("- ");
        output.push_str(line_builder(item)?.as_str());
        output.push('\n');
    }
    Some(output)
}

/// Where page views live, since they are trace spans rather than product actions.
const PAGE_VIEW_NOTE: &str = "Page views are trace spans, not actions. Count them with logbrew \
analytics overview and read one visit with logbrew read trace <trace_id>.\n";

/// Builds an empty-state message for list responses.
fn empty_list_message(title: &str) -> String {
    format!(
        "No {} found.\nNext: widen filters or check --release/--environment.\n",
        title.to_ascii_lowercase()
    )
}

/// Builds cursor-paginated output without clearing prior pages.
fn cursor_list_summary(
    title: &str,
    history_name: &str,
    wrapper_key: &str,
    cursor_id_key: &str,
    value: &serde_json::Value,
    line_builder: fn(&serde_json::Value) -> Option<String>,
    page_note: Option<CursorPageNote>,
) -> String {
    let Some(items) = value.get(wrapper_key).and_then(serde_json::Value::as_array) else {
        return invalid_cursor_message(title);
    };
    let Some(next_cursor) = value.get("next_cursor") else {
        return invalid_cursor_message(title);
    };
    let cursor = if next_cursor.is_null() {
        None
    } else {
        let Some(time) = field(next_cursor, "time") else {
            return invalid_cursor_message(title);
        };
        let Some(id) = field(next_cursor, cursor_id_key) else {
            return invalid_cursor_message(title);
        };
        if !is_rfc3339_utc(time) || !is_cursor_id(cursor_id_key, id) {
            return invalid_cursor_message(title);
        }
        Some((time, id))
    };

    let mut output = format!("{title} ({})\n", items.len());
    if items.is_empty() {
        output
            .push_str(format!("No {} found on this page.\n", title.to_ascii_lowercase()).as_str());
    } else {
        for item in items {
            let Some(line) = line_builder(item) else {
                return invalid_cursor_message(title);
            };
            output.push_str("- ");
            output.push_str(line.as_str());
            output.push('\n');
        }
    }
    if let Some(build_note) = page_note {
        let Some(note) = build_note(value, items.len(), cursor.is_some()) else {
            return invalid_cursor_message(title);
        };
        output.push_str(note.as_str());
    }

    let Some((time, id)) = cursor else {
        output.push_str(format!("End of {history_name} history.\n").as_str());
        return output;
    };
    output.push_str("Next page: set --cursor-time ");
    output.push_str(time);
    output.push_str(" --cursor-id ");
    output.push_str(id);
    output.push_str(
        " on the same command; keep --pagination cursor, --limit, and active filters unchanged.\n",
    );
    output.push_str("Retry: rerun that same command; the rows above remain visible.\n");
    output
}

/// Validates the endpoint-specific cursor identifier.
fn is_cursor_id(key: &str, value: &str) -> bool {
    match key {
        "id" => is_uuid(value),
        "trace_id" => {
            value.len() == 32
                && value.bytes().all(|byte| byte.is_ascii_hexdigit())
                && value.bytes().any(|byte| byte != b'0')
        }
        _ => false,
    }
}

/// Builds a value-safe recovery when a cursor response violates its public shape.
fn invalid_cursor_message(title: &str) -> String {
    format!(
        "{title} response could not be rendered safely.\nNext: retry the same command with --json and inspect next_cursor.\n",
    )
}

/// Builds a value-safe recovery for a malformed non-cursor list response.
fn invalid_list_message(title: &str) -> String {
    format!(
        "{title} response could not be rendered safely.\nNext: retry the same command with --json and inspect the public response shape.\n",
    )
}

/// Formats one log list item.
fn log_line(value: &serde_json::Value) -> Option<String> {
    let message = field(value, "message")?;
    let mut output = String::new();
    if let Some(severity) = display_severity(value) {
        output.push_str(&severity);
        output.push(' ');
    }
    output.push_str(message);
    append_labeled_field(&mut output, "service", value, "service_name");
    append_labeled_field(&mut output, "trace", value, "trace_id");
    output.push_str(release_environment_suffix(value).as_str());
    Some(output)
}

/// Formats one issue list item.
fn issue_line(value: &serde_json::Value) -> Option<String> {
    let id = field(value, "id")?;
    let status = field(value, "status")?;
    let mut output = format!("{id} {status}");
    if let Some(severity) = display_severity(value) {
        output.push(' ');
        output.push_str(&severity);
    }
    append_labeled_field(&mut output, "priority", value, "priority");
    if let Some(title) = field(value, "title") {
        output.push(' ');
        output.push_str(title);
    }
    if let Some(occurrences) = int_field(value, "occurrence_count") {
        output.push_str(" occurrences=");
        output.push_str(occurrences.to_string().as_str());
    }
    output.push_str(affected_users_label(value).as_str());
    append_labeled_field(&mut output, "last_seen", value, "last_seen_at");
    append_labeled_field(&mut output, "service", value, "service_name");
    append_labeled_field(&mut output, "trace", value, "trace_id");
    if let Some(assignee) = crate::issue_triage::assignee_label(value) {
        output.push_str(" assignee=");
        output.push_str(&assignee);
    }
    output.push_str(release_environment_suffix(value).as_str());
    Some(output)
}

/// Shows how many users an issue reached: `users=5` when every occurrence names a user,
/// `users=2+` when some do not, and `users=unknown` when no occurrence does.
fn affected_users_label(value: &serde_json::Value) -> String {
    let Some(impact) = value.get("user_impact") else {
        return String::new();
    };
    let known = impact
        .get("known_affected_users")
        .and_then(serde_json::Value::as_u64);
    match (
        impact.get("status").and_then(serde_json::Value::as_str),
        known,
    ) {
        (Some("complete"), Some(users)) => format!(" users={users}"),
        (Some("partial"), Some(users)) => format!(" users={users}+"),
        (Some("not_captured" | "unavailable"), _) => String::from(" users=unknown"),
        _ => String::new(),
    }
}

/// Formats a cursor issue only when every bounded list field has the public type.
fn issue_cursor_line(value: &serde_json::Value) -> Option<String> {
    let id = field(value, "id")?;
    let status = field(value, "status")?;
    let (_severity, _title, _occurrences) = (
        field(value, "severity")?,
        field(value, "title")?,
        value.get("occurrence_count")?.as_u64()?,
    );
    let last_seen = field(value, "last_seen_at")?;
    if !is_uuid(id)
        || !matches!(status, "unresolved" | "resolved" | "archived" | "ignored")
        || !is_rfc3339_utc(last_seen)
    {
        return None;
    }
    issue_line(value)
}

/// Formats one action list item.
fn action_line(value: &serde_json::Value) -> Option<String> {
    let name = field(value, "name")?;
    let mut output = name.to_owned();
    if let Some(severity) = display_severity(value) {
        output.push(' ');
        output.push_str(&severity);
    }
    append_labeled_field(&mut output, "service", value, "service_name");
    append_labeled_field(&mut output, "user", value, "distinct_id");
    append_labeled_field(&mut output, "trace", value, "trace_id");
    output.push_str(release_environment_suffix(value).as_str());
    Some(output)
}

/// Formats one release list item.
fn release_line(value: &serde_json::Value) -> Option<String> {
    let release = field(value, "release")?;
    let environment = field(value, "environment")?;
    let logs = count_field(value, "log_count");
    let issues = count_field(value, "issue_count");
    let spans = count_field(value, "trace_span_count");
    let actions = count_field(value, "action_count");
    let mut output = format!("{release} {environment}");
    append_labeled_field(&mut output, "service", value, "service_name");
    output
        .push_str(format!(" logs={logs} issues={issues} spans={spans} actions={actions}").as_str());
    Some(output)
}

/// Formats one metric without rendering attributes or caller payloads.
fn metric_line(value: &serde_json::Value) -> Option<String> {
    let id = field(value, "id")?;
    let project_id = field(value, "project_id")?;
    let name = bounded_display_text(field(value, "name")?, 160)?;
    let kind = bounded_display_text(field(value, "kind")?, 32)?;
    let number = value.get("value")?.as_number()?;
    let occurred_at = field(value, "occurred_at")?;
    let service = bounded_display_text(field(value, "service_name")?, 120)?;
    let sdk_name = bounded_display_text(field(value, "sdk_name")?, 120)?;
    let sdk_version = bounded_display_text(field(value, "sdk_version")?, 64)?;
    let release = bounded_display_text(field(value, "release")?, 120)?;
    let environment = bounded_display_text(field(value, "environment")?, 120)?;
    if !is_uuid(id)
        || !is_uuid(project_id)
        || bounded_display_text(field(value, "event_id")?, 160).is_none()
        || !is_rfc3339_utc(occurred_at)
        || value.get("attributes").is_none()
    {
        return None;
    }
    let unit = optional_display_field(value, "unit", 64)?;
    let temporality = optional_display_field(value, "temporality", 32)?;
    let trace = optional_w3c_field(value, "trace_id", 32)?;
    let span = optional_w3c_field(value, "span_id", 16)?;
    let mut output = format!("{name} {kind} value={number}");
    append_optional_value(&mut output, "unit", &unit);
    append_optional_value(&mut output, "temporality", &temporality);
    output.push_str(" service=");
    output.push_str(service.as_str());
    append_optional_value(&mut output, "trace", &trace);
    append_optional_value(&mut output, "span", &span);
    output.push_str(" occurred=");
    output.push_str(occurred_at);
    output.push_str(" sdk=");
    output.push_str(sdk_name.as_str());
    output.push('@');
    output.push_str(sdk_version.as_str());
    output.push_str(format!(" [{release} / {environment}]").as_str());
    Some(output)
}

/// Returns one optional exact W3C identifier.
fn optional_w3c_field(
    value: &serde_json::Value,
    key: &str,
    width: usize,
) -> Option<OptionalDisplayField> {
    let field = optional_display_field(value, key, width)?;
    match &field {
        OptionalDisplayField::Missing => Some(field),
        OptionalDisplayField::Present(id)
            if id.len() == width
                && id.bytes().all(|byte| byte.is_ascii_hexdigit())
                && id.bytes().any(|byte| byte != b'0') =>
        {
            Some(field)
        }
        OptionalDisplayField::Present(_) => None,
    }
}

/// Appends one validated optional display value.
fn append_optional_value(output: &mut String, label: &str, field: &OptionalDisplayField) {
    if let OptionalDisplayField::Present(value) = field {
        output.push(' ');
        output.push_str(label);
        output.push('=');
        output.push_str(value.as_str());
    }
}

/// Formats one cursor trace only after validating its bounded public shape.
fn trace_cursor_line(value: &serde_json::Value) -> Option<String> {
    let trace_id = field(value, "trace_id")?;
    let name = bounded_display_text(field(value, "root_span_name")?, 160)?;
    let service = bounded_display_text(field(value, "root_service_name")?, 120)?;
    let operation = bounded_display_text(field(value, "root_operation")?, 120)?;
    let spans = value.get("span_count")?.as_u64()?;
    let errors = value.get("error_span_count")?.as_u64()?;
    let services = value.get("service_count")?.as_u64()?;
    let duration = value.get("duration_ms")?.as_i64()?;
    let started = field(value, "started_at")?;
    let next_action = value.get("next_action")?;
    if !is_cursor_id("trace_id", trace_id)
        || errors > spans
        || services > spans
        || duration < 0
        || !is_rfc3339_utc(started)
        || !exact_next_action(next_action, "inspect_trace", "trace_summary")
        || !valid_trace_arrays(value, services, service.as_str())
    {
        return None;
    }
    Some(format!(
        "{trace_id} {} {name} service={service} operation={operation} spans={spans} errors={errors} services={services} duration={duration}ms started={started}",
        if errors > 0 { "error" } else { "ok" }
    ))
}

/// Validates trace scope arrays without rendering extra values.
fn valid_trace_arrays(value: &serde_json::Value, service_count: u64, root_service: &str) -> bool {
    let Some(projects) = value
        .get("project_ids")
        .and_then(serde_json::Value::as_array)
    else {
        return false;
    };
    let Some(services) = value.get("services").and_then(serde_json::Value::as_array) else {
        return false;
    };
    !projects.is_empty()
        && projects
            .iter()
            .all(|item| item.as_str().is_some_and(is_uuid))
        && usize::try_from(service_count).ok() == Some(services.len())
        && services
            .iter()
            .any(|item| item.as_str() == Some(root_service))
        && ["services", "releases", "environments"]
            .into_iter()
            .all(|key| {
                value
                    .get(key)
                    .and_then(serde_json::Value::as_array)
                    .is_some_and(|items| {
                        items.iter().enumerate().all(|(index, item)| {
                            item.as_str().is_some_and(|text| {
                                !text.is_empty()
                                    && !text.chars().any(char::is_control)
                                    && !items[..index]
                                        .iter()
                                        .any(|prior| prior.as_str() == Some(text))
                            })
                        })
                    })
            })
}

/// Renders a validated page-level trace naming receipt.
fn trace_naming_quality_line(
    value: &serde_json::Value,
    item_count: usize,
    has_next: bool,
) -> Option<String> {
    let quality = value.get("naming_quality")?;
    if !has_exact_object_keys(
        quality,
        &[
            "evaluated_traces",
            "meaningful_name_traces",
            "generic_name_traces",
            "unmatched_route_traces",
            "generic_operation_traces",
            "truncated",
            "next_action",
        ],
    ) {
        return None;
    }
    let evaluated = quality.get("evaluated_traces")?.as_u64()?;
    let meaningful = quality.get("meaningful_name_traces")?.as_u64()?;
    let generic = quality.get("generic_name_traces")?.as_u64()?;
    let unmatched = quality.get("unmatched_route_traces")?.as_u64()?;
    let generic_operations = quality.get("generic_operation_traces")?.as_u64()?;
    let truncated = quality.get("truncated")?.as_bool()?;
    let (actual_generic, actual_unmatched, actual_generic_operations) = trace_name_quality(value)?;
    let attention = generic > 0 || unmatched > 0 || generic_operations > 0;
    let action = quality.get("next_action")?;
    if usize::try_from(evaluated).ok()? != item_count
        || meaningful.checked_add(generic)?.checked_add(unmatched)? != evaluated
        || generic_operations > evaluated
        || (generic, unmatched, generic_operations)
            != (actual_generic, actual_unmatched, actual_generic_operations)
        || truncated != has_next
        || attention == action.is_null()
        || attention && !exact_next_action(action, "improve_trace_naming", "sdk_configuration")
    {
        return None;
    }
    let mut output = format!(
        "Naming quality: evaluated={evaluated} meaningful={meaningful} generic={generic} unmatched={unmatched} generic_operations={generic_operations} truncated={truncated}\n"
    );
    if attention {
        output.push_str("Naming action: improve_trace_naming target=sdk_configuration\n");
    }
    Some(output)
}

/// Recomputes the public trace-name categories from exactly the returned rows.
fn trace_name_quality(value: &serde_json::Value) -> Option<(u64, u64, u64)> {
    let mut counts = (0_u64, 0_u64, 0_u64);
    for trace in value.get("traces")?.as_array()? {
        let name = field(trace, "root_span_name")?.trim();
        let operation = field(trace, "root_operation")?.trim();
        let capture_evidence = operation.starts_with("logbrew.");
        if name
            .split(|byte: char| !byte.is_ascii_alphanumeric())
            .any(|token| token.eq_ignore_ascii_case("unmatched"))
        {
            counts.1 = counts.1.checked_add(1)?;
        } else if capture_evidence
            || name.eq_ignore_ascii_case(operation)
            || ["span", "operation", "request", "task", "unknown", "unnamed"]
                .iter()
                .any(|value| name.eq_ignore_ascii_case(value))
        {
            counts.0 = counts.0.checked_add(1)?;
        }
        if capture_evidence
            || ["sdk.span", "span", "custom", "unknown"]
                .iter()
                .any(|value| operation.eq_ignore_ascii_case(value))
        {
            counts.2 = counts.2.checked_add(1)?;
        }
    }
    Some(counts)
}

/// Checks one exact stable next-action pair.
fn exact_next_action(value: &serde_json::Value, code: &str, target: &str) -> bool {
    has_exact_object_keys(value, &["code", "target"])
        && field(value, "code") == Some(code)
        && field(value, "target") == Some(target)
}

/// Builds a concise recent-trace list with a detail-read next step.
fn trace_list_summary(items: &[serde_json::Value]) -> Option<String> {
    let mut output = format!("Traces ({})\n", items.len());
    if items.is_empty() {
        output.push_str(
            "No traces found.\nNext: widen --project/--service/--release/--environment/--status/\
             --since/--min-duration-ms filters.\n",
        );
        return Some(output);
    }
    for item in items {
        output.push_str("- ");
        output.push_str(trace_list_line(item)?.as_str());
        output.push('\n');
    }
    output.push_str("Next: logbrew trace <trace_id> or logbrew explain trace <trace_id>\n");
    Some(output)
}

/// Formats one recent trace summary.
fn trace_list_line(value: &serde_json::Value) -> Option<String> {
    let trace_id = field(value, "trace_id")?;
    let errors = count_field(value, "error_span_count");
    let status = if value
        .get("error_span_count")
        .and_then(serde_json::Value::as_u64)
        .is_some_and(|count| count > 0)
    {
        "error"
    } else {
        "ok"
    };
    let mut output = format!("{trace_id} {status}");
    if let Some(name) = field(value, "root_span_name") {
        output.push(' ');
        output.push_str(name);
    }
    append_labeled_field(&mut output, "service", value, "root_service_name");
    append_labeled_field(&mut output, "operation", value, "root_operation");
    output.push_str(" spans=");
    output.push_str(count_field(value, "span_count").as_str());
    output.push_str(" errors=");
    output.push_str(errors.as_str());
    output.push_str(" services=");
    output.push_str(count_field(value, "service_count").as_str());
    output.push_str(" duration=");
    output.push_str(count_field(value, "duration_ms").as_str());
    output.push_str("ms");
    append_labeled_field(&mut output, "started", value, "started_at");
    Some(output)
}

/// Builds a single trace summary from bare API span arrays or wrapper objects.
fn trace_summary(value: &serde_json::Value, fallback_trace_id: &str) -> Option<String> {
    let (trace_id, context, spans) = trace_parts(value, fallback_trace_id)?;
    let mut output = format!(
        "Trace {trace_id} spans={}{}\n",
        spans.len(),
        context.map_or_else(String::new, release_environment_suffix)
    );
    append_span_names(&mut output, spans);
    if spans.is_empty() {
        output.push_str("Next: widen filters or check --release/--environment.\n");
    }
    Some(output)
}

/// Extracts trace identity, display context, and span rows from supported shapes.
fn trace_parts<'a>(
    value: &'a serde_json::Value,
    fallback_trace_id: &'a str,
) -> Option<(
    &'a str,
    Option<&'a serde_json::Value>,
    &'a [serde_json::Value],
)> {
    if let Some(trace) = value.get("trace") {
        let spans = trace
            .get("spans")
            .and_then(serde_json::Value::as_array)
            .map_or(&[][..], Vec::as_slice);
        let trace_id = field(trace, "trace_id")
            .or_else(|| spans.first().and_then(|span| field(span, "trace_id")))
            .unwrap_or(fallback_trace_id);
        let context = if release_environment_suffix(trace).is_empty() {
            spans.first()
        } else {
            Some(trace)
        };
        return Some((trace_id, context, spans));
    }

    let spans = value.as_array()?;
    let trace_id = spans
        .first()
        .and_then(|span| field(span, "trace_id"))
        .unwrap_or(fallback_trace_id);
    Some((trace_id, spans.first(), spans.as_slice()))
}

/// Appends the first span names to a trace summary.
fn append_span_names(output: &mut String, spans: &[serde_json::Value]) {
    let names = spans
        .iter()
        .filter_map(|span| field(span, "name"))
        .collect::<Vec<_>>();
    for name in names.iter().take(SPAN_SUMMARY_LIMIT) {
        output.push_str("- ");
        output.push_str(name);
        output.push('\n');
    }
    if names.len() > SPAN_SUMMARY_LIMIT {
        output.push_str("- ... ");
        output.push_str((names.len() - SPAN_SUMMARY_LIMIT).to_string().as_str());
        output.push_str(" more spans\n");
    }
}

/// Builds a single issue summary.
fn issue_detail_summary(value: &serde_json::Value) -> Option<String> {
    let issue = issue_value(value)?;
    let id = field(issue, "id")?;
    let status = field(issue, "status")?;
    let mut output = format!("Issue {id} {status}");
    if let Some(severity) = display_severity(issue) {
        output.push(' ');
        output.push_str(&severity);
    }
    append_labeled_field(&mut output, "trace", issue, "trace_id");
    output.push_str(release_environment_suffix(issue).as_str());
    output.push('\n');
    if let (Some(priority), Some(source)) =
        (field(issue, "priority"), field(issue, "priority_source"))
    {
        output.push_str(format!("Priority: {priority} ({source})\n").as_str());
    }
    if let Some(assignee) = crate::issue_triage::assignee_label(issue) {
        output.push_str(format!("Assignee: {assignee}\n").as_str());
    }
    if let Some(title) = field(issue, "title") {
        output.push_str("Title: ");
        output.push_str(title);
        output.push('\n');
    }
    if let Some(message) = field(issue, "message") {
        output.push_str("Message: ");
        output.push_str(message);
        output.push('\n');
    }
    if let Some(occurrences) = int_field(issue, "occurrence_count") {
        output.push_str("Occurrences: ");
        output.push_str(occurrences.to_string().as_str());
        output.push('\n');
    }
    if let Some(first_seen) = field(issue, "first_seen_at") {
        output.push_str("First seen: ");
        output.push_str(first_seen);
        output.push('\n');
    }
    if let Some(last_seen) = field(issue, "last_seen_at") {
        output.push_str("Last seen: ");
        output.push_str(last_seen);
        output.push('\n');
    }
    output.push_str("Next: ");
    output.push_str(issue_next_step(id, status).as_str());
    output.push('\n');
    Some(output)
}

/// Returns an issue object from either real bare API objects or legacy wrappers.
fn issue_value(value: &serde_json::Value) -> Option<&serde_json::Value> {
    value
        .get("issue")
        .or_else(|| value.as_object().map(|_| value))
}

/// Returns a string field value.
fn field<'a>(value: &'a serde_json::Value, name: &str) -> Option<&'a str> {
    value.get(name)?.as_str()
}

/// Returns the user-facing severity label, preferring canonical backend severity.
fn display_severity(value: &serde_json::Value) -> Option<std::borrow::Cow<'_, str>> {
    field(value, "severity")
        .or_else(|| field(value, "level"))
        .map(canonical_severity_label)
}

/// Maps SDK/runtime aliases to the public severity vocabulary for human output.
fn canonical_severity_label(value: &str) -> std::borrow::Cow<'_, str> {
    match value.to_ascii_lowercase().as_str() {
        "trace" | "debug" | "info" | "information" => std::borrow::Cow::Borrowed("info"),
        "warn" | "warning" => std::borrow::Cow::Borrowed("warning"),
        "error" | "err" => std::borrow::Cow::Borrowed("error"),
        "fatal" | "critical" => std::borrow::Cow::Borrowed("critical"),
        _ => std::borrow::Cow::Borrowed(value),
    }
}

/// Appends a compact labeled string field to an existing line.
fn append_labeled_field(
    output: &mut String,
    label: &str,
    value: &serde_json::Value,
    field_name: &str,
) {
    if let Some(field_value) = field(value, field_name) {
        output.push(' ');
        output.push_str(label);
        output.push('=');
        output.push_str(field_value);
    }
}

/// Returns a signed integer field value.
fn int_field(value: &serde_json::Value, name: &str) -> Option<i64> {
    value.get(name)?.as_i64()
}

/// Returns a numeric count field as display text.
fn count_field(value: &serde_json::Value, name: &str) -> String {
    value
        .get(name)
        .and_then(serde_json::Value::as_u64)
        .map_or_else(|| String::from("0"), |count| count.to_string())
}

/// Returns the next issue action for the current status.
fn issue_next_step(id: &str, status: &str) -> String {
    match status {
        "resolved" | "archived" | "ignored" => format!("logbrew reopen {id}"),
        _ => format!("logbrew resolve {id} or logbrew ignore {id}"),
    }
}

/// Builds an optional release/environment suffix.
fn release_environment_suffix(value: &serde_json::Value) -> String {
    let release = field(value, "release");
    let environment = field(value, "environment");
    match (release, environment) {
        (Some(release), Some(environment)) => format!(" [{release} / {environment}]"),
        (Some(release), None) => format!(" [{release}]"),
        (None, Some(environment)) => format!(" [{environment}]"),
        (None, None) => String::new(),
    }
}
