//! What `loadline check` says about citations of records, and about the patterns in
//! their `paths`, in temporary repositories.

mod common;

use std::time::{Duration, Instant};

use common::{Run, Sandbox, check, run, write};

/// A config that asks for records to be checked.
const TABLE: &str = "version = 1\n[records]\n";
const RECORD: &str = "docs/decisions/D-012-x.md";
/// The end of an error about a pattern that says nothing more.
const NO_MATCH: &str = "matches no file. Correct it, remove it, or change the status of the record \
                        if it no longer applies.";

/// What a warning about an ID in code says about one that is only an example.
const IGNORE: &str = "If no ID in this file means a record, as in a test with examples, add its \
                      path to `ignore_ids_in`, a list under `[records]` in loadline.toml.";

/// A record with these last fields, each on a line that ends with a new line.
fn record(id: &str, status: &str, more: &str) -> String {
    format!("---\nid: {id}\ntitle: x\nstatus: {status}\n{more}---\n\nWhy.\n")
}

/// Checks a repository that has the config, an accepted D-012 and these files.
fn check_files(files: &[(&str, &str)]) -> Run {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    write(&repo, "loadline.toml", TABLE);
    write(&repo, RECORD, record("D-012", "accepted", ""));
    for (path, text) in files {
        write(&repo, path, text);
    }
    check(&sandbox, &repo)
}

/// Asserts that these are the errors, warnings and notes, and that there are no
/// others.
#[track_caller]
fn assert_findings(run: &Run, expected: &[&str]) {
    let lines = run.stdout.lines();
    let found: Vec<_> = lines
        .filter(|line| !line.starts_with("ok: ") && !line.starts_with("failed: "))
        .collect();
    assert_eq!(found, expected);
    let has_error = expected.iter().any(|line| line.starts_with("error: "));
    assert_eq!(run.code, Some(i32::from(has_error)));
    assert_eq!(run.stderr, "");
}

/// Asserts that a pattern of an accepted decision, written as YAML, has one error
/// that ends with this.
#[track_caller]
fn assert_pattern(files: &[&str], pattern: &str, expected: &str) {
    let text = record("D-012", "accepted", &format!("paths:\n  - {pattern}\n"));
    let mut files: Vec<_> = files.iter().map(|&path| (path, "x")).collect();
    files.push((RECORD, &text));
    let shown = pattern.trim_matches(['"', '\'']);
    let expected = format!("error: {RECORD}:6: \"{shown}\" in `paths` {expected}");
    assert_findings(&check_files(&files), &[&expected]);
}

#[test]
fn citations_of_records_that_exist_are_fine() {
    let run = check_files(&[
        (
            "AGENTS.md",
            "See D-012, and [why](docs/decisions/D-012-x.md).",
        ),
        ("src/a.rs", "// See D-012.\n"),
        ("docs/decisions/D-013-x.md", &record("D-013", "open", "")),
        // Named after an ID, so it is not missing, although this is no record.
        ("docs/decisions/D-014-diagram.svg", "x"),
        ("src/b.rs", "// D-013 D-014\n"),
    ]);
    assert_findings(&run, &[]);
}

