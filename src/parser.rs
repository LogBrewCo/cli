//! CLI command grammar.

mod analytics;
mod explain;
mod help_topics;
mod issue_shortcuts;
mod log_shortcuts;
mod native_debug;
mod operations;
mod project;
mod read;
mod support;
mod trace_reads;
mod watch;

use analytics::parse_analytics;
use help_topics::{
    command_shaped_help_topic, contains_help_flag, ensure_no_help_positionals, help_command,
    help_topic, is_direct_filter_help_alias, is_help_flag, parse_help, parse_help_alias,
    parse_literal_help, positional_args, validate_help_flags,
};
use issue_shortcuts::{
    is_issue_status_action_alias, parse_bare_issue_status_shortcut, parse_issue_status_shortcut,
    parse_status_first_issue_id_shortcut,
};
use log_shortcuts::literal_log_search_separator_index;
use operations::parse_operations;
use support::parse_support;
use watch::parse_watch;

use crate::flags::{FlagScope, normalize_status, parse_flags};
use crate::ids::{is_pasted_detail_id, is_trace_id, is_uuid};
use crate::{
    BillingTier, CliEnvironment, CliError, Command, HelpTopic, ISSUE_STATUS_ARGUMENT_NEXT_STEP,
    ReadTarget, SetTarget, auth_namespace, issue_ownership, issue_triage,
};
use explain::{parse_explain, parse_investigate};
use native_debug::parse_native_debug_artifacts;
use project::{parse_project, parse_setup_create_project};
use read::{
    has_issue_id_candidate, has_status_first_issue_resource_candidate, is_known_issue_status,
    is_log_search_shortcut, is_read_verb, log_search_shortcut_label, parse_pasted_detail_id,
    parse_read, parse_read_resource, parse_read_verb, parse_search_shortcut,
    parse_status_first_issue_read,
};

/// Standard next step for malformed help invocations.
const HELP_NEXT_STEP: &str = "run logbrew --help";
/// Recovery hint for users who type trace terminology as a top-level command.
const TRACE_COMMAND_NEXT_STEP: &str =
    "use logbrew trace <trace_id> or logbrew explain trace <trace_id>";
/// Valid resources for live watch.
const WATCH_RESOURCE_NEXT_STEP: &str = "choose logs, issues, actions, or omit a resource";
/// Valid resources for state mutation.
const SET_RESOURCE_NEXT_STEP: &str = "choose issue";
/// # Errors
/// Returns [`CliError`] if the command grammar is invalid.
pub fn parse_command<I, S>(args: I) -> Result<Command, CliError>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    parse_command_with_env(args, &CliEnvironment::empty())
}

/// Parses command-line arguments and resolves the default project from `env`
/// when a project-scoped command omits `--project`.
///
/// # Errors
/// Returns [`CliError`] if the command grammar is invalid or if the resolved
/// default project value is malformed or conflicting.
pub fn parse_command_with_env<I, S>(args: I, env: &CliEnvironment) -> Result<Command, CliError>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let values = args
        .into_iter()
        .map(|arg| arg.as_ref().to_owned())
        .collect::<Vec<_>>();
    parse_invocation(&values, env, false)
}

pub(super) fn parse_invocation(
    values: &[String],
    env: &CliEnvironment,
    agent: bool,
) -> Result<Command, CliError> {
    let command = parse_values(values, env, agent)?;
    apply_default_project_to_read(command, env)
}

/// Applies the resolved default project to read commands that accept optional `--project`,
/// while preserving explicit flags and read-key single-project scope.
fn apply_default_project_to_read(
    command: Command,
    env: &CliEnvironment,
) -> Result<Command, CliError> {
    let Command::Read {
        target,
        mut options,
        json,
    } = command
    else {
        return Ok(command);
    };
    let supports_default_project = matches!(
        target,
        ReadTarget::Logs
            | ReadTarget::Issues
            | ReadTarget::Actions
            | ReadTarget::Releases
            | ReadTarget::Metrics
            | ReadTarget::Traces
            | ReadTarget::Trace(_)
    );
    if supports_default_project
        && options.project.is_none()
        && !env
            .token
            .as_deref()
            .is_some_and(crate::auth::token_is_project_read_key)
    {
        options.project = crate::default_project::resolve(env)?;
    }
    Ok(Command::Read {
        target,
        options,
        json,
    })
}

