//! Common CLI flag parsing.

use crate::{
    ASSIGNEE_NEXT_STEP, CliError, ISSUE_STATUS_FILTER_NEXT_STEP, LoginProvider, ReadOptions,
};

/// Parsed common flags.
#[derive(Debug, Default)]
pub(crate) struct Flags {
    /// Output mode.
    output: OutputMode,
    /// Setup detection mode.
    setup: SetupDetection,
    /// Confirmation mode.
    confirmation: ConfirmationMode,
    /// Browser launch mode.
    browser: BrowserLaunch,
    /// OAuth provider selected for native browser login.
    login_provider: LoginProvider,
    /// Read endpoint filters.
    read: ReadOptions,
}

/// Target-specific vocabulary for the shared `--status` read flag.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ReadStatusKind {
    /// Grouped issue lifecycle status.
    Issue,
    /// Recent trace error status.
    Trace,
}

/// Command-specific flag policy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FlagScope {
    /// Browser login command.
    Login,
    /// Local logout command.
    Logout,
    /// SDK setup command.
    Setup,
    /// Local/API status command.
    Status,
    /// Authenticated account identity command.
    WhoAmI,
    /// Installed CLI version command.
    Version,
    /// Historical read commands.
    Read,
    /// Explanation command.
    Explain,
    /// State mutation command.
    Set,
    /// `resolve` issue shortcut.
    Resolve,
    /// `close` issue shortcut.
    Close,
    /// `ignore` issue shortcut.
    Ignore,
    /// `reopen` issue shortcut.
    Reopen,
    /// `resolved` issue status shortcut.
    StatusResolved,
    /// `closed` issue status shortcut.
    StatusClosed,
    /// `ignored` issue status shortcut.
    StatusIgnored,
    /// `open` issue status shortcut.
    StatusOpen,
    /// `unresolved` issue status shortcut.
    StatusUnresolved,
}

impl FlagScope {
    /// Returns the command name and matching help action shown in parse errors.
    const fn identity(self) -> (&'static str, &'static str) {
        match self {
            Self::Login => ("login", "run logbrew login --help"),
            Self::Logout => ("logout", "run logbrew logout --help"),
            Self::Setup => ("setup", "run logbrew setup --help"),
            Self::Status => ("status", "run logbrew status --help"),
            Self::WhoAmI => ("whoami", "run logbrew whoami --help"),
            Self::Version => ("version", "run logbrew version --help"),
            Self::Read => ("read", "run logbrew read --help"),
            Self::Explain => ("explain", "run logbrew explain --help"),
            Self::Set => ("set", "run logbrew set --help"),
            Self::Resolve => ("resolve", "run logbrew resolve --help"),
            Self::Close => ("close", "run logbrew close --help"),
            Self::Ignore => ("ignore", "run logbrew ignore --help"),
            Self::Reopen => ("reopen", "run logbrew reopen --help"),
            Self::StatusResolved => ("resolved", "run logbrew resolved --help"),
            Self::StatusClosed => ("closed", "run logbrew closed --help"),
            Self::StatusIgnored => ("ignored", "run logbrew ignored --help"),
            Self::StatusOpen => ("open", "run logbrew open --help"),
            Self::StatusUnresolved => ("unresolved", "run logbrew unresolved --help"),
        }
    }

