//! Standalone `logbrew mcp install` grammar, dry-run, merge, and safety contract tests.

use crate::{TestResult, execute_command, isolated_home, rendered_json_error};
use logbrew_cli::{
    CliEnvironment, Command, McpInstallClient, McpInstallOptions, RuntimeError, parse_command,
};
use std::path::{Path, PathBuf};

const HOSTED_URL: &str = "https://logbrew.co/mcp";
const ALL_CLIENTS: &[&str] = &[
    "--client",
    "claude",
    "--client",
    "cursor",
    "--client",
    "vscode",
    "--client",
    "codex",
    "--client",
    "opencode",
    "--client",
    "gemini-cli",
    "--client",
    "antigravity",
    "--client",
    "windsurf",
    "--client",
    "cline",
    "--client",
    "kiro",
    "--client",
    "zed",
];

fn install_env(cwd: &Path, home: &Path) -> CliEnvironment {
    CliEnvironment {
        base_url: String::from("https://api.logbrew.co"),
        token: None,
        home: Some(home.to_path_buf()),
        cwd: Some(cwd.to_path_buf()),
        project_id: None,
        project: None,
    }
}

async fn run_install(args: &[&str], cwd: &Path, home: &Path) -> TestResult<String> {
    let command = parse_command(args.iter().copied())?;
    let mut output = Vec::new();
    execute_command(&command, &install_env(cwd, home), &mut output).await?;
    Ok(String::from_utf8(output)?)
}

fn temp_pair(label: &str) -> std::io::Result<(PathBuf, PathBuf)> {
    let root = isolated_home("logbrew-mcp-install", label)?;
    let (project, home) = (root.join("project"), root.join("home"));
    std::fs::create_dir_all(&project)?;
    std::fs::create_dir_all(&home)?;
    Ok((project, home))
}

fn all_clients_cmd<'a>(extra: &[&'a str]) -> Vec<&'a str> {
    let mut args = vec!["logbrew", "mcp", "install"];
    args.extend_from_slice(ALL_CLIENTS);
    args.extend_from_slice(extra);
    args
}

#[test]
fn install_grammar_parses_clients_flags_and_fails_closed() -> TestResult {
    let bare = parse_command(["logbrew", "mcp", "install"])?;
    assert_eq!(
        bare,
        Command::McpInstall {
            options: McpInstallOptions::default(),
            json: false,
        }
    );
    assert!(bare.http_path().is_none() && bare.http_method().is_none());
    assert!(bare.request_body().is_none() && !bare.wants_json());

    let configured = parse_command([
        "logbrew",
        "--json",
        "mcp",
        "install",
        "--client",
        "claude-code",
        "--client=grok",
        "--client",
        "github-copilot",
        "--client=codex",
        "--client",
        "OpenCode",
        "--client=gemini",
        "--client",
        "antigravity",
        "--client=Windsurf",
        "--client",
        "cline",
        "--client=kiro",
        "--client",
        "zed",
        "--dry-run",
        "--yes",
    ])?;
    assert_eq!(
        configured,
        Command::McpInstall {
            options: McpInstallOptions {
                clients: McpInstallClient::ALL.to_vec(),
                dry_run: true,
                yes: true,
            },
            json: true,
        }
    );
    assert!(configured.wants_json());

    let secondary_aliases = parse_command([
        "logbrew",
        "mcp",
        "install",
        "--client",
        "grok-build",
        "--client",
        "vs-code",
        "--client",
        "gemini-cli",
    ])?;
    assert_eq!(
        secondary_aliases,
        Command::McpInstall {
            options: McpInstallOptions {
                clients: vec![
                    McpInstallClient::Cursor,
                    McpInstallClient::VsCode,
                    McpInstallClient::GeminiCli,
                ],
                dry_run: false,
                yes: false,
            },
            json: false,
        }
    );

    let leading_json = parse_command(["logbrew", "mcp", "--json", "install", "--client", "codex"])?;
    assert_eq!(
        leading_json,
        Command::McpInstall {
            options: McpInstallOptions {
                clients: vec![McpInstallClient::Codex],
                dry_run: false,
                yes: false,
            },
            json: true,
        }
    );

    for invalid in [
        "logbrew mcp install --client",
        "logbrew mcp install --client hostile-secret",
        "logbrew mcp install --client claude --client claude-code",
        "logbrew mcp install --client cursor --client grok",
        "logbrew mcp install --client grok --client grok-build",
        "logbrew mcp install --client vscode --client github-copilot",
        "logbrew mcp install --client gemini --client gemini-cli",
        "logbrew mcp install --dry-run --dry-run",
        "logbrew mcp install --yes --yes",
        "logbrew mcp install --json --json",
        "logbrew mcp install --unknown hostile-secret",
        "logbrew mcp install extra-hostile-arg",
    ] {
        let args = invalid.split_whitespace().collect::<Vec<_>>();
        let (body, text) = rendered_json_error(args.as_slice())?;
        assert_eq!(body["error"], "invalid_mcp_command", "{invalid}");
        assert!(!text.contains("hostile"), "{invalid} echoed hostile input");
    }
    Ok(())
}

