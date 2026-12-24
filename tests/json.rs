//! `loadline check --json`, read back by a parser that is not Loadline's own.

mod common;

use std::fs;
use std::path::Path;

use common::{Run, Sandbox, assert_failure, assert_ok, assert_problem, check, run, write};
use serde_json::{Value, json};

/// Runs the check with `--json` and reads what it printed, which must be one
/// object and a new line, whatever happened.
#[track_caller]
fn check_json(sandbox: &Sandbox, folder: &Path, options: &[&str]) -> (Run, Value) {
    let args = [&["check", "--json"], options].concat();
    parse(run(&mut sandbox.loadline(folder, &args)))
}

#[track_caller]
fn parse(run: Run) -> (Run, Value) {
    let line = run
        .stdout
        .strip_suffix('\n')
        .expect("a new line at the end");
    assert!(!line.contains(char::is_control), "{run:?}");
    let value: Value = serde_json::from_str(line).expect("valid JSON");
    assert_eq!(value["version"], 1);
    assert!(!line.contains("null"), "{run:?}");
    (run, value)
}

#[test]
fn a_passing_check_lists_every_file() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    let (run, value) = check_json(&sandbox, &repo, &[]);
    let nothing = json!({
        "version": 1,
        "status": "passed",
        "findings": [],
        "files": [],
        "binary_files_skipped": 0,
    });
    assert_eq!(value, nothing);
    assert_eq!((run.code, run.stderr.as_str()), (Some(0), ""));

    write(&repo, "AGENTS.md", "x".repeat(400));
    write(&repo, "CLAUDE.md", "@AGENTS.md");
    write(&repo, "docs/logo.png", b"\x89PNG\0");
    for number in 0..5 {
        write(&repo, format!("docs/{number}.md"), "x");
    }
    write(
        &repo,
        "loadline.toml",
        "version = 1\nlimits.'docs/**' = 9\n",
    );
    sandbox.commit(&repo);
    let (run, value) = check_json(&sandbox, &repo, &["--strict"]);
    // Unlike the text, which names only three.
    let text = "ok: docs/0.md 1 of 9 tokens, docs/1.md 1 of 9 tokens, docs/2.md 1 of 9 tokens \
                and 4 more (estimated, 1 binary file skipped)";
    assert_ok(&check(&sandbox, &repo), text);
    let mut files = vec![
        json!({"path": "AGENTS.md", "tokens": 100, "limit": 4000, "import_count": 0}),
        json!({"path": "CLAUDE.md", "tokens": 103, "limit": 4000, "import_count": 1}),
    ];
    files.extend((0..5).map(|number| {
        let path = format!("docs/{number}.md");
        json!({"path": path, "tokens": 1, "limit": 9, "import_count": 0})
    }));
    let expected = json!({
        "version": 1,
        "status": "passed",
        "findings": [],
        "files": files,
        "binary_files_skipped": 1,
    });
    assert_eq!(value, expected);
    assert_eq!((run.code, run.stderr.as_str()), (Some(0), ""));
}

/// Each finding has the same message as the text, but not joined to the rest.
#[test]
fn findings_are_in_order_of_severity_with_every_field_that_applies() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    write(&repo, "AGENTS.md", "@~/me.md and @gone.md");
    write(&repo, "docs/plan.md", "x".repeat(400));
    let config = "version = 1\n[limits]\n\"docs/plan.md\" = 99\n\"docs\" = 5\n\"*.txt\" = 5\n";
    write(&repo, "loadline.toml", config);
    let (json_run, value) = check_json(&sandbox, &repo, &[]);
    assert_eq!(value["status"], "failed");
    assert_eq!(json_run.code, Some(1));
    let findings = value["findings"].as_array().unwrap();
    let mut short = Vec::new();
    for finding in findings {
        let mut finding = finding.as_object().unwrap().clone();
        finding.remove("message").unwrap();
        finding.remove("next_step").unwrap();
        short.push(Value::Object(finding));
    }
    assert_eq!(
        Value::from(short),
        json!([
            {"severity": "error", "kind": "file-over-limit", "path": "docs/plan.md"},
            {
                "severity": "warning",
                "kind": "limit-on-folder",
                "path": "loadline.toml",
                "line": 4,
            },
            {
                "severity": "warning",
                "kind": "limit-matches-nothing",
                "path": "loadline.toml",
                "line": 5,
            },
            {
                "severity": "warning",
                "kind": "import-missing",
                "path": "AGENTS.md",
                "import": "gone.md",
            },
            {
                "severity": "note",
                "kind": "import-from-home",
                "path": "AGENTS.md",
                "import": "~/me.md",
            },
        ])
    );
    // The file over its limit is among the others.
    assert_eq!(value["files"][1]["path"], "docs/plan.md");
    assert_eq!(value["files"][1]["tokens"], 100);

    let text = check(&sandbox, &repo);
    assert_problem(&text, &["docs/plan.md is 100 tokens"]);
    let lines: Vec<_> = text.stdout.lines().collect();
    assert_eq!(lines.len(), findings.len() + 1);
    for (line, finding) in lines.iter().zip(findings) {
        let part = |name: &str| finding[name].as_str().unwrap();
        let (severity, message) = (part("severity"), part("message"));
        assert_eq!(
            *line,
            format!("{severity}: {message} {}", part("next_step"))
        );
    }
}

