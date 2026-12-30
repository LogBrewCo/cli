//! CLI help text discovery tests.

use logbrew_cli::{Command, HelpTopic, help, parse_command};

#[test]
fn root_help_surfaces_release_environment_pairing() {
    let text = help::help_text(HelpTopic::Root);

    assert!(text.contains("logbrew read logs [--severity error] [--search checkout]"));
    assert!(text.contains("logbrew logs checkout failed [--severity error]"));
    assert!(text.contains("logbrew logs error checkout failed [--release <release>]"));
    assert!(text.contains("logbrew search checkout [--release <release>]"));
    assert!(text.contains("logbrew find checkout [--release <release>]"));
    assert!(text.contains("logbrew grep checkout [--release <release>]"));
    assert!(text.contains("logbrew latest logs [--limit 20] [--json]"));
    assert!(text.contains("logbrew last 10 logs [--json]"));
    assert!(text.contains("logbrew last 5 open issues [--json]"));
    assert!(text.contains("[--environment production] [--since 24h] [--json]"));
    assert!(text.contains("logbrew read issues [--release <release>] [--environment production]"));
    assert!(text.contains("logbrew issues open [--release <release>]"));
    assert!(text.contains("logbrew issue open [--release <release>]"));
    assert!(text.contains("logbrew open issues [--release <release>]"));
    assert!(text.contains("logbrew open issue [--release <release>]"));
    assert!(text.contains("logbrew errors closed [--release <release>]"));
    assert!(text.contains("logbrew read actions [--release <release>] [--environment production]"));
    assert!(text.contains("logbrew events checkout_failed"));
    assert!(text.contains(
        "logbrew read trace <trace_id> [--release <release>] [--environment production]"
    ));
    assert!(text.contains("logbrew trace <trace_id>"));
    assert!(text.contains("logbrew issue <issue_id>"));
    assert!(text.contains("logbrew explain trace <trace_id> [--json]"));
    assert!(text.contains("logbrew explain <issue_id_or_trace_id> [--json]"));
    assert!(text.contains("logbrew resolve <issue_id> [--json]"));
    assert!(text.contains("logbrew close <issue_id> [--json]"));
    assert!(text.contains("logbrew whoami [--json]"));
    assert!(text.contains("logbrew health [--json]"));
    assert!(text.contains("logbrew doctor [--json]"));
    assert!(text.contains("logbrew doctor --project <project_id> [--json]"));
    assert!(text.contains(
        "Setup aliases (non-mutating plan): logbrew init, logbrew install, logbrew configure, \
         logbrew sdk."
    ));
    assert!(text.contains("logbrew projects [--json]"));
    assert!(text.contains("logbrew projects repositories [--json]"));
    assert!(
        text.contains(
            "logbrew projects create <name> --ingest-key-file <path> [--runtime <runtime>]"
        )
    );
    assert!(text.contains("logbrew projects archive <project_id> --yes [--json]"));
    assert!(
        text.contains("After CLI authentication, project creation requires no dashboard sign-in")
    );
    assert!(text.contains("logbrew usage [--json]"));
    assert!(text.contains("Popular terms: auth, status, health, setup, projects, usage"));
    assert!(text.contains("Shortcuts: logbrew auth, logbrew whoami, logbrew me"));
    assert!(text.contains("Health aliases: logbrew status, logbrew health, logbrew ping"));
    assert!(text.contains("logbrew errors"));
    assert!(text.contains("logbrew logs checkout failed"));
    assert!(text.contains("logbrew logs error checkout"));
    assert!(text.contains("logbrew events"));
    assert!(text.contains("Read verbs: logbrew show logs, logbrew latest logs"));
    assert!(text.contains("logbrew last 10 logs"));
    assert!(text.contains(
        "Singular read aliases: logbrew read log, read release, show log, list issue, get release."
    ));
    assert!(text.contains("Pasted IDs: logbrew issue_123 or logbrew <trace_id>."));
    assert!(text.contains("JSON mode: logbrew --json status and logbrew status --json both work"));
    assert!(text.contains(
        "Topic help: logbrew logs --help, logbrew help logs, logbrew help read logs, or logbrew \
         help json."
    ));
    assert!(text.contains("Examples: logbrew examples."));
    let issues_help = help::help_text(HelpTopic::ReadIssues);
    assert!(issues_help.contains("[--severity <info|warning|error|critical>]"));
    assert!(issues_help.contains("Severity accepts info, warning, error, or critical"));
    let examples_help = help::help_text(HelpTopic::Examples);
    assert!(examples_help.contains("--started-at \"$(date -u +%Y-%m-%dT%H:%M:%SZ)\""));
    assert!(examples_help.contains("--finished-at \"$(date -u +%Y-%m-%dT%H:%M:%SZ)\""));
    for topic in [
        HelpTopic::Examples,
        HelpTopic::Deploy,
        HelpTopic::ReadLogs,
        HelpTopic::ReadIssues,
        HelpTopic::ReadActions,
        HelpTopic::ReadReleases,
        HelpTopic::ReadMetrics,
        HelpTopic::ReadTraces,
    ] {
        assert!(
            !help::help_text(topic).contains("2026-"),
            "{topic:?} should not contain hardcoded stale dates"
        );
    }
}