/// Parses a collected argument slice.
fn parse_values(values: &[String], env: &CliEnvironment, agent: bool) -> Result<Command, CliError> {
    let args = values.get(1..).ok_or(CliError::UnknownCommand)?;
    let Some((head, tail)) = args.split_first() else {
        return Ok(Command::Help {
            topic: HelpTopic::Root,
            json: false,
        });
    };
    if is_help_flag(head) {
        validate_help_flags(tail)?;
        ensure_no_help_positionals(positional_args(tail).as_slice())?;
        return Ok(help_command(HelpTopic::Root, tail));
    }
    if head == "--json" {
        return parse_global_json(values, tail, env, agent);
    }
    if is_version_flag(head) {
        return parse_version(tail);
    }
    if head.starts_with('-') {
        return Err(unknown_flag(head, HELP_NEXT_STEP));
    }
    if head == "help" {
        return parse_help(tail);
    }
    if let Some(command) = parse_literal_help(head, tail)? {
        return Ok(command);
    }
    if is_setup_alias(head) && tail.iter().any(|arg| arg == "--create-project") {
        return parse_setup_create_project(tail);
    }
    if contains_help_flag(tail) && literal_log_search_separator_index(head, tail).is_none() {
        validate_help_flags(tail)?;
        if let Some(topic) = command_shaped_help_topic(head, tail) {
            return Ok(help_command(topic, tail));
        }
        return Ok(help_command(help_topic(head, tail)?, tail));
    }
    match head.as_str() {
        "login" => parse_login(tail),
        "logout" => parse_logout(tail),
        alias if is_setup_alias(alias) => parse_setup(tail),
        "status" | "health" | "ping" => parse_status(tail),
        "whoami" | "me" => parse_whoami(tail),
        "doctor" => parse_doctor(tail, env),
        "version" => parse_version(tail),
        "account" if tail.first().is_some_and(|arg| arg == "usage") => parse_usage(&tail[1..]),
        alias if auth_namespace::is_namespace(alias) => auth_namespace::parse(tail),
        alias if auth_namespace::is_help_alias(alias) => parse_help_alias(HelpTopic::Auth, tail),
        "json" | "output" => parse_help_alias(HelpTopic::Json, tail),
        alias if is_examples_help_alias(alias) => parse_help_alias(HelpTopic::Examples, tail),
        alias if is_project_help_alias(alias) => parse_project(tail, agent),
        "mcp" => parse_mcp(tail, agent),
        "usage" | "local" | "billing" | "operations" => parse_service_command(head, tail),
        "support" => parse_support(tail),
        "investigate" => parse_investigate(tail),
        "debug-artifacts" => parse_native_debug_artifacts(tail, env),
        "analytics" => parse_analytics(tail, env),
        alias if is_direct_filter_help_alias(alias) => parse_help_alias(HelpTopic::Read, tail),
        "read" => parse_read(tail),
        alias if is_read_verb(alias) => parse_read_verb(alias, tail),
        status if is_known_issue_status(status) && has_issue_id_candidate(tail) => {
            parse_status_first_issue_id_shortcut(status, tail)
        }
        status
            if is_known_issue_status(status) && has_status_first_issue_resource_candidate(tail) =>
        {
            parse_status_first_issue_read(status, tail)
        }
        status if is_known_issue_status(status) => parse_bare_issue_status_shortcut(status, tail),
        alias if is_log_search_shortcut(alias) => {
            parse_search_shortcut(log_search_shortcut_label(alias), tail)
        }
        "log" => parse_read_resource("logs", tail),
        "release" => parse_read_resource("releases", tail),
        alias if matches!(alias, "trace" | "span") && !has_position_candidate(tail) => {
            parse_help_alias(HelpTopic::ReadTrace, tail)
        }
        alias if matches!(alias, "traces" | "spans") && has_trace_id_candidate(tail) => {
            parse_read_resource("trace", tail)
        }
        "traces" | "spans" => parse_read_resource("traces", tail),
        "issues" if is_issue_triage_action(tail) => issue_triage::parse_with_env(tail, env),
        "issues" if issue_ownership::is_command(tail) => issue_ownership::parse_with_env(tail, env),
        "inbox" => issue_ownership::parse_inbox(tail),
        "logs" if issue_ownership::is_log_rule(tail) => issue_ownership::parse_log_rule(tail),
        "logs" | "issues" | "errors" | "error" | "exceptions" | "exception" | "actions"
        | "events" | "event" | "action" | "releases" | "metrics" | "metric" | "trace" | "issue" => {
            parse_read_resource(head, tail)
        }
        "span" if has_position_candidate(tail) => parse_read_resource("trace", tail),
        "resolve" | "close" | "ignore" | "reopen" => parse_issue_status_shortcut(head, tail),
        alias if is_watch_command_alias(alias) => parse_watch(tail),
        "explain" => parse_explain(tail, env),
        "deploy" => crate::deployment::parse_with_env(tail, env),
        "set" => parse_set(tail),
        id if is_pasted_detail_id(id) => parse_pasted_detail_id(id, tail),
        _ => Err(unknown_command(head)),
    }
}

