//! What `status` says about a repository, and that it stays on one screen.

mod common;

use std::fs;
use std::path::Path;

use common::{Run, Sandbox, assert_failure, assert_ok, run, write};
use serde_json::{Value, json};

/// Writes a record with this ID and status, and these other lines of frontmatter.
fn record(repo: &Path, id: &str, status: &str, fields: &str) {
    let folder = match &id[..1] {
        "D" => "decisions",
        "B" => "bugs",
        _ => "edge-cases",
    };
    let text = format!("---\nid: {id}\ntitle: About {id}\nstatus: {status}\n{fields}\n---\n");
    write(repo, format!("docs/{folder}/{id}.md"), text);
}

fn status(sandbox: &Sandbox, repo: &Path) -> Run {
    run(&mut sandbox.loadline(repo, &["status"]))
}

#[track_caller]
fn status_json(sandbox: &Sandbox, repo: &Path) -> Value {
    run_json(sandbox, repo, &["status"])
}

/// Runs a command with `--json`, which must succeed.
#[track_caller]
fn run_json(sandbox: &Sandbox, repo: &Path, args: &[&str]) -> Value {
    let run = run(&mut sandbox.loadline(repo, &[args, &["--json"]].concat()));
    assert_eq!((run.code, run.stderr.as_str()), (Some(0), ""), "{run:?}");
    let json: Value = serde_json::from_str(&run.stdout).unwrap();
    assert_eq!(json["status"], "passed");
    json
}

/// The IDs in a list of the JSON.
fn ids(json: &Value, list: &str) -> Vec<String> {
    let entries = json[list].as_array().unwrap().iter();
    let ids = entries.map(|entry| entry["id"].as_str().unwrap().to_owned());
    ids.collect()
}

#[test]
fn the_state_of_a_repository_is_shown() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    record(
        &repo,
        "D-001",
        "superseded",
        "date: 2026-01-01\npaths: [a.rs]",
    );
    record(&repo, "D-002", "accepted", "supersedes: D-001");
    record(&repo, "D-003", "open", "paths: [a.rs]\ndate: 2026-01-01");
    record(&repo, "D-0010", "open", "paths: [a.rs]");
    record(&repo, "B-001", "open", "");
    record(&repo, "E-001", "handled", "");
    // D-002 replaced what this cites.
    write(&repo, "a.rs", "// D-001 E-001");
    write(&repo, "AGENTS.md", "@rules.md\n");
    write(&repo, "rules.md", "x".repeat(20_000));
    // The first by its path.
    write(&repo, "ADMIN/AGENTS.md", "x".repeat(4_000));
    write(&repo, "GEMINI.md", "x".repeat(8_000));
    let expected = "\
6 records: 3 open, 2 active and 1 retired
- decision: 2 open, 1 accepted, 1 superseded
- bug: 1 open
- edge-case: 1 handled

3 open records:
- D-0010: About D-0010 (open, docs/decisions/D-0010.md)
- D-003: About D-003 (open, docs/decisions/D-003.md)
- B-001: About B-001 (open, docs/bugs/B-001.md)

3 files with a limit, 1 over it (estimated):
- AGENTS.md 5,003 of 4,000 tokens with 1 import, over
- GEMINI.md 2,000 of 4,000 tokens
- ADMIN/AGENTS.md 1,000 of 4,000 tokens

note: 1 open or active record has no `paths`, and no file that Git lists cites it, so \
`loadline context .` does not find it: B-001. Add `paths` to it, or cite it in the code.";
    assert_ok(&status(&sandbox, &repo), expected);

    let json = status_json(&sandbox, &repo);
    let entry = |number, record_type, status, group| json!({"type": record_type, "status": status, "group": group, "count": number});
    let file = |path, tokens, imports| json!({"path": path, "tokens": tokens, "limit": 4_000, "import_count": imports});
    let size = |path: &str| fs::read(repo.join(path)).unwrap().len().div_ceil(4);
    let bug = json!({
        "id": "B-001",
        "title": "About B-001",
        "status": "open",
        "group": "open",
        "path": "docs/bugs/B-001.md",
        "tokens": size("docs/bugs/B-001.md"),
    });
    let expected = json!({
        "version": 1,
        "status": "passed",
        "record_counts": [
            entry(2, "decision", "open", "open"),
            entry(1, "decision", "accepted", "active"),
            entry(1, "decision", "superseded", "retired"),
            entry(1, "bug", "open", "open"),
            entry(1, "edge-case", "handled", "active"),
        ],
        "open_records": [
            {
                "id": "D-0010",
                "title": "About D-0010",
                "status": "open",
                "group": "open",
                "path": "docs/decisions/D-0010.md",
                "tokens": size("docs/decisions/D-0010.md"),
            },
            {
                "id": "D-003",
                "title": "About D-003",
                "status": "open",
                "group": "open",
                "date": "2026-01-01",
                "path": "docs/decisions/D-003.md",
                "tokens": size("docs/decisions/D-003.md"),
            },
            bug,
        ],
        "unlinked_records": [bug],
        "unreadable": [],
        "files": [
            file("AGENTS.md", 5_003, 1),
            file("GEMINI.md", 2_000, 0),
            file("ADMIN/AGENTS.md", 1_000, 0),
        ],
        "unmeasured_files": [],
        "gaps": [],
    });
    assert_eq!(json, expected);
}

