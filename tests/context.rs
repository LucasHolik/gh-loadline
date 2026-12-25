//! Which records `context` prints for a path, in which order, and within which size.

mod common;

use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};

use common::{Run, Sandbox, assert_failure, assert_ok, run, write};
use serde_json::{Value, json};

/// Writes a record with this ID and these other lines of frontmatter. Its folder and
/// its status, if none is given, follow from the ID.
fn record(repo: &Path, id: &str, fields: &str, body: &str) -> String {
    let (folder, status) = match &id[..1] {
        "D" => ("decisions", "accepted"),
        "B" => ("bugs", "open"),
        _ => ("edge-cases", "handled"),
    };
    let mut text = format!("---\nid: {id}\n");
    if !fields.contains("title:") {
        let _ = writeln!(text, "title: About {id}");
    }
    if !fields.contains("status:") {
        let _ = writeln!(text, "status: {status}");
    }
    let _ = writeln!(text, "{fields}\n---\n\n{body}");
    let path = format!("docs/{folder}/{id}.md");
    write(repo, &path, text);
    path
}

fn context(sandbox: &Sandbox, folder: &Path, args: &[&str]) -> Run {
    run(&mut sandbox.loadline(folder, &[&["context"], args].concat()))
}

/// Runs the command with `--json`, which must succeed.
#[track_caller]
fn context_json(sandbox: &Sandbox, folder: &Path, args: &[&str]) -> Value {
    let run = context(sandbox, folder, &[&["--json"], args].concat());
    assert_eq!((run.code, run.stderr.as_str()), (Some(0), ""), "{run:?}");
    serde_json::from_str(&run.stdout).unwrap()
}

/// The IDs in a list of the JSON.
fn ids(json: &Value, list: &str) -> Vec<String> {
    let entries = json[list].as_array().unwrap().iter();
    let ids = entries.map(|entry| entry["id"].as_str().unwrap().to_owned());
    ids.collect()
}

/// The IDs of the records that apply, the best first. All must fit.
#[track_caller]
fn applying(sandbox: &Sandbox, folder: &Path, args: &[&str]) -> Vec<String> {
    let json = context_json(sandbox, folder, args);
    assert_eq!(json["left_out"], json!([]), "{json}");
    ids(&json, "records")
}

/// The tokens in some output, by the definition in the specification.
fn tokens(output: &str) -> usize {
    output.replace("\r\n", "\n").chars().count().div_ceil(4)
}

#[test]
fn a_record_is_printed_with_why_it_applies() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    let fields = "title: Keep sessions in cookies\ndate: 2026-12-24\npaths: [src/auth/**]";
    record(&repo, "D-012", fields, "Why.\n\n## More\n\n\ttabs stay\n\n");
    record(&repo, "B-003", "paths: [src/other.rs]", "Not about this.");
    record(&repo, "E-001", "", "Cited.");
    let code = "//\n// See D-012 and E-001.\n// D-012\n";
    write(&repo, "src/auth/login.rs", code);
    let expected = "\
2 records apply to src/auth/login.rs.

## D-012: Keep sessions in cookies
accepted, 2026-12-24, docs/decisions/D-012.md
Why: cited at src/auth/login.rs:2; matches src/auth/**

  Why.

  ## More

  \ttabs stay

## E-001: About E-001
handled, docs/edge-cases/E-001.md
Why: cited at src/auth/login.rs:2

  Cited.";
    let run = context(&sandbox, &repo, &["src/auth/login.rs"]);
    assert_ok(&run, expected);

    let json = context_json(&sandbox, &repo, &["src/auth/login.rs"]);
    let size = fs::read_to_string(repo.join("docs/decisions/D-012.md"));
    let expected = json!({
        "version": 1,
        "status": "passed",
        "paths": ["src/auth/login.rs"],
        "unreadable": [],
        "gaps": [],
        "missing_paths": [],
        "missing_records": [],
        "unreplaced_records": [],
        "records": [
            {
                "id": "D-012",
                "title": "Keep sessions in cookies",
                "status": "accepted",
                "group": "active",
                "date": "2026-12-24",
                "path": "docs/decisions/D-012.md",
                "tokens": tokens(&size.unwrap()),
                "reasons": [
                    {"kind": "citation", "path": "src/auth/login.rs", "line": 2},
                    {"kind": "pattern", "pattern": "src/auth/**"},
                ],
                "body": "Why.\n\n## More\n\n\ttabs stay",
            },
            {
                "id": "E-001",
                "title": "About E-001",
                "status": "handled",
                "group": "active",
                "path": "docs/edge-cases/E-001.md",
                "tokens": json["records"][1]["tokens"],
                "reasons": [{"kind": "citation", "path": "src/auth/login.rs", "line": 2}],
                "body": "Cited.",
            },
        ],
        "left_out": [],
        "cut": {},
        "limit": 4000,
        "retired_left_out": 0,
    });
    assert_eq!(json, expected);
}

#[test]
fn it_is_said_if_nothing_applies() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    write(&repo, "a.rs", "x");
    let because = "because Loadline found none in docs/decisions, docs/bugs and docs/edge-cases.";
    // Decisions in another format are none.
    for path in [
        "a.rs",
        "docs/decisions/0001-x.md",
        "docs/decisions/D-001-x.md",
    ] {
        let title = if path.contains("D-") {
            "# D-001: x"
        } else {
            "x"
        };
        write(&repo, path, title);
        let none = format!("No record applies to {path}, {because}");
        assert_ok(&context(&sandbox, &repo, &[path]), &none);
    }
    let json = context_json(&sandbox, &repo, &["docs"]);
    let folders = json!(["docs/decisions", "docs/bugs", "docs/edge-cases"]);
    assert_eq!(json["no_records_in"], folders);
    let run = context(&sandbox, &repo, &["--changed"]);
    assert!(run.stdout.contains(because), "{run:?}");

    // Many folders are counted.
    let types = ["one", "two", "three"].map(|name| {
        let prefix = name[..2].to_uppercase();
        format!("[records.{name}]\nprefix = \"{prefix}\"\nfolder = \"{name}\"\nopen = [\"x\"]\n")
    });
    write(
        &repo,
        "loadline.toml",
        format!("version = 1\n{}", types.concat()),
    );
    fs::remove_dir_all(repo.join("docs")).unwrap();
    let run = context(&sandbox, &repo, &["a.rs"]);
    assert_ok(
        &run,
        &format!(
            "No record applies to a.rs, {}",
            because
                .replace(" and ", ", ")
                .replace("cases.", "cases and 3 more.")
        ),
    );
    fs::remove_file(repo.join("loadline.toml")).unwrap();
    write(&repo, "a.rs", "x");

    record(&repo, "D-001", "paths: [b.rs]", "");
    let run = context(&sandbox, &repo, &["a.rs"]);
    assert_ok(&run, "No record applies to a.rs.");
    let json = context_json(&sandbox, &repo, &["a.rs"]);
    assert_eq!(json["records"], json!([]));
    assert_eq!(json.get("no_records_in"), None);
}

/// Without `--all`, retired records are only counted.
#[test]
fn retired_records_are_counted_unless_asked_for() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    record(&repo, "B-001", "status: fixed\npaths: [a.rs]", "Gone.");
    record(&repo, "B-002", "status: fixed\npaths: [b.rs]", "Gone.");
    record(&repo, "D-001", "status: withdrawn", "Gone.");
    write(&repo, "a.rs", "// D-001");
    write(&repo, "b.rs", "");
    let expected = "No open or active record applies to a.rs.\n\n\
                    2 retired records apply too. `--all` includes them.";
    assert_ok(&context(&sandbox, &repo, &["a.rs"]), expected);
    let json = context_json(&sandbox, &repo, &["a.rs"]);
    assert_eq!(json["retired_left_out"], 2);
    let expected = "No open or active record applies to b.rs.\n\n\
                    1 retired record applies too. `--all` includes it.";
    assert_ok(&context(&sandbox, &repo, &["b.rs"]), expected);

    let json = context_json(&sandbox, &repo, &["a.rs", "--all"]);
    assert_eq!(ids(&json, "records"), ["D-001", "B-001"]);
    assert_eq!(json.get("retired_left_out"), None);
    let run = context(&sandbox, &repo, &["a.rs", "--all"]);
    assert!(!run.stdout.contains("retired"), "{run:?}");
}

/// Open, cited, most specific, newest, highest ID. Each differs from the one before
/// it in one thing that makes it worse, and would come first by the next.
#[test]
fn the_best_records_come_first() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    let order = [
        ("B-001", "paths: ['*']"),
        ("D-001", "paths: ['*.rs']"),
        ("D-002", "date: 2020-01-01"),
        ("D-003", "date: 2019-12-31\npaths: [a.rs]"),
        ("D-004", "date: 2026-01-01\npaths: ['**/a.rs']"),
        ("D-0099", "date: 2025-01-02\npaths: ['*.rs']"),
        ("D-005", "date: 2025-01-01\npaths: ['*.rs']"),
        ("D-0100", "paths: ['*.rs']"),
        ("E-099", "paths: ['*.rs']"),
        ("D-0098", "paths: ['*.rs']"),
        ("E-098", "paths: ['*.rs']"),
        ("D-0101", "status: withdrawn\npaths: [a.rs]"),
    ];
    for (id, fields) in order {
        record(&repo, id, fields, "");
    }
    write(&repo, "a.rs", "// D-001 D-002");
    let expected = order.map(|(id, _)| id);
    assert_eq!(applying(&sandbox, &repo, &["a.rs", "--all"]), expected);
}

/// An edge case that will stay as it is does not come before what needs attention or
/// what the file cites, however well its pattern matches.
#[test]
fn an_accepted_edge_case_is_active() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    record(&repo, "E-001", "status: open\npaths: ['*']", "");
    record(&repo, "D-001", "", "");
    record(&repo, "E-002", "status: accepted\npaths: [a.rs]", "");
    write(&repo, "a.rs", "// D-001");
    let json = context_json(&sandbox, &repo, &["a.rs"]);
    assert_eq!(ids(&json, "records"), ["E-001", "D-001", "E-002"]);
    assert_eq!(json["records"][2]["status"], "accepted");
    assert_eq!(json["records"][2]["group"], "active");
    assert_eq!(json["retired_left_out"], 0);
}

/// Two records with one ID are a mistake, but either may be the one that matters.
#[test]
fn a_record_with_an_error_elsewhere_is_used() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    record(&repo, "D-001", "", "One.");
    let text = "---\nid: D-001\ntitle: x\nstatus: open\ndate: soon\n---\nTwo.";
    write(&repo, "docs/decisions/D-002-x.md", text);
    write(&repo, "a.rs", "// D-001");
    let json = context_json(&sandbox, &repo, &["a.rs"]);
    assert_eq!(ids(&json, "records"), ["D-001", "D-001"]);
    assert_eq!(json["records"][0]["body"], "Two.");
    assert_eq!(json["unreadable"], json!([]));
}

