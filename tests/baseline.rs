//! Files that were over their limits before Loadline came may stay so, but not grow.

mod common;

use std::fs;
use std::path::{Path, PathBuf};

use common::{Run, Sandbox, assert_failure, assert_ok, assert_problem, check, run, write};
use serde_json::{Value, json};

const FILE: &str = "loadline-baseline.toml";
const RECORDS: (&str, &str) = ("loadline.toml", "version = 1\n[records]\n");

/// This many tokens.
fn text(tokens: usize) -> String {
    "x".repeat(tokens * 4)
}

/// A decision with this many tokens.
fn decision(id: &str, tokens: usize) -> String {
    let start = format!("---\nid: {id}\ntitle: A title\nstatus: accepted\n---\n\n");
    let rest = tokens * 4 - start.len();
    start + &"x".repeat(rest)
}

/// A baseline with these lines, which start at line 7.
fn baseline(entries: &str) -> String {
    format!(
        "# Files that were over their limits before anyone checked them.\n\
         # `loadline baseline` lowers these numbers. Raising one is for a person to agree to.\n\
         # They are estimated tokens.\n\
         version = 1\n\n[files]\n{entries}"
    )
}

/// A repository with these files and this baseline.
fn repo(sandbox: &Sandbox, files: &[(&str, &str)], entries: &str) -> PathBuf {
    let repo = sandbox.repo("repo");
    for (path, contents) in files {
        write(&repo, path, contents);
    }
    write(&repo, FILE, baseline(entries));
    repo
}

fn lower(sandbox: &Sandbox, repo: &Path) -> Run {
    run(&mut sandbox.loadline(repo, &["baseline"]))
}

fn contents(repo: &Path) -> String {
    fs::read_to_string(repo.join(FILE)).unwrap()
}

/// Runs a command with `--json` too.
#[track_caller]
fn json_of(sandbox: &Sandbox, repo: &Path, args: &[&str]) -> Value {
    let run = run(&mut sandbox.loadline(repo, &[args, &["--json"]].concat()));
    serde_json::from_str(&run.stdout).unwrap_or_else(|error| panic!("{error}: {run:?}"))
}

/// The kind, path and line of every error and warning.
#[track_caller]
fn findings(sandbox: &Sandbox, repo: &Path) -> Vec<(String, String, Option<u64>)> {
    let value = json_of(sandbox, repo, &["check"]);
    let findings = value["findings"].as_array().unwrap().iter();
    let findings = findings.filter(|own| own["severity"] != "note");
    let text = |own: &Value| own.as_str().unwrap_or_default().to_owned();
    findings
        .map(|own| (text(&own["kind"]), text(&own["path"]), own["line"].as_u64()))
        .collect()
}

fn found(kind: &str, path: &str, line: Option<u64>) -> (String, String, Option<u64>) {
    (kind.to_owned(), path.to_owned(), line)
}

#[track_caller]
fn assert_says(text: &str, expected: &[&str]) {
    for expected in expected {
        assert!(text.contains(expected), "{expected:?} is not in {text}");
    }
}

mod checking {
    use super::*;

    #[test]
    fn a_file_may_stay_as_long_as_it_was() {
        let sandbox = Sandbox::new();
        let files = [("AGENTS.md", &*text(5_000)), ("a/AGENTS.md", &text(10))];
        let repo = repo(&sandbox, &files, "\"AGENTS.md\" = 5000\n");
        assert_ok(
            &check(&sandbox, &repo),
            "ok: a/AGENTS.md 10 tokens (limit 4,000, estimated, 1 file in the baseline)",
        );
        let value = json_of(&sandbox, &repo, &["check"]);
        assert_eq!(value["status"], "passed");
        assert_eq!(value["findings"], json!([]));
        assert_eq!(
            value["files"],
            json!([
                {"path": "AGENTS.md", "tokens": 5_000, "limit": 4_000, "import_count": 0,
                 "baseline": 5_000},
                {"path": "a/AGENTS.md", "tokens": 10, "limit": 4_000, "import_count": 0},
            ])
        );
    }

    #[test]
    fn a_file_may_not_grow() {
        let sandbox = Sandbox::new();
        let files = [("AGENTS.md", &*text(5_001)), ("a/AGENTS.md", &text(4_500))];
        let entries = "\"AGENTS.md\" = 5000\n\"a/AGENTS.md\" = 4500\n";
        let repo = repo(&sandbox, &files, entries);
        let run = check(&sandbox, &repo);
        assert_eq!(
            run.stdout,
            "error: AGENTS.md is 5,001 tokens, more than the 5,000 that it may have in \
             loadline-baseline.toml, and over the limit of 4,000 (estimated). Shorten it, or move \
             detail that is not needed for every task into other files and mention them by path. \
             Do not raise the number instead.\n\
             failed: 1 problem (1 file in the baseline)\n"
        );
        assert_eq!(run.code, Some(1));
        let expected = [found("file-over-baseline", "AGENTS.md", None)];
        assert_eq!(findings(&sandbox, &repo), expected);
        let value = json_of(&sandbox, &repo, &["check"]);
        assert_eq!(value["files"][0]["baseline"], 5_000);
    }

    #[test]
    fn a_file_that_shrinks_passes_and_its_entry_can_be_lowered() {
        let sandbox = Sandbox::new();
        let repo = repo(
            &sandbox,
            &[("AGENTS.md", &text(4_500))],
            "\"AGENTS.md\" = 5000\n",
        );
        assert_ok(
            &check(&sandbox, &repo),
            "ok: no file within its limit (estimated, 1 file in the baseline, 1 of which \
             `loadline baseline` can lower)",
        );
        assert_eq!(findings(&sandbox, &repo), []);
    }

