//! What `show` prints for IDs that exist, and for those that do not.

mod common;

use std::path::Path;

use common::{Run, Sandbox, assert_failure, assert_ok, run, write};
use serde_json::{Value, json};

/// Writes a decision in a file with this name.
fn decision(repo: &Path, name: &str, fields: &str, body: &str) {
    let text = format!("---\n{fields}\n---\n\n{body}\n");
    write(repo, format!("docs/decisions/{name}"), text);
}

/// Writes an accepted decision with this ID.
fn accepted(repo: &Path, id: &str) {
    let fields = format!("id: {id}\ntitle: About {id}\nstatus: accepted");
    decision(repo, &format!("{id}-x.md"), &fields, "Text.");
}

fn show(sandbox: &Sandbox, repo: &Path, ids: &[&str]) -> Run {
    run(&mut sandbox.loadline(repo, &[&["show"], ids].concat()))
}

/// Runs the command with `--json`. The status must agree with the exit code.
#[track_caller]
fn show_json(sandbox: &Sandbox, repo: &Path, ids: &[&str]) -> Value {
    let run = show(sandbox, repo, &[&["--json"], ids].concat());
    let json: Value = serde_json::from_str(&run.stdout).unwrap();
    let expected = if run.code == Some(0) {
        "passed"
    } else {
        "failed"
    };
    assert_eq!(json["status"], expected, "{run:?}");
    assert_eq!(run.stderr, "");
    json
}

/// The IDs in a list of the JSON.
fn ids(json: &Value, list: &str) -> Vec<String> {
    let entries = json[list].as_array().unwrap().iter();
    let ids = entries.map(|entry| entry["id"].as_str().unwrap_or("none").to_owned());
    ids.collect()
}

/// Asserts that the exit code is 1, and gives the lines of the first paragraph.
#[track_caller]
fn problems(run: &Run) -> Vec<&str> {
    assert_eq!((run.code, run.stderr.as_str()), (Some(1), ""), "{run:?}");
    let first = run.stdout.split("\n\n").next().unwrap();
    first.lines().collect()
}