/// The records of a repository in which D-001 was replaced by D-002, and that by
/// D-003 and D-004.
fn with_replacements(repo: &Path) {
    record(repo, "D-001", "status: superseded", "");
    let fields = "status: superseded\nsupersedes: D-001";
    record(repo, "D-002", fields, "");
    record(repo, "D-003", "supersedes: D-002", "");
    record(repo, "D-004", "supersedes: D-002", "");
}

#[test]
fn a_citation_of_a_superseded_record_leads_to_its_replacements() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    with_replacements(&repo);
    write(&repo, "a.rs", "// D-001");
    // Both lead to the same records, which are printed once.
    write(&repo, "b.rs", "// D-001 D-002\n// D-003");

    let run = context(&sandbox, &repo, &["a.rs"]);
    let why = "Why: a.rs:1 cites D-001, which this replaced\n";
    assert_eq!(run.stdout.matches(why).count(), 2, "{run:?}");
    let retired = "1 retired record applies too.";
    assert!(run.stdout.contains(retired), "{run:?}");

    let json = context_json(&sandbox, &repo, &["b.rs"]);
    assert_eq!(ids(&json, "records"), ["D-004", "D-003"]);
    // The record itself comes before those that it replaced.
    let expected = json!([
        {"kind": "citation", "path": "b.rs", "line": 2},
        {"kind": "citation", "path": "b.rs", "line": 1, "replaced_id": "D-001"},
    ]);
    assert_eq!(json["records"][1]["reasons"], expected);
    assert_eq!(json["records"][1]["more_reasons"], 1);
}

/// The records of a repository without the table, so nothing else reports this.
mod superseded_by_what_is_not_known {
    use super::*;

    /// What is said about the citations in `a.rs`, in the text and in the JSON.
    fn unreplaced(sandbox: &Sandbox, repo: &Path) -> (String, Value) {
        let run = context(sandbox, repo, &["a.rs"]);
        let start = "Superseded by a record that is not known: ";
        let line = run.stdout.lines().find_map(|line| line.strip_prefix(start));
        let json = context_json(sandbox, repo, &["a.rs"]);
        (
            line.unwrap_or_default().to_owned(),
            json["unreplaced_records"].clone(),
        )
    }

    #[test]
    fn is_said_if_no_record_supersedes_it() {
        let sandbox = Sandbox::new();
        let repo = sandbox.repo("repo");
        record(&repo, "D-001", "status: superseded", "");
        record(&repo, "D-002", "status: superseded", "");
        write(&repo, "a.rs", "\n// D-001\n// D-001");
        let (line, json) = unreplaced(&sandbox, &repo);
        assert_eq!(line, "D-001 (a.rs:2).");
        write(&repo, "b.rs", "// D-001");
        let both = context_json(&sandbox, &repo, &["a.rs", "b.rs"]);
        assert_eq!(both["unreplaced_records"], json);
        let expected = json!([{"id": "D-001", "path": "a.rs", "line": 2}]);
        assert_eq!(json, expected);

        // The replacement was replaced in turn.
        record(&repo, "D-002", "status: superseded\nsupersedes: D-001", "");
        let (line, json) = unreplaced(&sandbox, &repo);
        assert_eq!(line, "D-002 (a.rs:2 cites D-001, which this replaced).");
        let expected = json!([{"id": "D-002", "path": "a.rs", "line": 2, "replaced_id": "D-001"}]);
        assert_eq!(json, expected);

        // Each says that it replaced the other.
        record(&repo, "D-001", "status: superseded\nsupersedes: D-002", "");
        assert_eq!(unreplaced(&sandbox, &repo).0, "D-001 (a.rs:2).");

        record(&repo, "D-001", "status: superseded", "");
        record(&repo, "D-002", "supersedes: D-001", "");
        assert_eq!(unreplaced(&sandbox, &repo), (String::new(), json!([])));
    }

    #[test]
    fn names_the_files_that_may_have_replaced_it() {
        let sandbox = Sandbox::new();
        let repo = sandbox.repo("repo");
        record(
            &repo,
            "D-001",
            "status: superseded\nsupersedes: [D-001, {}]",
            "",
        );
        write(&repo, "a.rs", "// D-001");
        let two = "docs/decisions/D-002.md";
        for (fields, body) in [
            ("supersedes: {by: D-001}", ""),
            ("supersedes: D-001\nsupersedes: D-003", ""),
            ("supersedes: [D-001, x]", ""),
            // The whole record cannot be used.
            ("supersedes: D-001\nstatus: acepted", ""),
            ("supersedes: D-001\nx: a: b", ""),
        ] {
            record(&repo, "D-002", fields, body);
            let (line, json) = unreplaced(&sandbox, &repo);
            assert_eq!(
                line,
                format!("D-001 (a.rs:1, perhaps by {two})."),
                "{fields}"
            );
            assert_eq!(json[0]["perhaps_by"], json!([two]), "{fields}");
        }
        // A replacement that is known does not hide another.
        record(&repo, "D-003", "supersedes: D-001", "");
        assert!(unreplaced(&sandbox, &repo).0.contains(two));
        let json = context_json(&sandbox, &repo, &["a.rs"]);
        assert_eq!(ids(&json, "records"), ["D-003"]);

        for id in ["D-004", "D-005", "D-006"] {
            record(&repo, id, "supersedes: {by: D-001}", "");
        }
        let (_, json) = unreplaced(&sandbox, &repo);
        assert_eq!(json[0]["perhaps_by"].as_array().unwrap().len(), 3);
        record(&repo, "D-001", "status: superseded", "");
        let (_, json) = unreplaced(&sandbox, &repo);
        assert_eq!(json[0]["perhaps_by"].as_array().unwrap().len(), 3);
    }

    /// B-003. The one that is known must not be called unknown.
    #[test]
    fn is_only_perhaps_so_if_a_replacement_is_known() {
        let sandbox = Sandbox::new();
        let repo = sandbox.repo("repo");
        record(&repo, "D-001", "status: superseded", "");
        record(&repo, "D-002", "supersedes: D-001", "");
        record(&repo, "D-003", "supersedes: {by: D-001}", "");
        write(&repo, "a.rs", "// D-001");
        let three = "docs/decisions/D-003.md";
        let (line, json) = unreplaced(&sandbox, &repo);
        let expected =
            format!("perhaps D-001 (a.rs:1, superseded by D-002, and perhaps by {three}).");
        assert_eq!(line, expected);
        let expected = json!([{
            "id": "D-001",
            "path": "a.rs",
            "line": 1,
            "also_replaced_by": ["D-002"],
            "perhaps_by": [three],
        }]);
        assert_eq!(json, expected);

        // This leads nowhere, so nothing is known.
        record(&repo, "D-002", "status: superseded\nsupersedes: D-001", "");
        let (line, json) = unreplaced(&sandbox, &repo);
        let start = format!("D-001 (a.rs:1, perhaps by {three}), D-002 (a.rs:1 cites D-001");
        assert!(line.starts_with(&start), "{line}");
        assert_eq!(json[0].get("also_replaced_by"), None);
        // Neither does this one where another does, and nor does the record itself.
        record(&repo, "D-001", "status: superseded\nsupersedes: D-001", "");
        record(&repo, "D-004", "supersedes: D-001", "");
        let (line, json) = unreplaced(&sandbox, &repo);
        let start = "perhaps D-001 (a.rs:1, superseded by D-004, and perhaps by ";
        assert!(line.starts_with(start), "{line}");
        assert_eq!(json[0]["also_replaced_by"], json!(["D-004"]));
    }

    /// However many replacements are known, the entry must not lose its place to them.
    #[test]
    fn names_only_a_few_of_many_replacements_that_are_known() {
        let sandbox = Sandbox::new();
        let repo = sandbox.repo("repo");
        record(&repo, "D-001", "status: superseded", "");
        record(&repo, "D-002", "supersedes: {by: D-001}", "");
        for number in 100..500 {
            record(&repo, &format!("D-{number}"), "supersedes: D-001", "");
        }
        write(&repo, "a.rs", "// D-001");
        let (line, json) = unreplaced(&sandbox, &repo);
        let expected = "perhaps D-001 (a.rs:1, superseded by D-100, D-101, D-102 and 397 more, and \
                        perhaps by docs/decisions/D-002.md).";
        assert_eq!(line, expected);
        let expected = json!([{
            "id": "D-001",
            "path": "a.rs",
            "line": 1,
            "also_replaced_by": ["D-100", "D-101", "D-102"],
            "more_replacements": 397,
            "perhaps_by": ["docs/decisions/D-002.md"],
        }]);
        assert_eq!(json, expected);
    }

    #[test]
    fn is_counted_if_there_are_many() {
        let sandbox = Sandbox::new();
        let repo = sandbox.repo("repo");
        let mut code = String::new();
        for number in 1_000..1_100 {
            let id = format!("D-{number}");
            record(&repo, &id, "status: superseded", "");
            code += &format!("{id} ");
        }
        write(&repo, "a.rs", code);
        let (line, json) = unreplaced(&sandbox, &repo);
        assert!(line.ends_with("D-1004 (a.rs:1), 95 more."), "{line}");
        let cut = context_json(&sandbox, &repo, &["a.rs"])["cut"].clone();
        let cut = usize::try_from(cut["unreplaced_records"].as_u64().unwrap()).unwrap();
        assert_eq!(json.as_array().unwrap().len() + cut, 100);
    }
}

#[test]
fn an_id_without_a_record_is_named_once() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    record(&repo, "D-001", "", "");
    write(&repo, "a.rs", "\n// D-099 D-001\n// D-099");
    write(&repo, "b.rs", "// D-099 COVID-019 D-098");
    let run = context(&sandbox, &repo, &["a.rs", "b.rs"]);
    let line = "\n\nIDs that are cited, but that no record has: D-099 (a.rs:2), D-098 (b.rs:1).\n";
    assert!(run.stdout.ends_with(line), "{run:?}");
    let json = context_json(&sandbox, &repo, &["a.rs"]);
    let expected = json!([{"id": "D-099", "path": "a.rs", "line": 2}]);
    assert_eq!(json["missing_records"], expected);

    let many: String = (200..1_200).map(|id| format!("D-{id} ")).collect();
    write(&repo, "a.rs", many);
    let run = context(&sandbox, &repo, &["a.rs"]);
    assert!(run.stdout.contains("D-204 (a.rs:1), 995 more."), "{run:?}");
}

/// A template next to the records is only an example.
#[test]
fn a_template_cites_nothing() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    record(&repo, "D-001", "", "");
    write(&repo, "docs/decisions/_template.md", "D-001 D-099");
    let run = context(&sandbox, &repo, &["docs"]);
    assert_ok(&run, "No record applies to docs/.");
}

mod unusable_records {
    use super::*;