    #[test]
    fn an_entry_that_is_not_needed_is_a_warning() {
        let sandbox = Sandbox::new();
        let config = "version = 1\n[limits]\n\"b/AGENTS.md\" = 9000\n\"docs/*\" = 10\n";
        let files = [
            ("loadline.toml", config),
            (".gitignore", "ignored.md\n"),
            ("a/AGENTS.md", &text(4_000)),
            ("b/AGENTS.md", &text(6_000)),
            ("docs/image.png", &format!("\0{}", text(50))),
            ("ignored.md", "x"),
            ("notes.md", &text(5_000)),
        ];
        let entries = "\"a/AGENTS.md\" = 5000\n\"b/AGENTS.md\" = 5000\n\"docs/image.png\" = 60\n\
                       \"ignored.md\" = 5000\n\"notes.md\" = 5000\n";
        let repo = repo(&sandbox, &files, entries);
        let run = check(&sandbox, &repo);
        for expected in [
            "warning: loadline-baseline.toml:7: a/AGENTS.md is within its limit, at 4,000 of 4,000 \
             tokens, so it needs no entry. Run `loadline baseline`, which removes the entry.\n",
            ":8: b/AGENTS.md has a limit of 9,000 tokens now, which is no less than its entry, so",
            ":9: docs/image.png is a binary file, which its limit is not for, so",
            ":10: ignored.md is not a file that Loadline checks, because Git does not list it, so",
            ":11: notes.md has no limit, so",
        ] {
            assert_says(&run.stdout, &[expected]);
        }
        assert_eq!(run.code, Some(0));
        let expected = [7, 8, 9, 10, 11].map(|line| found("baseline-not-needed", FILE, Some(line)));
        assert_eq!(findings(&sandbox, &repo), expected);
        let strict = super::run(&mut sandbox.loadline(&repo, &["check", "--strict"]));
        assert_eq!(strict.code, Some(1));

        let run = lower(&sandbox, &repo);
        assert_says(
            &run.stdout,
            &["Lowered 0 entries", "removed 5", "0 entries now"],
        );
        assert_eq!(contents(&repo), baseline(""));
        assert_eq!(findings(&sandbox, &repo), []);
    }

    /// An entry no greater than the limit allows nothing.
    #[test]
    fn a_file_over_a_limit_above_its_entry_is_over_the_limit() {
        let sandbox = Sandbox::new();
        let repo = repo(
            &sandbox,
            &[("AGENTS.md", &text(5_000))],
            "\"AGENTS.md\" = 4000\n",
        );
        let expected = [
            found("file-over-limit", "AGENTS.md", None),
            found("baseline-not-needed", FILE, Some(7)),
        ];
        assert_eq!(findings(&sandbox, &repo), expected);
        let value = json_of(&sandbox, &repo, &["check"]);
        assert_eq!(value["files"][0].get("baseline"), None);
    }

    #[test]
    fn a_file_that_is_gone_is_a_warning() {
        let sandbox = Sandbox::new();
        let repo = repo(
            &sandbox,
            &[("AGENTS.md", "x"), ("old.md", "x")],
            "\"old.md\" = 5000\n\"never/was.md\" = 4500\n",
        );
        // Git still tracks it.
        sandbox.commit(&repo);
        fs::remove_file(repo.join("old.md")).unwrap();
        let run = check(&sandbox, &repo);
        assert_eq!(
            run.stdout,
            "warning: loadline-baseline.toml:7: old.md is gone, but still has an entry. Run \
             `loadline baseline`, which removes the entry.\n\
             warning: loadline-baseline.toml:8: never/was.md is gone, but still has an entry. Run \
             `loadline baseline`, which removes the entry.\n\
             ok: AGENTS.md 1 token (limit 4,000, estimated)\n"
        );
        let expected = [7, 8].map(|line| found("baseline-file-gone", FILE, Some(line)));
        assert_eq!(findings(&sandbox, &repo), expected);
    }

    #[test]
    fn a_renamed_file_is_named_next_to_its_old_entry() {
        let sandbox = Sandbox::new();
        let files = [
            ("web/AGENTS.md", &*text(5_000)),
            ("a/AGENTS.md", &text(4_100)),
            ("b/AGENTS.md", &text(9_000)),
        ];
        let repo = repo(&sandbox, &files, "\"frontend/AGENTS.md\" = 5000\n");
        let run = check(&sandbox, &repo);
        assert_problem(&run, &["a/AGENTS.md is 4,100 tokens, over the limit"]);
        assert_says(
            &run.stdout,
            &[
                "error: web/AGENTS.md is 5,000 tokens, over the limit of 4,000",
                "warning: loadline-baseline.toml:7: frontend/AGENTS.md is gone, but still has an \
                 entry. If web/AGENTS.md is the same file with another name, change the path in \
                 this line to that, and keep the number. Otherwise, run `loadline baseline`, \
                 which removes the entry.",
            ],
        );
        // Whoever runs this first still learns the number.
        let run = lower(&sandbox, &repo);
        assert_says(
            &run.stderr,
            &[
                "note: frontend/AGENTS.md is gone, and web/AGENTS.md is over its limit without an \
                 entry. If it is the same file with another name, add a line for it to \
                 loadline-baseline.toml with the old number, 5000.\n",
            ],
        );
        assert_says(&run.stdout, &["frontend/AGENTS.md: 5,000 tokens removed"]);
        assert_eq!(contents(&repo), baseline(""));
    }

    #[test]
    fn status_shows_both_numbers() {
        let sandbox = Sandbox::new();
        let files = [
            ("AGENTS.md", &*text(9_000)),
            ("a/AGENTS.md", &text(8_000)),
            ("b/AGENTS.md", &text(7_000)),
            ("c/AGENTS.md", &text(10)),
        ];
        let entries = "\"AGENTS.md\" = 9500\n\"a/AGENTS.md\" = 7500\n";
        let repo = repo(&sandbox, &files, entries);
        let run = run(&mut sandbox.loadline(&repo, &["status"]));
        assert_says(
            &run.stdout,
            &[
                "4 files with a limit, 3 over it and 2 of those in the baseline (estimated):\n\
               - AGENTS.md 9,000 of 4,000 tokens, over, with 9,500 in the baseline\n\
               - a/AGENTS.md 8,000 of 4,000 tokens, over, and over its 7,500 in the baseline\n\
               - b/AGENTS.md 7,000 of 4,000 tokens, over\n\
               - c/AGENTS.md 10 of 4,000 tokens\n",
            ],
        );
        let value = json_of(&sandbox, &repo, &["status"]);
        let files = value["files"].as_array().unwrap().iter();
        let entries: Vec<_> = files.map(|own| own["baseline"].as_u64()).collect();
        assert_eq!(entries, [Some(9_500), Some(7_500), None, None]);
    }

    /// Such as those of project templates.
    #[test]
    fn any_file_can_have_an_entry() {
        let sandbox = Sandbox::new();
        let path = "{{cookiecutter.name}}/[é] docs/AGENTS.md";
        let long = text(5_000);
        let repo = repo(&sandbox, &[(path, &long)], &format!("\"{path}\" = 5000\n"));
        if cfg!(unix) {
            write(&repo, r"a\b*c?/AGENTS.md", &long);
            let entry = r"'a\b*c?/AGENTS.md' = 5000";
            write(&repo, FILE, contents(&repo) + entry);
        }
        assert_eq!(findings(&sandbox, &repo), []);
        assert_eq!(check(&sandbox, &repo).code, Some(0));
    }

