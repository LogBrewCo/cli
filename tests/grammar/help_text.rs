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
        "logbrew mcp install [--client claude|cursor|vscode|codex|opencode]... [--dry-run] [--yes] [--json]"
    ));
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