    /// They might apply, so what is wrong is said, with or without the table.
    #[test]
    fn are_named_first_with_what_is_wrong() {
        let sandbox = Sandbox::new();
        let repo = sandbox.repo("repo");
        record(&repo, "D-001", "status: acepted", "");
        write(&repo, "docs/bugs/B-002-x.md", "---\nid: B-002\n---\n");
        record(&repo, "D-003", "paths: ['src\\a.rs', 'x/']", "");
        // Nobody asked about these.
        let retired = "status: withdrawn\npaths: ['src\\a.rs']";
        record(&repo, "D-004", retired, "");
        record(&repo, "D-005", "paths: [a.rs]", "");
        write(&repo, "a.rs", "// D-003x D-001");
        for config in [None, Some("version = 1\n[records]\n")] {
            if let Some(config) = config {
                write(&repo, "loadline.toml", config);
            }
            let run = context(&sandbox, &repo, &["a.rs"]);
            let paragraphs: Vec<_> = run.stdout.split("\n\n").collect();
            assert_eq!(paragraphs[0], "1 record applies to a.rs.");
            let lines: Vec<_> = paragraphs[1].lines().collect();
            assert_eq!(lines.len(), 4, "{run:?}");
            assert_eq!(lines[0], "3 records cannot be used, but might apply:");
            // The one that is cited does apply.
            let status = "- docs/decisions/D-001.md:4: `acepted` is not a status of the type \
                          `decision`. Did you mean `accepted`?";
            assert_eq!(lines[1], status);
            let missing = "- docs/bugs/B-002-x.md lacks `title` and `status` in its frontmatter.";
            assert!(lines[2].starts_with(missing), "{run:?}");
            let pattern = "- docs/decisions/D-003.md:5: \"src\\a.rs\" in `paths` has a backslash";
            assert!(lines[3].starts_with(pattern), "{run:?}");
            assert!(lines[3].ends_with(" (and 1 more problem there)"), "{run:?}");
            assert!(paragraphs[2].starts_with("## D-005: "), "{run:?}");
            // It is not missing, because it is named above.
            assert!(!run.stdout.contains("no record has"), "{run:?}");
        }
        let json = context_json(&sandbox, &repo, &["a.rs"]);
        assert_eq!(ids(&json, "unreadable"), ["D-001", "B-002", "D-003"]);
        // The names are those of a finding of `check --json`.
        let status = json!({
            "id": "D-001",
            "path": "docs/decisions/D-001.md",
            "line": 4,
            "message": "docs/decisions/D-001.md:4: `acepted` is not a status of the type `decision`.",
            "next_step": "Did you mean `accepted`?",
        });
        assert_eq!(json["unreadable"][0], status);
        assert_eq!(json["unreadable"][1]["path"], "docs/bugs/B-002-x.md");
        assert_eq!(json["unreadable"][1].get("line"), None);
        assert_eq!(json["unreadable"][2]["line"], 5);
        assert_eq!(json["unreadable"][2]["more_problems"], 1);
        record(&repo, "D-001", "status: acepted\ndate: soon", "");
        let json = context_json(&sandbox, &repo, &["a.rs"]);
        assert_eq!(json["unreadable"][0]["message"], status["message"]);
        assert_eq!(json["unreadable"][0]["more_problems"], 1);
        let json = context_json(&sandbox, &repo, &["a.rs", "--all"]);
        assert_eq!(ids(&json, "unreadable").len(), 4);
    }

    /// D-027. They may be in the format of another tool, so nothing is said until a
    /// file cites one.
    #[test]
    fn without_frontmatter_are_named_if_they_are_cited() {
        let sandbox = Sandbox::new();
        let repo = sandbox.repo("repo");
        let utf_16 = "\u{feff}---\nid: D-002\n---\n".encode_utf16();
        let utf_16: Vec<_> = utf_16.flat_map(u16::to_le_bytes).collect();
        write(
            &repo,
            "docs/decisions/D-001-x.md",
            "# D-001: x\n\nLike D-001.",
        );
        write(&repo, "docs/decisions/D-002-x.md", utf_16);
        write(&repo, "docs/decisions/D-003-x.md", "# D-003: x");
        write(&repo, "a.rs", "// D-002 D-001 D-099");
        write(&repo, "b.rs", "");
        for has_others in [false, true] {
            if has_others {
                record(&repo, "D-004", "", "");
            }
            let run = context(&sandbox, &repo, &["a.rs"]);
            let start = "No record applies to a.rs.\n\n\
                         2 records cannot be used, but might apply:\n\
                         - docs/decisions/D-001-x.md has a name that starts with the ID D-001, but \
                         no frontmatter, because its first line is not `---`. Start the file with";
            assert!(run.stdout.starts_with(start), "{run:?}");
            let second = "\n- docs/decisions/D-002-x.md:1: this line is not valid UTF-8";
            assert!(run.stdout.contains(second), "{run:?}");
            let end = "\n\nIDs that are cited, but that no record has: D-099 (a.rs:1).\n";
            assert!(run.stdout.ends_with(end), "{run:?}");
            let json = context_json(&sandbox, &repo, &["a.rs"]);
            assert_eq!(ids(&json, "unreadable"), ["D-001", "D-002"]);
            assert_eq!(json.get("no_records_in"), None);

            // One does not cite itself.
            for typed in ["b.rs", "docs"] {
                let json = context_json(&sandbox, &repo, &[typed]);
                assert_eq!(json["unreadable"], json!([]), "{typed}");
            }
        }
    }

    /// Nobody means to keep one, and it hides what the record says.
    #[test]
    fn with_a_merge_conflict_at_the_start_are_always_named() {
        let sandbox = Sandbox::new();
        let repo = sandbox.repo("repo");
        let text = "<<<<<<< HEAD\n---\nid: D-001\n=======\n>>>>>>> other\n";
        write(&repo, "docs/decisions/D-001-x.md", text);
        // Not a record by any sign.
        write(&repo, "docs/decisions/README.md", text);
        write(&repo, "a.rs", "");
        let run = context(&sandbox, &repo, &["a.rs"]);
        let start = "No record applies to a.rs.\n\n\
                     1 record cannot be used, but might apply:\n\
                     - docs/decisions/D-001-x.md:1: a merge conflict starts here";
        assert!(run.stdout.starts_with(start), "{run:?}");
        // Whoever has not asked for checks gets no more than before.
        let check = common::check(&sandbox, &repo);
        assert!(
            check.stdout.starts_with("ok: nothing to check"),
            "{check:?}"
        );
    }

    #[test]
    fn are_not_guessed_about_if_they_apply_anyway() {
        let sandbox = Sandbox::new();
        let repo = sandbox.repo("repo");
        record(&repo, "D-001", "paths: ['x/', a.rs]", "");
        write(&repo, "a.rs", "");
        let json = context_json(&sandbox, &repo, &["a.rs"]);
        assert_eq!(ids(&json, "records"), ["D-001"]);
        assert_eq!(json["unreadable"], json!([]));
    }

    #[test]
    fn are_counted_if_there_are_many() {
        let sandbox = Sandbox::new();
        let repo = sandbox.repo("repo");
        for number in 100..140 {
            record(&repo, &format!("D-{number}"), "status: x", "");
        }
        record(&repo, "E-001", "paths: [a.rs]", "Printed.");
        let run = context(&sandbox, &repo, &["a.rs"]);
        let text = &run.stdout;
        assert!(text.contains("40 records cannot be used"), "{run:?}");
        let named = text.matches("- docs/decisions/").count();
        assert!((3..=10).contains(&named), "{run:?}");
        let more = format!("\n- and {} more\n", 40 - named);
        assert!(text.contains(&more), "{run:?}");
        assert!(text.contains("\n  Printed.\n"), "{run:?}");
        let json = context_json(&sandbox, &repo, &["a.rs"]);
        let named = ids(&json, "unreadable").len();
        assert_eq!(json["cut"], json!({"unreadable": 40 - named}));
    }
}

mod paths {
    use super::*;

    /// A repository with records for `src/auth`, one of them for a file that does
    /// not exist.
    fn with_folders(sandbox: &Sandbox) -> PathBuf {
        let repo = sandbox.repo("repo");
        record(&repo, "D-001", "paths: [src/auth/login.rs]", "");
        // `check` calls this an error, but what was meant is clear.
        record(&repo, "D-002", "paths: [src/auth]", "");
        record(&repo, "D-003", "paths: [src/auth/new/x.rs]", "");
        record(&repo, "D-004", "paths: [src/auth2/**]", "");
        record(&repo, "D-005", "paths: ['src/*/**']", "");
        record(&repo, "D-006", "", "");
        write(&repo, "src/auth/login.rs", "x");
        write(&repo, "src/auth/deep/er.rs", "// D-006");
        write(&repo, "src/auth2/a.rs", "x");
        repo
    }

    #[test]
    fn a_folder_stands_for_everything_in_it() {
        let sandbox = Sandbox::new();
        let repo = with_folders(&sandbox);
        let all = |args: &[&str]| {
            let mut ids = applying(&sandbox, &repo, args);
            ids.sort();
            ids
        };
        let auth = ["D-001", "D-002", "D-003", "D-005", "D-006"];
        for typed in ["src/auth", "src/auth/", "./src/auth2/../auth/."] {
            assert_eq!(all(&[typed]), auth, "{typed}");
        }
        assert_eq!(all(&["src/auth/deep"]), ["D-002", "D-005", "D-006"]);
        assert_eq!(all(&["src/auth/login.rs"]), ["D-001", "D-002", "D-005"]);
        assert_eq!(all(&["src/auth2"]), ["D-004", "D-005"]);
        assert_eq!(all(&["."]).len(), 6);
        let run = context(&sandbox, &repo, &["."]);
        let start = "6 records apply to the whole repository.\n";
        assert!(run.stdout.starts_with(start), "{run:?}");
        // The pattern of a folder is no closer to a file than `src/auth/**` is.
        assert_eq!(
            applying(&sandbox, &repo, &["src/auth/login.rs"]),
            ["D-001", "D-002", "D-005"]
        );
    }

    #[test]
    fn a_path_that_does_not_exist_is_matched_and_said_to_be_missing() {
        let sandbox = Sandbox::new();
        let repo = with_folders(&sandbox);
        for (typed, shown, expected) in [
            ("src/auth/x.rs", "src/auth/x.rs", &["D-002", "D-005"][..]),
            ("src/auth/new", "src/auth/new", &["D-003", "D-002", "D-005"]),
            // Only the slash says that this is not a file in `src`.
            ("src/other/", "src/other/", &["D-005"]),
            ("src/other", "src/other", &[]),
            (
                "no/../src/auth/new/x.rs",
                "src/auth/new/x.rs",
                &["D-003", "D-002", "D-005"],
            ),
        ] {
            let json = context_json(&sandbox, &repo, &[typed]);
            assert_eq!(ids(&json, "records"), expected, "{typed}");
            assert_eq!(json["missing_paths"], json!([shown]));
            assert_eq!(json["paths"], json!([shown]));
        }
        let run = context(&sandbox, &repo, &["a.rs", "src/auth/login.rs"]);
        let note = "\nnote: a.rs does not exist, so only the `paths` of records could match.\n";
        assert!(run.stdout.contains(note), "{run:?}");
        let run = context(&sandbox, &repo, &["a", "b", "c", "d"]);
        let note = "\nnote: a, b, c and 1 more do not exist, ";
        assert!(run.stdout.contains(note), "{run:?}");
    }