    /// Nobody should have to list the list, however many files are in it.
    #[test]
    fn the_baseline_has_a_limit_only_if_a_key_names_it() {
        let sandbox = Sandbox::new();
        let config = |key: &str| format!("version = 1\n[limits]\n\"{key}\" = 60\n");
        let repo = repo(&sandbox, &[("loadline.toml", &config("**"))], "");
        assert_ok(
            &check(&sandbox, &repo),
            "ok: loadline.toml 8 tokens (limit 60, estimated)",
        );
        write(&repo, "loadline.toml", config(FILE).replace("60", "40"));
        assert_problem(&check(&sandbox, &repo), &["loadline-baseline.toml is "]);
    }
}

/// D-025, for files that load each other.
mod imports {
    use super::*;

    const BOTH: &str = "\"AGENTS.md\" = 5000\n\"CLAUDE.md\" = 5003\n";

    fn errors(sandbox: &Sandbox, repo: &Path) -> Vec<(String, Vec<String>)> {
        let value = json_of(sandbox, repo, &["check"]);
        let findings = value["findings"].as_array().unwrap().iter();
        let errors = findings.filter(|own| own["severity"] == "error");
        let errors = errors.map(|own| {
            let others = own["also_loaded_by"].as_array().into_iter().flatten();
            let others = others.map(|path| path.as_str().unwrap().to_owned());
            let name = format!(
                "{} {}",
                own["kind"].as_str().unwrap(),
                own["path"].as_str().unwrap()
            );
            (name, others.collect())
        });
        errors.collect()
    }

    #[track_caller]
    fn assert_errors(sandbox: &Sandbox, repo: &Path, expected: &[(&str, &[&str])]) {
        let expected = expected.iter().map(|&(name, others)| {
            let others = others.iter().map(|&path| path.to_owned());
            (name.to_owned(), others.collect::<Vec<_>>())
        });
        assert_eq!(errors(sandbox, repo), expected.collect::<Vec<_>>());
    }

    #[test]
    fn a_text_that_grows_gets_one_error() {
        let sandbox = Sandbox::new();
        let files = [("AGENTS.md", &*text(5_000)), ("CLAUDE.md", "@AGENTS.md\n")];
        let repo = repo(&sandbox, &files, BOTH);
        assert_ok(
            &check(&sandbox, &repo),
            "ok: no file within its limit (estimated, 2 files in the baseline)",
        );
        write(&repo, "AGENTS.md", text(5_100));
        assert_errors(
            &sandbox,
            &repo,
            &[("file-over-baseline AGENTS.md", &["CLAUDE.md"])],
        );
        let run = check(&sandbox, &repo);
        assert_problem(&run, &["(estimated). CLAUDE.md loads it too. Shorten it"]);

        // Its own text alone is over the limit, so this error would not cover it.
        write(&repo, "CLAUDE.md", format!("@AGENTS.md\n{}", text(4_100)));
        let expected: &[(&str, &[&str])] = &[
            ("file-over-baseline AGENTS.md", &[]),
            ("file-over-baseline CLAUDE.md", &[]),
        ];
        assert_errors(&sandbox, &repo, expected);
    }

    #[test]
    fn only_the_file_that_grew_gets_an_error() {
        let sandbox = Sandbox::new();
        let claude = format!("@AGENTS.md\n{}", text(10));
        let files = [("AGENTS.md", &*text(5_000)), ("CLAUDE.md", &claude)];
        let repo = repo(&sandbox, &files, BOTH);
        assert_errors(&sandbox, &repo, &[("file-over-baseline CLAUDE.md", &[])]);
        assert_problem(
            &check(&sandbox, &repo),
            &[
                "CLAUDE.md is 5,013 tokens with 1 import, more than the 5,003",
                "It loads AGENTS.md",
            ],
        );
    }

    /// Nothing else would report it.
    #[test]
    fn a_file_without_an_entry_gets_an_error_although_its_import_has_one() {
        let sandbox = Sandbox::new();
        let files = [("AGENTS.md", &*text(5_000)), ("CLAUDE.md", "@AGENTS.md\n")];
        let repo = repo(&sandbox, &files, "\"AGENTS.md\" = 5000\n");
        assert_errors(&sandbox, &repo, &[("file-over-limit CLAUDE.md", &[])]);
        // Shortening AGENTS.md to its entry would not be enough for CLAUDE.md.
        write(&repo, "AGENTS.md", text(5_100));
        let expected: &[(&str, &[&str])] = &[
            ("file-over-baseline AGENTS.md", &[]),
            ("file-over-limit CLAUDE.md", &[]),
        ];
        assert_errors(&sandbox, &repo, expected);
    }

    #[test]
    fn an_import_that_grows_is_an_error_of_the_file_that_loads_it() {
        let sandbox = Sandbox::new();
        let files = [
            ("AGENTS.md", "@docs/rules.md\n"),
            ("docs/rules.md", &text(5_000)),
        ];
        let repo = repo(&sandbox, &files, "\"AGENTS.md\" = 5004\n");
        assert_eq!(check(&sandbox, &repo).code, Some(0));
        write(&repo, "docs/rules.md", text(5_100));
        assert_problem(
            &check(&sandbox, &repo),
            &[
                "AGENTS.md is 5,104 tokens with 1 import, more than the 5,004",
                "It loads docs/rules.md 5,100 tokens, AGENTS.md 4 tokens. Shorten them, or put \
                 backticks around",
                "Do not raise the number instead.",
            ],
        );
    }
}

mod records {
    use super::*;

    const LONG: &str = "docs/decisions/D-001-long.md";

    /// A record whose whole file is exactly as large as its entry, with these fields
    /// added since then.
    fn grown_in_its_fields(sandbox: &Sandbox, fields: &str) -> PathBuf {
        let record = decision("D-001", 2_000).replace("---\n\n", &format!("{fields}---\n\n"));
        let files = [RECORDS, (LONG, &record), ("src/a.rs", "")];
        repo(sandbox, &files, &format!("\"{LONG}\" = 2000\n"))
    }

