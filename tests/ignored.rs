//! What every command does with files whose IDs are only examples, because
//! `ignore_ids_in` in `loadline.toml` names them (D-048).

mod common;

#[cfg(unix)]
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};

use common::{Run, Sandbox, assert_failure, check, run, write};

const TABLE: &str = "version = 1\n[records]\nignore_ids_in = [\"tests/**\"]\n";

/// A record with these last fields, each on a line that ends with a new line.
fn record(id: &str, status: &str, more: &str) -> String {
    format!("---\nid: {id}\ntitle: x\nstatus: {status}\n{more}---\n\nWhy.\n")
}

/// A repository with `TABLE`, an accepted D-012 about `src/**`, D-011 that it replaced, and
/// these files.
fn repo_with(sandbox: &Sandbox, files: &[(&str, &str)]) -> PathBuf {
    let repo = sandbox.repo("repo");
    write(&repo, "loadline.toml", TABLE);
    let more = "supersedes:\n  - D-011\n";
    write(
        &repo,
        "docs/decisions/D-012-x.md",
        record("D-012", "accepted", more),
    );
    write(
        &repo,
        "docs/decisions/D-011-x.md",
        record("D-011", "superseded", ""),
    );
    for (path, text) in files {
        write(&repo, path, text);
    }
    repo
}

fn loadline(sandbox: &Sandbox, repo: &Path, args: &[&str]) -> Run {
    run(&mut sandbox.loadline(repo, args))
}

/// Everything that a check found, without its last line.
fn findings(run: &Run) -> Vec<&str> {
    assert_eq!(run.stderr, "");
    let lines = run.stdout.lines();
    lines
        .filter(|line| !line.starts_with("ok: ") && !line.starts_with("failed: "))
        .collect()
}

/// Puts another list in place of the one in `TABLE`.
fn set_list(repo: &Path, list: &str) {
    let text = TABLE.replace("[\"tests/**\"]", list);
    write(repo, "loadline.toml", text);
}

/// E-079 and E-124.
#[test]
fn check_finds_nothing_about_an_id_there() {
    let sandbox = Sandbox::new();
    let examples = "// D-099\n// D-011\n";
    let repo = repo_with(
        &sandbox,
        &[
            ("tests/a.rs", examples),
            ("tests/deep/a.rs", examples),
            // Neither a document nor an entry file is an exception.
            ("tests/a.md", "D-099"),
            ("tests/AGENTS.md", "D-099 D-011"),
        ],
    );
    let strict = loadline(&sandbox, &repo, &["check", "--strict"]);
    assert_eq!(findings(&strict), [""; 0]);
    assert_eq!(strict.code, Some(0), "{strict:?}");

    // They count anywhere else.
    write(&repo, "src/a.rs", examples);
    let found = check(&sandbox, &repo);
    let found = findings(&found);
    assert_eq!(found.len(), 2, "{found:?}");
    assert!(
        found
            .iter()
            .all(|line| line.starts_with("warning: src/a.rs:"))
    );

    // Doing what both say, with the path as they name it, settles them.
    let advice = "add its path to `ignore_ids_in`, a list under `[records]` in loadline.toml.";
    assert!(found.iter().all(|line| line.contains(advice)), "{found:?}");
    set_list(&repo, "[\"tests/**\", \"src/a.rs\"]");
    let strict = loadline(&sandbox, &repo, &["check", "--strict"]);
    assert_eq!(strict.code, Some(0), "{strict:?}");
}

#[test]
fn links_and_sizes_there_are_checked_as_before() {
    let sandbox = Sandbox::new();
    let text = format!("D-099 [x](gone.md)\n{}", "x".repeat(20_000));
    let repo = repo_with(&sandbox, &[("tests/AGENTS.md", &text)]);
    let run = check(&sandbox, &repo);
    let found = findings(&run);
    assert_eq!(found.len(), 2, "{found:?}");
    assert!(
        found[0].contains("tests/AGENTS.md is 5,005 tokens, over the limit"),
        "{found:?}"
    );
    assert!(found[1].contains("the link to gone.md is broken"));
}

