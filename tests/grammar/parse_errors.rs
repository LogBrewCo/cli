//! CLI parse error rendering tests.

use super::{TestResult, assert_human_error, assert_json_error, rendered_json_error};
use logbrew_cli::{CliError, parse_command};

#[test]
fn project_doctor_rejects_malformed_or_hostile_grammar_without_reflection() -> TestResult {
    for args in [
        &["logbrew", "doctor", "--project", "not-a-project", "--json"][..],
        &[
            "logbrew",
            "doctor",
            "--authorization=hostile-secret",
            "--json",
        ],
        &[
            "logbrew",
            "doctor",
            "--project",
            "123e4567-e89b-12d3-a456-426614174000",
            "hostile-secret\ncontrol",
            "--json",
        ],
    ] {
        let (body, text) = rendered_json_error(args)?;

        assert_eq!(body["error"], "invalid_doctor_command");
        assert_eq!(body["message"], "invalid project doctor command");
        assert_eq!(
            body["next"],
            "use logbrew doctor --project <project_id> with optional --json"
        );
        assert!(
            !text.contains("hostile-secret"),
            "invalid doctor input must not be echoed"
        );
        assert!(
            !text.contains("authorization"),
            "invalid doctor input must not be echoed"
        );
        assert!(
            !text.contains("not-a-project"),
            "invalid doctor input must not be echoed"
        );
    }
    Ok(())
}

#[test]
fn rejects_common_json_parse_errors_with_exact_recovery() -> TestResult {
    for (args, code, message, next) in [
        (
            &["logbrew", "logs", "--limit", "banana", "--json"][..],
            "invalid_limit",
            "invalid limit: banana",
            "use --limit with a positive whole number",
        ),
        (
            &["logbrew", "issues", "--status", "done", "--json"][..],
            "unknown_status",
            "unknown issue status: done",
            "use one of unresolved/open, resolved/closed, archived/ignored",
        ),
        (
            &["logbrew", "logs", "--release", "--json"][..],
            "missing_flag_value",
            "missing value for --release",
            "provide a value after --release",
        ),
        (
            &["logbrew", "logs", "--release", "-x", "--json"][..],
            "missing_flag_value",
            "missing value for --release",
            "provide a value after --release",
        ),
        (
            &["logbrew", "logs", "--release=", "--json"][..],
            "missing_flag_value",
            "missing value for --release",
            "provide a value after --release",
        ),
        (
            &["logbrew", "logs", "--env", "--json"][..],
            "missing_flag_value",
            "missing value for --env",
            "provide a value after --env",
        ),
        (
            &[
                "logbrew",
                "logs",
                "--release",
                "api@1",
                "--release",
                "api@2",
                "--json",
            ][..],
            "duplicate_flag",
            "duplicate flag: --release",
            "use --release once",
        ),
        (
            &[
                "logbrew",
                "logs",
                "--env",
                "production",
                "--environment",
                "staging",
                "--json",
            ][..],
            "duplicate_flag",
            "duplicate flag: --environment",
            "use --environment once",
        ),
        (
            &["logbrew", "status", "production", "--json"][..],
            "unexpected_argument",
            "unexpected argument for status: production",
            "run logbrew status --help",
        ),
        (
            &["logbrew", "releases", "--bogus", "--json"][..],
            "unknown_flag",
            "unknown flag: --bogus",
            "run logbrew read releases --help",
        ),
        (
            &["logbrew", "status", "--limit", "10", "--json"][..],
            "unsupported_flag",
            "unsupported flag for status: --limit",
            "run logbrew status --help",
        ),
        (
            &["logbrew", "logs", "--level", "urgent", "--json"][..],
            "unknown_log_level",
            "unknown log level: urgent",
            "use one of info, warning, error, critical",
        ),
        (
            &[
                "logbrew",
                "read",
                "issues",
                "--severity",
                "urgent",
                "--json",
            ][..],
            "unknown_log_level",
            "unknown log level: urgent",
            "use one of info, warning, error, critical",
        ),
        (
            &["logbrew", "issues", "--level", "panic", "--json"][..],
            "unknown_log_level",
            "unknown log level: panic",
            "use one of info, warning, error, critical",
        ),
    ] {
        assert_json_error(args, code, message, next)?;
    }
    Ok(())
}