/// Restricts public UUID inputs to lowercase dashed canonical form.
fn is_canonical_lower_uuid(value: &str) -> bool {
    value.len() == 36
        && value.bytes().enumerate().all(|(index, byte)| {
            matches!(index, 8 | 13 | 18 | 23) && byte == b'-'
                || !matches!(index, 8 | 13 | 18 | 23)
                    && (byte.is_ascii_digit() || matches!(byte, b'a'..=b'f'))
        })
}

/// Parses a leading global `--json` flag.
fn parse_global_json(
    values: &[String],
    tail: &[String],
    env: &CliEnvironment,
    agent: bool,
) -> Result<Command, CliError> {
    if global_json_tail_has_duplicate(tail) {
        return Err(CliError::DuplicateFlag {
            flag: "--json",
            next: "use --json once",
        });
    }
    if tail.is_empty() {
        return Ok(Command::Help {
            topic: HelpTopic::Root,
            json: true,
        });
    }

    let mut normalized = Vec::with_capacity(values.len());
    if let Some(program) = values.first() {
        normalized.push(program.clone());
    }
    normalized.extend(tail.iter().cloned());
    normalized.push(String::from("--json"));
    parse_values(normalized.as_slice(), env, agent)
}

/// Returns whether a global JSON command also contains a JSON mode flag.
fn global_json_tail_has_duplicate(tail: &[String]) -> bool {
    if !tail.iter().any(|arg| arg == "--json") {
        return false;
    }
    let Some((command, rest)) = tail.split_first() else {
        return false;
    };
    let Some(separator_index) = literal_log_search_separator_index(command, rest) else {
        return true;
    };
    rest[..separator_index].iter().any(|arg| arg == "--json")
}
/// Builds an unknown-resource error with command-specific recovery guidance.
fn unknown_resource(resource: &str, next: &'static str) -> CliError {
    CliError::UnknownResource {
        resource: resource.to_owned(),
        next,
    }
}

/// Builds an unknown-flag error with command-specific recovery guidance.
fn unknown_flag(flag: &str, next: &'static str) -> CliError {
    CliError::UnknownFlag {
        flag: flag.to_owned(),
        next,
    }
}