#[test]
fn an_empty_repository_says_where_it_looked() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    let expected = "\
No records, because Loadline found none in docs/decisions, docs/bugs and docs/edge-cases.

No file with a limit, because this repository has no AGENTS.md, CLAUDE.md, GEMINI.md or \
.github/copilot-instructions.md.";
    assert_ok(&status(&sandbox, &repo), expected);
    let json = status_json(&sandbox, &repo);
    let folders = json!(["docs/decisions", "docs/bugs", "docs/edge-cases"]);
    assert_eq!(json["no_records_in"], folders);
    assert_eq!(json["open_records"], json!([]));
}

/// `check` is what fails, whatever is wrong.
#[test]
fn records_that_cannot_be_used_are_counted_and_named() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    for number in 100..105 {
        record(&repo, &format!("D-{number}"), "acepted", "");
    }
    let run = status(&sandbox, &repo);
    let start = "\
No records here that can be used.

5 records cannot be used, and are not counted above:
- docs/decisions/D-100.md:4: `acepted` is not a status of the type `decision`. Did you mean \
`accepted`?
";
    assert!(run.stdout.starts_with(start), "{run:?}");
    let more = "\n- and 2 more, which `loadline status --json` lists\n\n";
    assert!(run.stdout.contains(more), "{run:?}");
    assert_eq!(run.code, Some(0));
    // Without the table, `check` would not explain them.
    assert!(!run.stdout.contains("loadline check"), "{run:?}");
    write(&repo, "loadline.toml", "version = 1\n[records]\n");
    record(&repo, "B-001", "open", "");
    let run = status(&sandbox, &repo);
    let line = "\n5 records cannot be used, and are not counted above. `loadline check` has every \
                mistake:\n";
    assert!(run.stdout.contains(line), "{run:?}");
    assert!(
        run.stdout
            .starts_with("1 record: 1 open, 0 active and 0 retired\n")
    );
    let json = status_json(&sandbox, &repo);
    assert_eq!(ids(&json, "unreadable").len(), 5);
    assert_eq!(json["unreadable"][0]["line"], 4);
}

/// Files that somebody may take for records are not passed over in silence.
#[test]
fn files_that_may_not_be_records_are_counted() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    write(&repo, "docs/decisions/D-001-x.md", "# D-001");
    let json = status_json(&sandbox, &repo);
    let gap = "1 file next to records has a name that starts with an ID, but no frontmatter, so it \
               is not counted.";
    assert_eq!(json["gaps"], json!([gap]));
    write(&repo, "docs/decisions/D-002-x.md", "# D-002");
    let run = status(&sandbox, &repo);
    let note = "\nnote: 2 files next to records have names that start with an ID, but no \
                frontmatter, so they are not counted.\n";
    assert!(run.stdout.ends_with(note), "{run:?}");
}