#[test]
fn a_missing_record_is_an_error_in_a_managed_document_and_a_warning_elsewhere() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    let config = "version = 1\n[limits]\n\"docs/plan*\" = 100\n[records]\n";
    write(&repo, "loadline.toml", config);
    let bug = record("B-001", "open", "") + "D-099\n";
    write(&repo, "docs/bugs/B-001-x.md", bug);
    write(&repo, RECORD, record("D-012", "accepted", ""));
    write(&repo, "docs/plan.md", "x\nSee D-099.\n\nD-099 (D-099)\n");
    write(&repo, "docs/plan.txt", "D-099");
    write(&repo, "sub/AGENTS.md", "D-098 D-099 D-098");
    write(&repo, "README.md", "D-099");
    write(&repo, "src/a.rs", "\n\n// D-099, D-099\n");
    let in_document = "but no record has that ID. Correct the ID, or put backticks around it if it \
                       is only an example.";
    let in_code = format!(
        "but no record has that ID. Correct the ID. {IGNORE} If only this one does not, there is \
         nothing to do."
    );
    let expected = [
        format!("error: docs/bugs/B-001-x.md:8: this cites D-099, {in_document}"),
        format!("error: docs/plan.md:2: this cites D-099 (and 2 more times below), {in_document}"),
        format!("error: sub/AGENTS.md:1: this cites D-098 (and 1 more time below), {in_document}"),
        format!("error: sub/AGENTS.md:1: this cites D-099, {in_document}"),
        "warning: README.md:1: this cites D-099, but no record has that ID. Correct the ID, or put \
         backticks around it if it does not mean a record."
            .to_owned(),
        format!("warning: docs/plan.txt:1: this cites D-099, {in_code}"),
        format!("warning: src/a.rs:3: this cites D-099 (and 1 more time below), {in_code}"),
    ];
    let found = check(&sandbox, &repo);
    assert_findings(&found, &expected.each_ref().map(String::as_str));

    // Programs can tell the two apart.
    let found = run(&mut sandbox.loadline(&repo, &["check", "--json"]));
    let json: serde_json::Value = serde_json::from_str(&found.stdout).unwrap();
    let findings = json["findings"].as_array().unwrap();
    let of_kind = |kind: &str, severity: &str| {
        let own = findings.iter().filter(|own| own["kind"] == kind);
        own.inspect(|own| assert_eq!(own["severity"], severity))
            .count()
    };
    assert_eq!(of_kind("citation-missing-in-document", "error"), 4);
    assert_eq!(of_kind("citation-missing-elsewhere", "warning"), 3);
    assert_eq!(findings[0]["path"], "docs/bugs/B-001-x.md");
    assert_eq!(findings[0]["line"], 8);
}

/// E-077, E-078 and E-079.
#[test]
fn text_that_only_looks_like_a_citation_is_left_alone() {
    let run = check_files(&[
        (
            "AGENTS.md",
            "COVID-019 RFD-0123 `D-099`\n\n```\nD-099\n```\n",
        ),
        // No record is a bug, so this cannot mean one.
        ("src/planes.rs", "// B-737 D-737-800 d-099 D-99\n"),
        ("image.bin", "D-099\0"),
        // What a template says is an example.
        ("docs/decisions/_template.md", "---\nid: D-000\n---\nD-099"),
    ]);
    assert_findings(&run, &[]);
}

/// One mistake, one finding.
#[test]
fn a_link_to_a_missing_record_is_only_a_broken_link() {
    let run = check_files(&[
        ("AGENTS.md", "[why](docs/decisions/D-099-x.md)"),
        ("README.md", "[why](docs/decisions/D-099-x.md)"),
    ]);
    let expected = "error: AGENTS.md:1: the link to docs/decisions/D-099-x.md is broken, because \
                    docs/decisions/D-099-x.md does not exist. Correct the path, or remove the link.";
    assert_findings(&run, &[expected]);
}

/// The first is only a broken link, and the others are about something else.
#[test]
fn an_id_that_belongs_to_a_link_or_a_url_needs_no_record_here() {
    let agents = "[D-099](docs/decisions/D-099-x.md)\n\
                  [D-098](https://github.com/other/repo/blob/main/docs/decisions/D-098-x.md)\n\
                  https://tracker.example.com/browse/D-097\n\
                  [D-096](https://example.com/)\n";
    let run = check_files(&[
        ("AGENTS.md", agents),
        (
            "src/a.rs",
            "// See https://tracker.example.com/browse/D-097.\n",
        ),
    ]);
    assert_findings(
        &run,
        &[
            "error: AGENTS.md:1: the link to docs/decisions/D-099-x.md is broken, because \
             docs/decisions/D-099-x.md does not exist. Correct the path, or remove the link.",
            "error: AGENTS.md:4: this cites D-096, but no record has that ID. Correct the ID, or put \
             backticks around it if it is only an example.",
        ],
    );
}