    /// Returns command-specific help for unexpected positional arguments.
    fn unexpected_next(self, argument: &str) -> &'static str {
        match (self, argument) {
            (Self::Read, "trace-id") => "use --trace <trace_id> or --trace-id <trace_id>",
            (Self::Read, "trace" | "traces" | "span" | "spans") => {
                "use --trace <trace_id> or run logbrew trace <trace_id>"
            }
            (Self::Read, "env" | "environment") => {
                "use --environment <environment> or --env <environment>"
            }
            (Self::Read, "release") => "use --release <release>",
            (Self::Read, "project" | "project-id") => {
                "use --project <project_id> or --project-id <project_id>"
            }
            (Self::Read, "status") => ISSUE_STATUS_FILTER_NEXT_STEP,
            (Self::Read, "level" | "severity") => {
                "use --severity info, warning, error, or critical; --level is also accepted"
            }
            (Self::Read, "search") => "use --search <text>",
            (Self::Read, "user" | "distinct-id") => {
                "use --user <distinct_id> or --distinct-id <distinct_id>"
            }
            (Self::Read, "session" | "session-id") => {
                "use --session <session_id> or --session-id <session_id>"
            }
            (Self::Read, "name") => "use --name <name>",
            (Self::Read, "service" | "service-name") => {
                "use --service <service_name> or --service-name <service_name>"
            }
            (Self::Read, "since") => "use --since <duration>",
            (Self::Read, "until") => "use --until <RFC3339>",
            (Self::Read, "priority") => "use --priority high, medium, or low",
            (Self::Read, "assignee") => ASSIGNEE_NEXT_STEP,
            (Self::Read, "min-duration-ms") => {
                "use --min-duration-ms with a non-negative whole number"
            }
            (Self::Read, "pagination") => "use --pagination cursor",
            (Self::Read, "cursor-time" | "cursor-id") => {
                "use --cursor-time and --cursor-id together with --pagination cursor"
            }
            (Self::Read, "limit") => "use --limit with a positive whole number",
            (Self::Read, _) => "use --release <release> or run logbrew read --help",
            _ => self.identity().1,
        }
    }

    /// Returns whether a flag kind is allowed for this command.
    const fn allows(self, kind: FlagKind) -> bool {
        match kind {
            FlagKind::Json => true,
            FlagKind::Setup => matches!(self, Self::Setup),
            FlagKind::Login => matches!(self, Self::Login),
            FlagKind::ReadFilter => matches!(self, Self::Read),
        }
    }

    /// Builds an unsupported-flag parse error for this scope.
    fn unsupported(self, flag: &str) -> CliError {
        CliError::UnsupportedFlag {
            flag: flag.to_owned(),
            command: self.identity().0,
            next: self.identity().1,
        }
    }

    /// Builds an unknown-flag parse error for this scope.
    fn unknown_flag(self, flag: &str) -> CliError {
        CliError::UnknownFlag {
            flag: flag.to_owned(),
            next: self.identity().1,
        }
    }

    /// Builds an unexpected-argument parse error for this scope.
    fn unexpected_argument(self, argument: &str) -> CliError {
        CliError::UnexpectedArgument {
            argument: argument.to_owned(),
            command: self.identity().0,
            next: self.unexpected_next(argument),
        }
    }

    /// Rejects a flag if this scope does not support it.
    fn ensure_allows(self, kind: FlagKind, flag: &str) -> Result<(), CliError> {
        if self.allows(kind) {
            Ok(())
        } else {
            Err(self.unsupported(flag))
        }
    }
}

/// Known CLI flag categories.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FlagKind {
    /// Stable JSON output.
    Json,
    /// Setup-only behavior flags.
    Setup,
    /// Login-only behavior flags.
    Login,
    /// Historical read filter flags.
    ReadFilter,
}

impl Flags {
    /// Returns whether JSON output was requested.
    #[must_use]
    pub(crate) const fn is_json(&self) -> bool {
        self.output.is_json()
    }

    /// Returns whether automatic setup was requested.
    #[must_use]
    pub(crate) const fn is_auto(&self) -> bool {
        self.setup.is_auto()
    }

    /// Returns whether confirmation prompts should be skipped.
    #[must_use]
    pub(crate) const fn skip_prompts(&self) -> bool {
        self.confirmation.skip_prompts()
    }

    /// Returns whether the CLI should try to open a browser.
    #[must_use]
    pub(crate) const fn should_open_browser(&self) -> bool {
        self.browser.should_open()
    }

    /// Returns the selected native browser-login provider.
    #[must_use]
    pub(crate) const fn login_provider(&self) -> LoginProvider {
        self.login_provider
    }

    /// Consumes flag state into read endpoint options.
    #[must_use]
    pub(crate) fn into_read_options(self) -> ReadOptions {
        self.read
    }
}

/// Parses common CLI flags.
pub(crate) fn parse_flags(args: &[String], scope: FlagScope) -> Result<Flags, CliError> {
    parse_flags_with_status(args, scope, ReadStatusKind::Issue)
}