/// The severity, kind, path and import of each finding.
fn summaries(value: &Value) -> Vec<String> {
    let findings = value["findings"].as_array().unwrap().iter();
    let summaries = findings.map(|finding| {
        let fields = ["severity", "kind", "path", "import"];
        let fields = fields.iter().filter_map(|name| finding[name].as_str());
        fields.collect::<Vec<_>>().join(" ")
    });
    summaries.collect()
}

/// These two have the kinds that no other test reads from JSON.
#[test]
fn less_common_findings_have_their_kinds() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    write(&repo, "AGENTS.md", r"@a\b.md @logo.png @../out.md @1.md");
    write(&repo, "logo.png", b"\0");
    for step in 1..=5 {
        write(&repo, format!("{step}.md"), format!("@{}.md", step + 1));
    }
    // Text, by its start, and over 10 MiB, by its size.
    write(&repo, "big/AGENTS.md", "x".repeat(8_000));
    let big = fs::File::options()
        .write(true)
        .open(repo.join("big/AGENTS.md"));
    big.unwrap().set_len((10 << 20) + 1).unwrap();
    write(&repo, "loadline.toml", "version = 1");
    write(&repo, ".gitignore", "loadline.toml");
    let (_, value) = check_json(&sandbox, &repo, &[]);
    assert_eq!(
        summaries(&value),
        [
            "error file-too-large-to-read big/AGENTS.md",
            "warning config-ignored loadline.toml",
            r"warning import-backslash AGENTS.md a\b.md",
            "warning import-too-deep 4.md 5.md",
            "note import-from-outside AGENTS.md ../out.md",
            "note import-binary AGENTS.md logo.png",
        ]
    );
}

/// Unix only, because Windows may not allow symlinks. A link to itself stands in
/// for a file without permission, which would not stop root from reading it.
#[cfg(unix)]
#[test]
fn findings_about_links_and_special_files_have_their_kinds() {
    use std::os::unix::fs::symlink;

    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    write(&repo, "AGENTS.md", "@broken @loop @socket");
    symlink("gone", repo.join("broken")).unwrap();
    symlink("loop", repo.join("loop")).unwrap();
    let _socket = std::os::unix::net::UnixListener::bind(repo.join("socket")).unwrap();
    symlink("CLAUDE.md", repo.join("CLAUDE.md")).unwrap();
    write(&repo, "docs/a.txt", "x");
    symlink(".gitignore", repo.join("docs/.gitignore")).unwrap();
    let (_, value) = check_json(&sandbox, &repo, &[]);
    assert_eq!(
        summaries(&value),
        [
            "error file-unreadable CLAUDE.md",
            "warning import-broken-link AGENTS.md broken",
            "warning import-unreadable AGENTS.md loop",
            "warning import-not-a-file AGENTS.md socket",
            "note git-warning",
        ]
    );
}

#[test]
fn strict_changes_the_status_but_not_the_findings() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    write(&repo, "AGENTS.md", "@gone.md");
    let (lenient_run, lenient) = check_json(&sandbox, &repo, &[]);
    let (strict_run, strict) = check_json(&sandbox, &repo, &["--strict"]);
    assert_eq!((lenient_run.code, strict_run.code), (Some(0), Some(1)));
    assert_eq!(lenient["status"], "passed");
    assert_eq!(strict["status"], "failed");
    assert_eq!(lenient["findings"], strict["findings"]);
    assert_eq!(lenient["findings"][0]["severity"], "warning");
}

/// Asserts that the check could not run, and says so on stdout and stderr.
#[track_caller]
fn assert_error(run: Run, message: &str, path: Option<&str>, line: Option<usize>) {
    let (run, value) = parse(run);
    let full = value["error"]["message"].as_str().unwrap();
    assert!(full.contains(message), "{full:?}");
    assert_eq!(run.stderr, format!("error: {full}\n"));
    assert_eq!(run.code, Some(2));
    let mut error = json!({"message": full});
    if let Some(path) = path {
        error["path"] = path.into();
    }
    if let Some(line) = line {
        error["line"] = line.into();
    }
    let expected = json!({"version": 1, "status": "error", "error": error});
    assert_eq!(value, expected);
}

