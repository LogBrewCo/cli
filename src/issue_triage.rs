//! `logbrew issues archive|resolve|reopen|priority|assign|unassign`: change one issue, or up to
//! 100 issues of one project in a single request. `logbrew issues assignees` lists who can be
//! assigned.
//!
//! `archive` takes one optional condition that reopens the issue by itself:
//! `--until escalating`, `--for <duration>`, `--events <count>`, or `--users <count>`.

use crate::ids::is_uuid;
use crate::{CliEnvironment, CliError, Command, ReadTarget, SetTarget};

/// Most issues one bulk request may name.
const MAX_ISSUES: usize = 100;
/// Largest `--events` or `--users` count.
const MAX_ARCHIVE_COUNT: u64 = 1_000_000;
/// Longest `--for` duration, in minutes (365 days).
const MAX_ARCHIVE_MINUTES: u64 = 365 * 24 * 60;

/// When an archived issue reopens by itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IssueArchiveCondition {
    /// `escalating`, `time`, `events`, or `users`.
    pub until: String,
    /// Duration such as `30m`, `24h`, or `7d`, for `time`.
    pub duration: Option<String>,
    /// Number of new events or users, for `events` or `users`.
    pub count: Option<u64>,
}

impl IssueArchiveCondition {
    /// The `archive` request object.
    #[must_use]
    pub fn body(&self) -> serde_json::Value {
        let mut body = serde_json::json!({ "until": self.until });
        if let Some(duration) = &self.duration {
            body["duration"] = duration.as_str().into();
        }
        if let Some(count) = self.count {
            body["count"] = count.into();
        }
        body
    }

    /// Parses one condition flag and its value.
    fn parse(flag: &str, value: Option<&str>) -> Option<Self> {
        let value = value?;
        let count = || whole_number(value).filter(|count| (1..=MAX_ARCHIVE_COUNT).contains(count));
        let (until, duration, count) = match flag {
            "--until" if value == "escalating" => ("escalating", None, None),
            "--for" if is_duration(value) => ("time", Some(value.to_owned()), None),
            "--events" => ("events", None, Some(count()?)),
            "--users" => ("users", None, Some(count()?)),
            _ => return None,
        };
        Some(Self {
            until: until.to_owned(),
            duration,
            count,
        })
    }
}

/// Whether `value` is a whole number of minutes, hours, or days from 1m to 365d.
fn is_duration(value: &str) -> bool {
    let Some((amount, unit)) = value.split_at_checked(value.len().saturating_sub(1)) else {
        return false;
    };
    let minutes = match unit {
        "m" => 1,
        "h" => 60,
        "d" => 24 * 60,
        _ => return false,
    };
    whole_number(amount)
        .and_then(|amount| amount.checked_mul(minutes))
        .is_some_and(|total| (1..=MAX_ARCHIVE_MINUTES).contains(&total))
}

/// A positive decimal number without sign or leading zero.
fn whole_number(value: &str) -> Option<u64> {
    (!value.starts_with('0')
        && !value.is_empty()
        && value.bytes().all(|byte| byte.is_ascii_digit()))
    .then(|| value.parse().ok())
    .flatten()
}

/// Status, priority, or assignee change for several issues of one project.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IssueBulkOptions {
    /// Project that owns every issue.
    pub project_id: String,
    /// Distinct issue IDs, in the order given.
    pub issue_ids: Vec<String>,
    /// New status: `archived`, `resolved`, or `unresolved`.
    pub status: Option<String>,
    /// New priority: `high`, `medium`, or `low`.
    pub priority: Option<String>,
    /// New assignee: a user ID, `me`, or `none`.
    pub assignee: Option<String>,
    /// How archived issues reopen by themselves.
    pub archive: Option<IssueArchiveCondition>,
}

/// Parses the closed grammar after `logbrew issues`.
///
/// # Errors
///
/// Returns [`CliError::InvalidIssueTriageCommand`] for any other form.
///
/// One issue without `--project` updates that issue. `--project` updates every named issue of
/// that project in one request and is required for more than one issue.
pub fn parse(args: &[String]) -> Result<Command, CliError> {
    parse_with_env(args, &CliEnvironment::empty())
}