#[test]
fn rejects_common_human_parse_errors_with_exact_recovery() -> TestResult {
    for (args, message, next) in [
        (
            &["logbrew", "issues", "--limit", "0"][..],
            "invalid limit: 0",
            "use --limit with a positive whole number",
        ),
        (
            &["logbrew", "set", "issue", "issue_123", "done"][..],
            "unknown issue status: done",
            "use one of unresolved/open, resolved/closed, archived/ignored",
        ),
        (
            &["logbrew", "inspect"][..],
            "unknown command: inspect",
            "run logbrew --help",
        ),
        (
            &[
                "logbrew",
                "actions",
                "--name",
                "--environment",
                "production",
            ][..],
            "missing value for --name",
            "provide a value after --name",
        ),
        (
            &["logbrew", "login", "--no-open", "--no-open"][..],
            "duplicate flag: --no-open",
            "use --no-open once",
        ),
        (
            &["logbrew", "login", "--device", "--device"][..],
            "duplicate flag: --device",
            "use --device once",
        ),
        (
            &["logbrew", "logs", "checkout@1"][..],
            "unexpected argument for read: checkout@1",
            "use --release <release> or run logbrew read --help",
        ),
        (
            &["logbrew", "search", "--"][..],
            "missing argument: search",
            "provide search text or run logbrew logs --help",
        ),
        (
            &["logbrew", "logs", "--"][..],
            "missing value for --search",
            "provide a value after --search",
        ),
        (
            &["logbrew", "explain", "trace", "--json"][..],
            "missing argument: trace_id",
            "provide a trace id",
        ),
        (
            &["logbrew", "logs", "--search", "--json"][..],
            "missing value for --search",
            "provide a value after --search",
        ),
        (
            &["logbrew", "logs", "--level", "panic"][..],
            "unknown log level: panic",
            "use one of info, warning, error, critical",
        ),
        (
            &[
                "logbrew",
                "read",
                "issue",
                "issue_123",
                "--release",
                "checkout@1.2.3",
            ][..],
            "unsupported flag for read issue: --release",
            "run logbrew read issue --help",
        ),
        (
            &["logbrew", "watch", "logs", "--auto"][..],
            "unsupported flag for watch: --auto",
            "run logbrew watch --help",
        ),
        (
            &["logbrew", "releases", "--bogus"][..],
            "unknown flag: --bogus",
            "run logbrew read releases --help",
        ),
    ] {
        assert_human_error(args, message, next)?;
    }
    Ok(())
}

#[test]
fn rejects_unknown_resources_with_command_specific_next_steps() -> TestResult {
    for (args, message, next) in [
        (
            &["logbrew", "read", "profiles", "--json"][..],
            "unknown resource: profiles",
            "choose one of logs, issues, actions, releases, metrics, traces, trace, issue",
        ),
        (
            &["logbrew", "watch", "traces", "--json"][..],
            "unknown resource: traces",
            "use logbrew traces for recent traces, or logbrew trace <trace_id> for one trace",
        ),
        (
            &["logbrew", "explain", "logs", "--json"][..],
            "unknown resource: logs",
            "choose issue, log, action, trace, span, release, or metric",
        ),
        (
            &["logbrew", "set", "release", "api@1", "resolved", "--json"][..],
            "unknown resource: release",
            "choose issue",
        ),
    ] {
        assert_json_error(args, "unknown_resource", message, next)?;
    }
    Ok(())
}

