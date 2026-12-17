//! Default project resolution contracts across command families.

use super::TestResult;
use logbrew_cli::{
    CliEnvironment, CliError, Command, ExplainTarget, NativeDebugArtifactsTarget, ReadTarget,
    SetTarget, parse_command_with_env, write_cli_error,
};

/// Project UUID configured via environment variable.
const ENV_PROJECT: &str = "11111111-1111-4111-8111-111111111111";
/// Project UUID passed via explicit `--project` flag.
const FLAG_PROJECT: &str = "22222222-2222-4222-8222-222222222222";
/// First issue UUID for bulk triage tests.
const ISSUE_A: &str = "33333333-3333-4333-8333-333333333331";
/// Second issue UUID for bulk triage tests.
const ISSUE_B: &str = "33333333-3333-4333-8333-333333333332";
/// Synthetic trace ID for read and explain tests.
const TRACE_ID: &str = "0123456789abcdef0123456789abcdef";
/// Synthetic span ID for span explain tests.
const SPAN_ID: &str = "0123456789abcdef";
/// Synthetic debug-artifact image UUID.
const IMAGE_UUID: &str = "10111213-1415-1617-1819-1a1b1c1d1e1f";

/// Builds a synthetic authenticated environment with optional project variables.
fn env_with_project(project_id: Option<&str>, project: Option<&str>) -> CliEnvironment {
    CliEnvironment {
        base_url: String::from("https://api.logbrew.co"),
        token: Some(String::from("account-token")),
        home: None,
        cwd: None,
        project_id: project_id.map(str::to_owned),
        project: project.map(str::to_owned),
    }
}

/// Splits a whitespace-separated CLI command line into owned argument strings.
fn words(line: &str) -> Vec<String> {
    line.split_whitespace().map(str::to_owned).collect()
}

/// Returns every project-required command without `--project`.
fn required_project_commands(rules_path: &str) -> Vec<Vec<String>> {
    let mut ownership_set = words("logbrew issues ownership set --rules");
    ownership_set.push(rules_path.to_owned());
    vec![
        words("logbrew --json analytics overview --since 24h"),
        words("logbrew analytics properties --since 24h"),
        words(
            "logbrew analytics compare --since 7d --target-kind interaction --target-event checkout_completed --segment a=A --segment b=B --segment-release a=1.0 --segment-release b=1.1",
        ),
        words(
            "logbrew analytics paths following --since 24h --anchor-kind page-view --anchor-event /pricing",
        ),
        words(
            "logbrew analytics funnel --since 24h --step page-view /pricing --step interaction signup_completed",
        ),
        words(
            "logbrew analytics retention --since 30d --start-kind page-view --start-event /signup --return-kind interaction --return-event dashboard_opened",
        ),
        words(
            "logbrew analytics lifecycle --since 30d --event-kind interaction --event dashboard_opened",
        ),
        words("logbrew issues ownership"),
        ownership_set,
        words("logbrew issues assignees"),
        words(&format!("logbrew issues resolve {ISSUE_A} {ISSUE_B}")),
        words(
            "logbrew debug-artifacts upload App.dSYM --release checkout@1 --environment production --service checkout-api",
        ),
        words(&format!(
            "logbrew debug-artifacts lookup --release checkout@1 --environment production --service checkout-api --image-uuid {IMAGE_UUID} --architecture arm64"
        )),
        words(
            "logbrew deploy ci-42 --release checkout@1 --environment production --service checkout-api --status succeeded --started-at 2026-08-10T12:00:00Z --finished-at 2026-08-10T12:01:00Z",
        ),
        words(&format!(
            "logbrew explain span {TRACE_ID} {SPAN_ID} --environment production --release checkout@1"
        )),
        words("logbrew explain release checkout@1 --environment production --service checkout-api"),
        words("logbrew explain metric http.server.duration --since 24h"),
    ]
}