#[test]
fn records_are_printed_whole_in_the_order_asked() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    accepted(&repo, "D-001");
    let fields = "id: D-012\ntitle: Keep sessions in cookies\nstatus: accepted\n\
                  date: 2026-12-24\npaths: [src/auth/**, 'a, b.rs']\nsupersedes: D-004";
    let body = "\nWhy.\r\n\r\n## D-999: Not a record\n\nerror: \x1b[2Jx";
    decision(&repo, "D-012-x.md", fields, body);
    let fields = "id: D-004\ntitle: Old\nstatus: superseded";
    decision(&repo, "D-004-x.md", fields, "");
    let expected = "\
## D-012: Keep sessions in cookies
accepted, 2026-12-24, docs/decisions/D-012-x.md
Supersedes: D-004
Paths: src/auth/**, \"a, b.rs\"

  Why.

  ## D-999: Not a record

  error: \\u{1b}[2Jx

## D-001: About D-001
accepted, docs/decisions/D-001-x.md

  Text.

## D-004: Old
superseded, docs/decisions/D-004-x.md
Superseded by: D-012";
    // Each is printed once, however often it is asked for.
    let asked = ["D-012", "D-001", "D-012", "d-012", "D-004"];
    assert_ok(&show(&sandbox, &repo, &asked), expected);

    let json = show_json(&sandbox, &repo, &["D-012", "D-004"]);
    let tokens = &json["records"][0]["tokens"];
    assert!(tokens.as_u64().unwrap() > 20, "{json}");
    let expected = json!({
        "version": 1,
        "status": "passed",
        "missing_records": [],
        "unreadable": [],
        "gaps": [],
        "records": [
            {
                "id": "D-012",
                "title": "Keep sessions in cookies",
                "status": "accepted",
                "group": "active",
                "date": "2026-12-24",
                "path": "docs/decisions/D-012-x.md",
                "tokens": tokens,
                "paths": ["src/auth/**", "a, b.rs"],
                "supersedes": ["D-004"],
                "body": "Why.\n\n## D-999: Not a record\n\nerror: \x1b[2Jx",
            },
            {
                "id": "D-004",
                "title": "Old",
                "status": "superseded",
                "group": "retired",
                "path": "docs/decisions/D-004-x.md",
                "tokens": json["records"][1]["tokens"],
                "paths": [],
                "supersedes": [],
                "replaced_by": ["D-012"],
                "unreplaced_records": [],
                "body": "",
            },
        ],
    });
    assert_eq!(json, expected);
}

#[test]
fn an_unknown_id_is_named_above_the_others() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    for id in ["D-001", "D-012", "D-031"] {
        accepted(&repo, id);
    }
    write(
        &repo,
        "docs/bugs/B-012.md",
        "---\nid: B-012\ntitle: x\nstatus: open\n---\n",
    );
    for (typed, id, help) in [
        ("D-12", "D-12", "Did you mean D-012?"),
        ("d-12", "d-12", "Did you mean D-012?"),
        ("D0012", "D0012", "Did you mean D-012?"),
        ("12", "12", "Did you mean B-012 or D-012?"),
        ("D-012,", "`D-012,`", "Did you mean D-012?"),
        (
            "docs/decisions/D-012-x.md",
            "`docs/decisions/D-012-x.md`",
            "Did you mean D-012?",
        ),
        ("D-150", "D-150", "The nearest is D-031."),
        ("d-013", "d-013", "The nearest is D-012."),
        // Any type may be meant, so none is nearer than the others.
        ("13", "13", "IDs in this repository look like B-012, D-031."),
        (
            &format!("D-{}", "9".repeat(60)),
            &format!("D-{}", "9".repeat(60)),
            "The nearest is D-031.",
        ),
        (
            "COVID-019",
            "COVID-019",
            "IDs in this repository look like B-012, D-031.",
        ),
        ("", "``", "IDs in this repository look like B-012, D-031."),
        (
            "x\x1b[2J\n",
            "`x\\u{1b}[2J\\n`",
            "IDs in this repository look like B-012, D-031.",
        ),
    ] {
        let run = show(&sandbox, &repo, &["D-001", typed, typed]);
        let line = format!("error: No record has the ID {id}. {help}");
        assert_eq!(problems(&run), [line], "{typed}");
        assert!(run.stdout.contains("\n\n## D-001: "), "{run:?}");
    }
    let json = show_json(&sandbox, &repo, &["D-001", "D-12", "12", "D-150", "x"]);
    assert_eq!(ids(&json, "records"), ["D-001"]);
    let missing = json["missing_records"].as_array().unwrap();
    let nearest: Vec<_> = missing.iter().map(|own| own["nearest"].clone()).collect();
    let expected = [
        json!(["D-012"]),
        json!(["B-012", "D-012"]),
        json!(["D-031"]),
        json!([]),
    ];
    assert_eq!(nearest, expected);
    let expected = json!({
        "id": "D-12",
        "message": "No record has the ID D-12.",
        "next_step": "Did you mean D-012?",
        "nearest": ["D-012"],
    });
    assert_eq!(missing[0], expected);
}

/// Prefixes may differ only in letter case.
#[test]
fn another_letter_case_is_not_guessed_about() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    let config = "version = 1\n[records.note]\nprefix = \"dx\"\nfolder = \"notes\"\n\
                  open = [\"open\"]\n[records.other]\nprefix = \"DX\"\nfolder = \"others\"\n\
                  open = [\"open\"]\n";
    write(&repo, "loadline.toml", config);
    for (folder, id) in [("notes", "dx-001"), ("others", "DX-001")] {
        let text = format!("---\nid: {id}\ntitle: x\nstatus: open\n---\n");
        write(&repo, format!("{folder}/{id}-{folder}.md"), text);
    }
    let run = show(&sandbox, &repo, &["Dx-001"]);
    let line = "error: No record has the ID Dx-001. Did you mean DX-001 or dx-001?";
    assert_eq!(problems(&run), [line]);
    let run = show(&sandbox, &repo, &["dx-001"]);
    assert!(run.stdout.starts_with("## dx-001: "), "{run:?}");
    assert_eq!(run.code, Some(0));
}

#[test]
fn a_repository_without_records_says_where_it_looked() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    let run = show(&sandbox, &repo, &["D-001"]);
    let line = "error: No record has the ID D-001, because Loadline found none in \
                docs/decisions, docs/bugs and docs/edge-cases. Each record is a Markdown file of \
                its own, whose name starts with its ID.";
    assert_eq!(problems(&run), [line]);
    let json = show_json(&sandbox, &repo, &["D-001"]);
    assert_eq!(json["no_records_in"].as_array().unwrap().len(), 3);
}

#[test]
fn both_files_with_one_id_are_printed() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    decision(
        &repo,
        "D-001-a.md",
        "id: D-001\ntitle: One\nstatus: accepted",
        "",
    );
    let fields = "id: D-001\ntitle: Two\nstatus: superseded";
    decision(&repo, "D-001-b.md", fields, "");
    let expected = "\
note: 2 files have the ID D-001, and each is printed below: docs/decisions/D-001-a.md, \
docs/decisions/D-001-b.md.

## D-001: One
accepted, docs/decisions/D-001-a.md

## D-001: Two
superseded, docs/decisions/D-001-b.md
Superseded by: not known, because another file has this ID and another status";
    assert_ok(&show(&sandbox, &repo, &["D-001"]), expected);
    let json = show_json(&sandbox, &repo, &["D-001"]);
    assert_eq!(ids(&json, "records"), ["D-001", "D-001"]);
    assert_eq!(json["gaps"].as_array().unwrap().len(), 1);
    let expected = json!([{
        "id": "D-001",
        "message": "Not known, because another file has this ID and another status.",
    }]);
    assert_eq!(json["records"][1]["unreplaced_records"], expected);
}

/// What replaced a record, in the text and in the JSON.
#[test]
fn what_replaced_a_record_is_said_only_as_far_as_it_is_known() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    let superseded = |id: &str, more: &str| {
        let fields = format!("id: {id}\ntitle: x\nstatus: superseded\n{more}");
        decision(&repo, &format!("{id}.md"), &fields, "");
    };
    let replaced = |id: &str| {
        let run = show(&sandbox, &repo, &[id]);
        assert_eq!(run.code, Some(0), "{run:?}");
        let start = "Superseded by: ";
        let mut lines = run.stdout.lines();
        let line = lines.find_map(|line| line.strip_prefix(start));
        let json = show_json(&sandbox, &repo, &[id]);
        let record = json["records"][0].clone();
        (
            line.unwrap_or_default().to_owned(),
            record["replaced_by"].clone(),
            record["unreplaced_records"].clone(),
        )
    };
    superseded("D-001", "");
    let nobody = "a record that is not known";
    let expected = (nobody.to_owned(), json!([]), json!([{"id": "D-001"}]));
    assert_eq!(replaced("D-001"), expected);

    // The end of the chain matters most.
    superseded("D-002", "supersedes: D-001");
    let line = format!("D-002 (itself superseded by {nobody})");
    let expected = (line, json!([]), json!([{"id": "D-002"}]));
    assert_eq!(replaced("D-001"), expected);
    let fields = "id: D-003\ntitle: x\nstatus: accepted\nsupersedes: D-002";
    decision(&repo, "D-003.md", fields, "");
    let expected = ("D-003".to_owned(), json!(["D-003"]), json!([]));
    assert_eq!(replaced("D-001"), expected);

    // A file with a mistake may be another.
    let fields = "id: D-004\ntitle: x\nstatus: acepted\nsupersedes: D-002";
    decision(&repo, "D-004.md", fields, "");
    let four = "docs/decisions/D-004.md";
    let lost = json!([{"id": "D-002", "also_replaced_by": ["D-003"], "perhaps_by": [four]}]);
    let expected = (format!("D-003, perhaps {four}"), json!(["D-003"]), lost);
    assert_eq!(replaced("D-002"), expected);
    assert_eq!(replaced("D-001"), expected);
}

/// Where every record supersedes every other, each of them leads to all the others.
#[test]
fn records_that_supersede_each_other_do_not_fill_the_output() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    let ids: Vec<_> = (100..200).map(|number| format!("D-{number}")).collect();
    let supersedes = format!("supersedes: [{}]", ids.join(", "));
    for id in &ids {
        let fields = format!("id: {id}\ntitle: x\nstatus: superseded\n{supersedes}");
        decision(&repo, &format!("{id}.md"), &fields, "");
    }
    for (id, status) in [("D-998", "acepted"), ("D-999", "accepted")] {
        let fields = format!("id: {id}\ntitle: x\nstatus: {status}\n{supersedes}");
        decision(&repo, &format!("{id}.md"), &fields, "");
    }
    let ids: Vec<_> = ids.iter().map(String::as_str).collect();
    let run = show(&sandbox, &repo, &ids);
    assert_eq!(run.code, Some(0));
    assert!(run.stdout.len() < 500_000, "{}", run.stdout.len());
    let json = show_json(&sandbox, &repo, &ids);
    assert!(json.to_string().len() < 500_000);
    let first = &json["records"][0];
    assert_eq!(first["replaced_by"], json!(["D-999"]));
    assert_eq!(first["unreplaced_records"].as_array().unwrap().len(), 10);
    assert_eq!(first["more_unreplaced_records"], 90);
    let expected = json!({
        "id": "D-100",
        "also_replaced_by": ["D-101", "D-102", "D-103"],
        "more_replacements": 97,
        "perhaps_by": ["docs/decisions/D-998.md"],
    });
    assert_eq!(first["unreplaced_records"][0], expected);
}

/// The end of a chain is complete in JSON, and counted in the text.
#[test]
fn every_replacement_is_in_the_json() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    decision(
        &repo,
        "D-001.md",
        "id: D-001\ntitle: x\nstatus: superseded",
        "",
    );
    let newer: Vec<_> = (100..112).map(|number| format!("D-{number}")).collect();
    for id in &newer {
        let fields = format!("id: {id}\ntitle: x\nstatus: accepted\nsupersedes: D-001");
        decision(&repo, &format!("{id}.md"), &fields, "");
    }
    let run = show(&sandbox, &repo, &["D-001"]);
    let line = format!("\nSuperseded by: {} and 2 more\n", newer[..10].join(", "));
    assert!(run.stdout.ends_with(&line), "{run:?}");
    let json = show_json(&sandbox, &repo, &["D-001"]);
    assert_eq!(json["records"][0]["replaced_by"], json!(newer));
}

mod files_that_cannot_be_used {
    use super::*;

    /// With or without the table.
    #[test]
    fn are_named_with_what_is_wrong() {
        let sandbox = Sandbox::new();
        let repo = sandbox.repo("repo");
        accepted(&repo, "D-001");
        let fields = "id: D-002\ntitle: x\nstatus: acepted";
        decision(&repo, "D-002-x.md", fields, "");
        let line = "error: D-002 cannot be printed. docs/decisions/D-002-x.md:4: `acepted` is not \
                    a status of the type `decision`. Did you mean `accepted`?";
        for config in ["version = 1\n", "version = 1\n[records]\n"] {
            write(&repo, "loadline.toml", config);
            let run = show(&sandbox, &repo, &["D-001", "d-002"]);
            assert_eq!(problems(&run), [line]);
            assert!(run.stdout.contains("\n\n## D-001: "), "{run:?}");
        }
        let json = show_json(&sandbox, &repo, &["D-001", "D-002"]);
        let expected = json!([{
            "id": "D-002",
            "path": "docs/decisions/D-002-x.md",
            "line": 4,
            "message": "docs/decisions/D-002-x.md:4: `acepted` is not a status of the type \
                        `decision`.",
            "next_step": "Did you mean `accepted`?",
        }]);
        assert_eq!(json["unreadable"], expected);
        assert_eq!(json["missing_records"], json!([]));
    }

    /// Such a file may be in the format of another tool, but somebody asked for it.
    #[test]
    fn are_named_if_they_have_no_frontmatter() {
        let sandbox = Sandbox::new();
        let repo = sandbox.repo("repo");
        write(&repo, "docs/decisions/D-001-x.md", "# D-001: x");
        let run = show(&sandbox, &repo, &["D-001"]);
        let line = "error: D-001 cannot be printed. docs/decisions/D-001-x.md has a name that \
                    starts with the ID D-001, but no frontmatter";
        assert!(problems(&run)[0].starts_with(line), "{run:?}");
        let run = show(&sandbox, &repo, &["D-002"]);
        let line = "error: No record has the ID D-002. The nearest is D-001.";
        assert_eq!(problems(&run), [line]);
    }

    /// One of them may be what somebody asks for.
    #[test]
    fn are_named_if_nobody_can_tell_their_ids() {
        let sandbox = Sandbox::new();
        let repo = sandbox.repo("repo");
        accepted(&repo, "D-001");
        for number in 0..7 {
            let fields = "id: D-15\ntitle: x\nstatus: accepted";
            decision(&repo, &format!("{number}.md"), fields, "");
        }
        let run = show(&sandbox, &repo, &["D-015"]);
        let lines = problems(&run);
        assert_eq!(lines.len(), 8, "{run:?}");
        assert_eq!(
            lines[1],
            "note: The IDs of 7 records cannot be read, so one of them may be what you look for:"
        );
        assert!(lines[2].starts_with("- docs/decisions/0.md:2: `D-15` is not an ID."));
        assert_eq!(lines[7], "- and 2 more");
        let json = show_json(&sandbox, &repo, &["D-015"]);
        assert_eq!(ids(&json, "unreadable"), ["none"; 7]);
        // Nothing is missing here.
        assert_eq!(show(&sandbox, &repo, &["D-001"]).code, Some(0));
        let json = show_json(&sandbox, &repo, &["D-001"]);
        assert_eq!(json["unreadable"], json!([]));

        for number in 1..7 {
            let path = format!("docs/decisions/{number}.md");
            std::fs::remove_file(repo.join(path)).unwrap();
        }
        let run = show(&sandbox, &repo, &["D-015"]);
        let line = "note: The ID of 1 record cannot be read, so it may be what you look for:";
        assert_eq!(problems(&run)[1], line);
    }

    #[test]
    fn are_named_if_only_the_name_has_the_id() {
        let sandbox = Sandbox::new();
        let repo = sandbox.repo("repo");
        let fields = "id: D-002\ntitle: x\nstatus: accepted";
        decision(&repo, "D-001-x.md", fields, "");
        let run = show(&sandbox, &repo, &["D-001"]);
        let line = "error: No record has the ID D-001, although it starts the name of \
                    docs/decisions/D-001-x.md (`id: D-002`). Correct whichever is wrong. \
                    `loadline show D-002` prints what is there.";
        assert_eq!(problems(&run), [line]);
        let json = show_json(&sandbox, &repo, &["D-001"]);
        assert_eq!(json["missing_records"][0]["nearest"], json!(["D-002"]));

        decision(&repo, "D-001-y.md", &fields.replace("002", "001"), "");
        let run = show(&sandbox, &repo, &["D-001"]);
        let line = "note: D-001 also starts the name of a file with another ID, which is not \
                    printed: docs/decisions/D-001-x.md (`id: D-002`).\n\n## D-001: x\n";
        assert!(run.stdout.starts_with(line), "{run:?}");
        assert_eq!(run.code, Some(0));
    }

    /// The ID is taken, so it must not seem to be free.
    #[test]
    fn are_named_if_they_are_not_markdown() {
        let sandbox = Sandbox::new();
        let repo = sandbox.repo("repo");
        accepted(&repo, "D-001");
        write(&repo, "docs/decisions/D-002-x.png", "x");
        // These come first, but are not in the folder of a type, or have another ID.
        write(&repo, "a/D-002-x.png", "x");
        write(&repo, "docs/bugs/D-0021-x.png", "x");
        let run = show(&sandbox, &repo, &["D-002"]);
        let line = "error: No record has the ID D-002, although the name of \
                    docs/decisions/D-002-x.png starts with it.";
        assert!(problems(&run)[0].starts_with(line), "{run:?}");

        sandbox.commit(&repo);
        let set = ["sparse-checkout", "set", "--cone", "a"];
        sandbox.git(&repo, &set);
        let run = show(&sandbox, &repo, &["D-002"]);
        let line = line.replace("No record has", "No record here has");
        assert!(problems(&run)[0].starts_with(&line), "{run:?}");
    }

    /// Nothing may be called missing because it is not on disk.
    #[test]
    fn are_said_to_be_left_out_by_a_sparse_checkout() {
        let sandbox = Sandbox::new();
        let repo = sandbox.repo("repo");
        accepted(&repo, "D-001");
        write(
            &repo,
            "docs/bugs/B-001.md",
            "---\nid: B-001\ntitle: x\nstatus: open\n---\n",
        );
        sandbox.commit(&repo);
        let set = ["sparse-checkout", "set", "--cone", "docs/bugs"];
        sandbox.git(&repo, &set);
        let run = show(&sandbox, &repo, &["B-001", "D-001"]);
        let gets = "`git sparse-checkout add <folder>` gets it.";
        let line = format!(
            "error: D-001 cannot be printed. docs/decisions/D-001-x.md was left out by a sparse \
             checkout. {gets}"
        );
        assert_eq!(problems(&run), [line]);
        let run = show(&sandbox, &repo, &["E-001"]);
        let lines = problems(&run);
        assert!(lines[0].starts_with("error: No record here has the ID E-001."));
        let gap = format!(
            "note: A sparse checkout left out 1 file in docs/decisions that may be a record. {gets}"
        );
        assert_eq!(lines[1..], [gap.as_str()]);
        // What replaced this one may be there.
        let old = "---\nid: B-002\ntitle: x\nstatus: superseded\n---\n";
        write(&repo, "docs/bugs/B-002.md", old);
        let run = show(&sandbox, &repo, &["B-001"]);
        assert!(run.stdout.starts_with("## B-001: "), "{run:?}");
        let config = "version = 1\n[records.bug]\nopen = [\"open\"]\nretired = [\"superseded\"]\n";
        write(&repo, "loadline.toml", config);
        let run = show(&sandbox, &repo, &["B-001", "B-002"]);
        assert!(run.stdout.starts_with(&format!("{gap}\n\n")), "{run:?}");
        let line = "\nSuperseded by: a record that is not known\n";
        assert!(run.stdout.ends_with(line), "{run:?}");
        assert_eq!(run.code, Some(0));
    }

    /// Git may have left out the one that is asked for, or that replaced it.
    #[cfg(unix)]
    #[test]
    fn may_be_missing_if_git_gave_a_warning() {
        let sandbox = Sandbox::new();
        let repo = sandbox.repo("repo");
        let fields = "id: D-001\ntitle: x\nstatus: accepted\nsupersedes: D-004";
        decision(&repo, "D-001.md", fields, "");
        for id in ["D-002", "D-004"] {
            let fields = format!("id: {id}\ntitle: x\nstatus: superseded");
            decision(&repo, &format!("{id}.md"), &fields, "");
        }
        // Even root cannot read this.
        write(&repo, "a/x", "");
        std::os::unix::fs::symlink(".gitignore", repo.join("a/.gitignore")).unwrap();
        let gap = "Git gave 1 warning when it listed the files, so some may be missing here. \
                   `loadline check` has the text.";
        let run = show(&sandbox, &repo, &["D-003"]);
        let error = "error: No record here has the ID D-003. The nearest is D-002.";
        assert_eq!(problems(&run), [error, &format!("note: {gap}")]);
        // Nothing is missing here.
        let json = show_json(&sandbox, &repo, &["D-001", "D-004"]);
        assert_eq!(json["gaps"], json!([]));
        let json = show_json(&sandbox, &repo, &["D-001", "D-002"]);
        assert_eq!(json["gaps"], json!([gap]));
    }
}

/// They are a part of the record, and nothing in it may alter the terminal.
#[test]
fn every_pattern_and_id_in_the_frontmatter_is_printed() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    let long = "x".repeat(300);
    let paths: Vec<_> = (0..12).map(|own| format!("{own}.rs")).collect();
    let paths = paths.join(", ");
    let old: Vec<_> = (100..112).map(|own| format!("D-{own}")).collect();
    let old = old.join(", ");
    let fields = format!(
        "id: D-001\ntitle: x\nstatus: accepted\npaths: [\"\\e[2J\", {long}, {paths}]\n\
         supersedes: [{old}]"
    );
    decision(&repo, "D-001.md", &fields, "");
    let run = show(&sandbox, &repo, &["D-001"]);
    let lines = format!("\nSupersedes: {old}\nPaths: \\u{{1b}}[2J, {long}, {paths}\n");
    assert!(run.stdout.contains(&lines), "{run:?}");
    let json = show_json(&sandbox, &repo, &["D-001"]);
    let paths = json["records"][0]["paths"].as_array().unwrap();
    assert_eq!((paths.len(), &paths[0]), (14, &json!("\u{1b}[2J")));
}

/// Nothing is cut, however long it is.
#[test]
fn many_long_records_are_printed_whole() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    let body = "Line.\n".repeat(20_000);
    let ids: Vec<_> = (100..200).map(|number| format!("D-{number}")).collect();
    for id in &ids {
        let fields = format!("id: {id}\ntitle: x\nstatus: accepted");
        decision(&repo, &format!("{id}.md"), &fields, &body);
    }
    let ids: Vec<_> = ids.iter().map(String::as_str).collect();
    let run = show(&sandbox, &repo, &ids);
    assert_eq!(run.code, Some(0));
    assert_eq!(run.stdout.matches("\n  Line.").count(), 100 * 20_000);
}

#[test]
fn wrong_usage_and_failures_exit_with_2() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    let run = show(&sandbox, &repo, &[]);
    assert_eq!(run.code, Some(2));
    assert!(run.stderr.contains("<ID>..."), "{run:?}");
    write(&repo, "loadline.toml", "version = 1\n[recods]\n");
    let run = show(&sandbox, &repo, &["D-001"]);
    assert_failure(&run, &["loadline.toml:2"]);
}