#[test]
fn suggests_obvious_top_level_command_typos_for_agents() -> TestResult {
    for (command, next) in [
        ("logg", "did you mean logbrew logs?"),
        ("releaze", "did you mean logbrew releases?"),
        ("statuz", "did you mean logbrew status?"),
    ] {
        assert_json_error(
            &["logbrew", command, "--json"],
            "unknown_command",
            format!("unknown command: {command}").as_str(),
            next,
        )?;
    }
    Ok(())
}

#[test]
fn rejects_top_level_flag_typos_as_flags() -> TestResult {
    for args in [
        &["logbrew", "--bogus", "--json"][..],
        &["logbrew", "--json=true", "status", "--json"][..],
    ] {
        assert_json_error(
            args,
            "unknown_flag",
            format!("unknown flag: {}", args[1]).as_str(),
            "run logbrew --help",
        )?;
    }
    Ok(())
}

#[test]
fn rejects_inline_values_on_simple_command_flags_with_command_help() {
    assert_eq!(
        parse_command(["logbrew", "logs", "--json=true", "--json"]),
        Err(CliError::UnsupportedFlag {
            flag: "--json=true".to_owned(),
            command: "read logs",
            next: "run logbrew read logs --help",
        })
    );
}

#[test]
fn keeps_earlier_flag_errors_before_later_unsupported_filter() -> TestResult {
    for (command, error_code, message, next) in [
        (
            "logs --release --status unresolved --json",
            "missing_flag_value",
            "missing value for --release",
            "provide a value after --release",
        ),
        (
            "logs --release= --status unresolved --json",
            "missing_flag_value",
            "missing value for --release",
            "provide a value after --release",
        ),
        (
            "logs --limit=banana --status unresolved --json",
            "invalid_limit",
            "invalid limit: banana",
            "use --limit with a positive whole number",
        ),
        (
            "logs --level panic --status unresolved --json",
            "unknown_log_level",
            "unknown log level: panic",
            "use one of info, warning, error, critical",
        ),
        (
            "issues --status done --level error --json",
            "unknown_status",
            "unknown issue status: done",
            "use one of unresolved/open, resolved/closed, archived/ignored",
        ),
        (
            "logs --project not-a-uuid --status unresolved --json",
            "invalid_project_id",
            "invalid project id",
            "use --project with a project UUID from logbrew projects",
        ),
        (
            "logs --json --json --status unresolved",
            "duplicate_flag",
            "duplicate flag: --json",
            "use --json once",
        ),
        (
            "logs --release checkout@1 --release checkout@2 --status unresolved --json",
            "duplicate_flag",
            "duplicate flag: --release",
            "use --release once",
        ),
        (
            "logs --env production --environment staging --status unresolved --json",
            "duplicate_flag",
            "duplicate flag: --environment",
            "use --environment once",
        ),
    ] {
        let args: Vec<&str> = std::iter::once("logbrew")
            .chain(command.split_whitespace())
            .collect();
        assert_json_error(&args, error_code, message, next)?;
    }
    Ok(())
}

#[test]
fn rejects_duplicate_json_with_agent_next_step() -> TestResult {
    for args in [
        &["logbrew", "--json", "status", "--json"][..],
        &["logbrew", "--json", "search", "--json", "--", "--timeout"],
        &["logbrew", "help", "logs", "--json", "--json"],
        &["logbrew", "logs", "--help", "--json", "--json"],
    ] {
        assert_json_error(
            args,
            "duplicate_flag",
            "duplicate flag: --json",
            "use --json once",
        )?;
    }
    Ok(())
}

