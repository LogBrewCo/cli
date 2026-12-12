//! CLI issue shortcut recovery tests.

use super::{TestResult, assert_json_error};

#[test]
fn rejects_issue_shortcuts_without_ids_with_command_next_step() -> TestResult {
    for (args, argument, next) in [
        (
            &["logbrew", "open", "--json"][..],
            "issue_id_or_issues",
            "use logbrew open <issue_id> or logbrew open issues",
        ),
        (
            &["logbrew", "closed", "--json"][..],
            "issue_id_or_issues",
            "use logbrew closed <issue_id> or logbrew closed issues",
        ),
        (
            &["logbrew", "ignored", "--json"][..],
            "issue_id_or_issues",
            "use logbrew ignored <issue_id> or logbrew ignored issues",
        ),
        (
            &["logbrew", "resolve", "--json"][..],
            "issue_id",
            "use logbrew resolve <issue_id>",
        ),
        (
            &["logbrew", "close", "--json"][..],
            "issue_id",
            "use logbrew close <issue_id>",
        ),
        (
            &["logbrew", "ignore", "--json"][..],
            "issue_id",
            "use logbrew ignore <issue_id>",
        ),
        (
            &["logbrew", "reopen", "--json"][..],
            "issue_id",
            "use logbrew reopen <issue_id>",
        ),
    ] {
        assert_json_error(
            args,
            "missing_argument",
            format!("missing argument: {argument}").as_str(),
            next,
        )?;
    }
    Ok(())
}