/// Parses trace-discovery flags with the trace-specific status vocabulary.
pub(crate) fn parse_trace_flags(args: &[String]) -> Result<Flags, CliError> {
    parse_flags_with_status(args, FlagScope::Read, ReadStatusKind::Trace)
}

/// Parses common CLI flags with target-specific read-status validation.
fn parse_flags_with_status(
    args: &[String],
    scope: FlagScope,
    status_kind: ReadStatusKind,
) -> Result<Flags, CliError> {
    let mut flags = Flags::default();
    let mut seen = Vec::new();
    let mut index = 0;

    while let Some(flag) = args.get(index) {
        parse_one_flag(
            flag.as_str(),
            args,
            &mut index,
            scope,
            status_kind,
            &mut flags,
            &mut seen,
        )?;
        index += 1;
    }

    Ok(flags)
}

/// Returns whether a bare positional is likely a forgotten read filter flag.
pub(crate) fn is_read_filter_word(value: &str) -> bool {
    matches!(
        value,
        "env"
            | "environment"
            | "release"
            | "project"
            | "project-id"
            | "trace"
            | "trace-id"
            | "traces"
            | "span"
            | "spans"
            | "status"
            | "severity"
            | "level"
            | "search"
            | "user"
            | "distinct-id"
            | "session"
            | "session-id"
            | "name"
            | "service"
            | "service-name"
            | "since"
            | "until"
            | "priority"
            | "assignee"
            | "min-duration-ms"
            | "pagination"
            | "cursor-time"
            | "cursor-id"
            | "limit"
    )
}

/// Parses one flag or positional argument.
fn parse_one_flag(
    flag: &str,
    args: &[String],
    index: &mut usize,
    scope: FlagScope,
    status_kind: ReadStatusKind,
    flags: &mut Flags,
    seen: &mut Vec<&'static str>,
) -> Result<(), CliError> {
    if parse_simple_flag(flag, scope, flags, seen)?
        || parse_login_provider(flag, args, index, scope, flags, seen)?
        || parse_read_filter(flag, args, index, scope, status_kind, flags, seen)?
    {
        return Ok(());
    }
    if let Some((name, _)) = flag.split_once('=')
        && is_simple_flag(name)
    {
        return Err(scope.unsupported(flag));
    }
    if flag.starts_with('-') {
        Err(scope.unknown_flag(flag))
    } else {
        Err(scope.unexpected_argument(flag))
    }
}

/// Parses the value-taking native login provider flag.
fn parse_login_provider(
    flag: &str,
    args: &[String],
    index: &mut usize,
    scope: FlagScope,
    flags: &mut Flags,
    seen: &mut Vec<&'static str>,
) -> Result<bool, CliError> {
    let (name, inline_value) = split_inline_value(flag);
    if name != "--provider" {
        return Ok(false);
    }
    scope.ensure_allows(FlagKind::Login, "--provider")?;
    mark_seen(seen, "--provider")?;
    let value = if let Some(value) = inline_value {
        take_inline_value(value, "--provider")?
    } else {
        *index += 1;
        take_value(args, *index, "--provider")?
    };
    flags.login_provider = value.parse()?;
    Ok(true)
}

/// Returns whether a flag is a valueless common flag.
pub(crate) fn is_simple_flag(flag: &str) -> bool {
    matches!(
        flag,
        "--json" | "--auto" | "--yes" | "--no-open" | "--device"
    )
}

/// Parses output, setup, confirmation, and login flags.
fn parse_simple_flag(
    flag: &str,
    scope: FlagScope,
    flags: &mut Flags,
    seen: &mut Vec<&'static str>,
) -> Result<bool, CliError> {
    match flag {
        "--json" => {
            scope.ensure_allows(FlagKind::Json, "--json")?;
            mark_seen(seen, "--json")?;
            flags.output = OutputMode::Json;
        }
        "--auto" => {
            scope.ensure_allows(FlagKind::Setup, "--auto")?;
            mark_seen(seen, "--auto")?;
            flags.setup = SetupDetection::Auto;
        }
        "--yes" => {
            scope.ensure_allows(FlagKind::Setup, "--yes")?;
            mark_seen(seen, "--yes")?;
            flags.confirmation = ConfirmationMode::Skip;
        }
        "--no-open" | "--device" => {
            let flag = if flag == "--device" {
                "--device"
            } else {
                "--no-open"
            };
            scope.ensure_allows(FlagKind::Login, flag)?;
            mark_seen(seen, flag)?;
            flags.browser = BrowserLaunch::PrintOnly;
        }
        _ => return Ok(false),
    }
    Ok(true)
}