async_test!(install_dry_run_previews_all_clients_without_writing_files -> TestResult, {
    let (project, home) = temp_pair("dry-run")?;
    let json_args = all_clients_cmd(&["--dry-run", "--json"]);
    let body: serde_json::Value =
        serde_json::from_str(&run_install(&json_args, &project, &home).await?)?;
    assert_eq!(body["ok"], true);
    assert_eq!(body["server_url"], HOSTED_URL);
    assert_eq!(body["dry_run"], true);
    assert_eq!(body["status"], "planned");
    assert_eq!(
        body["clients"],
        serde_json::json!([
            {"id": "claude", "name": "Claude Code", "config": ".mcp.json", "action": "create"},
            {"id": "cursor", "name": "Cursor", "config": ".cursor/mcp.json", "action": "create"},
            {"id": "vscode", "name": "VS Code", "config": ".vscode/mcp.json", "action": "create"},
            {"id": "codex", "name": "Codex", "config": ".codex/config.toml", "action": "create"},
            {"id": "opencode", "name": "OpenCode", "config": "opencode.json", "action": "create"},
            {"id": "gemini-cli", "name": "Gemini CLI", "config": ".gemini/settings.json", "action": "create"},
            {"id": "antigravity", "name": "Antigravity", "config": "~/.gemini/config/mcp_config.json", "action": "create"},
            {"id": "windsurf", "name": "Windsurf", "config": "~/.codeium/windsurf/mcp_config.json", "action": "create"},
            {"id": "cline", "name": "Cline", "config": "~/.cline/data/settings/cline_mcp_settings.json", "action": "create"},
            {"id": "kiro", "name": "Kiro", "config": "~/.kiro/settings/mcp.json", "action": "create"},
            {"id": "zed", "name": "Zed", "config": "~/.config/zed/settings.json", "action": "create"},
        ])
    );
    let files = body["files"].as_array().ok_or("files must be an array")?;
    assert_eq!(files.len(), 11);
    assert!(files.iter().all(|file| {
        file["action"] == "create"
            && file["diff"]
                .as_str()
                .is_some_and(|diff| diff.contains(HOSTED_URL))
    }));

    let human_args = all_clients_cmd(&["--dry-run"]);
    let human = run_install(&human_args, &project, &home).await?;
    assert!(human.contains("Mode: dry-run\nNo files changed."));
    assert!(human.contains("- Claude Code: .mcp.json (would create)"));
    assert!(human.contains("- Codex: .codex/config.toml (would create)"));
    assert!(human.contains("- OpenCode: opencode.json (would create)"));
    assert!(human.contains("- Gemini CLI: .gemini/settings.json (would create)"));
    assert!(human.contains("- Antigravity: ~/.gemini/config/mcp_config.json (would create)"));
    assert!(human.contains("- Windsurf: ~/.codeium/windsurf/mcp_config.json (would create)"));
    assert!(human.contains("- Cline: ~/.cline/data/settings/cline_mcp_settings.json (would create)"));
    assert!(human.contains("- Kiro: ~/.kiro/settings/mcp.json (would create)"));
    assert!(human.contains("- Zed: ~/.config/zed/settings.json (would create)"));
    assert!(human.contains("+url = \"https://logbrew.co/mcp\""));

    let alias_dry_run: serde_json::Value = serde_json::from_str(
        &run_install(
            &[
                "logbrew",
                "mcp",
                "install",
                "--client",
                "grok-build",
                "--client",
                "github-copilot",
                "--dry-run",
                "--json",
            ],
            &project,
            &home,
        )
        .await?,
    )?;
    assert_eq!(
        alias_dry_run["clients"],
        serde_json::json!([
            {"id": "cursor", "name": "Cursor", "config": ".cursor/mcp.json", "action": "create"},
            {"id": "vscode", "name": "VS Code", "config": ".vscode/mcp.json", "action": "create"},
        ])
    );

    let built_binary = std::process::Command::new(env!("CARGO_BIN_EXE_logbrew"))
        .args(["mcp", "install", "--client", "zed", "--dry-run", "--json"])
        .current_dir(&project)
        .env("HOME", &home)
        .output()?;
    assert!(built_binary.status.success());
    let binary_json: serde_json::Value = serde_json::from_slice(&built_binary.stdout)?;
    assert_eq!(binary_json["dry_run"], true);
    assert_eq!(binary_json["clients"][0]["id"], "zed");
    assert_eq!(
        binary_json["clients"][0]["config"],
        "~/.config/zed/settings.json"
    );

    for rel in [
        ".mcp.json",
        ".cursor",
        ".vscode",
        ".codex",
        "opencode.json",
        ".gemini",
    ] {
        assert!(!project.join(rel).exists(), "dry-run must not create {rel}");
    }
    for rel in [".gemini", ".codeium", ".cline", ".kiro", ".config"] {
        assert!(
            !home.join(rel).exists(),
            "dry-run must not create home/{rel}"
        );
    }
    Ok(())
});