#[test]
fn mcp_help_and_root_help_list_every_command_form() -> Result<(), Box<dyn std::error::Error>> {
    for (args, json) in [
        (&["logbrew", "mcp", "--help"][..], false),
        (&["logbrew", "help", "mcp"][..], false),
        (&["logbrew", "mcp", "install", "--help"][..], false),
        (&["logbrew", "mcp", "serve", "--help"][..], false),
        (&["logbrew", "mcp", "grants", "--help", "--json"][..], true),
        (&["logbrew", "mcp", "revoke", "--help"][..], false),
    ] {
        assert_eq!(
            parse_command(args.iter().copied())?,
            Command::Help {
                topic: HelpTopic::Mcp,
                json
            },
            "{args:?}"
        );
    }
    let mcp = help::help_text(HelpTopic::Mcp);
    assert!(mcp.contains(
        "logbrew mcp install [--client claude|cursor|vscode|codex|opencode|gemini-cli|antigravity|windsurf|cline|kiro|zed]... [--dry-run] [--yes] [--json]"
    ));
    for alias in [
        "claude-code",
        "grok",
        "grok-build",
        "vs-code",
        "github-copilot",
        "gemini",
    ] {
        assert!(mcp.contains(alias), "MCP help missing alias {alias}");
    }
    assert!(mcp.contains(
        "logbrew mcp serve [--project <project_id>]... [--allow-write] [--url <api_url>]"
    ));
    assert!(mcp.contains("logbrew mcp grants [--json]"));
    assert!(mcp.contains("logbrew mcp revoke <grant_id> --yes [--json]"));
    let root = help::help_text(HelpTopic::Root);
    assert!(root.contains("\n  logbrew local [--port <port>] [--json] [--quiet]"));
    assert!(root.contains("\n  logbrew traces [--service <service_name>]"));
    assert!(root.contains("\n  logbrew read traces [--service <service_name>]"));
    Ok(())
}