/// Parses read filter flags.
fn parse_read_filter(
    flag: &str,
    args: &[String],
    index: &mut usize,
    scope: FlagScope,
    status_kind: ReadStatusKind,
    flags: &mut Flags,
    seen: &mut Vec<&'static str>,
) -> Result<bool, CliError> {
    let (flag, inline_value) = split_inline_value(flag);
    let Some(spec) = read_filter_spec(flag) else {
        return Ok(false);
    };
    let value = read_filter_value(args, index, scope, seen, spec, inline_value)?;
    apply_read_filter(&mut flags.read, spec.0, value, status_kind)?;
    Ok(true)
}

/// Field, canonical flag, and visible alias for one read filter.
type ReadFilterSpec = (ReadFilterKind, &'static str, &'static str);

/// Read option populated by a flag.
#[derive(Debug, Clone, Copy)]
enum ReadFilterKind {
    /// Action/event name filter.
    Name,
    /// Service name filter.
    Service,
    /// Relative or absolute time filter.
    Since,
    /// Exclusive RFC 3339 upper time bound.
    Until,
    /// Issue priority filter.
    Priority,
    /// Issue assignee filter.
    Assignee,
    /// Actor/distinct-id filter.
    User,
    /// Exact session filter.
    Session,
    /// Trace correlation filter.
    Trace,
    /// Log severity filter.
    Level,
    /// Log message search filter.
    Search,
    /// Project id filter.
    Project,
    /// Release filter.
    Release,
    /// Environment filter.
    Environment,
    /// Issue status filter.
    Status,
    /// Result limit filter.
    Limit,
    /// Minimum end-to-end trace duration filter.
    MinDuration,
    /// Explicit pagination mode.
    Pagination,
    /// Action continuation timestamp.
    CursorTime,
    /// Action continuation identifier.
    CursorId,
}

/// Resolves a raw flag name to read filter metadata.
fn read_filter_spec(flag: &str) -> Option<ReadFilterSpec> {
    let spec = match flag {
        "--name" => (ReadFilterKind::Name, "--name", "--name"),
        "--service" => (ReadFilterKind::Service, "--service", "--service"),
        "--service-name" => (ReadFilterKind::Service, "--service", "--service-name"),
        "--since" => (ReadFilterKind::Since, "--since", "--since"),
        "--until" => (ReadFilterKind::Until, "--until", "--until"),
        "--priority" => (ReadFilterKind::Priority, "--priority", "--priority"),
        "--assignee" => (ReadFilterKind::Assignee, "--assignee", "--assignee"),
        "--user" => (ReadFilterKind::User, "--user", "--user"),
        "--distinct-id" => (ReadFilterKind::User, "--user", "--distinct-id"),
        "--session" => (ReadFilterKind::Session, "--session", "--session"),
        "--session-id" => (ReadFilterKind::Session, "--session", "--session-id"),
        "--trace" => (ReadFilterKind::Trace, "--trace", "--trace"),
        "--trace-id" => (ReadFilterKind::Trace, "--trace", "--trace-id"),
        "--level" | "--severity" => (ReadFilterKind::Level, "--severity", "--severity"),
        "--search" => (ReadFilterKind::Search, "--search", "--search"),
        "--project" => (ReadFilterKind::Project, "--project", "--project"),
        "--project-id" => (ReadFilterKind::Project, "--project", "--project-id"),
        "--release" => (ReadFilterKind::Release, "--release", "--release"),
        "--environment" => (
            ReadFilterKind::Environment,
            "--environment",
            "--environment",
        ),
        "--env" => (ReadFilterKind::Environment, "--environment", "--env"),
        "--status" => (ReadFilterKind::Status, "--status", "--status"),
        "--limit" => (ReadFilterKind::Limit, "--limit", "--limit"),
        "--min-duration-ms" => (
            ReadFilterKind::MinDuration,
            "--min-duration-ms",
            "--min-duration-ms",
        ),
        "--pagination" => (ReadFilterKind::Pagination, "--pagination", "--pagination"),
        "--cursor-time" => (ReadFilterKind::CursorTime, "--cursor-time", "--cursor-time"),
        "--cursor-id" => (ReadFilterKind::CursorId, "--cursor-id", "--cursor-id"),
        _ => return None,
    };
    Some(spec)
}