/// Builds an unknown-command error with typo recovery guidance when available.
fn unknown_command(command: &str) -> CliError {
    CliError::UnknownCommandName {
        command: command.to_owned(),
        next: unknown_command_next_step(command),
    }
}

/// Returns a next step for common command typos.
fn unknown_command_next_step(command: &str) -> &'static str {
    match command {
        "logg" | "lgs" => "did you mean logbrew logs?",
        "action" | "event" | "events" => "did you mean logbrew actions?",
        "releaze" | "rels" => "did you mean logbrew releases?",
        "statuz" | "stats" => "did you mean logbrew status?",
        "error" | "errors" | "exception" | "exceptions" => "did you mean logbrew issues?",
        "trace" | "traces" | "span" | "spans" => TRACE_COMMAND_NEXT_STEP,
        "env" | "environment" | "environments" => {
            "use --environment <environment> with logs, issues, actions, releases, or traces"
        }
        alias if auth_namespace::is_help_alias(alias) => "run logbrew help auth",
        _ => HELP_NEXT_STEP,
    }
}

/// Returns whether a word should land on status/health help.
fn is_status_help_alias(value: &str) -> bool {
    matches!(value, "status" | "health" | "ping" | "doctor")
}

/// Returns whether a word should land on example-oriented help.
fn is_examples_help_alias(value: &str) -> bool {
    matches!(
        value,
        "example" | "examples" | "sample" | "samples" | "recipe" | "recipes"
    )
}

/// Returns whether a word should run the non-mutating setup plan.
fn is_setup_alias(value: &str) -> bool {
    matches!(value, "setup" | "init" | "install" | "configure" | "sdk")
}

/// Returns whether a word should land on backend-owned project setup help.
fn is_project_help_alias(value: &str) -> bool {
    matches!(value, "project" | "projects")
}

/// Returns whether a word should use the live watch placeholder flow.
fn is_watch_command_alias(value: &str) -> bool {
    matches!(value, "watch" | "tail" | "follow" | "stream")
}

/// Returns whether a value is a version flag.
fn is_version_flag(value: &str) -> bool {
    matches!(value, "--version" | "-V")
}

/// Parses `login`.
fn parse_login(args: &[String]) -> Result<Command, CliError> {
    let flags = parse_flags(args, FlagScope::Login)?;
    let json = flags.is_json();
    Ok(Command::Login {
        provider: flags.login_provider(),
        open_browser: flags.should_open_browser() && !json,
        json,
    })
}

/// Parses `logout`.
fn parse_logout(args: &[String]) -> Result<Command, CliError> {
    let flags = parse_flags(args, FlagScope::Logout)?;
    Ok(Command::Logout {
        json: flags.is_json(),
    })
}

/// Parses `setup`.
fn parse_setup(args: &[String]) -> Result<Command, CliError> {
    if args.iter().any(|arg| arg == "--create-project") {
        return parse_setup_create_project(args);
    }
    let (mut mcp, mut sample_data, mut project_id, mut rest) = (false, false, None, Vec::new());
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        let value = match arg.as_str() {
            "--mcp" if !mcp => {
                mcp = true;
                continue;
            }
            "--sample-data" if !sample_data => {
                sample_data = true;
                continue;
            }
            "--project" | "--project-id" => args.next().map(String::as_str),
            other => {
                let value = other
                    .strip_prefix("--project=")
                    .or_else(|| other.strip_prefix("--project-id="));
                if value.is_none() {
                    rest.push(arg.clone());
                    continue;
                }
                value
            }
        };
        match value {
            Some(value) if project_id.is_none() && is_uuid(value) => {
                project_id = Some(value.to_owned());
            }
            _ => {
                return Err(CliError::MissingFlagValue {
                    flag: "--project",
                    next: "use --project once with a project UUID from logbrew projects",
                });
            }
        }
    }
    let flags = parse_flags(rest.as_slice(), FlagScope::Setup)?;
    Ok(Command::Setup {
        auto: flags.is_auto(),
        yes: flags.skip_prompts(),
        json: flags.is_json(),
        mcp,
        project_id,
        sample_data,
    })
}