async_test!(install_creates_merges_and_is_idempotent_for_every_client -> TestResult, {
    let (fresh, home) = temp_pair("fresh")?;
    let install_args = all_clients_cmd(&["--yes", "--json"]);
    let body: serde_json::Value =
        serde_json::from_str(&run_install(&install_args, &fresh, &home).await?)?;
    assert_eq!(body["ok"], true);
    assert_eq!(body["dry_run"], false);
    assert_eq!(body["status"], "installed");

    let read_json = |path: PathBuf| -> TestResult<serde_json::Value> {
        Ok(serde_json::from_str(&std::fs::read_to_string(path)?)?)
    };
    assert_eq!(
        read_json(fresh.join(".mcp.json"))?,
        serde_json::json!({"mcpServers": {"logbrew": {"type": "http", "url": HOSTED_URL}}})
    );
    assert_eq!(
        read_json(fresh.join(".cursor/mcp.json"))?,
        serde_json::json!({"mcpServers": {"logbrew": {"url": HOSTED_URL}}})
    );
    assert_eq!(
        read_json(fresh.join(".vscode/mcp.json"))?,
        serde_json::json!({"servers": {"logbrew": {"type": "http", "url": HOSTED_URL}}})
    );
    assert_eq!(
        std::fs::read_to_string(fresh.join(".codex/config.toml"))?,
        "[mcp_servers.logbrew]\nurl = \"https://logbrew.co/mcp\"\n"
    );
    assert_eq!(
        read_json(fresh.join("opencode.json"))?,
        serde_json::json!({"mcp": {"logbrew": {"type": "remote", "url": HOSTED_URL}}})
    );
    assert_eq!(
        read_json(fresh.join(".gemini/settings.json"))?,
        serde_json::json!({"mcpServers": {"logbrew": {"httpUrl": HOSTED_URL}}})
    );
    assert_eq!(
        read_json(home.join(".gemini/config/mcp_config.json"))?,
        serde_json::json!({"mcpServers": {"logbrew": {"serverUrl": HOSTED_URL}}})
    );
    assert_eq!(
        read_json(home.join(".codeium/windsurf/mcp_config.json"))?,
        serde_json::json!({"mcpServers": {"logbrew": {"serverUrl": HOSTED_URL}}})
    );
    assert_eq!(
        read_json(home.join(".cline/data/settings/cline_mcp_settings.json"))?,
        serde_json::json!({"mcpServers": {"logbrew": {"type": "streamableHttp", "url": HOSTED_URL, "disabled": false}}})
    );
    assert_eq!(
        read_json(home.join(".kiro/settings/mcp.json"))?,
        serde_json::json!({"mcpServers": {"logbrew": {"url": HOSTED_URL}}})
    );
    assert_eq!(
        read_json(home.join(".config/zed/settings.json"))?,
        serde_json::json!({"context_servers": {"logbrew": {"url": HOSTED_URL}}})
    );

    let rerun: serde_json::Value =
        serde_json::from_str(&run_install(&all_clients_cmd(&["--json"]), &fresh, &home).await?)?;
    assert_eq!(rerun["status"], "present");
    assert_eq!(rerun["files"], serde_json::json!([]));

    let (merge, merge_home) = temp_pair("merge")?;
    let codex_before =
        "# User comment\nmodel = \"o3\"\n\n[mcp_servers.other]\nurl = \"https://other.example/mcp\"\n";
    for (root, rel, content) in [
        (
            &merge,
            ".mcp.json",
            "{\n  \"mcpServers\": {\n    \"other\": { \"command\": \"other-mcp\" }\n  }\n}\n",
        ),
        (
            &merge,
            ".cursor/mcp.json",
            "{\n  \"mcpServers\": {\n    \"existing\": { \"url\": \"https://other.example/mcp\" }\n  }\n}\n",
        ),
        (
            &merge,
            ".vscode/mcp.json",
            "{\n  \"inputs\": [],\n  \"servers\": {\n    \"local\": { \"type\": \"stdio\", \"command\": \"srv\" }\n  }\n}\n",
        ),
        (&merge, ".codex/config.toml", codex_before),
        (
            &merge,
            "opencode.json",
            "{\n  \"$schema\": \"https://opencode.ai/config.json\",\n  \"theme\": \"dark\"\n}\n",
        ),
        (
            &merge,
            ".gemini/settings.json",
            "{\n  \"contextFileName\": \"AGENTS.md\",\n  \"mcpServers\": {\n    \"other\": { \"httpUrl\": \"https://other.example/mcp\" }\n  }\n}\n",
        ),
        (
            &merge_home,
            ".gemini/config/mcp_config.json",
            "{\n  \"mcpServers\": {\n    \"other\": { \"serverUrl\": \"https://other.example/mcp\" }\n  }\n}\n",
        ),
        (
            &merge_home,
            ".codeium/windsurf/mcp_config.json",
            "{\n  \"mcpServers\": {\n    \"other\": { \"serverUrl\": \"https://other.example/mcp\" }\n  }\n}\n",
        ),
        (
            &merge_home,
            ".cline/data/settings/cline_mcp_settings.json",
            "{\n  \"mcpServers\": {\n    \"other\": { \"type\": \"streamableHttp\", \"url\": \"https://other.example/mcp\", \"disabled\": false }\n  }\n}\n",
        ),
        (
            &merge_home,
            ".kiro/settings/mcp.json",
            "{\n  \"mcpServers\": {\n    \"other\": { \"url\": \"https://other.example/mcp\" }\n  }\n}\n",
        ),
        (
            &merge_home,
            ".config/zed/settings.json",
            "{\n  \"theme\": \"One Dark\",\n  \"context_servers\": {\n    \"other\": { \"url\": \"https://other.example/mcp\" }\n  }\n}\n",
        ),
    ] {
        let target = root.join(rel);
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(target, content)?;
    }

    let merged: serde_json::Value =
        serde_json::from_str(&run_install(&install_args, &merge, &merge_home).await?)?;
    assert_eq!(merged["status"], "installed");
    assert!(
        merged["clients"]
            .as_array()
            .ok_or("clients must be an array")?
            .iter()
            .all(|client| client["action"] == "update")
    );

    let claude = read_json(merge.join(".mcp.json"))?;
    assert_eq!(claude["mcpServers"]["other"]["command"], "other-mcp");
    assert_eq!(claude["mcpServers"]["logbrew"]["url"], HOSTED_URL);
    let cursor = read_json(merge.join(".cursor/mcp.json"))?;
    assert_eq!(cursor["mcpServers"]["existing"]["url"], "https://other.example/mcp");
    assert_eq!(cursor["mcpServers"]["logbrew"]["url"], HOSTED_URL);
    let vscode = read_json(merge.join(".vscode/mcp.json"))?;
    assert_eq!(vscode["inputs"], serde_json::json!([]));
    assert_eq!(vscode["servers"]["local"]["command"], "srv");
    assert_eq!(vscode["servers"]["logbrew"]["url"], HOSTED_URL);
    let codex_after = std::fs::read_to_string(merge.join(".codex/config.toml"))?;
    assert!(codex_after.starts_with(codex_before));
    assert!(codex_after.ends_with("\n[mcp_servers.logbrew]\nurl = \"https://logbrew.co/mcp\"\n"));
    let opencode = read_json(merge.join("opencode.json"))?;
    assert_eq!(opencode["$schema"], "https://opencode.ai/config.json");
    assert_eq!(opencode["theme"], "dark");
    assert_eq!(
        opencode["mcp"]["logbrew"],
        serde_json::json!({"type": "remote", "url": HOSTED_URL})
    );
    let gemini = read_json(merge.join(".gemini/settings.json"))?;
    assert_eq!(gemini["contextFileName"], "AGENTS.md");
    assert_eq!(gemini["mcpServers"]["other"]["httpUrl"], "https://other.example/mcp");
    assert_eq!(gemini["mcpServers"]["logbrew"], serde_json::json!({"httpUrl": HOSTED_URL}));
    let antigravity = read_json(merge_home.join(".gemini/config/mcp_config.json"))?;
    assert_eq!(antigravity["mcpServers"]["other"]["serverUrl"], "https://other.example/mcp");
    assert_eq!(antigravity["mcpServers"]["logbrew"], serde_json::json!({"serverUrl": HOSTED_URL}));
    let windsurf = read_json(merge_home.join(".codeium/windsurf/mcp_config.json"))?;
    assert_eq!(windsurf["mcpServers"]["other"]["serverUrl"], "https://other.example/mcp");
    assert_eq!(windsurf["mcpServers"]["logbrew"], serde_json::json!({"serverUrl": HOSTED_URL}));
    let cline = read_json(merge_home.join(".cline/data/settings/cline_mcp_settings.json"))?;
    assert_eq!(cline["mcpServers"]["other"]["url"], "https://other.example/mcp");
    assert_eq!(
        cline["mcpServers"]["logbrew"],
        serde_json::json!({"type": "streamableHttp", "url": HOSTED_URL, "disabled": false})
    );
    let kiro = read_json(merge_home.join(".kiro/settings/mcp.json"))?;
    assert_eq!(kiro["mcpServers"]["other"]["url"], "https://other.example/mcp");
    assert_eq!(kiro["mcpServers"]["logbrew"], serde_json::json!({"url": HOSTED_URL}));
    let zed = read_json(merge_home.join(".config/zed/settings.json"))?;
    assert_eq!(zed["theme"], "One Dark");
    assert_eq!(zed["context_servers"]["other"]["url"], "https://other.example/mcp");
    assert_eq!(zed["context_servers"]["logbrew"], serde_json::json!({"url": HOSTED_URL}));

    let (alias_dir, alias_home) = temp_pair("aliases")?;
    let alias_body: serde_json::Value = serde_json::from_str(
        &run_install(
            &[
                "logbrew",
                "mcp",
                "install",
                "--client",
                "grok",
                "--client",
                "github-copilot",
                "--client",
                "gemini",
                "--yes",
                "--json",
            ],
            &alias_dir,
            &alias_home,
        )
        .await?,
    )?;
    assert_eq!(alias_body["status"], "installed");
    assert_eq!(
        read_json(alias_dir.join(".cursor/mcp.json"))?,
        serde_json::json!({"mcpServers": {"logbrew": {"url": HOSTED_URL}}})
    );
    assert_eq!(
        read_json(alias_dir.join(".vscode/mcp.json"))?,
        serde_json::json!({"servers": {"logbrew": {"type": "http", "url": HOSTED_URL}}})
    );
    assert_eq!(
        read_json(alias_dir.join(".gemini/settings.json"))?,
        serde_json::json!({"mcpServers": {"logbrew": {"httpUrl": HOSTED_URL}}})
    );
    Ok(())
});