/// Applies one parsed read filter value.
fn apply_read_filter(
    read: &mut ReadOptions,
    kind: ReadFilterKind,
    value: String,
    status_kind: ReadStatusKind,
) -> Result<(), CliError> {
    match kind {
        ReadFilterKind::Name => read.name = Some(value),
        ReadFilterKind::Service => read.service = Some(value),
        ReadFilterKind::Since => read.since = Some(value),
        ReadFilterKind::Until => read.until = Some(value),
        ReadFilterKind::Priority => read.priority = Some(normalize_priority(&value)?),
        ReadFilterKind::Assignee => read.assignee = Some(normalize_assignee(&value)?),
        ReadFilterKind::User => read.user = Some(value),
        ReadFilterKind::Session => read.session = Some(value),
        ReadFilterKind::Trace => read.trace = Some(value),
        ReadFilterKind::Level => read.level = Some(normalize_log_level(&value)?),
        ReadFilterKind::Search => read.search = Some(value),
        ReadFilterKind::Project => read.project = Some(validate_project_id(&value)?),
        ReadFilterKind::Release => read.release = Some(value),
        ReadFilterKind::Environment => read.environment = Some(value),
        ReadFilterKind::Status => {
            read.status = Some(match status_kind {
                ReadStatusKind::Issue => normalize_status(&value)?,
                ReadStatusKind::Trace => normalize_trace_status(&value)?,
            });
        }
        ReadFilterKind::Limit => read.limit = Some(validate_limit(&value)?),
        ReadFilterKind::MinDuration => {
            read.min_duration_ms = Some(validate_min_duration(&value)?);
        }
        ReadFilterKind::Pagination => read.pagination = Some(normalize_pagination(&value)?),
        ReadFilterKind::CursorTime => read.cursor_time = Some(value),
        ReadFilterKind::CursorId => read.cursor_id = Some(value),
    }
    Ok(())
}

/// Splits `--flag=value` while leaving ordinary flags untouched.
fn split_inline_value(flag: &str) -> (&str, Option<&str>) {
    flag.split_once('=')
        .map_or((flag, None), |(name, value)| (name, Some(value)))
}

/// Reads a value-taking read filter after validating policy and duplicates.
fn read_filter_value(
    args: &[String],
    index: &mut usize,
    scope: FlagScope,
    seen: &mut Vec<&'static str>,
    spec: ReadFilterSpec,
    inline_value: Option<&str>,
) -> Result<String, CliError> {
    let (kind, canonical_flag, visible_flag) = spec;
    scope.ensure_allows(FlagKind::ReadFilter, visible_flag)?;
    mark_seen(seen, canonical_flag)?;
    if let Some(value) = inline_value {
        return take_inline_value(value, visible_flag);
    }
    *index += 1;
    if matches!(kind, ReadFilterKind::MinDuration)
        && args.get(*index).is_some_and(|value| {
            value.strip_prefix('-').is_some_and(|digits| {
                !digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_digit())
            })
        })
    {
        return Ok(args[*index].clone());
    }
    take_value(args, *index, visible_flag)
}

/// Records a flag and rejects duplicate occurrences.
fn mark_seen(seen: &mut Vec<&'static str>, flag: &'static str) -> Result<(), CliError> {
    if seen.contains(&flag) {
        return Err(CliError::DuplicateFlag {
            flag,
            next: duplicate_flag_next(flag),
        });
    }
    seen.push(flag);
    Ok(())
}