/// Extracts the resolved project UUID from any project-scoped command.
fn extracted_project(command: &Command) -> Option<&str> {
    match command {
        Command::Doctor { project_id, .. } => Some(project_id.as_str()),
        Command::AnalyticsOverview { options, .. } => Some(options.project_id.as_str()),
        Command::AnalyticsProperties { options, .. } => Some(options.project_id.as_str()),
        Command::AnalyticsCompare { options, .. } => Some(options.project_id.as_str()),
        Command::AnalyticsPaths { options, .. } => Some(options.project_id.as_str()),
        Command::AnalyticsFunnel { options, .. } => Some(options.project_id.as_str()),
        Command::AnalyticsRetention { options, .. } => Some(options.project_id.as_str()),
        Command::AnalyticsLifecycle { options, .. } => Some(options.project_id.as_str()),
        Command::Deploy { options, .. } => Some(options.project_id.as_str()),
        Command::NativeDebugArtifacts {
            target: NativeDebugArtifactsTarget::Upload(options),
            ..
        } => Some(options.project_id.as_str()),
        Command::NativeDebugArtifacts {
            target: NativeDebugArtifactsTarget::Lookup(options),
            ..
        } => Some(options.project_id.as_str()),
        Command::Explain { target, .. } => match target {
            ExplainTarget::Span(target) => Some(target.project_id.as_str()),
            ExplainTarget::Release(target) => Some(target.project_id.as_str()),
            ExplainTarget::Metric(target) => Some(target.project_id.as_str()),
            ExplainTarget::Issue { .. }
            | ExplainTarget::IssueCorrection(_)
            | ExplainTarget::Log(_)
            | ExplainTarget::Action(_)
            | ExplainTarget::Trace(_) => None,
        },
        Command::Read {
            target, options, ..
        } => match target {
            ReadTarget::IssueOwnership(project_id) | ReadTarget::IssueAssignees(project_id) => {
                Some(project_id.as_str())
            }
            ReadTarget::Logs
            | ReadTarget::Issues
            | ReadTarget::Actions
            | ReadTarget::Releases
            | ReadTarget::Metrics
            | ReadTarget::Traces
            | ReadTarget::Trace(_)
            | ReadTarget::Issue(_)
            | ReadTarget::IssueOwners(_)
            | ReadTarget::IssueActivity(_)
            | ReadTarget::Notifications => options.project.as_deref(),
        },
        Command::Set { target, .. } => match target {
            SetTarget::IssueOwnership { project_id, .. } => Some(project_id.as_str()),
            SetTarget::IssueBulk(options) => Some(options.project_id.as_str()),
            SetTarget::IssueStatus { .. }
            | SetTarget::IssuePriority { .. }
            | SetTarget::IssueAssignee { .. }
            | SetTarget::IssueArchive { .. }
            | SetTarget::IssueRule { .. }
            | SetTarget::NotificationsRead
            | SetTarget::LogRule { .. } => None,
        },
        Command::Help { .. }
        | Command::Login { .. }
        | Command::Logout { .. }
        | Command::Setup { .. }
        | Command::Status { .. }
        | Command::WhoAmI { .. }
        | Command::ProjectCreate { .. }
        | Command::ProjectIngestKeyCreate { .. }
        | Command::ProjectArchive { .. }
        | Command::ProjectDeletion { .. }
        | Command::ProjectRepositories { .. }
        | Command::Projects { .. }
        | Command::Usage { .. }
        | Command::Billing { .. }
        | Command::Operations { .. }
        | Command::McpGrants { .. }
        | Command::McpServe { .. }
        | Command::McpInstall { .. }
        | Command::Local { .. }
        | Command::ProjectKeyList { .. }
        | Command::ProjectArchivedList { .. }
        | Command::ProjectRestore { .. }
        | Command::ProjectFilters { .. }
        | Command::ProjectRename { .. }
        | Command::ProjectKeyRevoke { .. }
        | Command::McpRevoke { .. }
        | Command::Version { .. }
        | Command::Watch { .. }
        | Command::InvestigateIssue { .. }
        | Command::ProjectSetupSeen { .. }
        | Command::Support { .. } => None,
    }
}

/// Checks `doctor`, optional telemetry reads, read-key scoping, and single-issue triage.
fn assert_doctor_reads_and_single_triage(
    env: &CliEnvironment,
    empty_env: &CliEnvironment,
    invalid_env: &CliEnvironment,
) -> TestResult {
    assert_eq!(
        parse_command_with_env(["logbrew", "doctor", "--json"], env)?,
        Command::Doctor {
            project_id: ENV_PROJECT.to_owned(),
            json: true,
        },
        "doctor must resolve default project"
    );
    assert_eq!(
        parse_command_with_env(["logbrew", "doctor", "--json"], empty_env)?,
        Command::Status { json: true },
        "doctor without default project must remain status"
    );
    assert_eq!(
        parse_command_with_env(
            ["logbrew", "doctor", "--project", FLAG_PROJECT],
            invalid_env
        )?,
        Command::Doctor {
            project_id: FLAG_PROJECT.to_owned(),
            json: false,
        },
        "doctor --project must override invalid env"
    );

    let read_key_env = CliEnvironment {
        token: Some(String::from("lbw_read_scoped-key")),
        ..env.clone()
    };
    for args in [
        &["logbrew", "logs"][..],
        &["logbrew", "issues", "open"][..],
        &["logbrew", "actions"][..],
        &["logbrew", "releases"][..],
        &["logbrew", "metrics"][..],
        &["logbrew", "traces"][..],
        &["logbrew", "trace", TRACE_ID][..],
        &["logbrew", TRACE_ID][..],
    ] {
        let scoped = parse_command_with_env(args, env)?;
        assert_eq!(
            extracted_project(&scoped),
            Some(ENV_PROJECT),
            "telemetry read must scope to default project for {args:?}"
        );
        let unscoped = parse_command_with_env(args, empty_env)?;
        assert_eq!(
            extracted_project(&unscoped),
            None,
            "telemetry read without default must omit project for {args:?}"
        );
        let read_key = parse_command_with_env(args, &read_key_env)?;
        assert_eq!(
            extracted_project(&read_key),
            None,
            "read key must keep single-project scope unchanged for {args:?}"
        );
        let mut explicit = args.to_vec();
        explicit.extend(["--project", FLAG_PROJECT]);
        let overridden = parse_command_with_env(&explicit, invalid_env)?;
        assert_eq!(
            extracted_project(&overridden),
            Some(FLAG_PROJECT),
            "explicit --project must override env on reads for {args:?}"
        );
    }

    assert_eq!(
        parse_command_with_env(["logbrew", "issues", "resolve", ISSUE_A], env)?,
        Command::Set {
            target: SetTarget::IssueStatus {
                id: ISSUE_A.to_owned(),
                status: String::from("resolved"),
            },
            json: false,
        },
        "single-issue triage must remain a single-issue mutation"
    );
    Ok(())
}