/// The error says to do that, and a file name can be an example as well as an ID.
#[test]
fn backticks_around_an_id_work_everywhere_in_a_document() {
    let agents = |id: &str| {
        format!("---\nabout: 'x {id}'\n---\n\n<!-- {id} -->\n\n<div>\n{id}\n</div>\n\nx {id}\n")
    };
    let run = check_files(&[("AGENTS.md", &agents("D-099"))]);
    assert!(
        run.stdout
            .contains("AGENTS.md:2: this cites D-099 (and 3 more times below)"),
        "{run:?}"
    );
    for example in ["`D-099`", "`docs/D-099.md`", "`D-099-x.md`"] {
        assert_findings(&check_files(&[("AGENTS.md", &agents(example))]), &[]);
    }
}

#[test]
fn what_is_wrong_in_a_document_is_in_the_order_of_its_lines() {
    let text = "[a](a.md)\nD-091\n[b](b.md)\nD-092\n";
    let run = check_files(&[("AGENTS.md", text)]);
    let starts = [
        "error: AGENTS.md:1: the link",
        "error: AGENTS.md:2: this cites",
        "error: AGENTS.md:3: the link",
        "error: AGENTS.md:4: this cites",
    ];
    for (line, start) in run.stdout.lines().zip(starts) {
        assert!(line.starts_with(start), "{run:#?}");
    }
}

/// Its own error says what is wrong. Another about each citation would not help.
#[test]
fn a_record_that_cannot_be_read_is_not_missing() {
    let run = check_files(&[
        ("docs/decisions/D-020-x.md", "---\nid: [\n---\n"),
        ("docs/decisions/D-021-x.md", "# No frontmatter"),
        (
            "docs/decisions/D-022-x.md",
            &record("D-023", "accepted", "").replace("title: x\n", ""),
        ),
        // One of the two is wrong, so this does not show that there are bugs.
        (
            "docs/decisions/D-024-x.md",
            &record("B-024", "accepted", ""),
        ),
        ("AGENTS.md", "D-020 D-021 D-022 D-023 B-024 D-024 B-737"),
    ]);
    assert!(!run.stdout.contains("cites"), "{run:?}");
    assert_eq!(run.stdout.matches("error: ").count(), 5, "{run:?}");
}

#[test]
fn citing_a_superseded_record_names_what_replaced_it() {
    let retired = |id| record(id, "superseded", "");
    let newer = |id, status, old| record(id, status, &format!("supersedes: [{old}]\n"));
    let decision = |id: &str| format!("docs/decisions/{id}.md");
    let records = [
        ("D-001", retired("D-001")),
        // Two steps, and two replacements, one of which D-003 replaced too.
        ("D-002", newer("D-002", "superseded", "D-001")),
        ("D-003", newer("D-003", "accepted", "D-002")),
        ("D-004", newer("D-004", "open", "D-002, D-001, D-005")),
        ("D-005", retired("D-005")),
        // Current, so citing it is fine.
        ("D-006", record("D-006", "withdrawn", "")),
    ];
    let records = records.map(|(id, text)| (decision(id), text));
    let mut files: Vec<_> = records
        .iter()
        .map(|(path, text)| (&**path, &**text))
        .collect();
    files.extend([
        (".github/copilot-instructions.md", "D-005"),
        ("AGENTS.md", "D-005"),
        // History may mention what is superseded.
        ("README.md", "D-005"),
        ("src/a.rs", "// D-001\n// D-005 D-003 D-006\n// D-005\n"),
    ]);
    let end = "Check that this still agrees with D-004, and cite that instead.";
    let expected = [
        format!(
            "warning: .github/copilot-instructions.md:1: this cites D-005, which D-004 replaced. \
             {end}"
        ),
        format!("warning: AGENTS.md:1: this cites D-005, which D-004 replaced. {end}"),
        "warning: src/a.rs:1: this cites D-001, which D-003 and D-004 together replaced. Check \
         that this still agrees with D-003 and D-004, and cite those that apply instead."
            .to_owned()
            + " "
            + IGNORE,
        format!(
            "warning: src/a.rs:2: this cites D-005 (and 1 more time below), which D-004 replaced. \
             {end} {IGNORE}"
        ),
    ];
    assert_findings(
        &check_files(&files),
        &expected.each_ref().map(String::as_str),
    );
}