/// Takes an inline or following flag value without reflecting invalid input.
fn flag_value<'a>(
    args: &'a [String],
    index: &mut usize,
    inline: Option<&'a str>,
) -> Option<&'a str> {
    if let Some(value) = inline {
        return Some(value);
    }
    *index += 1;
    args.get(*index)
        .map(String::as_str)
        .filter(|value| !value.starts_with('-'))
}

/// Parses `status`.
fn parse_status(args: &[String]) -> Result<Command, CliError> {
    let flags = parse_flags(args, FlagScope::Status)?;
    Ok(Command::Status {
        json: flags.is_json(),
    })
}

/// Parses an authenticated account identity read.
fn parse_whoami(args: &[String]) -> Result<Command, CliError> {
    let flags = parse_flags(args, FlagScope::WhoAmI)?;
    Ok(Command::WhoAmI {
        json: flags.is_json(),
    })
}

/// Parses `logbrew local [--port <port>] [--json] [--quiet]`.
fn parse_local(args: &[String]) -> Result<Command, CliError> {
    let mut port: Option<u16> = None;
    let mut json = false;
    let mut quiet = false;
    let mut index = 0;

    while let Some(arg) = args.get(index) {
        if let Some(value) = arg.strip_prefix("--port=") {
            set_local_port(&mut port, value)?;
            index += 1;
            continue;
        }
        match arg.as_str() {
            "--port" => {
                let Some(value) = args.get(index + 1) else {
                    return Err(CliError::InvalidLocalCommand);
                };
                set_local_port(&mut port, value.as_str())?;
                index += 2;
            }
            "--json" if !json => {
                json = true;
                index += 1;
            }
            "--quiet" if !quiet => {
                quiet = true;
                index += 1;
            }
            _ => return Err(CliError::InvalidLocalCommand),
        }
    }

    Ok(Command::Local {
        options: crate::LocalOptions {
            port: port.unwrap_or(crate::DEFAULT_LOCAL_PORT),
            quiet,
        },
        json,
    })
}

/// Validates and sets a single TCP port for `logbrew local`.
fn set_local_port(port: &mut Option<u16>, value: &str) -> Result<(), CliError> {
    if port.is_some() || value.is_empty() || !value.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(CliError::InvalidLocalCommand);
    }
    let parsed = value
        .parse::<u16>()
        .map_err(|_| CliError::InvalidLocalCommand)?;
    *port = Some(parsed);
    Ok(())
}

/// Maximum distinct `--project` filters accepted by `logbrew mcp serve`.
const MCP_SERVE_PROJECT_LIMIT: usize = 50;

/// Parses the closed MCP command grammar (`install`, `serve`, `grants`, and `revoke`).
fn parse_mcp(args: &[String], agent: bool) -> Result<Command, CliError> {
    if args.first().is_some_and(|arg| arg == "serve") {
        return parse_mcp_serve(&args[1..]);
    }
    match move_leading_json_to_tail(args).as_slice() {
        [action, tail @ ..] if action == "install" => parse_mcp_install(tail, agent),
        [action] if action == "grants" => Ok(Command::McpGrants { json: false }),
        [action, flag] if action == "grants" && flag == "--json" => {
            Ok(Command::McpGrants { json: true })
        }
        [action, tail @ ..] if action == "revoke" => {
            let ([grant_id], json) =
                confirmed_ids(tail, agent, "mcp revoke", CliError::InvalidMcpCommand)?;
            Ok(Command::McpRevoke { grant_id, json })
        }
        _ => Err(CliError::InvalidMcpCommand),
    }
}