    /// The first thing that anyone does with a record from a log is to add `paths`.
    #[test]
    fn the_fields_of_a_record_do_not_count_as_growth() {
        let sandbox = Sandbox::new();
        let repo = grown_in_its_fields(&sandbox, "paths:\n  - src/a.rs # why\n");
        assert_ok(
            &check(&sandbox, &repo),
            "ok: no file within its limit (estimated, 1 file in the baseline)",
        );
        let value = json_of(&sandbox, &repo, &["check"]);
        assert_eq!(value["findings"], json!([]));
        let file = json!({"path": LONG, "tokens": 2_007, "limit": 1_500, "import_count": 0,
                          "baseline": 2_000, "body_tokens": 1_988});
        assert_eq!(value["files"], json!([file]));
        let run = run(&mut sandbox.loadline(&repo, &["status"]));
        assert_says(
            &run.stdout,
            &[
                "D-001-long.md 2,007 of 1,500 tokens, over, with 2,000 in the baseline (its \
               frontmatter does not count)\n",
            ],
        );
        let before = contents(&repo);
        let run = lower(&sandbox, &repo);
        assert_ok(
            &run,
            "Nothing to lower or remove in loadline-baseline.toml, which has 1 entry. Nothing was \
             changed.",
        );
        // The same without a table, although nothing has a limit then.
        fs::remove_file(repo.join("loadline.toml")).unwrap();
        assert_eq!(lower(&sandbox, &repo).stderr, "");
        assert_eq!(contents(&repo), before);
    }

    #[test]
    fn superseding_a_record_does_not_break_its_entry() {
        let sandbox = Sandbox::new();
        let repo = grown_in_its_fields(&sandbox, "");
        let args = ["new", "decision", "Another", "--supersedes=D-001"];
        assert_ok(
            &run(&mut sandbox.loadline(&repo, &args)),
            "docs/decisions/D-002-another.md",
        );
        let value = json_of(&sandbox, &repo, &["check"]);
        assert_eq!(value["files"][0]["tokens"], 2_001);
        assert_eq!(value["findings"], json!([]));
    }

    #[test]
    fn a_record_whose_text_outgrows_its_entry_is_an_error() {
        let sandbox = Sandbox::new();
        let repo = grown_in_its_fields(&sandbox, "");
        let start = "---\nid: D-001\ntitle: A title\nstatus: accepted\n---\n";
        write(&repo, LONG, format!("{start}{}", text(2_000)));
        assert_eq!(findings(&sandbox, &repo), []);
        write(&repo, LONG, format!("{start}{}x", text(2_000)));
        assert_eq!(
            findings(&sandbox, &repo),
            [found("file-over-baseline", LONG, None)]
        );
        let expected = "D-001-long.md is 2,013 tokens, 2,001 without its frontmatter, more than \
                        the 2,000 that it may have in loadline-baseline.toml, and over the limit";
        assert_problem(&check(&sandbox, &repo), &[expected]);
        let run = run(&mut sandbox.loadline(&repo, &["status"]));
        assert_says(&run.stdout, &["over its 2,000 in the baseline"]);
        assert_says(
            &lower(&sandbox, &repo).stderr,
            &["is larger than its entry"],
        );
    }

    /// Nobody can tell where its text starts.
    #[test]
    fn a_record_whose_frontmatter_never_ends_counts_whole() {
        let sandbox = Sandbox::new();
        let repo = grown_in_its_fields(&sandbox, "");
        write(&repo, LONG, format!("---\nid: D-001\n{}", text(2_000)));
        let found = findings(&sandbox, &repo);
        assert!(found.contains(&super::found("file-over-baseline", LONG, None)));
    }

    /// Agents load all of it, whatever it starts with, and even if it is a record too.
    #[test]
    fn the_first_lines_of_an_entry_file_count() {
        let sandbox = Sandbox::new();
        let long = decision("D-001", 5_001);
        let nested = "docs/decisions/AGENTS.md";
        let files = [("AGENTS.md", &*long), (nested, &long)];
        let entries = format!("\"AGENTS.md\" = 5000\n\"{nested}\" = 5000\n");
        let repo = repo(&sandbox, &files, &entries);
        let expected = ["AGENTS.md", nested].map(|path| found("file-over-baseline", path, None));
        assert_eq!(findings(&sandbox, &repo), expected);
        let value = json_of(&sandbox, &repo, &["check"]);
        assert!(!value.to_string().contains("body_tokens"));
    }

    #[test]
    fn a_renamed_record_with_new_fields_is_still_found() {
        let sandbox = Sandbox::new();
        let repo = grown_in_its_fields(&sandbox, "paths: [src/a.rs]\n");
        let new = "docs/decisions/D-001-new.md";
        fs::rename(repo.join(LONG), repo.join(new)).unwrap();
        for table in ["", "[records]\n"] {
            write(&repo, "loadline.toml", format!("version = 1\n{table}"));
            let run = check(&sandbox, &repo);
            assert_says(&run.stdout, &[&format!("If {new} is the same file")]);
        }
    }

    /// They have no limit yet, but `init` and `import` list them already.
    #[test]
    fn without_a_table_they_keep_the_entries_that_they_will_need() {
        let sandbox = Sandbox::new();
        let short = "docs/decisions/D-002-short.md";
        let files = [
            (LONG, &*decision("D-001", 2_000)),
            (short, &decision("D-002", 1_500)),
        ];
        let entries = format!("\"{LONG}\" = 2500\n\"{short}\" = 2000\n");
        let repo = repo(&sandbox, &files, &entries);
        assert_eq!(findings(&sandbox, &repo), []);
        assert!(!check(&sandbox, &repo).stdout.contains("baseline"));

        let run = lower(&sandbox, &repo);
        assert_says(
            &run.stdout,
            &[
                "- docs/decisions/D-001-long.md: 2,500 to 2,000 tokens\n",
                "- docs/decisions/D-002-short.md: 2,000 tokens removed, because it is within its \
                 limit, at 1,500 of 1,500 tokens",
            ],
        );
        let expected = baseline(&format!("\"{LONG}\" = 2000\n"));
        assert_eq!(contents(&repo), expected);
        write(&repo, RECORDS.0, RECORDS.1);
        assert_eq!(findings(&sandbox, &repo), []);
        assert_eq!(check(&sandbox, &repo).code, Some(0));
    }