#[test]
fn context_says_so_for_a_file_that_was_named() {
    let sandbox = Sandbox::new();
    let by_path = record("D-013", "accepted", "paths:\n  - tests/b.rs\n");
    let repo = repo_with(
        &sandbox,
        &[
            ("docs/decisions/D-013-x.md", &by_path),
            ("tests/a.rs", "// D-012 D-011 D-099"),
            ("tests/b.rs", "// D-012 D-011 D-099"),
            ("src/a.rs", "// D-012"),
        ],
    );
    let context = |args: &[&str]| loadline(&sandbox, &repo, &[&["context"], args].concat());
    let one = context(&["tests/a.rs"]);
    assert_eq!(
        one.stdout,
        "No record applies to tests/a.rs.\n\nnote: The IDs in tests/a.rs were ignored, because \
         `ignore_ids_in` in loadline.toml matches it, so only the `paths` of records could \
         match.\n"
    );
    // Those still do. Several files get one line.
    let two = context(&["tests/a.rs", "tests/b.rs", "src/a.rs"]);
    let note = "note: The IDs in tests/a.rs and tests/b.rs were ignored, because `ignore_ids_in` \
                in loadline.toml matches them, so";
    assert!(two.stdout.contains(note), "{two:?}");
    assert!(two.stdout.contains("\nWhy: matches tests/b.rs\n"));
    assert!(two.stdout.contains("\nWhy: cited at src/a.rs:1\n"));
    assert!(!two.stdout.contains("D-099"), "{two:?}");

    let json = context(&["--json", "tests/a.rs"]);
    let json: serde_json::Value = serde_json::from_str(&json.stdout).unwrap();
    assert_eq!(json["records"], serde_json::json!([]));
    assert_eq!(json["missing_records"], serde_json::json!([]));
    let gap = json["gaps"][0].as_str().unwrap();
    assert!(gap.starts_with("The IDs in tests/a.rs were ignored,"));

    // Nobody asked about these by name.
    for args in [&["tests"][..], &["--changed"], &["src/a.rs"]] {
        let run = context(args);
        assert!(!run.stdout.contains("ignore"), "{run:?}");
        assert!(!run.stdout.contains("cited at tests/"), "{run:?}");
        assert!(!run.stdout.contains("D-099"), "{run:?}");
    }
}

/// There is nothing in it to search for, so nobody has to do anything about it.
#[test]
fn a_file_there_that_cannot_be_searched_is_no_gap() {
    let sandbox = Sandbox::new();
    let long = "x".repeat(11 * 1024 * 1024);
    let repo = repo_with(
        &sandbox,
        &[("tests/long.txt", &long), ("tests/long.md", &long)],
    );
    let gap = "long.txt";
    for args in [
        &["check"][..],
        &["context", "tests"],
        &["status"],
        &["new", "decision", "x"],
    ] {
        let run = loadline(&sandbox, &repo, args);
        assert_eq!(run.code, Some(0), "{run:?}");
        assert!(!run.stdout.contains(gap), "{run:?}");
        assert_eq!(run.stderr, "");
    }
    set_list(&repo, "[]");
    for args in [&["check"][..], &["context", "tests"]] {
        let run = loadline(&sandbox, &repo, args);
        assert!(run.stdout.contains(gap), "{run:?}");
    }
    let run = loadline(&sandbox, &repo, &["new", "decision", "x"]);
    assert!(run.stderr.contains("tests/long.md"), "{run:?}");
}