fn confirmed_ids<const N: usize>(
    args: &[String],
    agent: bool,
    command: &str,
    invalid: CliError,
) -> Result<([String; N], bool), CliError> {
    let values = args
        .iter()
        .map(String::as_str)
        .filter(|arg| *arg != "--json")
        .collect::<Vec<_>>();
    let json_count = args.len() - values.len();
    let (ids, confirmed) = match values.as_slice() {
        [ids @ .., "--yes"] => (ids, true),
        ids => (ids, false),
    };
    let Ok(ids) = <[&str; N]>::try_from(ids) else {
        return Err(invalid);
    };
    if json_count > 1 || !ids.iter().all(|id| is_uuid(id)) || (!confirmed && !agent) {
        return Err(invalid);
    }
    if !confirmed {
        return Err(CliError::ConfirmationRequired {
            next: format!("run logbrew {command} {} --yes", ids.join(" ")),
        });
    }
    Ok((ids.map(str::to_ascii_lowercase), json_count == 1))
}

/// Parses `logbrew mcp install [--client <name>]... [--dry-run] [--yes] [--json]`.
fn parse_mcp_install(args: &[String], agent: bool) -> Result<Command, CliError> {
    let mut clients = Vec::new();
    let mut dry_run = false;
    let mut yes = false;
    let mut json = false;
    let mut index = 0;

    while let Some(arg) = args.get(index) {
        if let Some(value) = arg.strip_prefix("--client=") {
            push_mcp_install_client(&mut clients, value)?;
            index += 1;
            continue;
        }
        match arg.as_str() {
            "--client" => {
                let Some(value) = args.get(index + 1) else {
                    return Err(CliError::InvalidMcpCommand);
                };
                push_mcp_install_client(&mut clients, value.as_str())?;
                index += 2;
            }
            "--dry-run" if !dry_run => {
                dry_run = true;
                index += 1;
            }
            "--yes" if !yes => {
                yes = true;
                index += 1;
            }
            "--json" if !json => {
                json = true;
                index += 1;
            }
            _ => return Err(CliError::InvalidMcpCommand),
        }
    }

    if agent && !yes && !dry_run {
        let mut next = String::from("run logbrew mcp install");
        for client in clients {
            next.push_str(" --client ");
            next.push_str(client.id());
        }
        next.push_str(" --yes");
        return Err(CliError::ConfirmationRequired { next });
    }
    Ok(Command::McpInstall {
        options: crate::McpInstallOptions {
            clients,
            dry_run,
            yes,
        },
        json,
    })
}

/// Validates and appends one unique MCP client target to `clients`.
fn push_mcp_install_client(
    clients: &mut Vec<crate::McpInstallClient>,
    value: &str,
) -> Result<(), CliError> {
    let Some(client) = crate::McpInstallClient::parse(value) else {
        return Err(CliError::InvalidMcpCommand);
    };
    if clients.contains(&client) {
        return Err(CliError::InvalidMcpCommand);
    }
    clients.push(client);
    Ok(())
}

/// Parses `logbrew mcp serve [--project <project_id>]... [--allow-write] [--url <api_url>]`.
fn parse_mcp_serve(args: &[String]) -> Result<Command, CliError> {
    let mut project_ids = Vec::new();
    let mut allow_write = false;
    let mut api_url: Option<String> = None;
    let mut index = 0;

    while let Some(arg) = args.get(index) {
        if let Some(value) = arg
            .strip_prefix("--project=")
            .or_else(|| arg.strip_prefix("--project-id="))
        {
            push_mcp_project_id(&mut project_ids, value)?;
            index += 1;
            continue;
        }
        if let Some(value) = arg.strip_prefix("--url=") {
            set_mcp_api_url(&mut api_url, value)?;
            index += 1;
            continue;
        }
        match arg.as_str() {
            "--project" | "--project-id" => {
                let Some(value) = args.get(index + 1) else {
                    return Err(CliError::InvalidMcpCommand);
                };
                push_mcp_project_id(&mut project_ids, value.as_str())?;
                index += 2;
            }
            "--url" => {
                let Some(value) = args.get(index + 1) else {
                    return Err(CliError::InvalidMcpCommand);
                };
                set_mcp_api_url(&mut api_url, value.as_str())?;
                index += 2;
            }
            "--allow-write" if !allow_write => {
                allow_write = true;
                index += 1;
            }
            _ => return Err(CliError::InvalidMcpCommand),
        }
    }

    Ok(Command::McpServe {
        options: crate::McpServeOptions {
            project_ids,
            allow_write,
            api_url,
        },
    })
}