/// E-011.
#[test]
fn an_error_that_stops_the_check_is_json_too() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    let json = ["check", "--json"];
    let folder = sandbox.path("plain");
    fs::create_dir(&folder).unwrap();
    let outside = run(&mut sandbox.loadline(&folder, &json));
    assert_error(outside, "not in a Git repository", None, None);
    let no_git = run(sandbox.loadline(&repo, &json).env("PATH", &folder));
    assert_error(no_git, "could not find Git", None, None);

    let config = Some("loadline.toml");
    write(&repo, "loadline.toml", "version = 1\n\n[limit]\n");
    let mistake = run(&mut sandbox.loadline(&repo, &json));
    assert_error(mistake, "Did you mean `limits`?", config, Some(3));
    write(&repo, "loadline.toml", "");
    let no_version = run(&mut sandbox.loadline(&repo, &json));
    assert_error(no_version, "has no version", config, None);

    // Without the option, there is only the message.
    assert_failure(&check(&sandbox, &folder), &["not in a Git repository"]);
}

/// Git explains this on several lines.
#[test]
fn an_error_may_have_several_lines() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    write(&repo, ".git/index", "not an index");
    let run = run(&mut sandbox.loadline(&repo, &["check", "--json"]));
    assert_error(run, "\n  fatal:", None, None);
}

/// A command line that is wrong gets no JSON, because it might not have asked.
#[test]
fn wrong_usage_prints_nothing_on_stdout() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    let run = run(&mut sandbox.loadline(&repo, &["check", "--json", "--jsonn"]));
    assert_failure(&run, &["--jsonn"]);
}

#[test]
fn a_closed_pipe_is_not_an_error() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    let (reader, writer) = std::io::pipe().unwrap();
    drop(reader);
    let mut command = sandbox.loadline(&repo, &["check", "--json"]);
    let run = run(command.stdout(writer));
    assert_eq!((run.code, run.stderr.as_str()), (Some(0), ""));
}

/// E-006 and E-007. An agent has to be able to open the path that it is given.
#[test]
fn paths_are_exact_and_messages_are_safe_to_print() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    let folder = "it's 日本\u{202e}/Zoë";
    write(&repo, format!("{folder}/AGENTS.md"), "@go\u{202e}\x1bne.md");
    let (run, value) = check_json(&sandbox, &repo, &[]);
    assert!(!run.stdout.contains(['\u{202e}', '\x1b']), "{run:?}");
    let path = format!("{folder}/AGENTS.md");
    assert_eq!(value["files"][0]["path"], path);
    let finding = &value["findings"][0];
    assert_eq!(finding["path"], path);
    assert_eq!(finding["import"], "go\u{202e}\u{1b}ne.md");
    let message = finding["message"].as_str().unwrap();
    let expected =
        r"it's 日本\u{202e}/Zoë/AGENTS.md imports @go\u{202e}\u{1b}ne.md, which is not counted";
    assert!(message.starts_with(expected), "{message}");
}

/// Windows does not allow these names.
#[cfg(unix)]
#[test]
fn paths_may_have_quotes_backslashes_and_control_characters() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    let path = "a\nb\"c\\\x1b[31m\t/AGENTS.md";
    write(&repo, path, "x");
    let (_, value) = check_json(&sandbox, &repo, &[]);
    assert_eq!(value["files"][0]["path"], path);
}

/// Other platforms do not allow names that are not valid Unicode.
#[cfg(target_os = "linux")]
#[test]
fn bytes_that_are_not_unicode_are_replaced() {
    use std::os::unix::ffi::OsStrExt;

    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    let path = std::ffi::OsStr::from_bytes(b"caf\xe9/AGENTS.md");
    write(&repo, path, "x");
    let (_, value) = check_json(&sandbox, &repo, &[]);
    assert_eq!(value["files"][0]["path"], "caf\u{fffd}/AGENTS.md");
}

/// E-039.
#[test]
fn no_finding_is_left_out() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    let imports: Vec<_> = (0..300).map(|number| format!("@{number}.md")).collect();
    write(&repo, "AGENTS.md", imports.join("\n"));
    let (_, value) = check_json(&sandbox, &repo, &[]);
    let findings = value["findings"].as_array().unwrap();
    let named: Vec<_> = findings
        .iter()
        .map(|finding| format!("@{}", finding["import"].as_str().unwrap()))
        .collect();
    assert_eq!(named, imports);
}