    #[test]
    fn without_a_table_one_that_was_renamed_is_found_but_not_counted() {
        let sandbox = Sandbox::new();
        let fine = "docs/decisions/D-003-fine.md";
        let config = format!("version = 1\n[limits]\n\"{fine}\" = 9000\n");
        let files = [
            ("loadline.toml", &*config),
            ("AGENTS.md", &text(5_000)),
            (LONG, &decision("D-001", 2_000)),
            ("docs/decisions/D-002-new.md", &decision("D-002", 2_000)),
            (fine, &decision("D-003", 2_400)),
        ];
        let entries = format!(
            "\"AGENTS.md\" = 5000\n\"{LONG}\" = 2500\n\"docs/decisions/D-002-old.md\" = 2500\n"
        );
        let repo = repo(&sandbox, &files, &entries);
        let run = check(&sandbox, &repo);
        assert_says(
            &run.stdout,
            &[
                "D-002-old.md is gone, but still has an entry. If docs/decisions/D-002-new.md is",
                "(estimated, 1 file in the baseline)\n",
            ],
        );
    }

    /// The names of records in the baseline say nothing about what cites them.
    #[test]
    fn the_baseline_cites_no_record() {
        let sandbox = Sandbox::new();
        let files = [RECORDS, (LONG, &decision("D-001", 2_000))];
        let entries = format!("\"{LONG}\" = 2000\n\"docs/decisions/D-009-gone.md\" = 2000\n");
        let repo = repo(&sandbox, &files, &entries);
        let expected = [found("baseline-file-gone", FILE, Some(8))];
        assert_eq!(findings(&sandbox, &repo), expected);
        let value = json_of(&sandbox, &repo, &["context", "."]);
        assert_eq!(value["records"], json!([]));
        assert_eq!(value["missing_records"], json!([]));
        let value = json_of(&sandbox, &repo, &["status"]);
        assert_eq!(value["unlinked_records"][0]["id"], "D-001");
    }

    #[test]
    fn renumbering_one_says_what_to_do_with_its_entry() {
        let sandbox = Sandbox::new();
        let twin = "docs/decisions/D-001-twin.md";
        let files = [
            RECORDS,
            (LONG, &decision("D-001", 2_000)),
            (twin, &decision("D-001", 20)),
        ];
        let repo = repo(&sandbox, &files, &format!("\"{LONG}\" = 2000\n"));
        let run = run(&mut sandbox.loadline(&repo, &["renumber", LONG]));
        assert_eq!(run.code, Some(0), "{run:?}");
        assert_says(
            &run.stdout,
            &["Change them", "\n  loadline-baseline.toml:7\n"],
        );
        let new = "docs/decisions/D-002-long.md";
        let expected = format!(
            "{LONG} is gone, but still has an entry. If {new} is the same file with another name, \
             change the path in this line to that, and keep the number."
        );
        assert_says(&run.stderr, &[&expected]);
        write(&repo, FILE, contents(&repo).replace(LONG, new));
        assert_eq!(findings(&sandbox, &repo), []);
    }

    /// The conflict hides that it is a record, but only until somebody settles it.
    #[test]
    fn one_that_cannot_be_read_keeps_its_entry() {
        let sandbox = Sandbox::new();
        let conflict = format!("<<<<<<< HEAD\n{}", decision("D-001", 2_000));
        for config in [RECORDS.1, "version = 1\n"] {
            let files = [(RECORDS.0, config), (LONG, &conflict)];
            let entries = format!("\"{LONG}\" = 2000\n");
            let repo = repo(&sandbox, &files, &entries);
            let run = lower(&sandbox, &repo);
            let expected = "docs/decisions/D-001-long.md keeps its entry of 2,000 tokens, because \
                            its size is not known now: it cannot be read as a record.\n";
            assert_says(&run.stderr, &[expected]);
            assert_eq!(contents(&repo), baseline(&entries));
            assert!(!check(&sandbox, &repo).stdout.contains("needs no entry"));
            fs::remove_dir_all(&repo).unwrap();
        }
    }
}

mod lowering {
    use super::*;

    #[test]
    fn sizes_are_lowered_and_entries_removed_but_none_is_raised_or_added() {
        let sandbox = Sandbox::new();
        let files = [
            ("a/AGENTS.md", &*text(4_500)),
            ("b/AGENTS.md", &text(6_000)),
            ("c/AGENTS.md", &text(4_100)),
            ("d/AGENTS.md", &text(100)),
            ("e/AGENTS.md", &text(9_000)),
        ];
        let entries = "\"a/AGENTS.md\" = 5000\n\"b/AGENTS.md\" = 5000\n\"c/AGENTS.md\" = 4100\n\
                       \"d/AGENTS.md\" = 5000\n\"gone.md\" = 5000\n";
        let repo = repo(&sandbox, &files, entries);
        let run = lower(&sandbox, &repo);
        assert_eq!(
            run.stdout,
            "Lowered 1 entry of loadline-baseline.toml and removed 2. It has 3 entries now.\n\
             - a/AGENTS.md: 5,000 to 4,500 tokens\n\
             - d/AGENTS.md: 5,000 tokens removed, because it is within its limit, at 100 of 4,000 \
             tokens\n\
             - gone.md: 5,000 tokens removed, because it is gone\n"
        );
        let larger = "note: b/AGENTS.md is larger than its entry, which this command never \
                      raises. `loadline check` says what to do.\n";
        assert_eq!(run.stderr, larger);
        assert_eq!(run.code, Some(0));
        let expected =
            baseline("\"a/AGENTS.md\" = 4500\n\"b/AGENTS.md\" = 5000\n\"c/AGENTS.md\" = 4100\n");
        assert_eq!(contents(&repo), expected);

        let modified = |repo: &Path| fs::metadata(repo.join(FILE)).unwrap().modified().unwrap();
        let before = modified(&repo);
        let run = lower(&sandbox, &repo);
        assert_eq!(
            run.stdout,
            "Nothing to lower or remove in loadline-baseline.toml, which has 3 entries. Nothing \
             was changed.\n"
        );
        assert_eq!(run.stderr, larger);
        assert_eq!(run.code, Some(0));
        assert_eq!(modified(&repo), before);
    }

    #[test]
    fn it_works_from_a_subfolder() {
        let sandbox = Sandbox::new();
        let files = [("a/AGENTS.md", &*text(4_500))];
        let repo = repo(&sandbox, &files, "\"a/AGENTS.md\" = 5000\n");
        assert_eq!(lower(&sandbox, &repo.join("a")).code, Some(0));
        assert_eq!(contents(&repo), baseline("\"a/AGENTS.md\" = 4500\n"));
    }

