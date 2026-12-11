//! Built-binary end-to-end tests for default project resolution precedence.

use crate::matchers::query_param;
use crate::{Mock, MockServer, ResponseTemplate, TestResult, assert_cli_success, run_cli_command};
use std::path::PathBuf;

/// Project UUID stored in the repository `.env` file.
const REPO_PROJECT: &str = "11111111-1111-4111-8111-111111111111";
/// Project UUID supplied via process environment variable.
const ENV_PROJECT: &str = "22222222-2222-4222-8222-222222222222";
/// Project UUID supplied via explicit `--project` flag.
const FLAG_PROJECT: &str = "33333333-3333-4333-8333-333333333333";
/// Synthetic native debug image UUID.
const IMAGE_UUID: &str = "10111213-1415-1617-1819-1a1b1c1d1e1f";

/// Temporary Git repository fixture removed on drop.
struct TempRepo {
    /// Repository root containing `.git`.
    root: PathBuf,
    /// Nested subdirectory used as CLI working directory.
    nested: PathBuf,
    /// Isolated temporary home directory.
    home: PathBuf,
}

impl TempRepo {
    /// Creates an isolated temporary Git repository with a nested subdirectory.
    fn new(label: &str) -> Result<Self, std::io::Error> {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "logbrew-cli-default-project-{label}-{}-{nonce}",
            std::process::id()
        ));
        let nested = root.join("apps/web");
        let home = root.join("home");
        std::fs::create_dir_all(root.join(".git"))?;
        std::fs::create_dir_all(nested.as_path())?;
        std::fs::create_dir_all(home.as_path())?;
        Ok(Self { root, nested, home })
    }
}

impl Drop for TempRepo {
    fn drop(&mut self) {
        drop(std::fs::remove_dir_all(self.root.as_path()));
    }
}

/// Prepares a built-binary command running inside `cwd` with an isolated `HOME`.
fn cli_in(
    server: &MockServer,
    cwd: &std::path::Path,
    home: &std::path::Path,
    args: &[&str],
) -> std::process::Command {
    let mut command = super::cli_command(server);
    let _command = command.current_dir(cwd).env("HOME", home).args(args);
    command
}

/// Mounts a single-use mock for `GET /api/projects/{project_id}/doctor`.
fn mount_doctor(server: &MockServer, project_id: &str) {
    Mock::auth(
        "GET",
        format!("/api/projects/{project_id}/doctor"),
        "account-token",
    )
    .respond_with(
        ResponseTemplate::new(200).set_body_json(&serde_json::json!({
            "project_id": project_id,
            "state": "needs_setup",
            "setup_status": "created",
            "setup_acknowledged": false,
            "has_active_ingest_key": true,
            "first_telemetry_seen_at": null,
            "last_seen_at": null,
            "last_signal": null,
            "next": "choose an SDK or CLI setup path for this project",
            "next_action": {"code": "choose_setup_path", "target": "project_setup"}
        })),
    )
    .expect(1)
    .mount(server);
}

/// Mounts a single-use mock for `GET /api/telemetry/issues/ownership?project_id={project_id}`.
fn mount_ownership(server: &MockServer, project_id: &str) {
    Mock::auth("GET", "/api/telemetry/issues/ownership", "account-token")
        .and(query_param("project_id", project_id))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(&serde_json::json!({
                "project_id": project_id,
                "rules": "",
                "codeowners": "",
                "updated_at": null,
                "unresolved_owners": []
            })),
        )
        .expect(1)
        .mount(server);
}