#[test]
fn rejects_filter_words_after_read_shortcuts_with_specific_hints() -> TestResult {
    for (argument, expected_next) in [
        (
            "env",
            "use --environment <environment> or --env <environment>",
        ),
        (
            "environment",
            "use --environment <environment> or --env <environment>",
        ),
        ("release", "use --release <release>"),
        (
            "project",
            "use --project <project_id> or --project-id <project_id>",
        ),
        (
            "status",
            "use --status unresolved/open, --status resolved/closed, or --status archived/ignored",
        ),
        (
            "level",
            "use --severity info, warning, error, or critical; --level is also accepted",
        ),
        ("search", "use --search <text>"),
        (
            "user",
            "use --user <distinct_id> or --distinct-id <distinct_id>",
        ),
        ("name", "use --name <name>"),
        ("since", "use --since <duration>"),
        ("limit", "use --limit with a positive whole number"),
    ] {
        assert_json_error(
            &["logbrew", "logs", argument, "value", "--json"],
            "unexpected_argument",
            format!("unexpected argument for read: {argument}").as_str(),
            expected_next,
        )?;
    }
    for (args, argument, expected_next) in [
        (
            vec![
                "logbrew",
                "logs",
                "trace",
                "4bf92f3577b34da6a3ce929d0e0e4736",
                "--json",
            ],
            "trace",
            "use --trace <trace_id> or run logbrew trace <trace_id>",
        ),
        (
            vec!["logbrew", "logs", "checkout@1.2.3", "--json"],
            "checkout@1.2.3",
            "use --release <release> or run logbrew read --help",
        ),
        (
            vec![
                "logbrew",
                "logs",
                "--level",
                "error",
                "release",
                "checkout@1",
                "--json",
            ],
            "release",
            "use --release <release>",
        ),
        (
            vec![
                "logbrew",
                "logs",
                "error",
                "release",
                "checkout@1",
                "--json",
            ],
            "release",
            "use --release <release>",
        ),
        (
            vec!["logbrew", "issues", "release", "checkout@1", "--json"],
            "release",
            "use --release <release>",
        ),
        (
            vec![
                "logbrew",
                "open",
                "issues",
                "release",
                "checkout@1",
                "--json",
            ],
            "release",
            "use --release <release>",
        ),
        (
            vec![
                "logbrew",
                "read",
                "open",
                "issues",
                "release",
                "checkout@1",
                "--json",
            ],
            "release",
            "use --release <release>",
        ),
        (
            vec!["logbrew", "actions", "release", "checkout@1", "--json"],
            "release",
            "use --release <release>",
        ),
        (
            vec!["logbrew", "events", "env", "production", "--json"],
            "env",
            "use --environment <environment> or --env <environment>",
        ),
        (
            vec![
                "logbrew",
                "read",
                "action",
                "status",
                "unresolved",
                "--json",
            ],
            "status",
            "use --status unresolved/open, --status resolved/closed, or --status archived/ignored",
        ),
        (
            vec!["logbrew", "events", "trace-id", "trace_123", "--json"],
            "trace-id",
            "use --trace <trace_id> or --trace-id <trace_id>",
        ),
        (
            vec!["logbrew", "event", "name", "checkout_failed", "--json"],
            "name",
            "use --name <name>",
        ),
        (
            vec!["logbrew", "actions", "service", "checkout-api", "--json"],
            "service",
            "use --service <service_name> or --service-name <service_name>",
        ),
    ] {
        assert_json_error(
            &args,
            "unexpected_argument",
            format!("unexpected argument for read: {argument}").as_str(),
            expected_next,
        )?;
    }
    Ok(())
}

#[test]
fn rejects_flag_like_missing_read_ids_with_agent_next_steps() -> TestResult {
    for (args, message, next) in [
        (
            ["logbrew", "read", "trace", "--json"],
            "missing argument: trace_id",
            "provide a trace id",
        ),
        (
            ["logbrew", "read", "issue", "--json"],
            "missing argument: issue_id",
            "provide an issue id",
        ),
    ] {
        assert_json_error(&args, "missing_argument", message, next)?;
    }
    Ok(())
}

