//! Output and confirmation rules for non-interactive CLI processes.

use crate::{TestResult, assert_cli_success, cli_json_error, isolated_home};
use std::process::{Command, Output};

fn run(args: &[&str], env: &[(&str, &str)]) -> std::io::Result<Output> {
    Command::new(env!("CARGO_BIN_EXE_logbrew"))
        .env_clear()
        .envs(env.iter().copied())
        .args(args)
        .output()
}

#[derive(serde::Deserialize)]
struct Version {
    version: String,
}

fn check_version(output: &Output) -> TestResult {
    assert_cli_success(output);
    let version: Version = serde_json::from_slice(&output.stdout)?;
    assert_eq!(version.version, env!("CARGO_PKG_VERSION"));
    Ok(())
}

#[test]
fn agent_output_covers_success_validation_and_runtime_errors() -> TestResult {
    for marker in ["CLAUDECODE", "CODEX_CI", "CURSOR_AGENT", "OPENCODE"] {
        let env = [(marker, "1")];
        check_version(&run(&["version"], &env)?)?;
        for (command, exit, error) in [
            ("unknown", 2, "unknown_command"),
            ("projects", 1, "not_logged_in"),
        ] {
            let result = run(&[command], &env)?;
            assert_eq!(result.status.code(), Some(exit));
            let _text = cli_json_error(result, error)?;
        }
    }
    Ok(())
}

#[test]
fn explicit_output_overrides_agent_detection() -> TestResult {
    let text = [("CLAUDECODE", "1"), ("LOGBREW_OUTPUT", "text")];
    let plain = run(&["version"], &[])?;
    assert_cli_success(&plain);
    assert_eq!(
        plain.stdout,
        concat!("logbrew ", env!("CARGO_PKG_VERSION"), "\n").as_bytes()
    );
    assert_eq!(run(&["version"], &text)?, plain);
    assert_eq!(run(&["unknown"], &text)?, run(&["unknown"], &[])?);
    check_version(&run(&["version", "--json"], &text)?)?;
    check_version(&run(
        &["version"],
        &[("OPENCODE_CLIENT", "cli"), ("LOGBREW_OUTPUT", "invalid")],
    )?)?;
    check_version(&run(&["version"], &[("LOGBREW_OUTPUT", "json")])?)?;
    let _text = cli_json_error(run(&["--json", "unknown"], &text)?, "unknown_command")?;
    Ok(())
}

#[test]
fn agent_defaults_preserve_protocol_and_literal_arguments() -> TestResult {
    let env = [("GEMINI_CLI", "1")];
    let serve = run(&["mcp", "serve"], &env)?;
    assert_eq!(serve.status.code(), Some(1));
    let _text = cli_json_error(serve, "not_logged_in")?;
    let _text = cli_json_error(run(&["logs", "--", "--json"], &env)?, "not_logged_in")?;
    let debug = run(&["debug-artifacts", "lookup"], &env)?;
    assert_eq!(debug, run(&["debug-artifacts", "lookup", "--json"], &[])?);
    Ok(())
}

fn check_confirmation(result: Output, command: &str) -> TestResult {
    #[derive(serde::Deserialize)]
    struct Recovery {
        ok: bool,
        next: String,
    }

    assert_eq!(result.status.code(), Some(2));
    let text = cli_json_error(result, "confirmation_required")?;
    let error: Recovery = serde_json::from_str(&text)?;
    assert!(!error.ok);
    assert_eq!(error.next, format!("run logbrew {command} --yes"));
    Ok(())
}

#[test]
fn agent_confirmation_only_applies_to_valid_unconfirmed_writes() -> TestResult {
    use super::project_key_revoke::{KEY, PROJECT};

    let env = [("CODEX_CI", "1")];
    for mut args in [
        vec!["projects", "archive", PROJECT],
        vec!["projects", "keys", "revoke", PROJECT, KEY],
        vec!["mcp", "revoke", PROJECT],
    ] {
        check_confirmation(run(&args, &env)?, &args.join(" "))?;
        args.push("--yes");
        let _text = cli_json_error(run(&args, &env)?, "not_logged_in")?;
    }

    let invalid = run(&["mcp", "revoke", "hostile-value"], &env)?;
    assert!(!cli_json_error(invalid, "invalid_mcp_command")?.contains("hostile-value"));
    let deletion = run(&["projects", "delete", PROJECT], &env)?;
    assert!(cli_json_error(deletion, "invalid_project_deletion_command")?.contains("--confirm"));
    assert_cli_success(&run(&["setup"], &env)?);
    Ok(())
}

#[test]
fn agent_install_previews_then_requires_confirmation_before_writing() -> TestResult {
    let dir = isolated_home("logbrew-agent", "install")?;
    let install = |extra: &[&str], output: &str| {
        Command::new(env!("CARGO_BIN_EXE_logbrew"))
            .env_clear()
            .env("CURSOR_AGENT", "true")
            .env("LOGBREW_OUTPUT", output)
            .current_dir(&dir)
            .args(["mcp", "install", "--client", "claude"])
            .args(extra)
            .output()
    };
    let config = dir.join(".mcp.json");
    assert_cli_success(&install(&["--dry-run"], "")?);
    assert!(!config.exists());
    let text = install(&[], "text")?;
    assert_eq!(text.status.code(), Some(2));
    assert!(std::str::from_utf8(&text.stderr)?.starts_with("confirmation required"));
    check_confirmation(install(&[], "")?, "mcp install --client claude")?;
    check_confirmation(install(&["--json"], "text")?, "mcp install --client claude")?;
    assert!(!config.exists());
    assert_cli_success(&install(&["--yes"], "")?);
    assert!(std::fs::read_to_string(config)?.contains("https://logbrew.co/mcp"));
    std::fs::remove_dir_all(dir)?;
    Ok(())
}