#[test]
fn status_does_not_take_an_example_for_a_citation() {
    let sandbox = Sandbox::new();
    let repo = repo_with(&sandbox, &[("tests/a.rs", "// D-012")]);
    let alone = loadline(&sandbox, &repo, &["status", "--json"]);
    let ids = |run: &Run| -> Vec<String> {
        let json: serde_json::Value = serde_json::from_str(&run.stdout).unwrap();
        let own = json["unlinked_records"].as_array().unwrap().iter();
        own.map(|own| own["id"].as_str().unwrap().to_owned())
            .collect()
    };
    assert_eq!(ids(&alone), ["D-012"]);
    write(&repo, "src/a.rs", "// D-012");
    let cited = loadline(&sandbox, &repo, &["status", "--json"]);
    assert_eq!(ids(&cited), [""; 0]);
}

#[test]
fn new_gives_an_id_that_only_examples_have() {
    let sandbox = Sandbox::new();
    let files = [("tests/a.rs", "// D-013 D-014"), ("tests/a.md", "D-050")];
    let repo = repo_with(&sandbox, &files);
    let run = loadline(&sandbox, &repo, &["new", "decision", "x"]);
    assert_eq!(run.stdout, "docs/decisions/D-013-x.md\n");
    assert_eq!(run.stderr, "");

    // A mention that counts still does.
    write(&repo, "src/a.rs", "// D-014");
    let run = loadline(&sandbox, &repo, &["new", "decision", "x"]);
    assert_eq!(run.stdout, "docs/decisions/D-015-x.md\n");
    assert!(run.stderr.contains("passed over D-014 (src/a.rs:1)"));
}

/// The fields of a record are never examples, and neither is its own ID.
#[test]
fn a_record_that_is_named_stays_a_record() {
    let sandbox = Sandbox::new();
    let gone = record("D-020", "accepted", "supersedes:\n  - D-030\n") + "D-040 D-011\n";
    let repo = repo_with(&sandbox, &[("docs/decisions/D-020-x.md", &gone)]);
    set_list(&repo, "[\"docs/decisions/**\"]");
    let run = check(&sandbox, &repo);
    let found = findings(&run);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].contains("D-030"), "{found:?}");

    let shown = loadline(&sandbox, &repo, &["show", "D-011"]);
    assert!(shown.stdout.contains("D-012"), "{shown:?}");
    let run = loadline(&sandbox, &repo, &["new", "decision", "x"]);
    assert_eq!(run.stdout, "docs/decisions/D-031-x.md\n");
    assert!(run.stderr.contains("the ID follows D-030"), "{run:?}");
}

#[test]
fn renumber_lists_what_leads_to_the_file_but_no_example() {
    let sandbox = Sandbox::new();
    let repo = repo_with(
        &sandbox,
        &[
            ("docs/decisions/D-012-y.md", &record("D-012", "open", "")),
            (
                "docs/decisions/D-020-x.md",
                &record("D-020", "accepted", "supersedes:\n  - D-012\n"),
            ),
            ("tests/a.rs", "// D-012"),
            ("tests/b.rs", "// docs/decisions/D-012-y.md"),
            ("src/a.rs", "// D-012"),
        ],
    );
    set_list(&repo, "[\"tests/**\", \"docs/decisions/**\"]");
    let run = loadline(&sandbox, &repo, &["renumber", "docs/decisions/D-012-y.md"]);
    let (dead, unclear) = run.stdout.split_once("These cite D-012,").unwrap();
    assert!(dead.contains("\n  tests/b.rs:1\n"), "{run:?}");
    assert!(unclear.contains("\n  docs/decisions/D-020-x.md:6"));
    assert!(unclear.contains("\n  src/a.rs:1"), "{run:?}");
    assert!(!run.stdout.contains("tests/a.rs"), "{run:?}");
}