    /// `src/auth` stands for what is in it too, but only itself is the exact path. The
    /// closest match counts, whatever was asked about last.
    #[test]
    fn the_most_specific_match_decides_the_place() {
        let sandbox = Sandbox::new();
        let repo = sandbox.repo("repo");
        record(&repo, "D-001", "paths: [src/auth]", "");
        record(&repo, "D-002", "paths: ['**/x.rs']", "");
        write(&repo, "src/auth/x.rs", "");
        let file = "src/auth/x.rs";
        assert_eq!(applying(&sandbox, &repo, &[file]), ["D-002", "D-001"]);
        for typed in [["src/auth", file], [file, "src/auth"]] {
            assert_eq!(applying(&sandbox, &repo, &typed), ["D-001", "D-002"]);
        }
    }

    #[test]
    fn a_path_typed_as_a_folder_is_one_before_it_exists() {
        let sandbox = Sandbox::new();
        let repo = sandbox.repo("repo");
        // Matches a file in any folder, but not at the top.
        record(&repo, "D-001", "paths: ['*/*']", "");
        for typed in ["new/", "new/.", "new/x/.."] {
            let json = context_json(&sandbox, &repo, &[typed]);
            assert_eq!(json["paths"], json!(["new/"]), "{typed}");
            assert_eq!(ids(&json, "records"), ["D-001"], "{typed}");
        }
        for typed in ["new", "new.", "x/../new"] {
            let json = context_json(&sandbox, &repo, &[typed]);
            assert_eq!(json["records"], json!([]), "{typed}");
        }
    }

    /// Git remembers what was in it.
    #[test]
    fn a_folder_that_was_deleted_is_still_one() {
        let sandbox = Sandbox::new();
        let repo = sandbox.repo("repo");
        record(&repo, "D-001", "paths: ['*/*']", "");
        record(&repo, "D-002", "paths: ['**/gone.rs']", "");
        write(&repo, "old/gone.rs", "");
        write(&repo, "kept/gone.rs", "");
        write(&repo, "kept/a.rs", "");
        sandbox.commit(&repo);
        fs::remove_dir_all(repo.join("old")).unwrap();
        let json = context_json(&sandbox, &repo, &["old"]);
        assert_eq!(json["paths"], json!(["old/"]));
        assert_eq!(json["missing_paths"], json!(["old/"]));
        assert_eq!(ids(&json, "records"), ["D-002", "D-001"]);
        fs::remove_file(repo.join("kept/gone.rs")).unwrap();
        assert_eq!(applying(&sandbox, &repo, &["kept"]), ["D-002", "D-001"]);
    }

    #[test]
    fn paths_are_relative_to_the_current_folder() {
        let sandbox = Sandbox::new();
        let repo = with_folders(&sandbox);
        let auth = repo.join("src/auth");
        let full = auth.join("login.rs").display().to_string();
        let expected = context_json(&sandbox, &repo, &["src/auth/login.rs"]);
        assert_eq!(expected["paths"], json!(["src/auth/login.rs"]));
        for (folder, typed) in [
            (&auth, "login.rs"),
            (&auth, "./login.rs"),
            (&auth, "../../src/auth/login.rs"),
            (&auth, &full),
            (&repo, &full),
            (&repo, "src//auth/./login.rs"),
        ] {
            assert_eq!(
                context_json(&sandbox, folder, &[typed]),
                expected,
                "{typed}"
            );
        }
        for typed in [".", "../auth/"] {
            let json = context_json(&sandbox, &auth, &[typed]);
            assert_eq!(json["paths"], json!(["src/auth/"]), "{typed}");
        }
        // One thing asked about twice is one.
        let twice = context_json(&sandbox, &repo, &["src/auth/login.rs", &full]);
        assert_eq!(twice, expected);
    }