/// Validates and appends one unique lowercase project UUID to `project_ids`.
fn push_mcp_project_id(project_ids: &mut Vec<String>, value: &str) -> Result<(), CliError> {
    if !is_uuid(value) || project_ids.len() >= MCP_SERVE_PROJECT_LIMIT {
        return Err(CliError::InvalidMcpCommand);
    }
    let normalized = value.to_ascii_lowercase();
    if project_ids.iter().any(|existing| existing == &normalized) {
        return Err(CliError::InvalidMcpCommand);
    }
    project_ids.push(normalized);
    Ok(())
}

/// Validates and sets a single API origin override for `logbrew mcp serve`.
fn set_mcp_api_url(api_url: &mut Option<String>, value: &str) -> Result<(), CliError> {
    if api_url.is_some() {
        return Err(CliError::InvalidMcpCommand);
    }
    let Some(origin) = crate::http::normalized_origin(value) else {
        return Err(CliError::InvalidMcpCommand);
    };
    *api_url = Some(origin);
    Ok(())
}

/// Returns whether `logbrew issues` continues with a change rather than a read.
fn is_issue_triage_action(args: &[String]) -> bool {
    args.iter()
        .find(|arg| *arg != "--json")
        .is_some_and(|action| {
            matches!(
                action.as_str(),
                "archive" | "resolve" | "reopen" | "priority" | "assign" | "unassign" | "assignees"
            )
        })
}

/// Parses top-level local collector and account-scoped namespaces.
fn parse_service_command(head: &str, args: &[String]) -> Result<Command, CliError> {
    match head {
        "local" => parse_local(args),
        "usage" => parse_usage(args),
        "operations" => parse_operations(args),
        _ => parse_billing(args),
    }
}

/// Parses the closed plan checkout and billing management grammar.
fn parse_billing(args: &[String]) -> Result<Command, CliError> {
    let normalized = move_leading_json_to_tail(args);
    let json_count = normalized.iter().filter(|value| *value == "--json").count();
    let values = normalized
        .iter()
        .map(String::as_str)
        .filter(|value| *value != "--json")
        .collect::<Vec<_>>();
    let tier = match values.as_slice() {
        _ if json_count > 1 => return Err(CliError::InvalidBillingCommand),
        ["upgrade", "pro"] => Some(BillingTier::Pro),
        ["upgrade", "business"] => Some(BillingTier::Business),
        ["portal"] => None,
        _ => return Err(CliError::InvalidBillingCommand),
    };
    Ok(Command::Billing {
        tier,
        json: json_count == 1,
    })
}

/// Parses the closed authenticated account-usage read grammar.
fn parse_usage(args: &[String]) -> Result<Command, CliError> {
    match args {
        [] => Ok(Command::Usage { json: false }),
        [flag] if flag == "--json" => Ok(Command::Usage { json: true }),
        _ => Err(CliError::InvalidUsageCommand),
    }
}