/// Neither `init` nor the steps after an import take a file with examples for a log.
#[test]
fn a_log_there_is_not_offered() {
    let log = |prefix: &str| -> String {
        let entries = (1..6).map(|own| format!("## {prefix}-10{own}. Title {own}\n\nText.\n\n"));
        entries.collect()
    };
    let sandbox = Sandbox::new();
    let repo = repo_with(
        &sandbox,
        &[
            ("notes/bugs.md", &log("BUG").replace("-10", "-00")),
            ("notes/decisions.md", &log("D")),
            (
                "docs/log.md",
                "## D-013. Own\n\nStatus: accepted\n\nText.\n",
            ),
        ],
    );
    let said = |list: &str, args: &[&str]| {
        set_list(&repo, list);
        let run = loadline(&sandbox, &repo, args);
        assert_eq!(run.code, Some(0), "{run:?}");
        run.stdout
    };
    let init = ["init", "--dry-run"];
    assert!(!said("[\"notes/**\"]", &init).contains("notes/bugs.md"));
    assert!(said("[]", &init).contains("notes/bugs.md"));
    let import = ["import", "--write", "docs/log.md"];
    assert!(!said("[\"notes/**\"]", &import).contains("notes/decisions.md"));
    // Nobody is kept from importing one all the same.
    let own = ["import", "notes/decisions.md", "--status", "accepted"];
    assert!(said("[\"notes/**\"]", &own).contains("D-101"));
}

/// What counts is the file itself, whatever its symlinks are called.
#[cfg(unix)]
#[test]
fn a_symlink_changes_nothing_about_the_file_that_it_leads_to() {
    let sandbox = Sandbox::new();
    let repo = repo_with(
        &sandbox,
        &[
            ("tests/a.rs", "// D-099"),
            ("tests/a.md", "D-050"),
            ("src/b.rs", "// D-098"),
        ],
    );
    // These come before the files, and the last one after its own.
    symlink("../tests/a.rs", repo.join("src/a.rs")).unwrap();
    symlink("tests/a.md", repo.join("a.md")).unwrap();
    symlink("../src/b.rs", repo.join("tests/b.rs")).unwrap();
    let run = check(&sandbox, &repo);
    let found = findings(&run);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].starts_with("warning: src/b.rs:1: this cites D-098,"));

    for path in ["src", "src/a.rs", "a.md"] {
        let run = loadline(&sandbox, &repo, &["context", path]);
        assert!(!run.stdout.contains("D-099"), "{run:?}");
        assert!(!run.stdout.contains("D-050"), "{run:?}");
    }
    let named = loadline(&sandbox, &repo, &["context", "src/a.rs"]);
    let note = "note: The IDs in tests/a.rs were ignored,";
    assert!(named.stdout.contains(note), "{named:?}");
    for path in ["tests", "tests/b.rs"] {
        let run = loadline(&sandbox, &repo, &["context", path]);
        assert!(run.stdout.contains("D-098"), "{run:?}");
        assert!(!run.stdout.contains("ignored"), "{run:?}");
    }
    let run = loadline(&sandbox, &repo, &["new", "decision", "x"]);
    assert_eq!(run.stdout, "docs/decisions/D-013-x.md\n");

    // Naming only the symlink would do nothing, so somebody is told.
    set_list(&repo, "[\"tests/a.*\", \"tests/b.rs\"]");
    let run = check(&sandbox, &repo);
    let expected = "warning: loadline.toml:3: \"tests/b.rs\" in `ignore_ids_in` is a symlink, and \
                    the IDs in the file that it leads to still count. Write \"src/b.rs\" instead.";
    assert_eq!(findings(&run)[0], expected);
    set_list(&repo, "[\"tests/a.*\", \"src/b.rs\"]");
    assert_eq!(findings(&check(&sandbox, &repo)), [""; 0]);
}