#[test]
fn rejects_missing_resources_with_command_specific_next_steps() -> TestResult {
    for (args, next) in [
        (
            &["logbrew", "read", "--json"][..],
            "choose one of logs, issues, actions, releases, metrics, traces, trace, issue",
        ),
        (
            &["logbrew", "explain", "--json"][..],
            "choose issue, log, action, trace, span, release, or metric",
        ),
        (&["logbrew", "set", "--json"][..], "choose issue"),
    ] {
        assert_json_error(args, "missing_argument", "missing argument: resource", next)?;
    }
    Ok(())
}

#[test]
fn rejects_missing_search_text_with_log_search_next_step() -> TestResult {
    for command in ["search", "find", "grep"] {
        assert_json_error(
            &["logbrew", command, "--json"],
            "missing_argument",
            format!("missing argument: {command}").as_str(),
            "provide search text or run logbrew logs --help",
        )?;
    }
    Ok(())
}

#[test]
fn rejects_flag_like_missing_set_fields_with_agent_next_steps() -> TestResult {
    for (args, message, next) in [
        (
            &["logbrew", "set", "issue", "--json"][..],
            "missing argument: issue_id",
            "provide an issue id",
        ),
        (
            &["logbrew", "set", "issue", "issue_123", "--json"][..],
            "missing argument: status",
            "provide one of unresolved/open, resolved/closed, archived/ignored",
        ),
    ] {
        assert_json_error(args, "missing_argument", message, next)?;
    }
    Ok(())
}

#[test]
fn rejects_read_filters_on_login_with_command_help_next_step() -> TestResult {
    for (args, message, next) in [
        (
            ["logbrew", "login", "--release", "api@1", "--json"],
            "unsupported flag for login: --release",
            "run logbrew login --help",
        ),
        (
            ["logbrew", "logout", "--release", "api@1", "--json"],
            "unsupported flag for logout: --release",
            "run logbrew logout --help",
        ),
    ] {
        assert_json_error(&args, "unsupported_flag", message, next)?;
    }
    Ok(())
}

#[test]
fn rejects_detail_filters_before_validating_list_only_values() -> TestResult {
    for (args, message, next) in [
        (
            &[
                "logbrew",
                "read",
                "trace",
                "4bf92f3577b34da6a3ce929d0e0e4736",
                "--limit",
                "0",
                "--json",
            ][..],
            "unsupported flag for read trace: --limit",
            "run logbrew read trace --help",
        ),
        (
            &[
                "logbrew",
                "4bf92f3577b34da6a3ce929d0e0e4736",
                "--limit",
                "0",
                "--json",
            ][..],
            "unsupported flag for read trace: --limit",
            "run logbrew read trace --help",
        ),
        (
            &[
                "logbrew",
                "read",
                "issue",
                "issue_123",
                "--status",
                "closed",
                "--json",
            ][..],
            "unsupported flag for read issue: --status",
            "run logbrew read issue --help",
        ),
        (
            &["logbrew", "issue_123", "--status", "closed", "--json"][..],
            "unsupported flag for read issue: --status",
            "run logbrew read issue --help",
        ),
        (
            &[
                "logbrew",
                "read",
                "trace",
                "4bf92f3577b34da6a3ce929d0e0e4736",
                "--service",
                "checkout-api",
                "--json",
            ][..],
            "unsupported flag for read trace: --service",
            "run logbrew read trace --help",
        ),
        (
            &[
                "logbrew",
                "read",
                "issue",
                "issue_123",
                "--service-name",
                "checkout-api",
                "--json",
            ][..],
            "unsupported flag for read issue: --service",
            "run logbrew read issue --help",
        ),
    ] {
        assert_json_error(args, "unsupported_flag", message, next)?;
    }
    Ok(())
}

