//! Issue mutation shortcut tests.

use super::{TestResult, assert_command};
use logbrew_cli::{Command, ReadOptions, ReadTarget, SetTarget, parse_command};

#[test]
fn parses_status_first_issue_ids_as_mutations() -> TestResult {
    for (args, expected_status) in [
        (
            &["logbrew", "resolved", "issue_123", "--json"][..],
            "resolved",
        ),
        (&["logbrew", "closed", "--json", "issue_123"], "resolved"),
        (&["logbrew", "ignored", "issue-123", "--json"], "ignored"),
        (&["logbrew", "open", "issue_123", "--json"], "unresolved"),
    ] {
        let command = parse_command(args.iter().copied())?;
        let expected_id = if args.contains(&"issue-123") {
            "issue-123"
        } else {
            "issue_123"
        };

        assert_eq!(
            command,
            Command::Set {
                target: SetTarget::IssueStatus {
                    id: expected_id.to_owned(),
                    status: expected_status.to_owned(),
                },
                json: true,
            }
        );
        assert_eq!(
            command.http_path(),
            Some(format!(
                "/api/telemetry/issues/{expected_id}?response_version=4"
            ))
        );
        assert_eq!(
            command.request_body(),
            Some(serde_json::json!({ "status": expected_status }))
        );
    }
    Ok(())
}

#[test]
fn keeps_status_first_issue_collections_as_reads() {
    assert_command(
        &["logbrew", "open", "issues", "--json"],
        Command::Read {
            target: ReadTarget::Issues,
            options: Box::new(ReadOptions {
                status: Some("unresolved".to_owned()),
                ..ReadOptions::default()
            }),
            json: true,
        },
    );
}
