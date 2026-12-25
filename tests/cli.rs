//! Runs the built binary and checks what a user would see.

use std::process::{Command, Output};

fn loadline(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_loadline"))
        .args(args)
        .output()
        .expect("the loadline binary should run")
}

#[test]
fn version_names_the_tool_and_its_version() {
    let output = loadline(&["--version"]);
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        String::from_utf8_lossy(&output.stdout).trim(),
        format!("loadline {}", env!("CARGO_PKG_VERSION"))
    );
}

#[test]
fn wrong_usage_exits_with_2() {
    let output = loadline(&["--no-such-option"]);
    assert_eq!(output.status.code(), Some(2));
}

#[test]
fn no_command_shows_the_help_and_exits_with_2() {
    let output = loadline(&[]);
    assert_eq!(output.status.code(), Some(2));
    assert!(output.stdout.is_empty());
    let help = String::from_utf8_lossy(&output.stderr);
    assert!(help.contains("Usage:"), "{help}");
    let lists_check = |line: &str| line.trim_start().starts_with("check ");
    assert!(help.lines().any(lists_check), "{help}");
}

#[test]
fn the_help_says_that_a_mistake_in_the_config_exits_with_2() {
    let output = loadline(&["--help"]);
    let help = String::from_utf8_lossy(&output.stdout);
    let codes = help.lines().find(|line| line.starts_with("Exit codes:"));
    assert!(
        codes.is_some_and(|codes| codes.contains("2 wrong usage, a mistake in loadline.toml")),
        "{help}"
    );
}

#[test]
fn the_help_for_check_explains_its_options_and_exit_codes() {
    let output = loadline(&["check", "--help"]);
    assert_eq!(output.status.code(), Some(0));
    let help = String::from_utf8_lossy(&output.stdout);
    for expected in [
        "--json ",
        "one JSON object",
        "--strict ",
        "on warnings too",
        "1 problems found, or warnings with --strict",
    ] {
        assert!(help.contains(expected), "{expected:?} is not in {help}");
    }
}

#[test]
fn the_help_for_show_and_status_explains_their_exit_codes() {
    for (command, expected) in [
        (
            "show",
            "1 at least one ID has no record that can be printed",
        ),
        ("status", "0 whatever it finds"),
    ] {
        let output = loadline(&[command, "--help"]);
        assert_eq!(output.status.code(), Some(0));
        let help = String::from_utf8_lossy(&output.stdout);
        for expected in [expected, "2 wrong usage", "--json", "one JSON object"] {
            // It may wrap anywhere.
            let help = help.split_whitespace().collect::<Vec<_>>().join(" ");
            assert!(help.contains(expected), "{expected:?} is not in {help}");
        }
    }
}