/// Git lists only the symlink, so there is no other path to go by.
#[cfg(unix)]
#[test]
fn a_symlink_to_a_file_that_git_ignores_stands_for_it() {
    let sandbox = Sandbox::new();
    let files = [(".gitignore", "made"), ("made/a.rs", "// D-099 D-012")];
    let repo = repo_with(&sandbox, &files);
    std::fs::create_dir(repo.join("tests")).unwrap();
    symlink("../made/a.rs", repo.join("tests/a.rs")).unwrap();
    // Git lists none of the files under this path.
    symlink("tests", repo.join("link")).unwrap();
    assert_eq!(findings(&check(&sandbox, &repo)), [""; 0]);
    let run = loadline(&sandbox, &repo, &["context", "tests"]);
    assert!(!run.stdout.contains("D-099"), "{run:?}");
    for path in ["tests/a.rs", "link/a.rs"] {
        let run = loadline(&sandbox, &repo, &["context", path]);
        let nothing = format!("No record applies to {path}.\n\nnote: The IDs in tests/a.rs were");
        assert!(run.stdout.starts_with(&nothing), "{run:?}");
        assert!(!run.stdout.contains("D-099"), "{run:?}");
    }

    // The setting does not name the file itself, which Git does not list at all.
    let run = loadline(&sandbox, &repo, &["context", "made/a.rs"]);
    assert!(run.stdout.contains("\nWhy: cited at made/a.rs:1\n"));
    assert!(run.stdout.contains("D-099"), "{run:?}");

    // The path of the symlink is the right one to write.
    set_list(&repo, "[\"tests/a.rs\"]");
    let strict = loadline(&sandbox, &repo, &["check", "--strict"]);
    assert_eq!(findings(&strict), [""; 0]);
    assert_eq!(strict.code, Some(0), "{strict:?}");
}

/// `/**` would not help for these, unlike for a folder with files that Git lists.
#[test]
fn a_folder_without_files_to_check_is_not_given_a_glob() {
    let sandbox = Sandbox::new();
    let library = sandbox.repo("library");
    write(&library, "a.rs", "// D-099");
    sandbox.commit(&library);
    let repo = repo_with(&sandbox, &[("src/a.rs", "x")]);
    // By default, Git does not clone submodules from a local path.
    let allow = ["-c", "protocol.file.allow=always"];
    let add = ["submodule", "--quiet", "add", "../library", "module"];
    sandbox.git(&repo, &[&allow[..], &add[..]].concat());
    #[cfg(unix)]
    symlink("src", repo.join("link")).unwrap();
    // Creating symlinks on Windows needs a privilege that a user may not have.
    let folders = if cfg!(unix) {
        &["module", "link"][..]
    } else {
        &["module"]
    };
    for folder in folders {
        set_list(&repo, &format!("[\"{folder}\"]"));
        let expected = format!(
            "warning: loadline.toml:3: \"{folder}\" in `ignore_ids_in` is a folder, and Loadline \
             checks no file under that path. Correct any upper and lower case. If it is a symlink, \
             write the path of the folder that it leads to, with `/**` at the end. Otherwise, \
             remove it from the list."
        );
        assert_eq!(findings(&check(&sandbox, &repo)), [expected]);
    }
}

#[test]
fn an_entry_that_matches_nothing_is_a_warning() {
    let sandbox = Sandbox::new();
    let repo = repo_with(&sandbox, &[("tests/a.rs", "x"), ("a.rs", "x")]);
    write(
        &repo,
        "loadline.toml",
        "version = 1\n[records]\nignore_ids_in = [\n  \"tests/**\",\n  \"tests\",\n  \
         \"test/**\",\n  \"A.rs2\",\n]\n",
    );
    let run = check(&sandbox, &repo);
    let nothing = "matches no file. Correct it, including upper and lower case, or remove it from \
                   the list.";
    let unseen = "Files that Git ignores, and those in submodules or symlinked folders, are not \
                  checked.";
    assert_eq!(
        findings(&run),
        [
            "warning: loadline.toml:5: \"tests\" in `ignore_ids_in` is a folder, and matches none \
             of the files in it. Write \"tests/**\" for every file in it."
                .to_owned(),
            format!(
                "warning: loadline.toml:6: \"test/**\" in `ignore_ids_in` {nothing} `*` stays \
                 within one file or folder name, and `**` is any number of folders. {unseen}"
            ),
            format!("warning: loadline.toml:7: \"A.rs2\" in `ignore_ids_in` {nothing} {unseen}"),
        ]
    );
    let json = loadline(&sandbox, &repo, &["check", "--json"]);
    let json: serde_json::Value = serde_json::from_str(&json.stdout).unwrap();
    for (own, line) in json["findings"].as_array().unwrap().iter().zip(5..) {
        assert_eq!(own["kind"], "ignore-matches-nothing");
        assert_eq!(own["path"], "loadline.toml");
        assert_eq!(own["line"], line);
    }
    let strict = loadline(&sandbox, &repo, &["check", "--strict"]);
    assert_eq!(strict.code, Some(1));
}