#[test]
fn rejects_list_filters_that_target_cannot_apply() -> TestResult {
    for (args, message, next) in [
        (
            &["logbrew", "logs", "--status", "unresolved", "--json"][..],
            "unsupported flag for read logs: --status",
            "run logbrew read logs --help",
        ),
        (
            &["logbrew", "logs", "--status", "closed", "--json"][..],
            "unsupported flag for read logs: --status",
            "run logbrew read logs --help",
        ),
        (
            &["logbrew", "logs", "--name", "checkout_failed", "--json"][..],
            "unsupported flag for read logs: --name",
            "run logbrew read logs --help",
        ),
        (
            &["logbrew", "actions", "--status", "unresolved", "--json"][..],
            "unsupported flag for read actions: --status",
            "run logbrew read actions --help",
        ),
        (
            &["logbrew", "issues", "--search", "checkout", "--json"][..],
            "unsupported flag for read issues: --search",
            "run logbrew read issues --help",
        ),
        (
            &["logbrew", "releases", "--name", "checkout_failed", "--json"][..],
            "unsupported flag for read releases: --name",
            "run logbrew read releases --help",
        ),
        (
            &["logbrew", "releases", "--level", "panic", "--json"][..],
            "unsupported flag for read releases: --severity",
            "run logbrew read releases --help",
        ),
    ] {
        assert_json_error(args, "unsupported_flag", message, next)?;
    }
    Ok(())
}

#[test]
fn built_binary_validates_read_project_uuid_and_severity_before_auth() -> TestResult {
    for (args, expected_error, expected_next) in [
        (
            &[
                "read",
                "issues",
                "--status",
                "open",
                "--project",
                "not-a-uuid",
                "--json",
            ][..],
            "invalid_project_id",
            "use --project with a project UUID from logbrew projects",
        ),
        (
            &["read", "logs", "--project", "hostile-secret", "--json"][..],
            "invalid_project_id",
            "use --project with a project UUID from logbrew projects",
        ),
        (
            &["read", "actions", "--project-id=not-a-uuid", "--json"][..],
            "invalid_project_id",
            "use --project with a project UUID from logbrew projects",
        ),
        (
            &["read", "releases", "--project", "not-a-uuid", "--json"][..],
            "invalid_project_id",
            "use --project with a project UUID from logbrew projects",
        ),
        (
            &["read", "metrics", "--project", "not-a-uuid", "--json"][..],
            "invalid_project_id",
            "use --project with a project UUID from logbrew projects",
        ),
        (
            &["read", "traces", "--project", "not-a-uuid", "--json"][..],
            "invalid_project_id",
            "use --project with a project UUID from logbrew projects",
        ),
        (
            &[
                "read",
                "trace",
                "4bf92f3577b34da6a3ce929d0e0e4736",
                "--project",
                "not-a-uuid",
                "--json",
            ][..],
            "invalid_project_id",
            "use --project with a project UUID from logbrew projects",
        ),
        (
            &["read", "issues", "--severity", "bogus", "--json"][..],
            "unknown_log_level",
            "use one of info, warning, error, critical",
        ),
    ] {
        let output = std::process::Command::new(env!("CARGO_BIN_EXE_logbrew"))
            .env_clear()
            .env("LOGBREW_API_URL", "http://127.0.0.1:1")
            .args(args)
            .output()?;
        assert_eq!(
            output.status.code(),
            Some(2),
            "{args:?} must fail fast with exit code 2 before auth, got {:?}, stderr: {}",
            output.status.code(),
            String::from_utf8_lossy(output.stderr.as_slice())
        );
        assert!(output.stdout.is_empty(), "{args:?} wrote to stdout");
        let stderr = String::from_utf8(output.stderr)?;
        assert!(
            !stderr.contains("hostile-secret"),
            "{args:?} echoed hostile input: {stderr}"
        );
        let body: serde_json::Value = serde_json::from_str(stderr.as_str())?;
        assert_eq!(body["ok"], false, "{args:?}");
        assert_eq!(body["error"], expected_error, "{args:?}");
        assert_eq!(body["next"], expected_next, "{args:?}");
    }
    Ok(())
}