    #[cfg(windows)]
    #[test]
    fn backslashes_separate_folders_on_windows() {
        let sandbox = Sandbox::new();
        let repo = with_folders(&sandbox);
        let expected = context_json(&sandbox, &repo, &["src/auth/login.rs"]);
        for typed in [r"src\auth\login.rs", r".\src/auth2\..\auth\login.rs"] {
            assert_eq!(context_json(&sandbox, &repo, &[typed]), expected);
        }
        let json = context_json(&sandbox, &repo, &[r"src\other\"]);
        assert_eq!(json["paths"], json!(["src/other/"]));
        // Nothing may contact the server.
        let run = context(&sandbox, &repo, &[r"\\server.invalid\share\a.rs"]);
        assert_failure(&run, &["is outside this repository"]);
    }

    /// As on Windows and macOS, unless the disk was set up otherwise.
    #[test]
    fn the_spelling_on_disk_is_used_where_case_makes_no_difference() {
        let sandbox = Sandbox::new();
        let repo = with_folders(&sandbox);
        let typed = "SRC/Auth/LOGIN.rs";
        let json = context_json(&sandbox, &repo, &[typed]);
        if repo.join(typed).exists() {
            assert_eq!(json["paths"], json!(["src/auth/login.rs"]));
            assert_eq!(ids(&json, "records"), ["D-001", "D-002", "D-005"]);
            let json = context_json(&sandbox, &repo, &["SRC/auth/New.rs"]);
            assert_eq!(json["paths"], json!(["src/auth/New.rs"]));
        } else {
            assert_eq!(json["missing_paths"], json!([typed]));
            assert_eq!(json["records"], json!([]));
        }
    }

    #[test]
    fn a_path_outside_the_repository_is_wrong_usage() {
        let sandbox = Sandbox::new();
        let repo = with_folders(&sandbox);
        write(&sandbox.path("repo2"), "a.rs", "");
        let full = sandbox.path("repo2/a.rs").display().to_string();
        for typed in ["../repo2/a.rs", "..", "src/../../no", &full] {
            let run = context(&sandbox, &repo, &["src", typed]);
            assert_failure(&run, &["is outside this repository. Give paths"]);
        }
        let run = context(&sandbox, &repo, &["--json", "../a.rs"]);
        assert_eq!(run.code, Some(2));
        let json: Value = serde_json::from_str(&run.stdout).unwrap();
        assert_eq!(json["status"], "error");
        let message = json["error"]["message"].as_str().unwrap();
        assert!(message.starts_with("../a.rs is outside"), "{message}");
    }

    #[test]
    fn a_file_that_git_ignores_can_be_asked_about() {
        let sandbox = Sandbox::new();
        let repo = with_folders(&sandbox);
        write(&repo, ".gitignore", "out/\n");
        write(&repo, "out/a.rs", "// D-006");
        assert_eq!(applying(&sandbox, &repo, &["out/a.rs"]), ["D-006"]);
        let json = context_json(&sandbox, &repo, &["out"]);
        assert_eq!(json["records"], json!([]));
        let gap = "Git lists no files in out/, so none were searched for citations.";
        assert_eq!(json["gaps"], json!([gap]));
    }

    #[test]
    fn files_that_cannot_be_searched_are_named() {
        let sandbox = Sandbox::new();
        let repo = with_folders(&sandbox);
        let large = "x".repeat((10 << 20) + 1);
        write(&repo, "logs/a.log", &large);
        write(&repo, "logs/b.bin", large.replacen('x', "\0", 1));
        let one = "note: logs/a.log was not searched for citations, because it is 10.1 MiB, and \
                   Loadline reads no file over 10 MiB.\n";
        for typed in ["logs/a.log", "logs"] {
            let run = context(&sandbox, &repo, &[typed]);
            assert!(run.stdout.ends_with(one), "{run:?}");
        }
        write(&repo, "logs/c.log", &large);
        let run = context(&sandbox, &repo, &["logs"]);
        let two = "note: 2 files were not searched for citations, because they are over 10 MiB or \
                   cannot be read: logs/a.log and logs/c.log.\n";
        assert!(run.stdout.ends_with(two), "{run:?}");
    }

    /// Its files and records belong to it.
    #[test]
    fn another_repository_inside_this_one_is_named() {
        let sandbox = Sandbox::new();
        let repo = with_folders(&sandbox);
        record(&repo, "D-007", "paths: [module]", "");
        sandbox.git(&repo, &["init", "--quiet", "module"]);
        write(&repo, "module/a.rs", "x");
        let gap = "What belongs to another Git repository, such as a submodule, is not included: \
                   module.";
        for typed in [".", "module", "module/a.rs"] {
            let json = context_json(&sandbox, &repo, &[typed]);
            assert_eq!(json["gaps"], json!([gap]), "{typed}");
            let ids = ids(&json, "records");
            assert!(ids.contains(&"D-007".to_owned()), "{typed}");
        }
        let json = context_json(&sandbox, &repo, &["src"]);
        assert_eq!(json["gaps"], json!([]));

        // Once, however many paths lead to one.
        sandbox.git(&repo, &["init", "--quiet", "another"]);
        write(&repo, "another/a.rs", "x");
        let typed = [".", "module", "another", "module/a.rs"];
        let json = context_json(&sandbox, &repo, &typed);
        let gap = gap.replace("module.", "another, module.");
        assert_eq!(json["gaps"], json!([gap]));
    }

    #[test]
    fn a_sparse_checkout_is_named() {
        let sandbox = Sandbox::new();
        let repo = with_folders(&sandbox);
        record(&repo, "D-007", "paths: ['**/a.rs']", "");
        sandbox.commit(&repo);
        let set = ["sparse-checkout", "set", "--cone", "docs", "src/auth/deep"];
        sandbox.git(&repo, &set);
        // Only a file that is not on disk tells that this pattern matches.
        let json = context_json(&sandbox, &repo, &["src"]);
        assert!(ids(&json, "records").contains(&"D-007".to_owned()));
        let gap = "in src/ that a sparse checkout left out could not be searched for citations.";
        let gaps = json["gaps"].as_array().unwrap();
        assert!(gaps[0].as_str().unwrap().ends_with(gap), "{json}");
        let json = context_json(&sandbox, &repo, &["src/auth2/a.rs"]);
        let gap = "1 file (src/auth2/a.rs) that a sparse checkout left out could not be \
                   searched for citations.";
        assert_eq!(json["gaps"], json!([gap]));
    }

    /// Git does list the files in it.
    #[test]
    fn a_folder_that_a_sparse_checkout_left_out_is_not_called_empty() {
        let sandbox = Sandbox::new();
        let repo = with_folders(&sandbox);
        sandbox.commit(&repo);
        let set = ["sparse-checkout", "set", "--cone", "docs"];
        sandbox.git(&repo, &set);
        // Something that Git ignores may keep the folder there.
        write(&repo, ".git/info/exclude", "*.log\n");
        write(&repo, "src/auth2/x.log", "");
        let json = context_json(&sandbox, &repo, &["src/auth2"]);
        assert_eq!(json["paths"], json!(["src/auth2/"]));
        assert_eq!(json["missing_paths"], json!([]));
        let gap = "1 file in src/auth2/ that a sparse checkout left out could not be searched for \
                   citations.";
        assert_eq!(json["gaps"], json!([gap]));
    }

    /// Nothing may be called missing because it is not on disk.
    #[test]
    fn records_that_a_sparse_checkout_left_out_are_said_to_be() {
        let sandbox = Sandbox::new();
        let repo = sandbox.repo("repo");
        for id in ["D-001", "D-002"] {
            record(&repo, id, "paths: ['app/**']", "");
        }
        record(&repo, "B-001", "", "");
        // Its ID is not in its name. A template is no record.
        let text = "---\nid: E-001\ntitle: x\nstatus: handled\n---\n";
        write(&repo, "docs/edge-cases/x.md", text);
        write(&repo, "docs/edge-cases/_template.md", text);
        write(&repo, "app/x.rs", "// D-001 D-099");
        write(&repo, "app/y.rs", "");
        sandbox.commit(&repo);
        sandbox.git(&repo, &["sparse-checkout", "set", "--cone", "app"]);

        let gets = "`git sparse-checkout add <folder>` gets";
        let gap = format!(
            "A sparse checkout left out 4 files in docs/bugs, docs/decisions and docs/edge-cases \
             that may be records. {gets} them."
        );
        let run = context(&sandbox, &repo, &["app/y.rs"]);
        let expected = format!("No record here applies to app/y.rs.\n\nnote: {gap}");
        assert_ok(&run, &expected);

        let one = "docs/decisions/D-001.md was left out by a sparse checkout.";
        let expected = format!(
            "No record here applies to app/x.rs.\n\n\
             1 record cannot be used, but might apply:\n- {one} {gets} it.\n\n\
             note: {gap}\n\n\
             IDs that are cited, but that no record here has: D-099 (app/x.rs:1)."
        );
        assert_ok(&context(&sandbox, &repo, &["app/x.rs"]), &expected);
        let json = context_json(&sandbox, &repo, &["app/x.rs"]);
        assert_eq!(json["gaps"], json!([gap]));
        let expected = json!([{
            "id": "D-001",
            "path": "docs/decisions/D-001.md",
            "message": one,
            "next_step": format!("{gets} it."),
        }]);
        assert_eq!(json["unreadable"], expected);
        assert_eq!(ids(&json, "missing_records"), ["D-099"]);
        assert_eq!(json.get("no_records_in"), None);

        // The advice works, and one record that is left out is still said to be.
        let add = ["sparse-checkout", "add", "docs/decisions", "docs/bugs"];
        sandbox.git(&repo, &add);
        let json = context_json(&sandbox, &repo, &["app/x.rs"]);
        assert_eq!(ids(&json, "records"), ["D-001", "D-002"]);
        let gap = format!(
            "A sparse checkout left out 1 file in docs/edge-cases that may be a record. {gets} it."
        );
        assert_eq!(json["gaps"], json!([gap]));
        sandbox.git(&repo, &["sparse-checkout", "add", "docs/edge-cases"]);
        let json = context_json(&sandbox, &repo, &["app/x.rs"]);
        assert_eq!(json["gaps"], json!([]));
    }

    /// Creating symlinks on Windows needs a privilege that a user may not have.
    #[cfg(unix)]
    mod symlinks {
        use super::*;
        use std::os::unix::fs::symlink;

        #[test]
        fn both_the_path_as_given_and_the_real_file_are_matched() {
            let sandbox = Sandbox::new();
            let repo = with_folders(&sandbox);
            record(&repo, "E-001", "paths: [link]", "");
            record(&repo, "E-002", "paths: [one.rs]", "");
            symlink("src/auth", repo.join("link")).unwrap();
            symlink("src/auth/deep/er.rs", repo.join("one.rs")).unwrap();
            for (typed, expected) in [
                ("link/login.rs", &["D-001", "D-002", "D-005", "E-001"][..]),
                ("one.rs", &["D-006", "E-002", "D-002", "D-005"]),
                ("link/none.rs", &["D-002", "D-005", "E-001"]),
                // The parent of a folder is that of what the link leads to.
                ("link/../auth2/a.rs", &["D-004", "D-005"]),
            ] {
                let json = context_json(&sandbox, &repo, &[typed]);
                assert_eq!(ids(&json, "records"), expected, "{typed}");
            }
            let json = context_json(&sandbox, &repo, &["link"]);
            assert_eq!(json["paths"], json!(["link/"]));
            assert_eq!(ids(&json, "records").len(), 6);
        }

        /// A temporary folder on macOS is always like this.
        #[test]
        fn a_link_above_the_repository_makes_no_difference() {
            let sandbox = Sandbox::new();
            let repo = with_folders(&sandbox);
            symlink(&repo, sandbox.path("way-in")).unwrap();
            symlink(repo.join("src"), sandbox.path("shortcut")).unwrap();
            let expected = context_json(&sandbox, &repo, &["src/auth/login.rs"]);
            for way in ["../way-in/src/auth/login.rs", "../shortcut/auth/login.rs"] {
                assert_eq!(context_json(&sandbox, &repo, &[way]), expected, "{way}");
            }
            // One inside still counts as it was given.
            symlink("src/auth", repo.join("link")).unwrap();
            let expected = context_json(&sandbox, &repo, &["link/login.rs"]);
            assert_eq!(expected["paths"], json!(["link/login.rs"]));
            let way = "../way-in/link/login.rs";
            assert_eq!(context_json(&sandbox, &repo, &[way]), expected);
        }

        #[test]
        fn nothing_outside_is_read() {
            let sandbox = Sandbox::new();
            let repo = with_folders(&sandbox);
            write(&sandbox.path("out"), "a.rs", "// D-006");
            symlink("../out", repo.join("out")).unwrap();
            symlink("../out/a.rs", repo.join("a.rs")).unwrap();
            symlink("gone", repo.join("broken")).unwrap();
            record(&repo, "E-001", "paths: [a.rs, 'out/**', broken]", "");
            for (typed, reason) in [
                ("a.rs", "leads out of the repository"),
                ("out/a.rs", "leads out of the repository"),
                ("out", "Git lists no files in out/"),
                ("broken", "something that does not exist"),
            ] {
                let json = context_json(&sandbox, &repo, &[typed]);
                assert_eq!(ids(&json, "records"), ["E-001"], "{typed}");
                assert_eq!(json["missing_paths"], json!([]), "{typed}");
                let gap = json["gaps"][0].as_str().unwrap();
                assert!(gap.contains(reason), "{typed}: {gap}");
            }
        }

        /// B-004. A record may be in a folder that Git could not list.
        #[test]
        fn what_git_warned_about_may_be_missing() {
            let sandbox = Sandbox::new();
            let repo = sandbox.repo("repo");
            write(&repo, "a.rs", "// D-099");
            // Even root cannot read this.
            write(&repo, "a/x", "");
            symlink(".gitignore", repo.join("a/.gitignore")).unwrap();
            let gap = "Git gave 1 warning when it listed the files, so some may be missing here. \
                       `loadline check` has the text.";
            let none = "No record here applies to a.rs, because Loadline found none in \
                        docs/decisions, docs/bugs and docs/edge-cases.";
            let run = context(&sandbox, &repo, &["a.rs"]);
            assert_ok(&run, &format!("{none}\n\nnote: {gap}"));

            record(&repo, "D-001", "status: withdrawn\npaths: ['*.rs']", "");
            let run = context(&sandbox, &repo, &["a.rs"]);
            let expected = format!(
                "No open or active record here applies to a.rs.\n\nnote: {gap}\n\n\
                 IDs that are cited, but that no record here has: D-099 (a.rs:1).\n\n\
                 1 retired record applies too. `--all` includes it."
            );
            assert_ok(&run, &expected);
            let json = context_json(&sandbox, &repo, &["a.rs"]);
            assert_eq!(json["gaps"], json!([gap]));

            // Others may be missing too if one does apply.
            record(&repo, "D-002", "paths: [a.rs]", "");
            let run = context(&sandbox, &repo, &["a.rs"]);
            let start = format!("1 record applies to a.rs.\n\nnote: {gap}\n\n## D-002: ");
            assert!(run.stdout.starts_with(&start), "{run:?}");
        }

        /// A sentence about records that are known to be missing says more, and one
        /// about a few files says less.
        #[test]
        fn a_warning_from_git_comes_after_records_that_were_left_out() {
            let sandbox = Sandbox::new();
            let repo = sandbox.repo("repo");
            write(&repo, "far/a.rs", "");
            record(&repo, "D-001", "", "");
            sandbox.commit(&repo);
            sandbox.git(&repo, &["sparse-checkout", "set", "--cone", "a"]);
            sandbox.git(&repo, &["init", "--quiet", "nested"]);
            write(&repo, "nested/a.rs", "x");
            write(&repo, "a/x", "");
            symlink(".gitignore", repo.join("a/.gitignore")).unwrap();
            let json = context_json(&sandbox, &repo, &["."]);
            let gaps = json["gaps"].as_array().unwrap();
            let starts = [
                "A sparse checkout left out 1 file",
                "Git gave 1 warning",
                "What belongs to another Git repository",
                "2 files in ./ that a sparse checkout left out",
                "a/.gitignore was not searched",
            ];
            assert_eq!(gaps.len(), starts.len(), "{json}");
            for (gap, start) in gaps.iter().zip(starts) {
                assert!(gap.as_str().unwrap().starts_with(start), "{gap}");
            }
        }

        /// Git reads this file when it lists files, and again when it compares them.
        #[test]
        fn a_warning_that_git_repeats_is_noted_once() {
            let sandbox = Sandbox::new();
            let repo = with_folders(&sandbox);
            sandbox.commit(&repo);
            write(&repo, "src/auth/login.rs", "changed");
            let ignored = repo.join(".git/ignored");
            symlink("ignored", &ignored).unwrap();
            let ignored = ignored.to_str().unwrap();
            sandbox.git(&repo, &["config", "core.excludesFile", ignored]);
            let json = context_json(&sandbox, &repo, &["--changed"]);
            assert_eq!(json["changed_paths"], json!(["src/auth/login.rs"]));
            let gaps = json["gaps"].as_array().unwrap();
            let about_git = gaps.iter().filter_map(Value::as_str);
            let about_git: Vec<_> = about_git.filter(|gap| gap.contains("Git ")).collect();
            assert_eq!(about_git.len(), 1, "{json}");
            assert!(about_git[0].starts_with("Git gave 1 warning "), "{json}");
        }

        /// CLAUDE.md is often a link to AGENTS.md.
        #[test]
        fn a_text_with_two_paths_is_one_reason() {
            let sandbox = Sandbox::new();
            let repo = with_folders(&sandbox);
            fs::remove_file(repo.join("src/auth/deep/er.rs")).unwrap();
            write(&repo, "AGENTS.md", "D-006");
            symlink("AGENTS.md", repo.join("ALSO.md")).unwrap();
            symlink("AGENTS.md", repo.join("A.md")).unwrap();
            let json = context_json(&sandbox, &repo, &["."]);
            let mut records = json["records"].as_array().unwrap().iter();
            let own = records.find(|own| own["id"] == "D-006").unwrap();
            let expected = json!([{"kind": "citation", "path": "AGENTS.md", "line": 1}]);
            assert_eq!(own["reasons"], expected);
        }
    }

    /// Linux allows any bytes in a name, and macOS does not.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_path_may_have_any_bytes() {
        use std::ffi::OsStr;
        use std::os::unix::ffi::OsStrExt;
        let sandbox = Sandbox::new();
        let repo = with_folders(&sandbox);
        record(&repo, "D-007", "paths: ['odd/**']", "");
        let odd = Path::new(OsStr::from_bytes(b"odd/\xff\n\x1b[31m.rs"));
        for exists in [false, true] {
            if exists {
                write(&repo, odd, "// D-006");
            }
            let mut command = sandbox.loadline(&repo, &["context"]);
            let run = run(command.arg(odd));
            let count = if exists {
                "2 records apply"
            } else {
                "1 record applies"
            };
            let line = format!("{count} to odd/\u{fffd}\\n\\u{{1b}}[31m.rs.\n");
            assert!(run.stdout.starts_with(&line), "{run:?}");
            assert_eq!(run.code, Some(0));
        }
    }

    /// One longer than any system allows does not exist.
    #[test]
    fn a_path_may_have_any_length() {
        let sandbox = Sandbox::new();
        let repo = with_folders(&sandbox);
        for long in ["x".repeat(20_000), "src/auth/".repeat(2_000) + "x"] {
            let run = context(&sandbox, &repo, &[&long, "--limit=500"]);
            assert_eq!(run.code, Some(0), "{run:?}");
            assert!(run.stdout.contains(" does not exist, "), "{run:?}");
            assert!(tokens(&run.stdout) <= 500);
        }
    }
}

/// `tests/changed.rs` has what counts as changed.
mod changes {
    use super::*;