#[test]
fn default_project_resolves_across_command_families_and_respects_overrides_and_read_keys()
-> TestResult {
    let rules_file = std::env::temp_dir().join(format!(
        "logbrew-default-project-rules-{}.txt",
        std::process::id()
    ));
    std::fs::write(rules_file.as_path(), "path:src/** dev@example.com\n")?;
    let rules_path = rules_file.to_string_lossy().into_owned();

    let env = env_with_project(None, Some(ENV_PROJECT));
    let invalid_env = env_with_project(None, Some("hostile-secret-invalid"));
    let empty_env = env_with_project(None, None);

    for args in required_project_commands(rules_path.as_str()) {
        let resolved = parse_command_with_env(&args, &env)?;
        assert_eq!(
            extracted_project(&resolved),
            Some(ENV_PROJECT),
            "default env project must populate {args:?}"
        );
        let missing = parse_command_with_env(&args, &empty_env);
        assert!(
            missing.is_err(),
            "missing project must fail closed without default for {args:?}"
        );
        let mut with_flag = args.clone();
        with_flag.push("--project".into());
        with_flag.push(FLAG_PROJECT.into());
        let overridden = parse_command_with_env(&with_flag, &invalid_env)?;
        assert_eq!(
            extracted_project(&overridden),
            Some(FLAG_PROJECT),
            "explicit --project must override even invalid env for {args:?}"
        );
    }

    assert_doctor_reads_and_single_triage(&env, &empty_env, &invalid_env)?;
    std::fs::remove_file(rules_file)?;
    Ok(())
}

#[test]
fn invalid_and_conflicting_defaults_fail_closed_without_reflecting_values() -> TestResult {
    let invalid_env = env_with_project(Some("hostile-secret-not-a-uuid"), None);
    let conflict_env = env_with_project(Some(ENV_PROJECT), Some(FLAG_PROJECT));

    for args in [
        &["logbrew", "analytics", "overview", "--since", "24h"][..],
        &["logbrew", "doctor"][..],
        &["logbrew", "issues", "ownership"][..],
        &[
            "logbrew",
            "debug-artifacts",
            "lookup",
            "--release",
            "checkout@1",
            "--environment",
            "production",
            "--service",
            "checkout-api",
            "--image-uuid",
            IMAGE_UUID,
            "--architecture",
            "arm64",
        ][..],
        &["logbrew", "logs"][..],
    ] {
        let invalid = parse_command_with_env(args, &invalid_env)
            .err()
            .ok_or("invalid default project must fail")?;
        assert_eq!(
            invalid,
            CliError::InvalidDefaultProject,
            "wrong error for invalid default on {args:?}"
        );
        let mut rendered = Vec::new();
        write_cli_error(&invalid, true, &mut rendered)?;
        let text = String::from_utf8(rendered)?;
        let body: serde_json::Value = serde_json::from_str(text.as_str())?;
        assert_eq!(
            body["error"], "invalid_default_project",
            "wrong json code for {args:?}"
        );
        assert!(
            !text.contains("hostile-secret"),
            "invalid default project value must never be reflected for {args:?}"
        );

        let conflict = parse_command_with_env(args, &conflict_env)
            .err()
            .ok_or("conflicting default projects must fail")?;
        assert_eq!(
            conflict,
            CliError::ConflictingDefaultProject,
            "wrong error for conflicting defaults on {args:?}"
        );
        let mut conflict_rendered = Vec::new();
        write_cli_error(&conflict, true, &mut conflict_rendered)?;
        let conflict_body: serde_json::Value = serde_json::from_slice(&conflict_rendered)?;
        assert_eq!(
            conflict_body["error"], "conflicting_default_project",
            "wrong conflict json code for {args:?}"
        );
    }

    Ok(())
}