/// Other machines have these files, so following the warning would harm them.
#[test]
fn a_file_that_a_sparse_checkout_left_out_is_matched() {
    let sandbox = Sandbox::new();
    let repo = repo_with(&sandbox, &[("tests/a.rs", "// D-099")]);
    sandbox.commit(&repo);
    sandbox.git(&repo, &["sparse-checkout", "set", "--cone", "docs"]);
    assert!(!repo.join("tests").exists());
    assert_eq!(findings(&check(&sandbox, &repo)), [""; 0]);
}

#[test]
fn mistakes_in_the_setting_name_the_line_and_the_next_step() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    let list = "`ignore_ids_in` must be a list of paths, each in quotes, such as `ignore_ids_in = \
                [\"tests/**\"]`.";
    for (text, line, expected) in [
        ("[records]\nignore_ids_in = \"tests/**\"", 3, list),
        ("[records]\nignore_ids_in = 5", 3, list),
        ("[records]\nignore_ids_in = [\n  5]", 4, list),
        ("[records]\nignore_ids_in = [[\"a\"]]", 3, list),
        ("[records.ignore_ids_in]\nx = 1", 2, list),
        (
            "[records]\nignore_ids_in = [\n  \"a\",\n  \"\"]",
            5,
            "\"\" is an empty path.",
        ),
        (
            "[records]\nignore_ids_in = [\"tests/\"]",
            3,
            "\"tests/\" ends with a slash. Write \"tests/**\"",
        ),
        (
            "[records]\nignore_ids_in = [\"a\\\\b\"]",
            3,
            "has a backslash",
        ),
        ("[records]\nignore_ids_in = [\"{a,b}\"]", 3, "has a brace"),
        (
            "[records]\nignore_id_in = [\"a\"]",
            3,
            "Did you mean `ignore_ids_in`?",
        ),
        (
            "[records]\nexamples = [\"a\"]",
            3,
            "The only keys are `limit` and `ignore_ids_in`, and",
        ),
        // Where somebody may put it, who adds it at the start or the end of the file.
        (
            "ignore_ids_in = [\"a\"]",
            2,
            "and `ignore_ids_in` under `[records]`.",
        ),
        (
            "[limits]\nignore_ids_in = [\"a\"]",
            3,
            "This key belongs under `[records]`.",
        ),
        (
            "[records.bug]\nignore_ids_in = [\"a\"]",
            3,
            "It is for all types, so write it directly under `[records]`, above `[records.bug]`.",
        ),
    ] {
        write(&repo, "loadline.toml", format!("version = 1\n{text}\n"));
        let place = format!("loadline.toml:{line}: ");
        assert_failure(&check(&sandbox, &repo), &[&place, expected]);
    }
    // An empty list is fine, and is what is left after its only entry was removed.
    write(
        &repo,
        "loadline.toml",
        "version = 1\n[records]\nignore_ids_in = []\n",
    );
    assert_eq!(check(&sandbox, &repo).code, Some(0));
}