async_test!(install_auto_detects_clients_and_reports_no_clients -> TestResult, {
    let (project, home) = temp_pair("detect")?;
    let empty: serde_json::Value = serde_json::from_str(
        &run_install(&["logbrew", "mcp", "install", "--json"], &project, &home).await?,
    )?;
    assert_eq!(empty["ok"], true);
    assert_eq!(empty["status"], "no_clients");
    assert_eq!(empty["clients"], serde_json::json!([]));

    std::fs::create_dir_all(project.join(".codex"))?;
    std::fs::create_dir_all(home.join(".config/opencode"))?;
    std::fs::create_dir_all(home.join(".gemini/config"))?;
    std::fs::create_dir_all(home.join(".config/zed"))?;
    let detected: serde_json::Value = serde_json::from_str(
        &run_install(
            &["logbrew", "mcp", "install", "--yes", "--json"],
            &project,
            &home,
        )
        .await?,
    )?;
    assert_eq!(detected["status"], "installed");
    assert_eq!(
        detected["clients"],
        serde_json::json!([
            {"id": "codex", "name": "Codex", "config": ".codex/config.toml", "action": "create"},
            {"id": "opencode", "name": "OpenCode", "config": "opencode.json", "action": "create"},
            {"id": "antigravity", "name": "Antigravity", "config": "~/.gemini/config/mcp_config.json", "action": "create"},
            {"id": "zed", "name": "Zed", "config": "~/.config/zed/settings.json", "action": "create"},
        ])
    );
    assert!(project.join(".codex/config.toml").is_file());
    assert!(project.join("opencode.json").is_file());
    assert!(home.join(".gemini/config/mcp_config.json").is_file());
    assert!(home.join(".config/zed/settings.json").is_file());
    assert!(!project.join(".mcp.json").exists());
    assert!(
        !project.join(".gemini/settings.json").exists(),
        "Antigravity ~/.gemini/config must not trigger Gemini CLI detection"
    );
    Ok(())
});