#[test]
fn what_a_sparse_checkout_left_out_is_said() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    record(&repo, "D-001", "accepted", "");
    record(&repo, "B-001", "open", "");
    write(&repo, "src/AGENTS.md", "D-001");
    sandbox.commit(&repo);
    let set = ["sparse-checkout", "set", "--cone", "docs/decisions"];
    sandbox.git(&repo, &set);
    let json = status_json(&sandbox, &repo);
    let gaps = [
        "A sparse checkout left out 1 file in docs/bugs that may be a record. `git \
         sparse-checkout add <folder>` gets it.",
        "A sparse checkout left out 2 files in all, so nothing is said here about their sizes and \
         what they cite.",
    ];
    assert_eq!(json["gaps"], json!(gaps));
    // A file that was left out cites it.
    let run = status(&sandbox, &repo);
    let note = "\nnote: 1 open or active record has no `paths`, and no file that was searched cites \
                it, so `loadline context .` does not find it: D-001.";
    assert!(run.stdout.contains(note), "{run:?}");
    sandbox.git(&repo, &["sparse-checkout", "set", "--cone", "docs"]);
    let gap = "A sparse checkout left out 1 file in all, so nothing is said here about its size and \
               what it cites.";
    assert_eq!(status_json(&sandbox, &repo)["gaps"], json!([gap]));
    sandbox.git(&repo, &["sparse-checkout", "set", "--cone", "none"]);
    let run = status(&sandbox, &repo);
    let start = "No records here that can be used.\n\nNo file here with a limit.\n\nnote: ";
    assert!(run.stdout.starts_with(start), "{run:?}");
    sandbox.git(&repo, &["sparse-checkout", "set", "--cone", "src"]);
    let run = status(&sandbox, &repo);
    let start = "No records here that can be used.\n\n1 file with a limit, ";
    assert!(run.stdout.starts_with(start), "{run:?}");
}

/// `context` names them too, and without the table `check` does not.
#[test]
fn records_with_a_pattern_that_is_not_valid_are_named() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    record(&repo, "D-001", "open", "paths: ['**/{a}.rs', x, '{b}.rs']");
    record(&repo, "D-002", "withdrawn", "paths: '{a}.rs'");
    let run = status(&sandbox, &repo);
    let start = "1 record cannot be used:\n- docs/decisions/D-001.md:5: \"**/{a}.rs\" in `paths` ";
    let text = run.stdout.split("\n\n").nth(1).unwrap();
    assert!(text.starts_with(start), "{run:?}");
    assert!(text.ends_with(" (and 1 more problem there)"), "{run:?}");
    // The rest of it is known.
    assert!(run.stdout.starts_with("2 records: 1 open, "), "{run:?}");
    let json = status_json(&sandbox, &repo);
    let context = run_json(&sandbox, &repo, &["context", "a.rs"]);
    assert_eq!(json["unreadable"], context["unreadable"]);
    assert_eq!(ids(&json, "unreadable"), ["D-001"]);
    assert_eq!(ids(&json, "open_records"), ["D-001"]);

    record(&repo, "E-001", "opn", "");
    let run = status(&sandbox, &repo);
    let line = "\n2 records cannot be used, and 1 of them is not counted above:\n- docs/decisions/";
    assert!(run.stdout.contains(line), "{run:?}");
}

/// Git may have left some out.
#[cfg(unix)]
#[test]
fn a_warning_from_git_is_noted() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    // Even root cannot read this.
    write(&repo, "a/x", "");
    std::os::unix::fs::symlink(".gitignore", repo.join("a/.gitignore")).unwrap();
    let gap = "Git gave 1 warning when it listed the files, so some may be missing here. `loadline \
               check` has the text.";
    assert_eq!(status_json(&sandbox, &repo)["gaps"], json!([gap]));
}

/// E-094. `context` does not find these, unless somebody asks about a file that Git
/// does not list.
#[test]
fn records_that_nothing_leads_to_are_counted() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    // It cites only itself, in its text and in its name.
    record(&repo, "D-100", "accepted", "x: D-100");
    record(&repo, "D-101", "open", "paths: []");
    record(&repo, "D-102", "withdrawn", "");
    record(&repo, "D-103", "accepted", "paths: [gone.rs]");
    record(&repo, "D-104", "accepted", "");
    record(&repo, "D-105", "accepted", "");
    write(&repo, "notes.txt", "See D-104.");
    // This is an example.
    write(&repo, "docs/decisions/_template.md", "D-105");
    let json = status_json(&sandbox, &repo);
    assert_eq!(ids(&json, "unlinked_records"), ["D-100", "D-101", "D-105"]);
    for number in 200..210 {
        record(&repo, &format!("D-{number}"), "accepted", "");
    }
    let run = status(&sandbox, &repo);
    let note = "\nnote: 13 open or active records have no `paths`, and no file that Git lists \
                cites them, so `loadline context .` does not find them: D-100, D-101, D-105, D-200, \
                D-201 and 8 more. Add `paths` to them, or cite them in the code.\n";
    assert!(run.stdout.ends_with(note), "{run:?}");

    write(&repo, ".gitignore", "ignored.rs");
    write(&repo, "ignored.rs", "D-100");
    assert!(status(&sandbox, &repo).stdout.ends_with(note));
    let json = run_json(&sandbox, &repo, &["context", "ignored.rs"]);
    assert_eq!(ids(&json, "records"), ["D-100"]);

    // A file that cannot be searched may cite them.
    write(&repo, "large.txt", "D-100 ".repeat(2_000_000));
    let run = status(&sandbox, &repo);
    let note = "no file that was searched cites them, so `loadline context .` does not find them: ";
    assert!(run.stdout.contains(note), "{run:?}");
    let json = status_json(&sandbox, &repo);
    let gap = json["gaps"][0].as_str().unwrap();
    assert!(gap.starts_with("large.txt was not searched"), "{json}");
}