/// Parses `logbrew issues` triage commands using default project resolution from `env`.
pub(crate) fn parse_with_env(args: &[String], env: &CliEnvironment) -> Result<Command, CliError> {
    let json = args.iter().filter(|arg| *arg == "--json").count();
    let mut words = args
        .iter()
        .map(String::as_str)
        .filter(|arg| *arg != "--json");
    let (status, priority, assignee) = match words.next() {
        Some("archive") => (Some("archived"), None, None),
        Some("resolve") => (Some("resolved"), None, None),
        Some("reopen") => (Some("unresolved"), None, None),
        Some("priority") => match words.next() {
            Some(level @ ("high" | "medium" | "low")) => (None, Some(level), None),
            _ => return Err(CliError::InvalidIssueTriageCommand),
        },
        Some("assign") => match words.next() {
            Some(user) if user == "me" || crate::ids::is_assignee_id(user) => {
                (None, None, Some(user))
            }
            _ => return Err(CliError::InvalidIssueTriageCommand),
        },
        Some("unassign") => (None, None, Some("none")),
        Some("assignees") => return parse_assignees(words, json, env),
        _ => return Err(CliError::InvalidIssueTriageCommand),
    };
    let mut project_id = None;
    let mut archive = None;
    let mut issue_ids: Vec<String> = Vec::new();
    while let Some(word) = words.next() {
        if let Some(value) = parse_project_flag(word, &mut words)? {
            if project_id.replace(value).is_some() {
                return Err(CliError::InvalidIssueTriageCommand);
            }
        } else if matches!(word, "--until" | "--for" | "--events" | "--users") {
            let condition = IssueArchiveCondition::parse(word, words.next());
            if status != Some("archived") || archive.is_some() || condition.is_none() {
                return Err(CliError::InvalidIssueTriageCommand);
            }
            archive = condition;
        } else if word.starts_with('-') || issue_ids.iter().any(|id| id.eq_ignore_ascii_case(word))
        {
            return Err(CliError::InvalidIssueTriageCommand);
        } else {
            issue_ids.push(word.to_owned());
        }
    }
    if json > 1 || issue_ids.is_empty() || issue_ids.len() > MAX_ISSUES {
        return Err(CliError::InvalidIssueTriageCommand);
    }
    let json = json == 1;
    let (status, priority, assignee) = (
        status.map(str::to_owned),
        priority.map(str::to_owned),
        assignee.map(str::to_ascii_lowercase),
    );
    let target = match (project_id, issue_ids.as_slice()) {
        (None, [id]) => {
            let id = id.clone();
            match (status, priority, assignee, archive) {
                (.., Some(archive)) => SetTarget::IssueArchive { id, archive },
                (Some(status), ..) => SetTarget::IssueStatus { id, status },
                (_, Some(priority), ..) => SetTarget::IssuePriority { id, priority },
                (_, _, assignee, None) => SetTarget::IssueAssignee {
                    id,
                    assignee: assignee.unwrap_or_default(),
                },
            }
        }
        (explicit_project, _) if issue_ids.iter().all(|id| is_uuid(id)) => {
            let project_id = match explicit_project {
                Some(project_id) => project_id,
                None => crate::default_project::resolve(env)?
                    .ok_or(CliError::InvalidIssueTriageCommand)?,
            };
            SetTarget::IssueBulk(IssueBulkOptions {
                project_id,
                issue_ids: issue_ids.iter().map(|id| id.to_ascii_lowercase()).collect(),
                status,
                priority,
                assignee,
                archive,
            })
        }
        _ => return Err(CliError::InvalidIssueTriageCommand),
    };
    Ok(Command::Set { target, json })
}

/// Parses `--project` or `--project-id` (separate or `=`-joined UUID) when `word` matches.
fn parse_project_flag<'a, I>(word: &str, words: &mut I) -> Result<Option<String>, CliError>
where
    I: Iterator<Item = &'a str>,
{
    let raw = if matches!(word, "--project" | "--project-id") {
        words.next()
    } else if let Some(value) = word
        .strip_prefix("--project=")
        .or_else(|| word.strip_prefix("--project-id="))
    {
        Some(value)
    } else {
        return Ok(None);
    };
    let project = raw
        .filter(|value| is_uuid(value))
        .ok_or(CliError::InvalidIssueTriageCommand)?;
    Ok(Some(project.to_ascii_lowercase()))
}

/// Parses `logbrew issues assignees [--project <project_id>] [--json]`.
fn parse_assignees<'a, I>(
    mut words: I,
    json: usize,
    env: &CliEnvironment,
) -> Result<Command, CliError>
where
    I: Iterator<Item = &'a str>,
{
    if json > 1 {
        return Err(CliError::InvalidIssueTriageCommand);
    }
    let project = match words.next() {
        Some(word) => {
            let value =
                parse_project_flag(word, &mut words)?.ok_or(CliError::InvalidIssueTriageCommand)?;
            if words.next().is_some() {
                return Err(CliError::InvalidIssueTriageCommand);
            }
            value
        }
        None => crate::default_project::resolve(env)?.ok_or(CliError::InvalidIssueTriageCommand)?,
    };
    Ok(Command::Read {
        target: ReadTarget::IssueAssignees(project),
        options: Box::default(),
        json: json == 1,
    })
}

/// Request body for a bulk update.
#[must_use]
pub fn request_body(options: &IssueBulkOptions) -> serde_json::Value {
    let mut body = serde_json::json!({
        "project_id": options.project_id,
        "issue_ids": options.issue_ids,
        "response_version": 2,
    });
    for (name, value) in [
        ("status", &options.status),
        ("priority", &options.priority),
        ("assignee", &options.assignee),
    ] {
        if let (Some(value), Some(object)) = (value, body.as_object_mut()) {
            let _previous = object.insert(name.to_owned(), serde_json::Value::from(value.as_str()));
        }
    }
    if let Some(archive) = &options.archive {
        body["archive"] = archive.body();
    }
    body
}