/// Returns the next step for a duplicate flag.
fn duplicate_flag_next(flag: &'static str) -> &'static str {
    match flag {
        "--json" => "use --json once",
        "--auto" => "use --auto once",
        "--yes" => "use --yes once",
        "--no-open" => "use --no-open once",
        "--device" => "use --device once",
        "--provider" => "use --provider once",
        "--name" => "use --name once",
        "--service" => "use --service once",
        "--since" => "use --since once",
        "--until" => "use --until once",
        "--priority" => "use --priority once",
        "--assignee" => "use --assignee once",
        "--user" => "use --user once",
        "--session" => "use --session once",
        "--trace" => "use --trace once",
        "--severity" => "use --severity once",
        "--search" => "use --search once",
        "--project" => "use --project once",
        "--release" => "use --release once",
        "--environment" => "use --environment once",
        "--status" => "use --status once",
        "--limit" => "use --limit once",
        "--min-duration-ms" => "use --min-duration-ms once",
        "--pagination" => "use --pagination once",
        "--cursor-time" => "use --cursor-time once",
        "--cursor-id" => "use --cursor-id once",
        _ => "use the flag once",
    }
}

/// Normalizes human-friendly status aliases.
pub(crate) fn normalize_status(status: &str) -> Result<String, CliError> {
    match status.to_ascii_lowercase().as_str() {
        "open" | "unresolved" => Ok(String::from("unresolved")),
        "resolved" | "closed" => Ok(String::from("resolved")),
        "ignored" => Ok(String::from("ignored")),
        "archived" => Ok(String::from("archived")),
        other => Err(CliError::UnknownStatus(other.to_owned())),
    }
}

/// Normalizes an issue priority filter.
fn normalize_priority(priority: &str) -> Result<String, CliError> {
    match priority.to_ascii_lowercase().as_str() {
        level @ ("high" | "medium" | "low") => Ok(level.to_owned()),
        other => Err(CliError::UnknownPriority(other.to_owned())),
    }
}

/// Normalizes an issue assignee filter: `me`, `none`, `my_teams`, a user ID, or
/// `team:<team_id>`.
fn normalize_assignee(assignee: &str) -> Result<String, CliError> {
    let assignee = assignee.to_ascii_lowercase();
    if matches!(assignee.as_str(), "me" | "none" | "my_teams")
        || crate::ids::is_assignee_id(&assignee)
    {
        Ok(assignee)
    } else {
        Err(CliError::InvalidAssignee(assignee))
    }
}

/// Normalizes recent-trace status values.
fn normalize_trace_status(status: &str) -> Result<String, CliError> {
    match status.to_ascii_lowercase().as_str() {
        "error" => Ok(String::from("error")),
        "ok" => Ok(String::from("ok")),
        other => Err(CliError::UnknownTraceStatus(other.to_owned())),
    }
}

/// Normalizes human-friendly severity aliases.
pub(crate) fn normalize_log_level(level: &str) -> Result<String, CliError> {
    match level.to_ascii_lowercase().as_str() {
        "trace" | "debug" | "info" | "information" => Ok(String::from("info")),
        "warn" | "warning" => Ok(String::from("warning")),
        "error" | "err" => Ok(String::from("error")),
        "fatal" | "critical" => Ok(String::from("critical")),
        other => Err(CliError::UnknownLogLevel(other.to_owned())),
    }
}

/// Validates and lowercases a project UUID filter.
fn validate_project_id(project: &str) -> Result<String, CliError> {
    if crate::ids::is_uuid(project) {
        Ok(project.to_ascii_lowercase())
    } else {
        Err(CliError::InvalidProjectId)
    }
}

/// Validates a positive whole-number row limit.
fn validate_limit(limit: &str) -> Result<String, CliError> {
    let is_positive = limit.parse::<u32>().is_ok_and(|value| value > 0);
    if is_positive {
        Ok(limit.to_owned())
    } else {
        Err(CliError::InvalidLimit(limit.to_owned()))
    }
}

/// Validates a non-negative whole-number trace duration.
pub(crate) fn validate_min_duration(duration: &str) -> Result<String, CliError> {
    if !duration.is_empty()
        && duration.bytes().all(|byte| byte.is_ascii_digit())
        && duration.parse::<i64>().is_ok()
    {
        Ok(duration.to_owned())
    } else {
        Err(CliError::InvalidMinDuration(duration.to_owned()))
    }
}

/// Accepts only the deployed explicit action pagination mode.
fn normalize_pagination(pagination: &str) -> Result<String, CliError> {
    if pagination == "cursor" {
        Ok(String::from("cursor"))
    } else {
        Err(CliError::UnknownPagination)
    }
}

/// Takes a flag value from `args`.
fn take_value(args: &[String], index: usize, flag: &'static str) -> Result<String, CliError> {
    let value = args.get(index).ok_or_else(|| missing_flag_value(flag))?;
    if value.starts_with('-') {
        return Err(missing_flag_value(flag));
    }
    Ok(value.clone())
}

/// Takes a value from `--flag=value` syntax.
fn take_inline_value(value: &str, flag: &'static str) -> Result<String, CliError> {
    if value.is_empty() {
        return Err(missing_flag_value(flag));
    }
    Ok(value.to_owned())
}

/// Builds a parse error for flags that are missing values.
fn missing_flag_value(flag: &'static str) -> CliError {
    CliError::MissingFlagValue {
        flag,
        next: missing_flag_value_next(flag),
    }
}

/// Returns the next step for a flag missing its value.
fn missing_flag_value_next(flag: &'static str) -> &'static str {
    match flag {
        "--name" => "provide a value after --name",
        "--service" => "provide a value after --service",
        "--service-name" => "provide a value after --service-name",
        "--since" => "provide a value after --since",
        "--until" => "provide a value after --until",
        "--priority" => "provide a value after --priority",
        "--assignee" => "provide a value after --assignee",
        "--user" => "provide a value after --user",
        "--distinct-id" => "provide a value after --distinct-id",
        "--session" => "provide a value after --session",
        "--session-id" => "provide a value after --session-id",
        "--trace" => "provide a value after --trace",
        "--trace-id" => "provide a value after --trace-id",
        "--level" => "provide a value after --level",
        "--severity" => "provide a value after --severity",
        "--search" => "provide a value after --search",
        "--project" => "provide a value after --project",
        "--project-id" => "provide a value after --project-id",
        "--release" => "provide a value after --release",
        "--environment" => "provide a value after --environment",
        "--env" => "provide a value after --env",
        "--status" => "provide a value after --status",
        "--limit" => "provide a value after --limit",
        "--min-duration-ms" => "provide a value after --min-duration-ms",
        "--pagination" => "provide a value after --pagination",
        "--cursor-time" => "provide a value after --cursor-time",
        "--cursor-id" => "provide a value after --cursor-id",
        "--provider" => {
            "provide a provider your LogBrew server offers after --provider, such as github"
        }
        _ => "provide a value after the flag",
    }
}

/// Output mode selected by common flags.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum OutputMode {
    /// Human-readable output.
    #[default]
    Human,
    /// Machine-readable JSON output.
    Json,
}

impl OutputMode {
    /// Returns whether JSON output was requested.
    const fn is_json(self) -> bool {
        matches!(self, Self::Json)
    }
}

/// Setup detection mode selected by common flags.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum SetupDetection {
    /// Ask or infer without forced automatic setup.
    #[default]
    Manual,
    /// Automatically detect project setup.
    Auto,
}

impl SetupDetection {
    /// Returns whether automatic setup was requested.
    const fn is_auto(self) -> bool {
        matches!(self, Self::Auto)
    }
}

/// Confirmation behavior selected by common flags.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum ConfirmationMode {
    /// Prompt before changes.
    #[default]
    Prompt,
    /// Skip confirmation prompts.
    Skip,
}

impl ConfirmationMode {
    /// Returns whether confirmation prompts should be skipped.
    const fn skip_prompts(self) -> bool {
        matches!(self, Self::Skip)
    }
}

/// Browser launch behavior selected by common flags.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum BrowserLaunch {
    /// Open the login URL in a browser.
    #[default]
    Open,
    /// Sign in from another device with a printed link and code.
    PrintOnly,
}

impl BrowserLaunch {
    /// Returns whether the CLI should try to open a browser.
    const fn should_open(self) -> bool {
        matches!(self, Self::Open)
    }
}