#[test]
fn a_file_that_cannot_be_measured_is_named() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    write(&repo, "AGENTS.md", "@large.md");
    write(&repo, "large.md", "x".repeat((10 << 20) + 1));
    let line = "The size of AGENTS.md is not known, and there is a limit for it. `loadline check` \
                says why.";
    let run = status(&sandbox, &repo);
    assert!(run.stdout.ends_with(&format!("\n\n{line}\n")), "{run:?}");
    assert!(!run.stdout.contains("with a limit"), "{run:?}");
    write(&repo, "web/AGENTS.md", "x");
    let run = status(&sandbox, &repo);
    let files = "\n\n1 file with a limit, none over it (estimated):\n\
                 - web/AGENTS.md 1 of 4,000 tokens\n";
    assert!(run.stdout.ends_with(&format!("{files}{line}\n")), "{run:?}");
    let json = status_json(&sandbox, &repo);
    assert_eq!(json["unmeasured_files"], json!(["AGENTS.md"]));
    assert_eq!(json["files"].as_array().unwrap().len(), 1);
}

/// However much there is, it fits on one screen, and what is cut is counted.
#[test]
fn long_lists_are_cut_and_counted() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    let mut config = "version = 1\n[records]\n".to_owned();
    for number in 0..20 {
        let statuses: Vec<_> = (0..20).map(|own| format!("\"s{own}\\u001B\"")).collect();
        config += &format!(
            "[records.type{number}]\nprefix = \"T{number}\"\nfolder = \"types/{number}\"\nopen = \
             [{}]\n",
            statuses.join(", ")
        );
        for status in 0..20 {
            let id = format!("T{number}-1{status:02}");
            let title = "\u{202e}long ".repeat(500);
            let text =
                format!("---\nid: {id}\ntitle: \"{title}\"\nstatus: \"s{status}\\e\"\n---\n");
            write(&repo, format!("types/{number}/{id}.md"), text);
        }
        write(&repo, format!("types/{number}/x.md"), "---\nid: T1-\n---\n");
    }
    write(&repo, "loadline.toml", config);
    let run = status(&sandbox, &repo);
    assert_eq!(run.code, Some(0));
    let text = &run.stdout;
    assert!(text.lines().count() <= 40, "{text}");
    assert!(
        text.lines().all(|line| line.chars().count() < 1_500),
        "{text}"
    );
    assert!(!text.contains(['\u{202e}', '\u{1b}']));
    assert!(text.starts_with("400 records: 400 open, "), "{text}");
    let more = |number| format!("\n- and {number} more, which `loadline status --json` lists\n");
    for number in [12, 390, 17, 415] {
        assert!(text.contains(&more(number)), "{number}: {text}");
    }
    assert!(text.contains(" and 395 more. Add"), "{text}");
    let json = status_json(&sandbox, &repo);
    assert_eq!(json["record_counts"].as_array().unwrap().len(), 400);
    assert_eq!(ids(&json, "open_records").len(), 400);
    assert_eq!(json["files"].as_array().unwrap().len(), 420);
}

#[test]
fn a_mistake_in_the_config_is_a_failure() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    write(&repo, "loadline.toml", "version = 1\n[recods]\n");
    assert_failure(&status(&sandbox, &repo), &["loadline.toml:2"]);
    let run = run(&mut sandbox.loadline(&repo, &["status", "--json"]));
    let json: Value = serde_json::from_str(&run.stdout).unwrap();
    assert_eq!(json["status"], "error");
}