/// Human summary of a bulk update response, or `None` when its shape is not the contract.
#[must_use]
pub fn summary(value: &serde_json::Value) -> Option<String> {
    let project = value.get("project_id")?.as_str()?;
    let results = value.get("results")?.as_array()?;
    let mut counts = [0_usize; 3];
    let mut lines = String::new();
    for result in results {
        let id = result.get("issue_id")?.as_str()?;
        let outcome = result.get("outcome")?.as_str()?;
        let slot = ["updated", "unchanged", "not_found"]
            .iter()
            .position(|name| *name == outcome)?;
        counts[slot] += 1;
        lines.push_str(format!("  {id} {}", outcome.replace('_', " ")).as_str());
        if let Some(issue) = result.get("issue").filter(|issue| !issue.is_null()) {
            let status = issue.get("status")?.as_str()?;
            let priority = issue.get("priority")?.as_str()?;
            let assignee = assignee_label(issue)?;
            lines
                .push_str(format!(": {status}, priority {priority}, assignee {assignee}").as_str());
        }
        lines.push('\n');
    }
    let [updated, unchanged, not_found] = counts;
    Some(format!(
        "Project {project}: {updated} updated, {unchanged} unchanged, {not_found} not found.\n{lines}"
    ))
}

/// Human list of accounts that can be assigned, or `None` when its shape is not the contract.
#[must_use]
pub fn assignees_summary(value: &serde_json::Value) -> Option<String> {
    let project = value.get("project_id")?.as_str()?;
    let assignees = value.get("assignees")?.as_array()?;
    let mut output = format!("Assignees for project {project} ({})\n", assignees.len());
    for assignee in assignees {
        let (user_id, name, email) = account(assignee)?;
        let name = name.map(|name| format!("{name} ")).unwrap_or_default();
        let line = crate::http::terminal_safe(format!("{user_id} {name}<{email}>").as_str());
        output.push_str(format!("- {line}\n").as_str());
    }
    let teams = value.get("teams")?.as_array()?;
    output.push_str(format!("Teams ({})\n", teams.len()).as_str());
    for team in teams {
        let (team_id, slug, name) = team_parts(team)?;
        let line = crate::http::terminal_safe(format!("team:{team_id} #{slug} {name}").as_str());
        output.push_str(format!("- {line}\n").as_str());
    }
    Some(output)
}

/// Display label of an issue's assignee: name, else email, else user ID, or `unassigned`.
/// `None` when the issue has no `assignee` field or it is not the contract shape.
#[must_use]
pub fn assignee_label(issue: &serde_json::Value) -> Option<String> {
    let assignee = issue.get("assignee")?;
    if assignee.is_null() {
        return Some(String::from("unassigned"));
    }
    if assignee.get("type").and_then(serde_json::Value::as_str) == Some("team") {
        let (_team_id, slug, _name) = team_parts(assignee)?;
        return Some(crate::http::terminal_safe(format!("team #{slug}").as_str()));
    }
    let (user_id, name, email) = account(assignee)?;
    let label = [name.unwrap_or_default(), email]
        .into_iter()
        .find(|text| !text.trim().is_empty())
        .unwrap_or(user_id);
    Some(crate::http::terminal_safe(label))
}

/// How an archived issue reopens, as `, reopens ...`, or `None` when the shape is not the
/// contract.
#[must_use]
pub fn archive_label(archive: &serde_json::Value) -> Option<String> {
    let until = archive.get("until")?.as_str()?;
    let count = archive.get("count")?.as_u64();
    let reopen_at = archive.get("reopen_at")?.as_str();
    Some(match (until, count, reopen_at) {
        ("forever", None, None) => String::new(),
        ("escalating", Some(count), None) => {
            format!(", reopens when it escalates ({count} events in 1 hour)")
        }
        ("time", None, Some(at)) if crate::time::is_rfc3339_utc(at) => format!(", reopens at {at}"),
        ("events", Some(count), None) => format!(", reopens after {count} more events"),
        ("users", Some(count), None) => format!(", reopens after {count} more users"),
        _ => return None,
    })
}

/// Team ID, slug, and name of one team object.
pub(crate) fn team_parts(value: &serde_json::Value) -> Option<(&str, &str, &str)> {
    let team_id = value.get("team_id")?.as_str().filter(|id| is_uuid(id))?;
    Some((
        team_id,
        value.get("slug")?.as_str()?,
        value.get("name")?.as_str()?,
    ))
}

/// User ID, optional name, and email of one account object.
fn account(value: &serde_json::Value) -> Option<(&str, Option<&str>, &str)> {
    let user_id = value.get("user_id")?.as_str().filter(|id| is_uuid(id))?;
    let name = value.get("name")?;
    let name = if name.is_null() {
        None
    } else {
        Some(name.as_str()?)
    };
    Some((user_id, name, value.get("email")?.as_str()?))
}