/// Parses bare status-compatible doctor or one strict project-scoped diagnostic.
fn parse_doctor(args: &[String], env: &CliEnvironment) -> Result<Command, CliError> {
    if args.iter().all(|arg| arg == "--json") {
        let json = parse_flags(args, FlagScope::Status)?.is_json();
        return Ok(crate::default_project::resolve(env)?.map_or(
            Command::Status { json },
            |project_id| Command::Doctor { project_id, json },
        ));
    }

    let mut project_id = None;
    let mut json = false;
    let mut index = 0;
    while let Some(argument) = args.get(index) {
        if let Some(value) = argument
            .strip_prefix("--project=")
            .or_else(|| argument.strip_prefix("--project-id="))
        {
            if project_id.is_some() || !is_uuid(value) {
                return Err(CliError::InvalidDoctorCommand);
            }
            project_id = Some(value.to_owned());
            index += 1;
            continue;
        }
        match argument.as_str() {
            "--json" if !json => json = true,
            "--project" | "--project-id" if project_id.is_none() => {
                index += 1;
                let Some(value) = args.get(index) else {
                    return Err(CliError::InvalidDoctorCommand);
                };
                if !is_uuid(value) {
                    return Err(CliError::InvalidDoctorCommand);
                }
                project_id = Some(value.clone());
            }
            _ => return Err(CliError::InvalidDoctorCommand),
        }
        index += 1;
    }

    project_id.map_or(Err(CliError::InvalidDoctorCommand), |project_id| {
        Ok(Command::Doctor { project_id, json })
    })
}

/// Parses `version`.
fn parse_version(args: &[String]) -> Result<Command, CliError> {
    let flags = parse_flags(args, FlagScope::Version)?;
    Ok(Command::Version {
        json: flags.is_json(),
    })
}

/// Takes one required positional argument and rejects flags in its place.
fn take_required_arg<'a>(
    args: &'a [String],
    argument: &'static str,
    next: &'static str,
) -> Result<(&'a str, &'a [String]), CliError> {
    let Some((value, rest)) = args.split_first() else {
        return Err(CliError::MissingArgument { argument, next });
    };
    if value.starts_with('-') {
        return Err(CliError::MissingArgument { argument, next });
    }
    Ok((value.as_str(), rest))
}

/// Moves a leading JSON flag behind required positional arguments.
fn move_leading_json_to_tail(args: &[String]) -> Vec<String> {
    if args.first().is_some_and(|arg| arg == "--json") {
        let mut normalized = Vec::with_capacity(args.len());
        normalized.extend(args[1..].iter().cloned());
        normalized.push(String::from("--json"));
        normalized
    } else {
        args.to_vec()
    }
}

/// Returns whether a command has a required positional candidate after `--json`.
fn has_position_candidate(args: &[String]) -> bool {
    move_leading_json_to_tail(args)
        .first()
        .is_some_and(|arg| !arg.starts_with('-'))
}

/// Returns whether args begin with an obvious copied trace id after optional `--json`.
fn has_trace_id_candidate(args: &[String]) -> bool {
    move_leading_json_to_tail(args)
        .first()
        .is_some_and(|arg| is_trace_id(arg))
}

/// Takes a required positional argument after tolerating a leading JSON flag.
fn take_required_position(
    args: &[String],
    argument: &'static str,
    next: &'static str,
) -> Result<(String, Vec<String>), CliError> {
    let normalized = move_leading_json_to_tail(args);
    let (value, rest) = take_required_arg(normalized.as_slice(), argument, next)?;
    Ok((value.to_owned(), rest.to_vec()))
}

/// Parses `set`.
fn parse_set(args: &[String]) -> Result<Command, CliError> {
    let (resource, rest) = take_required_position(args, "resource", SET_RESOURCE_NEXT_STEP)?;
    if resource != "issue" {
        return Err(unknown_resource(resource.as_str(), SET_RESOURCE_NEXT_STEP));
    }
    let (id, rest) = take_required_position(rest.as_slice(), "issue_id", "provide an issue id")?;
    let (status, tail) =
        take_required_position(rest.as_slice(), "status", ISSUE_STATUS_ARGUMENT_NEXT_STEP)?;
    let status = normalize_status(status.as_str())?;
    let flags = parse_flags(tail.as_slice(), FlagScope::Set)?;

    Ok(Command::Set {
        target: SetTarget::IssueStatus { id, status },
        json: flags.is_json(),
    })
}