    #[test]
    fn without_a_baseline_none_is_created() {
        let sandbox = Sandbox::new();
        let repo = sandbox.repo("repo");
        write(&repo, "AGENTS.md", text(5_000));
        assert_ok(
            &lower(&sandbox, &repo),
            "There is no loadline-baseline.toml at the top of this repository, so there is nothing \
             to lower. None was created.",
        );
        assert!(!repo.join(FILE).exists());
    }

    /// The file stays even with no entries, because its presence means something.
    #[test]
    fn what_a_person_wrote_stays_as_it_is() {
        let sandbox = Sandbox::new();
        let repo = repo(&sandbox, &[("a/AGENTS.md", &text(4_500))], "");
        // With CRLF, a byte order mark, no order, and nothing at the end.
        let before = "\u{feff}# About this file.\r\nversion = 1 # one\r\n\r\n[files] # these\r\n  \
                      'z.md' = 5_000   # agreed\twith Ann\r\n# About a.\r\n\"a/AGENTS.md\"=0x1388 \
                      # as agreed\r\n\r\n\"b.md\" = 5000";
        write(&repo, FILE, before);
        let run = lower(&sandbox, &repo);
        let after = "\u{feff}# About this file.\r\nversion = 1 # one\r\n\r\n[files] # these\r\n# \
                     About a.\r\n\"a/AGENTS.md\"=4500 # as agreed\r\n\r\n";
        assert_eq!(contents(&repo), after);
        assert_says(
            &run.stdout,
            &[
                "- z.md: 5,000 tokens removed, because it is gone. Its comment went too: # agreed\\twith Ann\n",
                "- b.md: 5,000 tokens removed, because it is gone\n",
            ],
        );
        fs::remove_file(repo.join("a/AGENTS.md")).unwrap();
        assert_eq!(lower(&sandbox, &repo).code, Some(0));
        let after = after.replace("\"a/AGENTS.md\"=4500 # as agreed\r\n", "");
        assert_eq!(contents(&repo), after);
        let nothing = "Nothing to lower or remove in loadline-baseline.toml, which has 0 entries.";
        assert_says(&lower(&sandbox, &repo).stdout, &[nothing]);
    }

    #[test]
    fn an_entry_that_shares_its_line_is_not_removed() {
        let sandbox = Sandbox::new();
        let repo = repo(&sandbox, &[("AGENTS.md", &text(4_500))], "");
        let start = "version = 1\nfiles = { \"AGENTS.md\" = 5000";
        write(&repo, FILE, format!("{start}, \"gone.md\" = 5000 }}\n"));
        let before = contents(&repo);
        let expected = [
            "loadline-baseline.toml:2: ",
            "cannot remove the entry of gone.md",
            "Nothing was changed. Write each entry on a line of its own below `[files]`",
        ];
        assert_failure(&lower(&sandbox, &repo), &expected);
        assert_eq!(contents(&repo), before);
        // Lowering one works all the same.
        write(&repo, FILE, format!("{start} }}\n"));
        assert_eq!(lower(&sandbox, &repo).code, Some(0));
        assert_eq!(
            contents(&repo),
            format!("{start} }}\n").replace("5000", "4500")
        );
    }

    #[test]
    fn a_long_list_is_cut_and_counted() {
        let sandbox = Sandbox::new();
        let entries: String = (0..45)
            .map(|number| format!("\"gone-{number}.md\" = 5000\n"))
            .collect();
        let repo = repo(&sandbox, &[], &entries);
        let run = lower(&sandbox, &repo);
        assert_eq!(run.stdout.lines().count(), 32, "{run:?}");
        assert_eq!(run.stdout.lines().last(), Some("- and 15 more"));
        assert_eq!(contents(&repo), baseline(""));
    }

    #[test]
    fn a_read_only_baseline_is_an_error() {
        let sandbox = Sandbox::new();
        let repo = repo(&sandbox, &[], "\"gone.md\" = 5000\n");
        let permissions = fs::metadata(repo.join(FILE)).unwrap().permissions();
        let mut read_only = permissions.clone();
        read_only.set_readonly(true);
        fs::set_permissions(repo.join(FILE), read_only).unwrap();
        let expected = [FILE, "is read-only", "Nothing was changed."];
        assert_failure(&lower(&sandbox, &repo), &expected);
        // Windows cannot remove the folder otherwise.
        fs::set_permissions(repo.join(FILE), permissions).unwrap();
        assert_eq!(contents(&repo), baseline("\"gone.md\" = 5000\n"));
    }

    /// Otherwise nobody would learn what was removed.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_result_that_cannot_be_printed_is_not_lost() {
        let sandbox = Sandbox::new();
        let repo = repo(&sandbox, &[], "\"gone.md\" = 5000\n");
        for expected in [
            &["the change was made", "gone.md: 5,000 tokens removed"][..],
            &["could not write the report"],
        ] {
            let full = fs::OpenOptions::new().write(true).open("/dev/full");
            let mut command = sandbox.loadline(&repo, &["baseline"]);
            let run = Run::from(command.stdout(full.unwrap()).output().unwrap());
            assert_failure(&run, expected);
        }
    }
}

/// A size that is not known now must not be taken for a small one.
mod unknown_sizes {
    use super::*;

    /// Checks that nothing is said about the entry of `CLAUDE.md`, and that it stays,
    /// for this reason.
    #[track_caller]
    fn assert_kept(sandbox: &Sandbox, repo: &Path, reason: &str) {
        let kinds = findings(sandbox, repo).into_iter().map(|(kind, ..)| kind);
        let mut kinds = kinds.filter(|kind| kind.starts_with("baseline"));
        assert_eq!(kinds.next(), None);
        assert!(!check(sandbox, repo).stdout.contains("can lower"));
        let before = contents(repo);
        let run = lower(sandbox, repo);
        let expected = format!(
            "note: CLAUDE.md keeps its entry of 9,000 tokens, because its size is not known now: \
             {reason}"
        );
        assert_says(&run.stderr, &[&expected]);
        assert_says(&run.stdout, &["Nothing to lower or remove"]);
        assert_eq!(run.code, Some(0));
        assert_eq!(contents(repo), before);
    }

    const ENTRY: &str = "\"CLAUDE.md\" = 9000\n";

