//! Local non-HTTP command tests.

use super::{TestResult, assert_help};
use logbrew_cli::{CliEnvironment, Command, HelpTopic, execute_command, parse_command};

#[test]
fn parses_version_forms_for_humans_and_agents() -> TestResult {
    for (args, json) in [
        (&["logbrew", "version"][..], false),
        (&["logbrew", "--version", "--json"], true),
        (&["logbrew", "--json", "version"], true),
        (&["logbrew", "--json", "--version"], true),
    ] {
        assert_local_command(args, &Command::Version { json }, json)?;
    }
    Ok(())
}

#[test]
fn setup_help_is_discoverable_and_create_project_never_mutates() {
    for (args, topic) in [
        (&["logbrew", "setup", "--help"][..], HelpTopic::Setup),
        (&["logbrew", "init", "--help"], HelpTopic::Setup),
        (&["logbrew", "help", "install"], HelpTopic::Setup),
        (&["logbrew", "configure", "help"], HelpTopic::Setup),
        (&["logbrew", "sdk", "help", "--json"], HelpTopic::Setup),
        (
            &["logbrew", "setup", "--create-project", "--json"],
            HelpTopic::Projects,
        ),
        (
            &["logbrew", "--json", "setup", "--create-project"],
            HelpTopic::Projects,
        ),
        (
            &["logbrew", "setup", "--create-project", "--help", "--json"],
            HelpTopic::Projects,
        ),
    ] {
        assert_help(args, topic, args.contains(&"--json"));
    }
}

async_test!(version_output_is_exact_for_humans_and_agents -> TestResult, {
    let env = environment(None, None);
    let mut human = Vec::new();
    execute_command(&parse_command(["logbrew", "version"])?, &env, &mut human).await?;
    assert_eq!(
        String::from_utf8(human)?,
        format!("logbrew {}\n", env!("CARGO_PKG_VERSION"))
    );

    let mut json = Vec::new();
    execute_command(
        &parse_command(["logbrew", "version", "--json"])?,
        &env,
        &mut json,
    )
    .await?;
    let body: serde_json::Value = serde_json::from_slice(json.as_slice())?;
    assert_eq!(body["ok"], true);
    assert_eq!(body["name"], "logbrew");
    assert_eq!(body["version"], env!("CARGO_PKG_VERSION"));
    assert_eq!(body["binary"], "native");
    assert_eq!(body["os"], std::env::consts::OS);
    assert_eq!(body["arch"], std::env::consts::ARCH);
    Ok(())
});

async_test!(logout_json_removes_legacy_local_credentials_without_leaking_them -> TestResult, {
    for (args, home_name) in [
        (&["logbrew", "logout", "--json"][..], "logout-json"),
        (&["logbrew", "--json", "logout"][..], "logout-global-json"),
        (
            &["logbrew", "--json", "auth", "logout"][..],
            "auth-logout-global-json",
        ),
    ] {
        let home = local_command_home(home_name)?;
        let auth_dir = home.join(".logbrew");
        let token_path = auth_dir.join("token");
        let refresh_path = auth_dir.join("refresh-token");
        let origin_path = auth_dir.join("auth-origin");
        let session_path = auth_dir.join("session.json");
        std::fs::create_dir_all(token_path.parent().ok_or("token path has no parent")?)?;
        std::fs::write(token_path.as_path(), "fixture-token\n")?;
        let command = parse_command(args.iter().copied())?;
        let env = environment(None, Some(home));
        let mut output = Vec::new();

        execute_command(&command, &env, &mut output).await?;

        let text = String::from_utf8(output)?;
        assert!(!text.contains("fixture-token"));
        let body: serde_json::Value = serde_json::from_str(text.as_str())?;
        assert_eq!(body["ok"], true);
        assert_eq!(body["removed"], true);
        assert_eq!(body["auth_source"], "token_file");
        assert_eq!(body["env_token_active"], false);
        assert_eq!(body["server_session"], "not_applicable");
        assert_eq!(body["next"], "run logbrew login to authenticate again");
        assert!(!session_path.exists());
        assert!(!token_path.exists());
        assert!(!refresh_path.exists());
        assert!(!origin_path.exists());
    }
    Ok(())
});

async_test!(logout_human_is_idempotent_without_local_token -> TestResult, {
    let home = local_command_home("logout-empty")?;
    let command = parse_command(["logbrew", "logout"])?;
    let env = environment(None, Some(home));
    let mut output = Vec::new();

    execute_command(&command, &env, &mut output).await?;

    let text = String::from_utf8(output)?;
    assert_eq!(
        text,
        "No local LogBrew token found.\nNext: run logbrew login to authenticate\n"
    );
    Ok(())
});

async_test!(logout_warns_when_env_token_still_authenticates -> TestResult, {
    let home = local_command_home("logout-env")?;
    let token_path = home.join(".logbrew").join("token");
    std::fs::create_dir_all(token_path.parent().ok_or("token path has no parent")?)?;
    std::fs::write(token_path.as_path(), "file-token\n")?;
    let command = parse_command(["logbrew", "logout"])?;
    let env = environment(Some("env-token"), Some(home));
    let mut output = Vec::new();

    execute_command(&command, &env, &mut output).await?;

    let text = String::from_utf8(output)?;
    assert_eq!(
        text,
        "Local LogBrew token removed.\nAuth: env token still active\nNext: unset LOGBREW_TOKEN to \
         fully log out\n"
    );
    assert!(!text.contains("file-token"));
    assert!(!text.contains("env-token"));
    assert!(!token_path.exists());
    Ok(())
});

fn local_command_home(name: &str) -> Result<std::path::PathBuf, std::io::Error> {
    crate::isolated_home("logbrew-cli", name)
}

fn environment(token: Option<&str>, home: Option<std::path::PathBuf>) -> CliEnvironment {
    CliEnvironment {
        base_url: "https://example.test".to_owned(),
        token: token.map(str::to_owned),
        home,
        cwd: None,
        project_id: None,
        project: None,
    }
}

fn assert_local_command(args: &[&str], expected: &Command, json: bool) -> TestResult {
    let command = parse_command(args.iter().copied())?;
    assert_eq!(&command, expected, "unexpected local command for {args:?}");
    assert_eq!(
        command.wants_json(),
        json,
        "unexpected output mode for {args:?}"
    );
    assert_eq!(
        command.http_path(),
        None,
        "local command must not have an endpoint"
    );
    Ok(())
}