/// The records have errors, which say what to correct first.
#[test]
fn a_superseded_record_without_a_replacement_causes_no_warning() {
    let newer = |id, old| record(id, "superseded", &format!("supersedes: {old}\n"));
    let run = check_files(&[
        ("docs/decisions/D-001.md", &newer("D-001", "D-002")),
        ("docs/decisions/D-002.md", &newer("D-002", "D-001")),
        (
            "docs/decisions/D-003.md",
            &record("D-003", "superseded", ""),
        ),
        ("src/a.rs", "// D-001 D-003"),
    ]);
    assert!(!run.stdout.contains("warning: "), "{run:?}");
    assert_eq!(run.stdout.matches("error: ").count(), 2, "{run:?}");
}

#[test]
fn a_very_large_file_is_noted_but_not_searched() {
    let large = "x".repeat((10 << 20) + 1);
    let files = [
        ("AGENTS.md", &*large),
        ("a.txt", &*large),
        ("b.bin", &*format!("\0{large}")),
        ("src/a.rs", "x"),
    ];
    let run = check_files(&files);
    // Not the entry file, which has an error.
    let error = "error: AGENTS.md cannot be measured: it is 10.1 MiB, and Loadline reads no file \
                 over 10 MiB. Shorten it.";
    let expected = "note: 1 file is not searched for citations, because it is over 10 MiB or \
                    cannot be read: a.txt. There is nothing to do unless they should cite records.";
    assert_findings(&run, &[error, expected]);
    // Without records, nothing is searched, so there is nothing to say.
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    write(&repo, "loadline.toml", TABLE);
    write(&repo, "a.txt", &large);
    assert_findings(&check(&sandbox, &repo), &[]);
}

#[test]
fn a_file_with_several_paths_is_reported_once() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    write(&repo, "loadline.toml", TABLE);
    write(&repo, RECORD, record("D-012", "accepted", ""));
    write(&repo, "docs/agents.md", "D-099");
    write(&repo, "AGENTS.md", "docs/agents.md");
    sandbox.git(&repo, &["add", "."]);
    let object = sandbox.git(&repo, &["hash-object", "AGENTS.md"]);
    let entry = format!("120000,{object},AGENTS.md");
    sandbox.git(&repo, &["update-index", "--cacheinfo", &entry]);
    // An error, because agents load it as an entry file.
    let expected = "error: docs/agents.md:1: this cites D-099, but no record has that ID. Correct \
                    the ID, or put backticks around it if it is only an example.";
    assert_findings(&check(&sandbox, &repo), &[expected]);
}

#[test]
fn patterns_that_match_are_fine_and_those_of_retired_records_are_not_checked() {
    let paths = "paths: [src/**, src/a.rs, '**/a.rs', '*.md', 'src/[id]/*']\n";
    let run = check_files(&[
        (RECORD, &record("D-012", "accepted", paths)),
        (
            "docs/bugs/B-001.md",
            &record("B-001", "fixed", "paths: [gone/**, 'a\\b']\n"),
        ),
        ("src/a.rs", "x"),
        ("src/[id]/b.rs", "x"),
        ("README.md", "x"),
    ]);
    assert_findings(&run, &[]);
}

#[test]
fn a_pattern_that_matches_nothing_is_an_error() {
    assert_pattern(&["src/a.rs"], "src/b.rs", NO_MATCH);
    let wildcards = "`*` stays within one file or folder name, and `**` is any number of folders.";
    let files = ["src/b/a.rs"];
    assert_pattern(&files, "src/*.rs", &format!("{NO_MATCH} {wildcards}"));
    assert_pattern(&files, "gone/**", &format!("{NO_MATCH} {wildcards}"));
    let folder = "is a folder, and matches none of the files in it. Write \"src/b/**\" for every \
                  file in it.";
    assert_pattern(&files, "src/b", folder);
    let case = "matches no file, because upper and lower case differ. Write";
    assert_pattern(&files, "SRC/**", &format!("{case} \"src/**\" instead."));
    assert_pattern(
        &files,
        "src/B/a.rs",
        &format!("{case} \"src/b/a.rs\" instead."),
    );
    // Not `src/b`, which would be the next error.
    assert_pattern(&files, "SRC/b", &format!("{case} \"src/b/**\" instead."));
    // Correcting the letters would only lead to the next error.
    assert_pattern(&files, "SRC/*.py", &format!("{NO_MATCH} {wildcards}"));
    assert_pattern(&files, "SRC/*.rs", &format!("{NO_MATCH} {wildcards}"));
    assert_pattern(
        &files,
        "SRC/*/*.rs",
        &format!("{case} \"src/*/*.rs\" instead."),
    );
    // Only the letters of an example differ, which may not be what is wrong.
    let files = ["docs/X/A.md"];
    assert_pattern(&files, "docs/*/a.md", &format!("{NO_MATCH} {wildcards}"));
    let files = ["src/b/a.rs"];
    let moved = "matches no file. Did you mean \"src/b/a.rs\"? Otherwise, remove it.";
    assert_pattern(&files, "src/a.rs", moved);
}