    #[test]
    fn a_file_that_is_too_large_to_read() {
        let sandbox = Sandbox::new();
        let huge = "x".repeat((10 << 20) + 1);
        let repo = repo(&sandbox, &[("CLAUDE.md", &huge)], ENTRY);
        assert_kept(
            &sandbox,
            &repo,
            "it is 10.1 MiB, and Loadline reads no file",
        );
    }

    #[test]
    fn a_file_with_an_import_that_is_too_large_to_read() {
        let sandbox = Sandbox::new();
        let huge = "x".repeat((10 << 20) + 1);
        let files = [("CLAUDE.md", "@docs/huge.md"), ("docs/huge.md", &huge)];
        let repo = repo(&sandbox, &files, ENTRY);
        assert_kept(&sandbox, &repo, "it loads docs/huge.md, too large to read.");
        // What can be read is over the limit, but not over the entry, and the other
        // error fails the check anyway.
        write(
            &repo,
            "CLAUDE.md",
            format!("@docs/huge.md\n{}", text(5_000)),
        );
        assert_kept(&sandbox, &repo, "it loads docs/huge.md, too large to read.");
        let expected = [found("import-too-large-to-read", "CLAUDE.md", None)];
        assert_eq!(findings(&sandbox, &repo), expected);
        write(
            &repo,
            "CLAUDE.md",
            format!("@docs/huge.md\n{}", text(9_500)),
        );
        let run = check(&sandbox, &repo);
        let expected = "CLAUDE.md is at least 9,504 tokens, more than the 9,000 that it may have";
        assert_says(&run.stdout, &[expected]);
    }

    /// A binary file is never counted, so nothing is missing.
    #[test]
    fn but_not_one_with_a_large_binary_import() {
        let sandbox = Sandbox::new();
        let huge = "\0".repeat((10 << 20) + 1);
        let files = [("CLAUDE.md", "@docs/huge.md"), ("docs/huge.md", &huge)];
        let repo = repo(&sandbox, &files, ENTRY);
        assert_eq!(lower(&sandbox, &repo).code, Some(0));
        assert_eq!(contents(&repo), baseline(""));
    }

    /// Two files load it, and only one finding names it.
    #[test]
    fn a_file_with_an_import_that_git_ignores_and_that_is_not_here() {
        let sandbox = Sandbox::new();
        let files = [
            (".gitignore", "*.local.md\n"),
            ("AGENTS.md", "@CLAUDE.local.md"),
            ("CLAUDE.md", "@AGENTS.md"),
        ];
        let repo = repo(&sandbox, &files, ENTRY);
        let reason = "it imports a file that Git ignores and that is not here, but may be";
        assert_kept(&sandbox, &repo, reason);
        // Nobody has it if Git does not ignore it.
        fs::remove_file(repo.join(".gitignore")).unwrap();
        assert_eq!(lower(&sandbox, &repo).code, Some(0));
        assert_eq!(contents(&repo), baseline(""));
    }

    #[test]
    fn what_a_sparse_checkout_left_out() {
        let sandbox = Sandbox::new();
        let files = [
            ("CLAUDE.md", "@docs/rules.md"),
            ("docs/rules.md", &*text(9_000)),
            ("web/AGENTS.md", &text(5_000)),
        ];
        let entries = "\"CLAUDE.md\" = 9000\n\"web/AGENTS.md\" = 5000\n";
        let repo = repo(&sandbox, &files, entries);
        sandbox.commit(&repo);
        sandbox.git(&repo, &["sparse-checkout", "set", "--cone", "src"]);
        assert!(!repo.join("web").exists());
        let reason = "it imports a file that a sparse checkout left out.";
        assert_kept(&sandbox, &repo, reason);
        let run = lower(&sandbox, &repo);
        assert_says(
            &run.stderr,
            &[
                "web/AGENTS.md keeps its entry of 5,000 tokens, because its size is not known now: \
               it was left out by a sparse checkout.",
            ],
        );
    }

    /// Creating symlinks on Windows needs a privilege that a user may not have.
    #[cfg(unix)]
    #[test]
    fn a_link_that_leads_nowhere_now() {
        use std::os::unix::fs::symlink;

        let sandbox = Sandbox::new();
        let repo = repo(&sandbox, &[], ENTRY);
        symlink("gone.md", repo.join("CLAUDE.md")).unwrap();
        let reason = "it is a symlink to something that does not exist.";
        assert_kept(&sandbox, &repo, reason);

        fs::remove_file(repo.join("CLAUDE.md")).unwrap();
        write(&repo, "CLAUDE.md", "@rules.md");
        symlink("gone.md", repo.join("rules.md")).unwrap();
        let reason = "it imports a file that cannot be read.";
        assert_kept(&sandbox, &repo, reason);
        // This one leads to itself.
        fs::remove_file(repo.join("rules.md")).unwrap();
        symlink("rules.md", repo.join("rules.md")).unwrap();
        assert_kept(&sandbox, &repo, reason);
    }

    #[cfg(unix)]
    #[test]
    fn a_file_without_permission_to_read_it() {
        use std::os::unix::fs::PermissionsExt;

        let sandbox = Sandbox::new();
        let files = [("CLAUDE.md", "@rules.md"), ("rules.md", &*text(5_000))];
        let repo = repo(&sandbox, &files, ENTRY);
        let set_mode = |path: &str, mode| {
            fs::set_permissions(repo.join(path), fs::Permissions::from_mode(mode)).unwrap();
        };
        set_mode("rules.md", 0);
        if fs::read(repo.join("rules.md")).is_ok() {
            eprintln!("skipped, because permissions do not stop root from reading");
            return;
        }
        assert_kept(&sandbox, &repo, "it imports a file that cannot be read.");
        set_mode("rules.md", 0o644);
        set_mode("CLAUDE.md", 0);
        assert_kept(&sandbox, &repo, "");
    }
}

/// A mistake stops every command, as one in `loadline.toml` does.
mod mistakes {
    use super::*;

