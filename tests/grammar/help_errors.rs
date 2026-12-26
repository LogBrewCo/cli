//! CLI help error recovery tests.

use super::{TestResult, assert_human_error, assert_json_error};

#[test]
fn rejects_flags_in_help_with_root_help_next_step() -> TestResult {
    assert_json_error(
        &["logbrew", "help", "logs", "--bogus", "--json"],
        "unknown_flag",
        "unknown flag: --bogus",
        "run logbrew --help",
    )?;
    assert_human_error(
        &["logbrew", "logs", "--help", "--release", "api@1"],
        "unknown flag: --release",
        "run logbrew --help",
    )
}

#[test]
fn rejects_extra_arguments_in_every_help_form() -> TestResult {
    for (args, extra) in [
        (&["logbrew", "--help", "logs", "--json"][..], "logs"),
        (&["logbrew", "logs", "--help", "checkout@1"], "checkout@1"),
        (
            &["logbrew", "help", "read", "logs", "extra", "--json"],
            "extra",
        ),
        (
            &["logbrew", "help", "explain", "trace", "trace_123", "extra"],
            "extra",
        ),
        (
            &[
                "logbrew",
                "help",
                "explain",
                "span",
                "4bf92f3577b34da6a3ce929d0e0e4736",
                "00f067aa0ba902b7",
                "extra",
            ],
            "extra",
        ),
        (&["logbrew", "help", "trace", "trace_123", "extra"], "extra"),
        (
            &["logbrew", "help", "trace", "trace_123", "explain", "extra"],
            "extra",
        ),
        (&["logbrew", "help", "issue", "issue_123", "extra"], "extra"),
        (
            &["logbrew", "help", "issue", "issue_123", "explain", "extra"],
            "extra",
        ),
        (
            &["logbrew", "help", "read", "trace", "trace_123", "extra"],
            "extra",
        ),
        (
            &["logbrew", "help", "show", "errors", "issue_123", "extra"],
            "extra",
        ),
        (
            &["logbrew", "help", "issue_123", "explain", "extra"],
            "extra",
        ),
        (
            &["logbrew", "help", "trace_123", "explain", "extra"],
            "extra",
        ),
        (
            &["logbrew", "help", "explain", "issue_123", "extra"],
            "extra",
        ),
        (
            &[
                "logbrew",
                "help",
                "explain",
                "4bf92f3577b34da6a3ce929d0e0e4736",
                "extra",
            ],
            "extra",
        ),
    ] {
        let message = format!("unexpected argument for help: {extra}");
        if args.contains(&"--json") {
            assert_json_error(args, "unexpected_argument", &message, "run logbrew --help")?;
        } else {
            assert_human_error(args, &message, "run logbrew --help")?;
        }
    }
    Ok(())
}