#[test]
fn what_is_wrong_with_patterns_is_in_the_order_of_their_lines() {
    let paths = "paths:\n  - gone-1\n  - gone\\2\n  - gone-3\n  - gone\\4\n";
    let run = check_files(&[(RECORD, &record("D-012", "open", paths))]);
    let lines = run
        .stdout
        .lines()
        .zip(["6: \"gone-1", "7: ", "8: \"gone-3", "9: "]);
    for (line, start) in lines {
        let start = format!("error: {RECORD}:{start}");
        assert!(line.starts_with(&start), "{run:#?}");
    }
    assert_eq!(run.stdout.matches("error: ").count(), 4);
}

/// They follow the rules of the keys in `[limits]`, but have nothing to do with
/// limits.
#[test]
fn a_pattern_with_a_mistake_says_what_to_write() {
    let slashes = "has a backslash, or a control character that was made from one. Separate \
                   folders with forward slashes on every platform.";
    assert_pattern(&[], r"src\a.rs", slashes);
    let brace = "has a brace, which is not supported. Write one line for each choice, or `*` in \
                 place of a brace in a name.";
    assert_pattern(&[], "src/*.{rs,md}", brace);
    let every = "ends with a slash. Write \"src/**\" for every file in that folder.";
    assert_pattern(&["src/a.rs"], "src/", every);
    let start = "starts with a slash. Remove it. Every path starts from the top of the repository.";
    assert_pattern(&["src/a.rs"], "/src/**", start);
}

#[test]
fn a_pattern_for_files_that_git_does_not_list_says_so() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    write(&repo, "loadline.toml", TABLE);
    write(&repo, ".gitignore", "/build/\n*.log\n");
    write(&repo, "build/x.js", "x");
    write(&repo, "docs/x.md", "x");
    let nested = repo.join("nested");
    std::fs::create_dir(&nested).unwrap();
    sandbox.git(&nested, &["init", "--quiet"]);
    write(&nested, "x.md", "x");
    let patterns = [
        "build/**",
        "docs/*.log",
        "build/x.js",
        "nested/**",
        "nested",
        // Git ignores what may be in it, although not the folder.
        "gone/*.log",
    ];
    let paths = format!("paths: ['{}']\n", patterns.join("', '"));
    write(&repo, RECORD, record("D-012", "open", &paths));
    let run = check(&sandbox, &repo);
    let ignored = "matches no file, because Git ignores what it names. Write the path of files that \
                   are in the repository, or remove it.";
    let is_nested = "is in a submodule or another repository inside this one, whose files Loadline \
                     does not see. Remove it, or keep the record in that repository.";
    let reasons = [ignored, ignored, ignored, is_nested, is_nested, ignored];
    let expected: Vec<_> = patterns
        .iter()
        .zip(reasons)
        .map(|(pattern, reason)| format!("error: {RECORD}:5: \"{pattern}\" in `paths` {reason}"))
        .collect();
    let expected: Vec<_> = expected.iter().map(String::as_str).collect();
    // `docs/decisions` is not in the config, but its record is still open.
    assert_findings(&run, &expected);
}