    #[test]
    fn a_mistake_is_named_with_its_line() {
        let sandbox = Sandbox::new();
        let repo = sandbox.repo("repo");
        write(&repo, "AGENTS.md", "x");
        let file = |entry: &str| format!("version = 1\n[files]\n{entry}\n");
        for (contents, expected) in [
            (
                file("\"a.md\" = 5,000"),
                &[":3: this is not valid TOML", "not `5,000`"][..],
            ),
            (
                file("\"a.md\" = "),
                &[
                    ":3: ",
                    "An entry is a line such as `\"docs/plan.md\" = 5000`",
                ],
            ),
            (
                file("\"a.md\" = 5000\n'a.md' = 6000"),
                &[":4: this is not valid TOML: duplicate key"],
            ),
            (
                file("\"a.md\" = 0"),
                &[":3: the size of \"a.md\" is 0. It must be a whole number"],
            ),
            (file("\"a.md\" = -5"), &[":3: ", "is -5."]),
            (
                file("\"a.md\" = 99999999999999999999999"),
                &[":3: ", "is too large."],
            ),
            (file("\"a.md\" = \"5000\""), &[":3: ", "is text in quotes."]),
            (
                file("a.md = 5000"),
                &[":3: a.md is not in quotes", "directly under `[files]`"],
            ),
            (file("\"\" = 5000"), &[":3: ", "is an empty path."]),
            (
                file("\"docs/**\" = 5000"),
                &[":3: \"docs/**\" has a wildcard, but each entry is for one file."],
            ),
            (file("'docs\\a.md' = 5000"), &[":3: ", "has a backslash"]),
            (file("\"/a.md\" = 5000"), &[":3: ", "starts with a slash"]),
            (
                file("\"./a.md\" = 5000"),
                &[":3: ", "is not the plain path"],
            ),
            (
                file("\"../a.md\" = 5000"),
                &[":3: ", "is not the plain path"],
            ),
            (file("\"docs/\" = 5000"), &[":3: ", "is not the plain path"]),
            (
                file("\"a//b.md\" = 5000"),
                &[":3: ", "is not the plain path"],
            ),
            (
                "version = 2\n[files]\n".to_owned(),
                &[":1: version 2 needs a newer Loadline"],
            ),
            (
                "[files]\n".to_owned(),
                &[" has no version. Add `version = 1` as its first line, above `[files]`."],
            ),
            (
                "version = 1\n[file]\n".to_owned(),
                &[":2: unknown key `file`. Did you mean `files`?"],
            ),
            (
                "version = 1\n[limits]\n".to_owned(),
                &[":2: unknown key `limits`. The only keys are `version` and `files`, and"],
            ),
            (
                "version = 1\nfiles = 3\n".to_owned(),
                &[":2: `files` must be a table."],
            ),
            (
                file("<<<<<<< HEAD\n\"a.md\" = 1\n=======\n\"a.md\" = 2\n>>>>>>> x"),
                &[":3: this is a merge conflict. Keep one line for each file, with the lower"],
            ),
        ] {
            write(&repo, FILE, &contents);
            let place = format!("error: {FILE}{}", expected[0]);
            for command in ["check", "status", "baseline"] {
                let run = run(&mut sandbox.loadline(&repo, &[command]));
                assert_failure(&run, &[&[&*place], &expected[1..]].concat());
            }
            assert_eq!(fs::read_to_string(repo.join(FILE)).unwrap(), contents);
        }
        write(&repo, FILE, b"version = 1\n[files]\n# \xff\n");
        let expected = "loadline-baseline.toml:3: this line is not valid UTF-8.";
        assert_failure(&check(&sandbox, &repo), &[expected]);
    }

    #[test]
    fn json_names_the_file() {
        let sandbox = Sandbox::new();
        let repo = repo(&sandbox, &[("AGENTS.md", "x")], "\"a.md\" = 0\n");
        for args in [
            &["check"][..],
            &["status"],
            &["context", "."],
            &["show", "D-001"],
        ] {
            let value = json_of(&sandbox, &repo, args);
            assert_eq!(value["status"], "error");
            assert_eq!(value["error"]["path"], FILE);
            assert_eq!(value["error"]["line"], 7);
        }
    }

    #[test]
    fn a_baseline_that_cannot_be_read_is_an_error() {
        let sandbox = Sandbox::new();
        let repo = sandbox.repo("repo");
        fs::create_dir(repo.join(FILE)).unwrap();
        let expected = "loadline-baseline.toml cannot be read: it is a folder.";
        assert_failure(&check(&sandbox, &repo), &[expected]);
    }

    #[test]
    fn a_baseline_that_git_ignores_applies_with_a_warning() {
        let sandbox = Sandbox::new();
        let files = [("AGENTS.md", &*text(5_000)), (".gitignore", FILE)];
        let repo = repo(&sandbox, &files, "\"AGENTS.md\" = 5000\n");
        let run = check(&sandbox, &repo);
        assert_says(
            &run.stdout,
            &[
                "warning: Git ignores loadline-baseline.toml, or has it with other upper and lower \
               case letters, so on other machines the check may fail for the files in it. Commit \
               it with exactly this name.\n",
            ],
        );
        assert_eq!(run.code, Some(0));
        let expected = [found("baseline-ignored", FILE, None)];
        assert_eq!(findings(&sandbox, &repo), expected);
    }

    #[test]
    fn strange_names_are_safe_to_print() {
        let sandbox = Sandbox::new();
        let entry = "\"\u{202e}gone.md\" = 5000 # \u{202e}x\n";
        let repo = repo(&sandbox, &[], entry);
        for run in [check(&sandbox, &repo), lower(&sandbox, &repo)] {
            assert_says(&run.stdout, &[r"\u{202e}gone.md"]);
            assert!(!run.stdout.contains('\u{202e}'), "{run:?}");
        }
    }
}

#[test]
fn the_help_says_that_it_never_raises_a_number() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    let run = run(&mut sandbox.loadline(&repo, &["baseline", "--help"]));
    let help = run.stdout.split_whitespace().collect::<Vec<_>>().join(" ");
    assert_says(
        &help,
        &[
            "It never raises or adds one",
            "is for a person to agree to",
            "Exit codes: 0",
        ],
    );
}

/// Every entry is looked up on its own, so this must not grow faster than they do.
#[test]
fn tens_of_thousands_of_entries_are_reported_quickly() {
    let sandbox = Sandbox::new();
    let entries: String = (0..50_000)
        .map(|number| format!("\"gone/{number}.md\" = 5000\n"))
        .collect();
    let repo = repo(&sandbox, &[("AGENTS.md", &text(4_500))], &entries);
    let started = std::time::Instant::now();
    let run = check(&sandbox, &repo);
    assert_says(
        &run.stdout,
        &["warning: 49,990 more of the kind baseline-file-gone"],
    );
    assert_eq!(lower(&sandbox, &repo).code, Some(0));
    assert_eq!(contents(&repo), baseline(""));
    let took = started.elapsed();
    assert!(took.as_secs() < 60, "{took:?}");
}
