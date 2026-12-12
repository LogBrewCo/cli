//! Issue mutation shortcut tests.

use super::assert_command;
use logbrew_cli::{Command, ReadOptions, ReadTarget};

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