// Creating symlinks on Windows needs a privilege that a user may not have.
#[cfg(unix)]
#[test]
fn a_pattern_through_a_linked_folder_says_what_to_write() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    write(&repo, "loadline.toml", TABLE);
    write(&repo, "docs/x.md", "x");
    write(&repo, "docs/deep/y.md", "x");
    std::os::unix::fs::symlink("docs", repo.join("link")).unwrap();
    std::os::unix::fs::symlink("..", repo.join("out")).unwrap();
    std::os::unix::fs::symlink("deep", repo.join("docs/again")).unwrap();
    let paths = "paths:\n  - link/*.md\n  - link\n  - link/x.md\n  - out/**\n  - link/deep\n  \
                 - link/again\n  - LINK\n";
    write(&repo, RECORD, record("D-012", "open", paths));
    let run = check(&sandbox, &repo);
    let through =
        "leads through a symlink, and matches only the paths that files have without one.";
    let expected = [
        format!("6: \"link/*.md\" in `paths` {through} Write \"docs/*.md\" instead."),
        "7: \"link\" in `paths` is a symlink to a folder, and matches none of the files in it. \
         Write \"docs/**\" instead."
            .to_owned(),
        format!("8: \"link/x.md\" in `paths` {through} Write \"docs/x.md\" instead."),
        "9: \"out/**\" in `paths` leads through a symlink out of the repository, where Loadline \
         never reads. Remove it, or write the path of a file in the repository."
            .to_owned(),
        // Each can be followed in one step.
        format!("10: \"link/deep\" in `paths` {through} Write \"docs/deep/**\" instead."),
        format!("11: \"link/again\" in `paths` {through} Write \"docs/deep/**\" instead."),
        "12: \"LINK\" in `paths` matches no file, because upper and lower case differ. Write \
         \"docs/**\" instead."
            .to_owned(),
    ]
    .map(|line| format!("error: {RECORD}:{line}"));
    assert_findings(&run, &expected.each_ref().map(String::as_str));
}

/// D-027.
#[test]
fn without_the_table_nothing_is_said_about_citations() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    write(&repo, "AGENTS.md", "D-099");
    write(&repo, "src/a.rs", "// D-099");
    write(
        &repo,
        RECORD,
        record("D-012", "accepted", "paths: gone/**\n"),
    );
    let run = check(&sandbox, &repo);
    assert!(
        run.stdout
            .starts_with("note: 1 record in docs/decisions is not checked.")
    );
    assert_eq!(run.stdout.lines().count(), 2, "{run:?}");
    assert_eq!(run.code, Some(0));
}

#[test]
fn text_from_the_repository_is_safe_to_print() {
    let paths = "paths:\n  - \"a\\x1b[31m\"\n  - \"b\\u202e/**\"\n";
    let run = check_files(&[(RECORD, &record("D-012", "open", paths))]);
    assert!(!run.stdout.contains(['\u{1b}', '\u{202e}']), "{run:?}");
    assert_eq!(run.stdout.matches("error: ").count(), 2, "{run:?}");
}

/// None of this may take quadratic time.
#[test]
fn hundreds_of_thousands_of_citations_are_checked_quickly() {
    let each = |form: fn(usize) -> String| (100_000..150_000).map(form).collect::<String>();
    let started = Instant::now();
    let run = check_files(&[
        ("a.rs", &each(|number| format!("// D-{number}\n"))),
        ("b.md", &each(|number| format!("`x` D-{number} "))),
        ("0.txt", &"D-099 ".repeat(200_000)),
        ("d.txt", &"D-".repeat(200_000)),
        ("e.rs", &each(|number| format!("x://D-{number} "))),
        ("f.rs", &format!("x://{}", "D-099/".repeat(200_000))),
        // Each of these lines is one word.
        ("h.md", &"D-099/".repeat(200_000)),
        ("i.md", &format!("<!-- `{}` -->", "D-099/".repeat(200_000))),
        ("j.md", &format!("<!-- {} -->", "`D-099`".repeat(200_000))),
        // Each ID is in the text of every link around it.
        (
            "g.md",
            &format!("{}{}", "![".repeat(20_000), "D-099](D-099)".repeat(20_000)),
        ),
        (
            "AGENTS.md",
            &each(|number| format!("[D-{number}](x{number}.md)\n")),
        ),
    ]);
    assert!(
        run.stdout
            .contains("this cites D-099 (and 199,999 more times below)")
    );
    assert!(run.stdout.contains("49,990 more of the kind link-broken."));
    assert_eq!(run.code, Some(1));
    assert!(started.elapsed() < Duration::from_secs(60));
}