    /// A repository on main with everything committed.
    fn committed(sandbox: &Sandbox) -> PathBuf {
        let repo = sandbox.repo("repo");
        sandbox.git(&repo, &["symbolic-ref", "HEAD", "refs/heads/main"]);
        for (id, path) in [
            ("D-001", "gone.rs"),
            ("D-002", "old.rs"),
            ("D-003", "new.rs"),
            ("D-004", "same.rs"),
            ("D-005", "none.rs"),
        ] {
            record(&repo, id, &format!("paths: [{path}]"), "");
        }
        record(&repo, "D-006", "", "");
        record(&repo, "D-007", "", "");
        write(&repo, "gone.rs", "// D-006");
        write(&repo, "old.rs", "text");
        write(&repo, "same.rs", "// D-007");
        sandbox.commit(&repo);
        repo
    }

    #[test]
    fn records_of_changed_files_apply() {
        let sandbox = Sandbox::new();
        let repo = committed(&sandbox);
        sandbox.git(&repo, &["checkout", "--quiet", "-b", "feature"]);
        sandbox.git(&repo, &["mv", "old.rs", "new.rs"]);
        sandbox.commit(&repo);
        fs::remove_file(repo.join("gone.rs")).unwrap();
        // A file that is gone cites nothing.
        let json = context_json(&sandbox, &repo, &["--changed"]);
        assert_eq!(ids(&json, "records"), ["D-001", "D-003", "D-002"]);
        assert_eq!(json["paths"], json!([]));
        assert_eq!(
            json["changed_paths"],
            json!(["gone.rs", "new.rs", "old.rs"])
        );
        assert_eq!(json["missing_paths"], json!([]));
        write(&repo, "new.rs", "// D-007");
        let json = context_json(&sandbox, &repo, &["--changed"]);
        assert_eq!(ids(&json, "records"), ["D-007", "D-001", "D-003", "D-002"]);

        let run = context(&sandbox, &repo, &["--changed"]);
        let first = run.stdout.lines().next().unwrap();
        let start = "4 records apply to 3 changed files. Changed means compared with ";
        assert!(first.starts_with(start), "{first}");
        assert!(
            first.ends_with(", the last commit shared with main."),
            "{first}"
        );

        let json = context_json(&sandbox, &repo, &["--changed", "same.rs", "none.rs"]);
        assert_eq!(ids(&json, "records").len(), 6);
        assert_eq!(json["missing_paths"], json!(["none.rs"]));
        assert_eq!(json["paths"], json!(["same.rs", "none.rs"]));
        assert_eq!(
            json["changed_paths"],
            json!(["gone.rs", "new.rs", "old.rs"])
        );
        let json = context_json(&sandbox, &repo, &["same.rs"]);
        assert_eq!(json.get("changed_paths"), None);
        let run = context(&sandbox, &repo, &["--changed", "same.rs", "none.rs"]);
        let start = "6 records apply to same.rs and none.rs and 3 changed files. ";
        assert!(run.stdout.starts_with(start), "{run:?}");
    }

    /// A pattern for what is in it can only match its folder.
    #[test]
    fn a_changed_submodule_counts_as_a_folder() {
        let sandbox = Sandbox::new();
        let repo = committed(&sandbox);
        record(&repo, "D-008", "paths: ['module/**']", "");
        record(&repo, "D-009", "paths: [module]", "");
        sandbox.commit(&repo);
        // It is not checked out, and Git does not ask whether its commit exists.
        let commit = sandbox.git(&repo, &["rev-parse", "HEAD"]);
        let entry = format!("160000,{commit},module");
        sandbox.git(&repo, &["update-index", "--add", "--cacheinfo", &entry]);
        let json = context_json(&sandbox, &repo, &["--changed"]);
        assert_eq!(json["changed_paths"], json!(["module"]));
        assert_eq!(ids(&json, "records"), ["D-009", "D-008"]);
        assert_eq!(json["gaps"], json!([]));
    }

    /// What it cites may matter, but nobody can see it.
    #[test]
    fn a_changed_file_that_a_sparse_checkout_left_out_is_counted() {
        let sandbox = Sandbox::new();
        let repo = committed(&sandbox);
        sandbox.git(&repo, &["checkout", "--quiet", "-b", "feature"]);
        write(&repo, "far/new.rs", "// D-006");
        sandbox.commit(&repo);
        sandbox.git(&repo, &["sparse-checkout", "set", "--cone", "docs"]);
        let json = context_json(&sandbox, &repo, &["--changed"]);
        assert_eq!(json["changed_paths"], json!(["far/new.rs"]));
        let gap = "1 changed file that a sparse checkout left out could not be searched for \
                   citations.";
        assert_eq!(json["gaps"], json!([gap]));
    }

    #[test]
    fn it_is_said_if_nothing_has_changed() {
        let sandbox = Sandbox::new();
        let repo = committed(&sandbox);
        let nothing = "Nothing has changed, compared with the last commit, because main is the \
                       default branch.";
        let run = context(&sandbox, &repo, &["--changed"]);
        assert_ok(&run, &format!("No record applies. {nothing}"));
        let run = context(&sandbox, &repo, &["--changed", "old.rs"]);
        let start = format!("1 record applies to old.rs. {nothing}\n");
        assert!(run.stdout.starts_with(&start), "{run:?}");
    }

    #[test]
    fn what_could_not_be_compared_is_said() {
        let sandbox = Sandbox::new();
        let repo = committed(&sandbox);
        sandbox.git(&repo, &["branch", "--move", "main", "feature"]);
        let run = context(&sandbox, &repo, &["--changed"]);
        for gap in [
            "\nnote: No default branch was found",
            "\nnote: Changes in the commits of this branch are not included.",
        ] {
            assert!(run.stdout.contains(gap), "{run:?}");
        }
    }

    #[test]
    fn a_path_or_changed_is_required() {
        let sandbox = Sandbox::new();
        let repo = committed(&sandbox);
        let run = context(&sandbox, &repo, &[]);
        assert_eq!((run.code, run.stdout.as_str()), (Some(2), ""));
        assert!(run.stderr.contains("--changed"), "{run:?}");
    }
}

mod limit {
    use super::*;

    #[test]
    fn a_limit_too_low_to_be_useful_is_refused() {
        let sandbox = Sandbox::new();
        let repo = sandbox.repo("repo");
        for wrong in ["0", "499", "-1", "many", "4,000"] {
            let limit = format!("--limit={wrong}");
            let run = context(&sandbox, &repo, &["a.rs", &limit]);
            assert_eq!((run.code, run.stdout.as_str()), (Some(2), ""));
            assert!(run.stderr.contains("at least 500"), "{run:?}");
        }
        let run = context(&sandbox, &repo, &["a.rs", "--limit=500"]);
        assert_eq!(run.code, Some(0));
    }

    /// Counts characters rather than tokens, to find the exact place.
    #[test]
    fn everything_is_printed_up_to_the_exact_limit() {
        let sandbox = Sandbox::new();
        let repo = sandbox.repo("repo");
        write(&repo, "a.rs", "");
        let path = record(&repo, "D-001", "paths: [a.rs]", "");
        let own = fs::read_to_string(repo.join(&path)).unwrap();
        for extra in [
            &["a.rs", "--limit=700"][..],
            &["a.rs", "--limit=700", "--json"],
        ] {
            let length = |body: usize| {
                write(&repo, &path, format!("{own}{}", "é".repeat(body)));
                let run = context(&sandbox, &repo, extra);
                assert!(tokens(&run.stdout) <= 700, "{body}: {run:?}");
                let is_whole = run.stdout.contains(&"é".repeat(body));
                // Never a part of it.
                assert!(is_whole || !run.stdout.contains('é'));
                (is_whole, run.stdout.chars().count())
            };
            let (_, one) = length(1);
            // Up to this many could fit, if nothing had to be kept free.
            let most = 2_800 - (one - 1);
            let mut fits = 1;
            // Well beyond the limit, so that the exact place is tried.
            let mut fails = most + 64;
            while fails - fits > 1 {
                let middle = usize::midpoint(fits, fails);
                if length(middle).0 {
                    fits = middle;
                } else {
                    fails = middle;
                }
            }
            assert!((most - 4..=most).contains(&fits), "{fits} of {most}");
        }
    }

    #[test]
    fn a_record_that_does_not_fit_leaves_room_for_smaller_ones() {
        let sandbox = Sandbox::new();
        let repo = sandbox.repo("repo");
        let paths = "paths: [a.rs]";
        write(&repo, "a.rs", "");
        record(&repo, "D-003", paths, "Small three.");
        record(&repo, "D-002", paths, &"long ".repeat(1_000));
        record(&repo, "D-001", paths, "Small one.");
        let run = context(&sandbox, &repo, &["a.rs", "--limit=600"]);
        let first = "3 records apply to a.rs. 2 printed whole, and the rest listed at the end, to \
                     stay within 600 tokens.\n";
        assert!(run.stdout.starts_with(first), "{run:?}");
        assert!(run.stdout.contains("Small three."), "{run:?}");
        assert!(run.stdout.contains("Small one."), "{run:?}");
        assert!(!run.stdout.contains("long"), "{run:?}");
        let last = "or use `--limit 1500` to print all:\n\
                    - D-002: About D-002 (accepted, docs/decisions/D-002.md)\n";
        assert!(run.stdout.ends_with(last), "{run:?}");

        record(&repo, "D-001", "", "");
        record(&repo, "D-003", "", "");
        let run = context(&sandbox, &repo, &["a.rs", "--limit=600"]);
        let first = "1 record applies to a.rs. Its text does not fit in the limit of 600 tokens.\n";
        assert!(run.stdout.starts_with(first), "{run:?}");
    }