async_test!(install_fails_closed_on_malformed_configs_and_symlinks -> TestResult, {
    let (bad_json, home) = temp_pair("malformed-json")?;
    std::fs::write(bad_json.join(".mcp.json"), "{ not valid json")?;
    let cmd = parse_command([
        "logbrew", "mcp", "install", "--client", "cursor", "--client", "claude", "--yes",
    ])?;
    let mut output = Vec::new();
    let error = execute_command(&cmd, &install_env(&bad_json, &home), &mut output)
        .await
        .err()
        .ok_or("malformed JSON must fail closed")?;
    assert!(matches!(
        &error,
        RuntimeError::McpConfig { message, next }
            if message.contains("Claude Code")
                && message.contains(".mcp.json")
                && next.contains(".mcp.json")
    ));
    assert!(output.is_empty() && !bad_json.join(".cursor/mcp.json").exists());
    assert_eq!(std::fs::read_to_string(bad_json.join(".mcp.json"))?, "{ not valid json");

    for broken_toml in [
        "mcp_servers = { other = { url = \"https://other.example/mcp\" } }\n",
        "[unclosed\n",
    ] {
        let (bad_toml, toml_home) = temp_pair("malformed-toml")?;
        std::fs::create_dir_all(bad_toml.join(".codex"))?;
        std::fs::write(bad_toml.join(".codex/config.toml"), broken_toml)?;
        let cmd = parse_command(["logbrew", "mcp", "install", "--client", "codex", "--yes"])?;
        let mut out = Vec::new();
        let err = execute_command(&cmd, &install_env(&bad_toml, &toml_home), &mut out)
            .await
            .err()
            .ok_or("unsupported TOML must fail closed")?;
        assert!(matches!(
            &err,
            RuntimeError::McpConfig { message, .. }
                if message.contains("Codex") && message.contains(".codex/config.toml")
        ));
        assert_eq!(std::fs::read_to_string(bad_toml.join(".codex/config.toml"))?, broken_toml);
    }

    for existing_toml in [
        "[mcp_servers.\"logbrew\"]\nurl = \"https://logbrew.co/mcp\"\n",
        "[mcp_servers]\nlogbrew = { url = \"https://logbrew.co/mcp\" }\n",
        "mcp_servers.logbrew.url = \"https://logbrew.co/mcp\"\n",
    ] {
        let (present_toml, present_home) = temp_pair("present-toml")?;
        std::fs::create_dir_all(present_toml.join(".codex"))?;
        std::fs::write(present_toml.join(".codex/config.toml"), existing_toml)?;
        let body: serde_json::Value = serde_json::from_str(
            &run_install(
                &["logbrew", "mcp", "install", "--client", "codex", "--json"],
                &present_toml,
                &present_home,
            )
            .await?,
        )?;
        assert_eq!(body["status"], "present");
        assert_eq!(std::fs::read_to_string(present_toml.join(".codex/config.toml"))?, existing_toml);
    }

    #[cfg(unix)]
    {
        let (linked, link_home) = temp_pair("symlink")?;
        let elsewhere = linked.join("elsewhere");
        std::fs::create_dir_all(&elsewhere)?;
        std::os::unix::fs::symlink(&elsewhere, linked.join(".cursor"))?;
        let cmd = parse_command([
            "logbrew", "mcp", "install", "--client", "claude", "--client", "cursor", "--yes",
        ])?;
        let mut out = Vec::new();
        let err = execute_command(&cmd, &install_env(&linked, &link_home), &mut out)
            .await
            .err()
            .ok_or("symlinked directory must fail closed")?;
        assert!(matches!(
            &err,
            RuntimeError::McpConfig { message, .. }
                if message.contains("Cursor") && message.contains(".cursor/mcp.json")
        ));
        assert!(!linked.join(".mcp.json").exists() && !elsewhere.join("mcp.json").exists());

        let (home_linked, home_link_root) = temp_pair("home-symlink")?;
        let outside = home_link_root.join("outside");
        std::fs::create_dir_all(&outside)?;
        std::fs::create_dir_all(home_link_root.join(".config"))?;
        std::os::unix::fs::symlink(&outside, home_link_root.join(".config/zed"))?;
        let cmd = parse_command([
            "logbrew", "mcp", "install", "--client", "claude", "--client", "zed", "--yes",
        ])?;
        let mut out = Vec::new();
        let err = execute_command(&cmd, &install_env(&home_linked, &home_link_root), &mut out)
            .await
            .err()
            .ok_or("symlinked home config directory must fail closed")?;
        assert!(matches!(
            &err,
            RuntimeError::McpConfig { message, .. }
                if message.contains("Zed") && message.contains("~/.config/zed/settings.json")
        ));
        assert!(!home_linked.join(".mcp.json").exists() && !outside.join("settings.json").exists());
    }

    let (no_home_project, _) = temp_pair("missing-home")?;
    let no_home_env = CliEnvironment {
        home: None,
        ..install_env(&no_home_project, &no_home_project)
    };
    let cmd = parse_command(["logbrew", "mcp", "install", "--client", "zed", "--yes"])?;
    let mut out = Vec::new();
    let err = execute_command(&cmd, &no_home_env, &mut out)
        .await
        .err()
        .ok_or("home-scoped client without HOME must fail closed")?;
    assert!(matches!(
        err,
        RuntimeError::Unavailable {
            message: "home directory is unavailable",
            ..
        }
    ));
    Ok(())
});

