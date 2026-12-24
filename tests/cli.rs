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