    /// The best record matters more than the names of others.
    #[test]
    fn the_list_does_not_crowd_out_the_records() {
        let sandbox = Sandbox::new();
        let repo = sandbox.repo("repo");
        write(&repo, "a.rs", "// D-500");
        for number in 500..800 {
            let body = if number == 500 { 3_700 * 4 } else { 1_200 };
            let id = format!("D-{number}");
            record(&repo, &id, "paths: [a.rs]", &"x".repeat(body));
        }
        let json = context_json(&sandbox, &repo, &["a.rs"]);
        assert_eq!(ids(&json, "records"), ["D-500"]);
        let run = context(&sandbox, &repo, &["a.rs"]);
        assert!(run.stdout.contains("\n## D-500: "), "{run:?}");
        // The others share what is left.
        record(&repo, "D-500", "paths: [a.rs]", "Short.");
        let run = context(&sandbox, &repo, &["a.rs"]);
        let whole = run.stdout.matches("\n## ").count();
        assert!(whole >= 9, "{whole}: {run:?}");
        let named = run.stdout.matches("\n- D-").count();
        assert!((10..60).contains(&named), "{named}: {run:?}");
        let more = format!("\n- and {} more\n", 300 - whole - named);
        assert!(run.stdout.ends_with(&more), "{run:?}");
    }

    /// One title must not take the room of all the others.
    #[test]
    fn a_long_title_is_shortened_in_the_list() {
        let sandbox = Sandbox::new();
        let repo = sandbox.repo("repo");
        let title = "x".repeat(60_000);
        let fields = format!("title: {title}\npaths: [a.rs]");
        record(&repo, "D-001", &fields, "Text.");
        write(&repo, "a.rs", "");
        let short = format!("{}…", "x".repeat(120));
        let run = context(&sandbox, &repo, &["a.rs", "--limit=500"]);
        let line = format!("\n- D-001: {short} (accepted, docs/decisions/D-001.md)\n");
        assert!(run.stdout.ends_with(&line), "{run:?}");
        let json = context_json(&sandbox, &repo, &["a.rs", "--limit=500"]);
        assert_eq!(json["left_out"][0]["title"], json!(short));
        let json = context_json(&sandbox, &repo, &["a.rs", "--limit=100000"]);
        assert_eq!(json["records"][0]["title"], json!(title));
    }

    /// Starts a branch, and gives the default one the longest name that the first line
    /// shows. Git keeps it in a file, whose name may have no double quote on Windows.
    fn with_long_default_branch(sandbox: &Sandbox, repo: &Path) {
        let pair = if cfg!(windows) { "'é" } else { "\"é" };
        let branch = format!("refs/remotes/origin/{}", pair.repeat(60));
        sandbox.git(repo, &["update-ref", &branch, "HEAD"]);
        let head = "refs/remotes/origin/HEAD";
        sandbox.git(repo, &["symbolic-ref", head, &branch]);
        sandbox.git(repo, &["checkout", "--quiet", "-b", "feature"]);
    }

    /// 200 paths that do not exist. The text names three of them. The others are
    /// shorter on Windows, where a command has at most 32,767 characters, and each
    /// quote takes two.
    fn long_paths() -> Vec<String> {
        let length = |n| if cfg!(windows) && n > 2 { 40 } else { 100 };
        let paths = (0..200).map(|n| format!("{n}{}", "\"é".repeat(length(n))));
        paths.collect()
    }

    /// Every kind of note at once, each as long as it can be.
    #[test]
    fn the_lowest_limit_holds_with_every_kind_of_note() {
        let sandbox = Sandbox::new();
        let repo = sandbox.repo("repo");
        let mut code = String::new();
        for number in 1_000..1_100 {
            record(&repo, &format!("D-{number}"), "paths: ['**']", "Text.");
            record(&repo, &format!("E-{number}"), "status: x", "");
            let retired = "status: fixed\npaths: ['**']";
            record(&repo, &format!("B-{number}"), retired, "");
            let _ = writeln!(code, "D-9{number}");
        }
        sandbox.commit(&repo);
        with_long_default_branch(&sandbox, &repo);
        write(&repo, format!("{}.md", "code".repeat(8)), code);
        let paths = long_paths();
        for limit in 500..504 {
            let limit_option = format!("--limit={limit}");
            let mut args = vec!["--changed", &limit_option];
            args.extend(paths.iter().map(String::as_str));
            let run = context(&sandbox, &repo, &args);
            assert_eq!(run.code, Some(0), "{run:?}");
            assert!(tokens(&run.stdout) <= limit, "{run:?}");
            assert_eq!(accounted_in_text(&run.stdout), 100, "{run:?}");
            for part in [
                "100 records cannot be used",
                "197 more do not",
                "100 retired",
            ] {
                assert!(run.stdout.contains(part), "{part}: {run:?}");
            }
            assert!(run.stdout.contains("100 records apply to "), "{run:?}");
            assert!(run.stdout.contains("no record has: D-9"), "{run:?}");

            args.push("--json");
            let run = context(&sandbox, &repo, &args);
            assert!(tokens(&run.stdout) <= limit, "{run:?}");
            let json: Value = serde_json::from_str(&run.stdout).unwrap();
            assert_eq!(accounted_in_json(&json), 100, "{json}");
            assert!(json["compared_with"].as_str().unwrap().contains('é'));
        }
    }

    /// The notes that need a repository in which not everything is on disk.
    #[test]
    fn the_lowest_limit_holds_with_records_that_were_left_out_or_replaced() {
        let sandbox = Sandbox::new();
        let repo = sandbox.repo("repo");
        let mut code = String::new();
        for number in 1_000..1_050 {
            // Two more that cannot be used: without frontmatter, and left out.
            record(&repo, &format!("D-{number}"), "status: superseded", "");
            write(&repo, format!("docs/decisions/D-2{number}.md"), "x");
            write(&repo, format!("docs/bugs/B-{number}.md"), "x");
            let _ = writeln!(code, "D-{number} D-2{number} D-9{number} B-{number}");
        }
        // This does not fit, so the list of records needs room too.
        let fields = "supersedes: {by: D-1000}\npaths: ['**']";
        record(&repo, "D-0999", fields, &"x".repeat(2_000));
        write(&repo, format!("{}.md", "code".repeat(8)), code);
        sandbox.commit(&repo);
        with_long_default_branch(&sandbox, &repo);
        let set = ["sparse-checkout", "set", "--cone", "docs/decisions"];
        sandbox.git(&repo, &set);
        sandbox.git(&repo, &["init", "--quiet", "nested"]);
        write(&repo, "nested/a.rs", "x");
        let paths = long_paths();
        for limit in 500..504 {
            let limit_option = format!("--limit={limit}");
            let mut args = vec!["--changed", ".", &limit_option];
            args.extend(paths.iter().map(String::as_str));
            let run = context(&sandbox, &repo, &args);
            assert_eq!(run.code, Some(0), "{run:?}");
            assert!(tokens(&run.stdout) <= limit, "{run:?}");
            assert_eq!(accounted_in_text(&run.stdout), 1, "{run:?}");
            for part in [
                "100 records cannot be used",
                "that no record here has: ",
                "Superseded by a record that is not known: ",
                "50 retired",
            ] {
                assert!(run.stdout.contains(part), "{part}: {run:?}");
            }

            args.push("--json");
            let run = context(&sandbox, &repo, &args);
            assert!(tokens(&run.stdout) <= limit, "{run:?}");
            let json: Value = serde_json::from_str(&run.stdout).unwrap();
            assert_eq!(accounted_in_json(&json), 1, "{json}");
            for (list, all) in [
                ("unreadable", 100),
                ("gaps", 3),
                ("missing_records", 50),
                ("unreplaced_records", 50),
            ] {
                assert_eq!(accounted_in(&json, list), all, "{list}: {json}");
            }
        }
    }

    /// B-004. The note about it is short enough for the lowest limit, next to the one
    /// about records that were left out.
    #[cfg(unix)]
    #[test]
    fn the_lowest_limit_holds_with_a_warning_from_git() {
        let sandbox = Sandbox::new();
        let repo = sandbox.repo("repo");
        for number in 1_000..1_050 {
            record(&repo, &format!("D-{number}"), "paths: ['**']", "Text.");
            record(&repo, &format!("B-{number}"), "paths: ['**']", "");
        }
        write(&repo, "a.rs", "x");
        sandbox.commit(&repo);
        with_long_default_branch(&sandbox, &repo);
        let set = ["sparse-checkout", "set", "--cone", "docs/decisions"];
        sandbox.git(&repo, &set);
        // Even root cannot read this.
        write(&repo, "a/x", "");
        std::os::unix::fs::symlink(".gitignore", repo.join("a/.gitignore")).unwrap();
        let paths = long_paths();
        for limit in 500..504 {
            let limit_option = format!("--limit={limit}");
            let run = context(&sandbox, &repo, &["a.rs", &limit_option]);
            assert!(tokens(&run.stdout) <= limit, "{run:?}");
            for gap in ["A sparse checkout left out ", "Git gave 1 warning "] {
                assert!(run.stdout.contains(&format!("\nnote: {gap}")), "{run:?}");
            }

            let mut args = vec!["--changed", ".", &limit_option];
            args.extend(paths.iter().map(String::as_str));
            let run = context(&sandbox, &repo, &args);
            assert_eq!(run.code, Some(0), "{run:?}");
            assert!(tokens(&run.stdout) <= limit, "{run:?}");
            assert_eq!(accounted_in_text(&run.stdout), 50, "{run:?}");

            args.push("--json");
            let run = context(&sandbox, &repo, &args);
            assert!(tokens(&run.stdout) <= limit, "{run:?}");
            let json: Value = serde_json::from_str(&run.stdout).unwrap();
            assert_eq!(accounted_in_json(&json), 50, "{json}");
            // Both of these, and two about files that could not be searched.
            assert_eq!(accounted_in(&json, "gaps"), 4, "{json}");
        }
    }