async_test!(install_requires_yes_noninteractively_and_supports_jsonc_and_dry_run_manual -> TestResult, {
    let (project, home) = temp_pair("non-interactive-confirm")?;
    std::fs::create_dir_all(project.join(".claude"))?;
    std::fs::create_dir_all(home.join(".gemini/config"))?;
    for args in [
        &["mcp", "install", "--json"][..],
        &["mcp", "install"][..],
    ] {
        let out = std::process::Command::new(env!("CARGO_BIN_EXE_logbrew"))
            .env_clear()
            .env("HOME", &home)
            .current_dir(&project)
            .args(args)
            .output()?;
        assert_eq!(out.status.code(), Some(2), "{args:?} must exit 2 without --yes");
        assert!(out.stdout.is_empty(), "{args:?} must not emit stdout on confirmation error");
        assert!(!project.join(".mcp.json").exists(), "{args:?} must not write .mcp.json");
        assert!(
            !home.join(".gemini/config/mcp_config.json").exists(),
            "{args:?} must not write home config"
        );
        if args.contains(&"--json") {
            let err: serde_json::Value = serde_json::from_slice(&out.stderr)?;
            assert_eq!(err["error"], "confirmation_required");
            assert_eq!(err["next"], "run logbrew mcp install --yes");
        }
    }

    // JSONC config (Zed default settings with comments and trailing commas) merges cleanly.
    let (jsonc_project, jsonc_home) = temp_pair("jsonc")?;
    std::fs::create_dir_all(jsonc_home.join(".config/zed"))?;
    let zed_before = "// Zed settings\n// See https://zed.dev/docs/configuring-zed\n{\n  /* user theme */\n  \"theme\": \"One Dark\",\n}\n";
    std::fs::write(jsonc_home.join(".config/zed/settings.json"), zed_before)?;
    let merged: serde_json::Value = serde_json::from_str(
        &run_install(
            &["logbrew", "mcp", "install", "--client", "zed", "--yes", "--json"],
            &jsonc_project,
            &jsonc_home,
        )
        .await?,
    )?;
    assert_eq!(merged["status"], "installed");
    let zed_after = std::fs::read_to_string(jsonc_home.join(".config/zed/settings.json"))?;
    assert!(zed_after.contains("// Zed settings"), "comments must be preserved:\n{zed_after}");
    assert!(zed_after.contains("https://logbrew.co/mcp"), "{zed_after}");

    // Dry-run does not abort when one detected client has a malformed config.
    let (mixed_project, mixed_home) = temp_pair("dry-run-manual")?;
    std::fs::create_dir_all(mixed_project.join(".claude"))?;
    std::fs::create_dir_all(mixed_home.join(".config/zed"))?;
    std::fs::write(mixed_home.join(".config/zed/settings.json"), "{ not valid json")?;
    let dry: serde_json::Value = serde_json::from_str(
        &run_install(
            &["logbrew", "mcp", "install", "--dry-run", "--json"],
            &mixed_project,
            &mixed_home,
        )
        .await?,
    )?;
    assert_eq!(dry["ok"], true);
    assert_eq!(dry["dry_run"], true);
    assert_eq!(dry["status"], "planned");
    let clients = dry["clients"].as_array().ok_or("clients array")?;
    assert_eq!(clients.len(), 2);
    assert_eq!(clients[0]["id"], "claude");
    assert_eq!(clients[0]["action"], "create");
    assert_eq!(clients[1]["id"], "zed");
    assert_eq!(clients[1]["action"], "manual");
    assert!(
        clients[1]["instructions"]
            .as_str()
            .is_some_and(|text| text.contains("~/.config/zed/settings.json"))
    );
    assert!(!mixed_project.join(".mcp.json").exists());
    Ok(())
});