/// Verifies invalid default projects and missing projects fail closed without network I/O.
async fn assert_invalid_and_missing_failures(server: &MockServer, repo: &TempRepo) -> TestResult {
    let requests_before = server.received_requests().len();

    let mut invalid_analytics = cli_in(
        server,
        repo.nested.as_path(),
        repo.home.as_path(),
        &["analytics", "overview", "--since", "24h", "--json"],
    );
    let _cmd = invalid_analytics.env("LOGBREW_PROJECT", "hostile-secret-invalid");
    let invalid_out = run_cli_command(invalid_analytics).await?;
    assert_eq!(
        invalid_out.status.code(),
        Some(2),
        "invalid default project must exit with code 2"
    );
    let stderr_text = super::cli_json_error(invalid_out, "invalid_default_project")?;
    assert!(
        !stderr_text.contains("hostile-secret"),
        "invalid default project must not echo input"
    );

    let mut invalid_debug = cli_in(
        server,
        repo.nested.as_path(),
        repo.home.as_path(),
        &[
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
            "--json",
        ],
    );
    let _cmd = invalid_debug.env("LOGBREW_PROJECT", "hostile-secret-invalid");
    let debug_out = run_cli_command(invalid_debug).await?;
    assert_eq!(
        debug_out.status.code(),
        Some(2),
        "debug-artifacts invalid default project must exit with code 2"
    );
    assert!(
        debug_out.stderr.is_empty(),
        "debug-artifacts --json failure belongs on stdout"
    );
    let debug_text = String::from_utf8(debug_out.stdout)?;
    let debug_body: serde_json::Value = serde_json::from_str(debug_text.as_str())?;
    assert_eq!(
        debug_body["error"], "invalid_default_project",
        "wrong error code for debug-artifacts invalid default project"
    );
    assert!(
        !debug_text.contains("hostile-secret"),
        "debug-artifacts must not echo invalid default project"
    );

    let empty_dir = TempRepo::new("empty")?;
    let missing_out = run_cli_command(cli_in(
        server,
        empty_dir.nested.as_path(),
        empty_dir.home.as_path(),
        &["analytics", "overview", "--since", "24h", "--json"],
    ))
    .await?;
    assert_eq!(
        missing_out.status.code(),
        Some(2),
        "missing project must exit with code 2"
    );
    let _missing_text = super::cli_json_error(missing_out, "missing_argument")?;

    assert_eq!(
        server.received_requests().len(),
        requests_before,
        "invalid and missing project failures must send no HTTP requests"
    );
    Ok(())
}

async_test!(built_binary_resolves_flag_env_and_repo_dotenv_precedence -> TestResult, {
    let server = MockServer::start().await?;
    let repo = TempRepo::new("precedence")?;
    std::fs::write(
        repo.root.join(".env"),
        format!("LOGBREW_PROJECT_ID={REPO_PROJECT}\n"),
    )?;

    // 1. Repository `.env` (discovered from nested subdirectory up to `.git`) scopes commands.
    mount_doctor(&server, REPO_PROJECT);
    let doctor_repo = run_cli_command(cli_in(
        &server,
        repo.nested.as_path(),
        repo.home.as_path(),
        &["doctor", "--json"],
    ))
    .await?;
    assert_cli_success(&doctor_repo);
    let doctor_body: serde_json::Value = serde_json::from_slice(&doctor_repo.stdout)?;
    assert_eq!(
        doctor_body["status"], "needs_setup",
        "doctor must run project diagnostics when repo .env defines a project"
    );

    mount_ownership(&server, REPO_PROJECT);
    let ownership_repo = run_cli_command(cli_in(
        &server,
        repo.nested.as_path(),
        repo.home.as_path(),
        &["issues", "ownership", "--json"],
    ))
    .await?;
    assert_cli_success(&ownership_repo);

    Mock::auth("GET", "/api/logs", "account-token")
        .and(query_param("project_id", REPO_PROJECT))
        .respond_with(ResponseTemplate::new(200).set_body_json(&serde_json::json!([])))
        .expect(1)
        .mount(&server);
    let logs_repo = run_cli_command(cli_in(
        &server,
        repo.nested.as_path(),
        repo.home.as_path(),
        &["read", "logs", "--json"],
    ))
    .await?;
    assert_cli_success(&logs_repo);

    // 2. Process `LOGBREW_PROJECT` overrides repository `.env`.
    mount_ownership(&server, ENV_PROJECT);
    let mut env_cmd = cli_in(
        &server,
        repo.nested.as_path(),
        repo.home.as_path(),
        &["issues", "ownership", "--json"],
    );
    let _cmd = env_cmd.env("LOGBREW_PROJECT", ENV_PROJECT);
    assert_cli_success(&run_cli_command(env_cmd).await?);

    // 3. Explicit `--project` overrides both `LOGBREW_PROJECT` and repository `.env`.
    mount_ownership(&server, FLAG_PROJECT);
    let mut flag_cmd = cli_in(
        &server,
        repo.nested.as_path(),
        repo.home.as_path(),
        &["issues", "ownership", "--project", FLAG_PROJECT, "--json"],
    );
    let _cmd = flag_cmd.env("LOGBREW_PROJECT", ENV_PROJECT);
    assert_cli_success(&run_cli_command(flag_cmd).await?);

    assert_invalid_and_missing_failures(&server, &repo).await
});