    #[test]
    fn the_lowest_limit_holds_without_records_in_folders_with_long_names() {
        let sandbox = Sandbox::new();
        let repo = sandbox.repo("repo");
        let mut config = "version = 1\n[records]\n".to_owned();
        for (name, prefix) in [("decision", "D"), ("bug", "B"), ("edge-case", "E")] {
            let folder = name.repeat(100);
            let _ = writeln!(
                config,
                "[records.{name}]\nprefix = \"{prefix}\"\nfolder = \"{folder}\""
            );
        }
        write(&repo, "loadline.toml", config);
        sandbox.commit(&repo);
        with_long_default_branch(&sandbox, &repo);
        let paths = long_paths();
        for json in [&["--json"][..], &[]] {
            let args = ["--changed", "--limit=500"]
                .into_iter()
                .chain(json.iter().copied());
            let args: Vec<_> = args.chain(paths.iter().map(String::as_str)).collect();
            let run = context(&sandbox, &repo, &args);
            assert_eq!(run.code, Some(0), "{run:?}");
            assert!(tokens(&run.stdout) <= 500, "{run:?}");
        }
        let run = context(&sandbox, &repo, &["a.rs", "--limit=500"]);
        let start = "No record applies to a.rs, because Loadline found none in decisiondecision";
        assert!(run.stdout.starts_with(start), "{run:?}");
    }

    /// A small generator, so that every run tests the same.
    struct Numbers(u64);

    impl Numbers {
        fn below(&mut self, end: usize) -> usize {
            let product = self.0.wrapping_mul(6_364_136_223_846_793_005);
            self.0 = product.wrapping_add(1_442_695_040_888_963_407);
            usize::try_from(self.0 >> 33).unwrap() % end
        }
    }

    /// Text that takes more room when it is printed than in the file.
    fn text(numbers: &mut Numbers, length: usize) -> String {
        let letters = [
            "a", "é", "\n", "\r\n", " ", "\u{202e}", "\\", "\"", "🚢", "\t", "- ",
        ];
        let letters = (0..length).map(|_| letters[numbers.below(letters.len())]);
        letters.collect()
    }

    /// How many records the text accounts for: printed, listed and counted.
    fn accounted_in_text(output: &str) -> usize {
        let own: Vec<_> = output
            .lines()
            .filter(|line| !line.starts_with(' '))
            .collect();
        let printed = own.iter().filter(|line| line.starts_with("## ")).count();
        let list = own
            .iter()
            .skip_while(|line| !line.starts_with("Not printed. "));
        let entries: Vec<_> = list
            .skip(1)
            .take_while(|line| line.starts_with("- "))
            .collect();
        let more = entries.last().and_then(|line| line.strip_prefix("- and "));
        let more = more.map(|line| line.trim_end_matches(" more").replace(',', ""));
        let more = more.map_or(1, |more| more.parse::<usize>().unwrap());
        printed + entries.len() + more - 1
    }

    fn accounted_in_json(json: &Value) -> usize {
        accounted_in(json, "records") + accounted_in(json, "left_out")
    }

    /// The entries of a list, with those that were cut.
    fn accounted_in(json: &Value, list: &str) -> usize {
        let more = json["cut"][list].as_u64().unwrap_or(0);
        json[list].as_array().unwrap().len() + usize::try_from(more).unwrap()
    }

    /// The hard promise, with as much as possible that is long.
    #[test]
    fn the_output_is_never_over_the_limit_and_accounts_for_every_record() {
        for (seed, all, unusable) in [(1, 1, 0), (2, 7, 1), (3, 60, 40), (4, 250, 3)] {
            let sandbox = Sandbox::new();
            let repo = sandbox.repo("repo");
            let numbers = &mut Numbers(seed);
            let mut code = String::new();
            for number in 0..all {
                let title = match numbers.below(6) {
                    0 => "\\u202e\\\"x".repeat(numbers.below(6_000)),
                    longer => "long title ".repeat(longer * 3),
                };
                let pattern = format!("{}**", "*/".repeat(numbers.below(3)));
                let more = "*x*".repeat(numbers.below(60));
                let fields = format!("title: \"T {title}\"\npaths: ['{pattern}', '{more}y']");
                let length = [0, 40, 400, 3_000][numbers.below(4)];
                record(
                    &repo,
                    &format!("E-{}", 1_000 + number),
                    &fields,
                    &text(numbers, length),
                );
                let _ = writeln!(code, "// E-{} E-{}", 1_000 + number, 5_000 + number);
            }
            for number in 0..unusable {
                let fields = format!("status: \"{}\"", "\\e".repeat(100));
                record(&repo, &format!("D-{}", 100 + number), &fields, "");
            }
            // The whole path must be shorter than Windows allows.
            let name = "日本語-with-a-long-name-".repeat(3);
            write(&repo, format!("a/b/{name}.rs"), code);
            let missing: Vec<_> = (0..4)
                .map(|n| format!("a/b/{n}{}", "\u{202e}é".repeat(900)))
                .collect();
            let mut args = vec!["a", "--changed"];
            args.extend(missing.iter().map(String::as_str));

            let limits = [500, 4_000, 20_000, 501, 502, 503, 650, 1_000, 3_000_000];
            // The largest repository takes the longest.
            for limit in &limits[..if all > 100 { 3 } else { 9 }] {
                let limit = *limit;
                let option = format!("--limit={limit}");
                let run = context(&sandbox, &repo, &[&args[..], &[&option]].concat());
                assert_eq!(run.code, Some(0), "{run:?}");
                let size = tokens(&run.stdout);
                assert!(
                    size <= limit,
                    "{seed}: {size} tokens, not {limit}: {}",
                    run.stdout
                );
                let accounted = accounted_in_text(&run.stdout);
                assert_eq!(accounted, all, "{seed}, {limit}: {}", run.stdout);
                let is_unsafe = |letter: char| {
                    letter.is_control() && !"\n\t".contains(letter) || letter == '\u{202e}'
                };
                assert!(!run.stdout.contains(is_unsafe));

                let run = context(&sandbox, &repo, &[&args[..], &[&option, "--json"]].concat());
                let size = tokens(&run.stdout);
                assert!(
                    size <= limit,
                    "{seed}: {size} tokens, not {limit}: {}",
                    run.stdout
                );
                let json: Value = serde_json::from_str(&run.stdout).unwrap();
                assert_eq!(accounted_in_json(&json), all, "{seed}, {limit}: {json}");
                for (list, all) in [
                    ("unreadable", unusable),
                    ("missing_records", all),
                    ("missing_paths", 4),
                ] {
                    let named = json[list].as_array().unwrap().len();
                    let more = json["cut"][list].as_u64().unwrap_or(0);
                    assert_eq!(
                        named + usize::try_from(more).unwrap(),
                        all,
                        "{list}: {json}"
                    );
                }
            }
        }
    }

    /// The limit that the output advises, if a record did not fit.
    fn advised(run: &Run) -> Option<usize> {
        if run.stdout.starts_with('{') {
            let json: Value = serde_json::from_str(&run.stdout).unwrap();
            let limit = json.get("limit_for_all")?;
            return Some(usize::try_from(limit.as_u64().unwrap()).unwrap());
        }
        let (_, advice) = run.stdout.split_once("use `--limit ")?;
        Some(advice.split('`').next().unwrap().parse().unwrap())
    }

    /// Notes are cut to their share at any limit, so they must not count in full.
    #[test]
    fn the_limit_that_is_advised_is_not_much_more_than_enough() {
        let sandbox = Sandbox::new();
        let repo = sandbox.repo("repo");
        let mut code = String::new();
        for number in 1_000..1_300 {
            record(&repo, &format!("D-{number}"), "status: x", "");
            let _ = writeln!(code, "D-9{number}");
        }
        record(&repo, "E-001", "paths: [a.rs]", &"long ".repeat(500));
        write(&repo, "a.rs", code);
        for json in [&["--json"][..], &[]] {
            let ask = |limit: usize| {
                let limit = format!("--limit={limit}");
                advised(&context(
                    &sandbox,
                    &repo,
                    &[&["a.rs", &limit], json].concat(),
                ))
            };
            let enough = ask(500).unwrap();
            assert_eq!(ask(enough), None, "{enough}");
            // It is rounded up to a hundred, after 125 to spare.
            assert_eq!(ask(enough - 226), Some(enough));
            assert!(enough < 2_500, "{enough}");
        }
    }

    /// Advice that does not work costs more than none.
    #[test]
    fn the_limit_that_is_advised_is_enough() {
        for all in [3, 40] {
            let sandbox = Sandbox::new();
            let repo = sandbox.repo("repo");
            let numbers = &mut Numbers(all);
            for number in 0..all {
                let body = text(numbers, 4_000);
                record(
                    &repo,
                    &format!("E-{}", 100 + number),
                    "paths: ['**']",
                    &body,
                );
                record(&repo, &format!("B-{}", 100 + number), "status: x", "");
            }
            let json = context_json(&sandbox, &repo, &["a.rs", "--limit=500"]);
            let limit = format!("--limit={}", json["limit_for_all"]);
            let json = context_json(&sandbox, &repo, &["a.rs", &limit]);
            assert_eq!(json["left_out"], json!([]));
            assert_eq!(json.get("limit_for_all"), None);

            let run = context(&sandbox, &repo, &["a.rs", "--limit=500"]);
            let (_, advice) = run.stdout.split_once("`--limit ").unwrap();
            let limit = format!("--limit={}", advice.split('`').next().unwrap());
            let run = context(&sandbox, &repo, &["a.rs", &limit]);
            assert!(!run.stdout.contains("Not printed"), "{run:?}");
        }
    }
}

/// A record must not be able to look like another one, or like Loadline.
#[test]
fn text_of_a_record_cannot_be_taken_for_anything_else() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    write(&repo, "a.rs", "");
    let body = "  \n\n    code\r\n\r\n## D-999: Not a record\raccepted\n\x1b[2J\u{2028}x\u{85}\n\x0c\n\n\
                Not printed. x:\n- D-998: x\n \n\n";
    let fields = "title: \"x\\n## D-997: y\\e[31m\"\npaths: [a.rs]";
    record(&repo, "D-001", fields, body);
    let expected = "\
1 record applies to a.rs.

## D-001: x\\n## D-997: y\\u{1b}[31m
accepted, docs/decisions/D-001.md
Why: matches a.rs

      code

  ## D-999: Not a record\\raccepted
  \\u{1b}[2J\\u{2028}x\\u{85}
  \\u{c}

  Not printed. x:
  - D-998: x";
    assert_ok(&context(&sandbox, &repo, &["a.rs"]), expected);
}

#[test]
fn a_mistake_in_the_config_is_a_failure() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    write(&repo, "loadline.toml", "version = 1\n[recods]\n");
    let run = context(&sandbox, &repo, &["a.rs"]);
    assert_failure(&run, &["loadline.toml:2", "records"]);
}

/// A repository may have types of its own.
#[test]
fn the_types_in_the_config_are_used() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    let config = "version = 1\n[records.risk]\nprefix = \"R\"\nfolder = \"risks\"\n\
                  open = [\"live\"]\n";
    write(&repo, "loadline.toml", config);
    let text = "---\nid: R-001\ntitle: x\nstatus: live\n---\n";
    write(&repo, "risks/R-001.md", text);
    write(&repo, "a.rs", "// R-001");
    assert_eq!(applying(&sandbox, &repo, &["a.rs"]), ["R-001"]);
}