#[test]
fn built_binary_nested_help_exits_zero_with_accurate_usage()
-> Result<(), Box<dyn std::error::Error>> {
    let cases: &[(&[&str], &[&str], &[&str])] = &[
        (
            &["explain", "issue", "--help"],
            &["logbrew explain issue <issue_id>"],
            &[],
        ),
        (
            &["explain", "log", "--help"],
            &["logbrew explain log <log_id> [--json]"],
            &[],
        ),
        (
            &["explain", "action", "--help"],
            &["logbrew explain action <action_id> [--json]"],
            &[],
        ),
        (
            &["explain", "trace", "--help"],
            &["logbrew explain trace <trace_id> [--json]"],
            &[],
        ),
        (
            &["explain", "span", "--help"],
            &[
                "logbrew explain span <trace_id> <span_id> --project <project_id> --environment <environment> --release <release> [--json]",
            ],
            &[],
        ),
        (
            &["explain", "release", "--help"],
            &["logbrew explain release <release> --project <project_id>"],
            &[],
        ),
        (
            &["explain", "metric", "--help"],
            &["logbrew explain metric <name> --project <project_id>"],
            &[],
        ),
        (
            &["watch", "--help"],
            &[
                "logbrew watch --json",
                "logbrew watch logs --json",
                "logbrew watch issues --json",
                "logbrew watch actions --json",
            ],
            &["[--json]"],
        ),
        (
            &["watch", "logs", "--help"],
            &["logbrew watch logs --json"],
            &["[--json]"],
        ),
        (
            &["watch", "issues", "--help"],
            &["logbrew watch issues --json"],
            &["[--json]"],
        ),
        (
            &["watch", "actions", "--help"],
            &["logbrew watch actions --json"],
            &["[--json]"],
        ),
        (
            &["mcp", "install", "--help"],
            &[
                "logbrew mcp install [--client claude|cursor|vscode|codex|opencode|gemini-cli|antigravity|windsurf|cline|kiro|zed]... [--dry-run] [--yes] [--json]",
                "claude-code",
                "grok-build",
                "vs-code",
                "github-copilot",
                "gemini-cli",
                "~/.gemini/config/mcp_config.json",
                "~/.codeium/windsurf/mcp_config.json",
                "~/.cline/data/settings/cline_mcp_settings.json",
                "~/.kiro/settings/mcp.json",
                "~/.config/zed/settings.json",
            ],
            &[],
        ),
        (
            &["billing", "--help"],
            &[
                "logbrew billing upgrade pro [--json]",
                "logbrew billing upgrade business [--json]",
                "logbrew billing portal [--json]",
            ],
            &[],
        ),
        (
            &["billing", "upgrade", "--help"],
            &["logbrew billing upgrade pro [--json]"],
            &[],
        ),
        (
            &["help", "billing"],
            &["logbrew billing portal [--json]"],
            &[],
        ),
        (
            &["inbox", "--help"],
            &[
                "logbrew inbox [--limit <1-200>]",
                "logbrew inbox read [--json]",
            ],
            &[],
        ),
        (&["help", "inbox"], &["logbrew inbox read [--json]"], &[]),
        (
            &["issues", "--help"],
            &[
                "logbrew issues archive|resolve|reopen <issue_id>...",
                "logbrew issues priority <high|medium|low>",
                "logbrew issues assign <user_id|me|team:<team_id>>",
                "logbrew issues ownership --project <project_id>",
                "logbrew issues rule <issue_id>",
            ],
            &[],
        ),
        (
            &["issues", "resolve", "--help"],
            &["logbrew issues archive|resolve|reopen <issue_id>..."],
            &[],
        ),
        (
            &["issues", "archive", "--help"],
            &["--until escalating"],
            &[],
        ),
        (
            &["issues", "ownership", "--help"],
            &["logbrew issues ownership set --project <project_id>"],
            &[],
        ),
        (
            &["issues", "priority", "--help"],
            &["logbrew issues priority <high|medium|low>"],
            &[],
        ),
        (
            &["issues", "assign", "--help"],
            &["logbrew issues assign <user_id|me|team:<team_id>>"],
            &[],
        ),
        (
            &["issues", "rule", "--help"],
            &["logbrew issues rule <issue_id> <source|info|warning|error|critical> [--json]"],
            &[],
        ),
        (
            &["logs", "rule", "--help"],
            &[
                "logbrew logs rule <log_id> <source|info|warning|error|critical> [--ignore] [--json]",
            ],
            &[],
        ),
        (&["--help"], &["logbrew projects setup <project_id>"], &[]),
        (
            &["projects", "--help"],
            &["logbrew projects setup <project_id>"],
            &[],
        ),
        (
            &["projects", "setup", "--help"],
            &["logbrew projects setup <project_id>"],
            &[],
        ),
        (
            &["investigate", "--help"],
            &["schema-version-18"],
            &["schema-version-17"],
        ),
        (
            &["explain", "--help"],
            &["schema-version-18"],
            &["schema-version-10"],
        ),
    ];

    for (args, expected, forbidden) in cases {
        let output = std::process::Command::new(env!("CARGO_BIN_EXE_logbrew"))
            .env_clear()
            .args(*args)
            .output()?;
        assert!(
            output.status.success(),
            "{args:?} exited {:?}, stderr: {}",
            output.status.code(),
            String::from_utf8_lossy(output.stderr.as_slice())
        );
        let stdout = String::from_utf8(output.stdout)?;
        for snippet in *expected {
            assert!(
                stdout.contains(snippet),
                "{args:?} missing {snippet:?} in:\n{stdout}"
            );
        }
        for snippet in *forbidden {
            assert!(
                !stdout.contains(snippet),
                "{args:?} unexpectedly contained {snippet:?} in:\n{stdout}"
            );
        }
    }
    Ok(())
}
