//! Signed-out `logbrew setup --yes --json` with ingest keys from process env, `.env.local`, and `.env`.

#![cfg(unix)]

use crate::{Mock, MockServer, ResponseTemplate, TestResult, cli_command};
use std::os::unix::fs::PermissionsExt as _;
use std::path::{Path, PathBuf};

const PROJECT_ID: &str = "123e4567-e89b-12d3-a456-426614174000";
const OTHER_PROJECT_ID: &str = "423e4567-e89b-12d3-a456-426614174000";
const FLAG_PROJECT_ID: &str = "523e4567-e89b-12d3-a456-426614174000";
const APP_JS: &str =
    "import express from \"express\";\n\nconst app = express();\napp.listen(3000);\n";
const EXPRESS_PACKAGE_JSON: &str =
    r#"{"name":"api","main":"app.js","dependencies":{"express":"5.1.0"}}"#;

async_test!(setup_without_sign_in_uses_env_local_and_repo_root_precedence -> TestResult, {
    let local_key = "lbw_ingest_env_local_secret_value";
    let stale_key = "lbw_ingest_stale_dotenv_value";
    let bin = fake_npm("env-local")?;

    // 1. `.env.local` overrides `.env`, strips inline comments, and resolves `LOGBREW_PROJECT`.
    let repo = setup_repo(
        "env-local-override",
        &[
            (".git/HEAD", "ref: refs/heads/main\n"),
            ("apps/api/package.json", EXPRESS_PACKAGE_JSON),
            ("apps/api/app.js", APP_JS),
            (
                "apps/api/.env",
                &format!("LOGBREW_SERVER_API_KEY={stale_key}\nLOGBREW_PROJECT_ID={OTHER_PROJECT_ID}\n"),
            ),
            (
                "apps/api/.env.local",
                &format!(
                    "export  LOGBREW_SERVER_API_KEY=\"{local_key}\" # copied from dashboard\n\
                     LOGBREW_PROJECT='{PROJECT_ID}' # alias\n"
                ),
            ),
        ],
    )?;
    let api_dir = repo.join("apps/api");
    let server = MockServer::start().await?;
    Mock::auth("POST", "/api/telemetry/ingest", local_key)
        .respond_with(ResponseTemplate::new(200).set_body_json(&ingest_accepted(1, 0)))
        .mount(&server);

    let output = run_signed_out(&server, &api_dir, &bin, &[], &[]).await?;
    assert!(
        output.status.success(),
        "setup with .env.local key must succeed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8(output.stdout)?;
    let stderr = String::from_utf8(output.stderr)?;
    assert_no_secret(&stdout, &stderr, &[local_key, stale_key]);
    let body: serde_json::Value = serde_json::from_str(&stdout)?;
    assert_eq!(body["ok"], true);
    assert_eq!(step(&body, "sign_in")["status"], "not_needed");
    assert_eq!(step(&body, "project")["status"], "kept");
    assert_eq!(step(&body, "project")["key"], "kept");
    assert_eq!(step(&body, "project")["env_file"], ".env.local");
    assert_eq!(step(&body, "project")["project"]["id"], PROJECT_ID);
    assert_eq!(step(&body, "install")["status"], "done");
    assert_eq!(step(&body, "init")["status"], "done");
    assert_eq!(step(&body, "verify")["status"], "accepted");
    assert_eq!(server.received_requests().len(), 1);
    let sent: serde_json::Value = serde_json::from_slice(&server.received_requests()[0].body)?;
    assert_eq!(sent["project_id"], PROJECT_ID);
    let app_js = std::fs::read_to_string(api_dir.join("app.js"))?;
    assert!(
        app_js.contains("import { logbrewErrorHandler, logbrewMiddleware } from \"@logbrew/express\";")
            && app_js.contains("app.use(logbrewErrorHandler());")
    );
    let env_local = std::fs::read_to_string(api_dir.join(".env.local"))?;
    assert!(
        !env_local.contains("<new ingest key>"),
        ".env.local must not contain a placeholder key:\n{env_local}"
    );
    assert!(
        std::fs::read_to_string(api_dir.join(".env"))?
            .contains(&format!("LOGBREW_SERVER_API_KEY={stale_key}")),
        ".env must remain untouched when .env.local holds the key"
    );

    // 2. Split files: `.env.local` holds the key and `.env` holds `LOGBREW_PROJECT_ID`.
    let split = setup_repo(
        "split-env",
        &[
            ("package.json", EXPRESS_PACKAGE_JSON),
            ("app.js", APP_JS),
            (".env", &format!("LOGBREW_PROJECT_ID={PROJECT_ID}\n")),
            (".env.local", &format!("LOGBREW_SERVER_API_KEY={local_key} # secret\n")),
        ],
    )?;
    server.reset();
    Mock::auth("POST", "/api/telemetry/ingest", local_key)
        .respond_with(ResponseTemplate::new(202).set_body_json(&ingest_accepted(1, 0)))
        .mount(&server);
    let output = run_signed_out(&server, &split, &bin, &[], &[]).await?;
    assert!(
        output.status.success(),
        "split .env + .env.local must succeed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8(output.stdout)?;
    assert_no_secret(&stdout, &String::from_utf8(output.stderr)?, &[local_key]);
    let body: serde_json::Value = serde_json::from_str(&stdout)?;
    assert_eq!(body["ok"], true);
    assert_eq!(step(&body, "verify")["status"], "accepted");

    // 3. Monorepo root `.env` is inherited up to `.git` without writing `<new ingest key>`.
    let monorepo = setup_repo(
        "monorepo-root-env",
        &[
            (".git/HEAD", "ref: refs/heads/main\n"),
            (
                ".env",
                &format!("LOGBREW_SERVER_API_KEY={local_key}\nLOGBREW_PROJECT_ID={PROJECT_ID}\n"),
            ),
            ("apps/api/package.json", EXPRESS_PACKAGE_JSON),
            ("apps/api/app.js", APP_JS),
        ],
    )?;
    let nested_api = monorepo.join("apps/api");
    server.reset();
    Mock::auth("POST", "/api/telemetry/ingest", local_key)
        .respond_with(ResponseTemplate::new(200).set_body_json(&ingest_accepted(1, 0)))
        .mount(&server);
    let output = run_signed_out(&server, &nested_api, &bin, &[], &[]).await?;
    assert!(
        output.status.success(),
        "repo root .env must be inherited: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8(output.stdout)?;
    assert_no_secret(&stdout, &String::from_utf8(output.stderr)?, &[local_key]);
    let nested_env = std::fs::read_to_string(nested_api.join(".env")).unwrap_or_default();
    assert!(
        !nested_env.contains("<new ingest key>") && !nested_env.contains(local_key),
        "nested .env must neither write a placeholder nor duplicate the root key:\n{nested_env}"
    );
    Ok(())
});

async_test!(setup_without_sign_in_uses_process_env_key_and_fails_closed -> TestResult, {
    let process_key = "lbw_ingest_process_env_secret_value";
    let stale_key = "lbw_ingest_file_fallback_value";
    let bin = fake_npm("process-env")?;

    // 1. Process env key + project ID works with no `.env` file, and `--project` overrides env.
    let dir = setup_repo(
        "process-only",
        &[("package.json", EXPRESS_PACKAGE_JSON), ("app.js", APP_JS)],
    )?;
    let server = MockServer::start().await?;
    Mock::auth("POST", "/api/telemetry/ingest", process_key)
        .respond_with(ResponseTemplate::new(202).set_body_json(&ingest_accepted(1, 0)))
        .mount(&server);

    let output = run_signed_out(
        &server,
        &dir,
        &bin,
        &["--project", FLAG_PROJECT_ID],
        &[
            ("LOGBREW_SERVER_API_KEY", process_key),
            ("LOGBREW_PROJECT_ID", PROJECT_ID),
        ],
    )
    .await?;
    assert!(
        output.status.success(),
        "setup with process env key must succeed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8(output.stdout)?;
    let stderr = String::from_utf8(output.stderr)?;
    assert_no_secret(&stdout, &stderr, &[process_key]);
    let body: serde_json::Value = serde_json::from_str(&stdout)?;
    assert_eq!(body["ok"], true);
    assert_eq!(step(&body, "sign_in")["status"], "not_needed");
    assert_eq!(step(&body, "project")["project"]["id"], FLAG_PROJECT_ID);
    assert_eq!(step(&body, "project")["key"], "kept");
    assert_eq!(step(&body, "verify")["status"], "accepted");
    let sent: serde_json::Value = serde_json::from_slice(&server.received_requests()[0].body)?;
    assert_eq!(sent["project_id"], FLAG_PROJECT_ID);
    let written_env = std::fs::read_to_string(dir.join(".env")).unwrap_or_default();
    assert!(
        !written_env.contains(process_key) && !written_env.contains("<new ingest key>"),
        "process env secret must not be written to disk or replaced with placeholder:\n{written_env}"
    );

    // Rerun with same process env is idempotent and changes no files.
    let rerun = run_signed_out(
        &server,
        &dir,
        &bin,
        &["--project", FLAG_PROJECT_ID],
        &[
            ("LOGBREW_SERVER_API_KEY", process_key),
            ("LOGBREW_PROJECT_ID", PROJECT_ID),
        ],
    )
    .await?;
    assert!(rerun.status.success());
    let rerun_body: serde_json::Value = serde_json::from_slice(&rerun.stdout)?;
    assert_eq!(rerun_body["files"], serde_json::json!([]));

    // 2. Process env key overrides `.env` key, and HTTP 403 fails closed without leaking key.
    let rejected_dir = setup_repo(
        "process-403",
        &[
            ("package.json", EXPRESS_PACKAGE_JSON),
            ("app.js", APP_JS),
            (
                ".env",
                &format!("LOGBREW_SERVER_API_KEY={stale_key}\nLOGBREW_PROJECT_ID={PROJECT_ID}\n"),
            ),
        ],
    )?;
    server.reset();
    Mock::auth("POST", "/api/telemetry/ingest", process_key)
        .respond_with(
            ResponseTemplate::new(403)
                .set_body_json(&serde_json::json!({"error": "forbidden", "key": process_key})),
        )
        .mount(&server);
    let rejected = run_signed_out(
        &server,
        &rejected_dir,
        &bin,
        &[],
        &[("LOGBREW_SERVER_API_KEY", process_key)],
    )
    .await?;
    assert!(!rejected.status.success(), "HTTP 403 must fail setup");
    let stdout = String::from_utf8(rejected.stdout)?;
    let stderr = String::from_utf8(rejected.stderr)?;
    assert_no_secret(&stdout, &stderr, &[process_key, stale_key]);
    let body: serde_json::Value = serde_json::from_str(&stdout)?;
    assert_eq!(body["ok"], false);
    assert_eq!(step(&body, "sign_in")["status"], "not_needed");
    assert_eq!(step(&body, "verify")["status"], "not_arrived");
    assert_eq!(server.received_requests().len(), 1);

    // 3. Invalid or conflicting `.env.local` project UUID fails closed before network or edits.
    let bad_uuid = setup_repo(
        "invalid-uuid",
        &[
            ("package.json", EXPRESS_PACKAGE_JSON),
            ("app.js", APP_JS),
            (
                ".env.local",
                &format!("LOGBREW_SERVER_API_KEY={process_key}\nLOGBREW_PROJECT_ID=not-a-uuid-secret\n"),
            ),
        ],
    )?;
    server.reset();
    let bad_out = run_signed_out(&server, &bad_uuid, &bin, &[], &[]).await?;
    assert_eq!(bad_out.status.code(), Some(2));
    let stderr = String::from_utf8(bad_out.stderr)?;
    assert!(!stderr.contains("not-a-uuid-secret") && !stderr.contains(process_key));
    let error: serde_json::Value = serde_json::from_str(&stderr)?;
    assert_eq!(error["error"], "invalid_default_project");
    assert!(server.received_requests().is_empty());
    assert_eq!(std::fs::read_to_string(bad_uuid.join("app.js"))?, APP_JS);

    std::fs::write(
        bad_uuid.join(".env.local"),
        format!(
            "LOGBREW_SERVER_API_KEY={process_key}\n\
             LOGBREW_PROJECT_ID={PROJECT_ID}\n\
             LOGBREW_PROJECT={OTHER_PROJECT_ID}\n"
        ),
    )?;
    let conflict_out = run_signed_out(&server, &bad_uuid, &bin, &[], &[]).await?;
    assert_eq!(conflict_out.status.code(), Some(2));
    let conflict_err: serde_json::Value = serde_json::from_slice(&conflict_out.stderr)?;
    assert_eq!(conflict_err["error"], "conflicting_default_project");
    assert!(server.received_requests().is_empty());

    // 4. Symlinked `.env.local` is never followed.
    let symlink_dir = setup_repo(
        "symlink-env-local",
        &[
            ("package.json", EXPRESS_PACKAGE_JSON),
            ("app.js", APP_JS),
            (
                "outside.env",
                &format!("LOGBREW_SERVER_API_KEY={process_key}\nLOGBREW_PROJECT_ID={PROJECT_ID}\n"),
            ),
        ],
    )?;
    std::os::unix::fs::symlink(
        symlink_dir.join("outside.env"),
        symlink_dir.join(".env.local"),
    )?;
    server.reset();
    Mock::auth("POST", "/api/telemetry/ingest", process_key)
        .respond_with(ResponseTemplate::new(200).set_body_json(&ingest_accepted(1, 0)))
        .mount(&server);
    let sym_out = run_signed_out(&server, &symlink_dir, &bin, &[], &[]).await?;
    assert!(
        !sym_out.status.success(),
        "symlinked .env.local must not authorize signed-out setup"
    );
    assert!(
        server
            .received_requests()
            .iter()
            .all(|req| req.url.path() != "/api/telemetry/ingest"),
        "setup must never send ingest requests using a symlinked .env.local key"
    );
    Ok(())
});

async fn run_signed_out(
    server: &MockServer,
    dir: &Path,
    bin: &Path,
    extra_args: &[&str],
    extra_env: &[(&str, &str)],
) -> TestResult<std::process::Output> {
    let mut command = cli_command(server);
    let _command = command
        .env_remove("LOGBREW_TOKEN")
        .args(["setup", "--yes", "--json"])
        .args(extra_args)
        .current_dir(dir)
        .env("HOME", bin)
        .env("PATH", bin)
        .env("FAKE_LOG", bin.join("calls.log"));
    for (key, value) in extra_env {
        let _command = command.env(key, value);
    }
    Ok(tokio::task::spawn_blocking(move || crate::run_bounded(&mut command)).await??)
}

fn setup_repo(label: &str, files: &[(&str, &str)]) -> std::io::Result<PathBuf> {
    let root = crate::isolated_home("logbrew-setup-env-key", label)?;
    for (name, contents) in files {
        let path = root.join(name);
        std::fs::create_dir_all(
            path.parent()
                .ok_or_else(|| std::io::Error::other("no parent"))?,
        )?;
        std::fs::write(path, contents)?;
    }
    Ok(root)
}

fn fake_npm(label: &str) -> std::io::Result<PathBuf> {
    let bin = crate::isolated_home("logbrew-setup-env-key-bin", label)?;
    let path = bin.join("npm");
    std::fs::write(
        path.as_path(),
        "#!/bin/sh\nprintf '%s %s\\n' \"${0##*/}\" \"$*\" >> \"$FAKE_LOG\"\n",
    )?;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755))?;
    Ok(bin)
}

fn ingest_accepted(logs: usize, already_accepted: usize) -> serde_json::Value {
    serde_json::json!({
        "issues": 0,
        "logs": logs,
        "trace_spans": 0,
        "actions": 0,
        "already_accepted": already_accepted,
        "next": "review accepted telemetry in logs, issues, traces, actions, or live feed",
        "next_action": {"code": "review_ingested_telemetry", "target": "telemetry_reads"}
    })
}

fn step<'a>(body: &'a serde_json::Value, name: &str) -> &'a serde_json::Value {
    body["steps"]
        .as_array()
        .and_then(|steps| steps.iter().find(|step| step["step"] == name))
        .unwrap_or(&serde_json::Value::Null)
}

fn assert_no_secret(stdout: &str, stderr: &str, secrets: &[&str]) {
    for secret in secrets {
        assert!(
            !stdout.contains(secret) && !stderr.contains(secret),
            "secret leaked in CLI output"
        );
    }
}
