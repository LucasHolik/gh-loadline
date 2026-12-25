//! What `loadline check` says about records, in temporary repositories.

mod common;

use std::path::Path;
use std::time::{Duration, Instant};

use common::{Run, Sandbox, assert_ok, assert_problem, check, run, write};

/// A config that asks for records to be checked.
const TABLE: &str = "version = 1\n[records]\n";
const NOTHING: &str = "ok: nothing to check, because this repository has no AGENTS.md, CLAUDE.md, \
                       GEMINI.md or .github/copilot-instructions.md";

/// A decision with these last fields, each on a line that ends with a new line.
fn decision(id: &str, status: &str, more: &str) -> String {
    format!("---\nid: {id}\ntitle: Keep sessions\nstatus: {status}\n{more}---\n\nWhy.\n")
}

/// Checks a repository that has these files, and nothing but them and a config.
fn check_files(config: &str, files: &[(&str, &str)]) -> Run {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    write(&repo, "loadline.toml", config);
    for (path, text) in files {
        write(&repo, path, text);
    }
    check(&sandbox, &repo)
}

/// Checks these files, and asserts that there is an error for each of these, in
/// this order, that starts and ends with them. No error can go unnoticed.
#[track_caller]
fn assert_errors(files: &[(&str, &str)], expected: &[(&str, &str)]) {
    let run = check_files(TABLE, files);
    let errors: Vec<_> = run
        .stdout
        .lines()
        .filter_map(|line| line.strip_prefix("error: docs/"))
        .collect();
    assert_eq!(errors.len(), expected.len(), "{run:#?}");
    for (error, (start, end)) in errors.iter().zip(expected) {
        assert!(
            error.starts_with(start),
            "{start:?} does not start {error:?}"
        );
        assert!(error.ends_with(end), "{end:?} does not end {error:?}");
    }
    assert!(!run.stdout.contains("\nwarning: "), "{run:?}");
    assert_eq!(run.code, Some(i32::from(!expected.is_empty())), "{run:?}");
    assert_eq!(run.stderr, "");
}

/// Asserts that a decision with this frontmatter has one error, on this line.
#[track_caller]
fn assert_mistake(yaml: &str, line: usize, problem: &str, next_step: &str) {
    let text = format!("---\n{yaml}\n---\n\nWhy.\n");
    let start = format!("decisions/D-012-x.md:{line}: {problem}");
    assert_errors(
        &[("docs/decisions/D-012-x.md", &text)],
        &[(&start, next_step)],
    );
}

#[test]
fn records_of_every_type_can_pass() {
    let bug = "---\nid: B-0001\ntitle: \"Use a: b\"\nstatus: open # now\nowner: [{a: b}]\n---";
    let edge_case = "---\nid: \"E-070\"\ntitle: x\nstatus: handled\npaths: []\ndate:\n---\n";
    let more = "date: 2026-12-24\npaths:\n  - src/**\n  - \"**/x.md\"\nsupersedes: D-003\n";
    let run = check_files(
        TABLE,
        &[
            (
                "docs/decisions/D-003.md",
                &decision("D-003", "superseded", ""),
            ),
            (
                "docs/decisions/auth/D-004-x.md",
                &decision("D-004", "accepted", more),
            ),
            ("docs/bugs/B-0001-x.md", bug),
            ("docs/edge-cases/E-070-x.md", edge_case),
            // None of these is a record.
            ("docs/decisions/README.md", "# Decisions"),
            ("docs/decisions/_template.md", "---\nid: D-000\n---\n"),
            ("docs/decisions/other.md", "---\nid: 12\n---\n"),
            (
                "docs/decisions/nested.md",
                "---\nabout:\n  id: D-003\n---\n",
            ),
            ("docs/decisions/D-005.txt", "x"),
            ("docs/D-006-x.md", "x"),
            // The patterns need a file to match.
            ("src/x.md", "x"),
        ],
    );
    assert_ok(
        &run,
        "ok: docs/decisions/auth/D-004-x.md 33 tokens, docs/bugs/B-0001-x.md 18 tokens, \
         docs/decisions/D-003.md 16 tokens and 1 more (limit 1,500, estimated)",
    );
}

/// One that is known, and will be left as it is, is not open.
#[test]
fn an_edge_case_can_be_accepted() {
    let edge_case =
        |status| format!("---\nid: E-001\ntitle: x\nstatus: {status}\n---\n\nNo plan to.\n");
    let path = "docs/edge-cases/E-001-x.md";
    let run = check_files(TABLE, &[(path, &edge_case("accepted"))]);
    assert_ok(
        &run,
        &format!("ok: {path} 15 tokens (limit 1,500, estimated)"),
    );
    assert_errors(
        &[(path, &edge_case("ignored"))],
        &[(
            "edge-cases/E-001-x.md:4: ",
            "Write one of `open`, `handled`, `accepted`, `withdrawn`.",
        )],
    );
}

/// E-070, E-072, E-073, E-074 and E-076.
#[test]
fn frontmatter_that_is_not_valid_names_the_line() {
    let quotes = "Put quotes around it: `\"Use a: b\"`.";
    assert_mistake(
        "id: D-012\ntitle: Use a: b\nstatus: open",
        3,
        "`Use a: b` has a colon",
        quotes,
    );
    assert_mistake(
        "id: D-012\ntitle: x\nstatus: open\npaths:\n  - **/x.md",
        6,
        "`**/x.md` starts with `*`",
        "Put quotes around it: `\"**/x.md\"`.",
    );
    assert_mistake(
        "id: D-012\ntitle: x\nstatus: open\nstatus: accepted",
        5,
        "`status` is here for a second time, after line 4.",
        "remove the other.",
    );
    let deep = format!("id: D-012\nx: {}", "[".repeat(5_000));
    assert_mistake(&deep, 3, "`[[[", "after its last item.");
    let long = format!("id: D-012\nx: {}", "x".repeat(70_000));
    let path = "docs/decisions/D-012-x.md";
    let run = check_files(TABLE, &[(path, &format!("---\n{long}\n---\n"))]);
    assert!(
        run.stdout
            .contains("D-012-x.md:1: the frontmatter is over 64 KiB"),
        "{run:?}"
    );

    assert_errors(
        &[(path, "---\nid: D-012\ntitle: x\nstatus: open\n\nWhy.\n")],
        &[(
            "decisions/D-012-x.md:1: the frontmatter that starts here never ends.",
            "Add a line `---` after its last field.",
        )],
    );
    // A rule in the body is only a rule.
    let text = decision("D-012", "open", "") + "\n---\n\nid: x: y\n---\n";
    assert_errors(&[(path, &text)], &[]);
}

/// E-071.
#[test]
fn a_title_cut_at_a_hash_is_a_warning() {
    let text = "---\nid: D-012\ntitle: Fix #12\nstatus: open # for now\n---\n";
    let run = check_files(TABLE, &[("docs/decisions/D-012.md", text)]);
    let lines: Vec<_> = run.stdout.lines().collect();
    assert_eq!(
        lines[0],
        "warning: docs/decisions/D-012.md:3: the title is only `Fix`, because YAML takes `#12` for \
         a comment. Put quotes around it: `\"Fix #12\"`. If it is a comment, move it to a line of \
         its own."
    );
    assert_eq!((lines.len(), run.code), (2, Some(0)), "{run:?}");
    assert_mistake(
        "id: D-012\ntitle: #12\nstatus: open",
        3,
        "`title` is empty, because YAML takes `#12` for a comment.",
        "Put quotes around it: `\"#12\"`.",
    );
}

#[test]
fn each_mistake_in_a_field_names_the_line_and_the_next_step() {
    for (yaml, line, problem, next_step) in [
        (
            "id: D-12\ntitle: x\nstatus: open",
            2,
            "`D-12` is not an ID. Write `id: D-012`",
            "digits.",
        ),
        (
            "id: d-012\ntitle: x\nstatus: open",
            2,
            "`d-012` is not an ID.",
            "digits.",
        ),
        (
            "id:\ntitle: x\nstatus: open",
            2,
            "`id` is empty.",
            "after the colon.",
        ),
        (
            "id: D-012\ntitle: ' '\nstatus: open",
            3,
            "`title` is empty.",
            "after the colon.",
        ),
        (
            "id: D-012\ntitle: [WIP]\nstatus: open",
            3,
            "`title` is a list",
            "quotes around it.",
        ),
        (
            "id: D-012\ntitle: {a}\nstatus: open",
            3,
            "`title` is a group",
            "quotes around it.",
        ),
        (
            "id: D-012\ntitle: !x y\nstatus: open",
            3,
            "`title` starts with `!`",
            "whole value.",
        ),
        (
            "id: D-012\ntitle: x\nstatus: Accepted",
            4,
            "`Accepted` is not a status of the type `decision`.",
            " Did you mean `accepted`?",
        ),
        (
            "id: D-012\ntitle: x\nstatus: opne",
            4,
            "`opne` is not",
            "Did you mean `open`?",
        ),
        (
            "id: D-012\ntitle: x\nstatus: done",
            4,
            "`done` is not",
            "Write one of `open`, `accepted`, `superseded`, `withdrawn`.",
        ),
        (
            "id: D-012\ntitle: x\nstatus: open\ndate: 2026-02-30",
            5,
            "`2026-02-30` is not a date.",
            "or remove the line.",
        ),
        (
            "id: D-012\ntitle: x\nstatus: open\npaths:\n  - a.md\n  - b: c",
            7,
            "`paths` must be a list of texts",
            "a colon or brackets.",
        ),
        (
            "id: D-012\ntitle: x\nstatus: open\npaths:\n  -\n  - a.md",
            6,
            "an item of `paths` is empty.",
            "remove the line.",
        ),
        (
            "id: D-012\ntitle: x\nstatus: open\nsupersedes: D-001, D-002",
            5,
            "`D-001, D-002` in `supersedes` is not an ID.",
            "below `supersedes:`.",
        ),
        (
            "id: D-012\ntitle: x\nstatus: open\ndate: 2026-01-01\ndate: 2026-01-01",
            6,
            "`date` is here for a second time, after line 5.",
            "remove the other.",
        ),
    ] {
        assert_mistake(yaml, line, problem, next_step);
    }
}

/// Correcting the first one would not help if the second is right.
#[test]
fn only_the_repetition_of_a_field_is_reported() {
    for second in ["open", "yyy"] {
        assert_mistake(
            &format!("id: D-012\ntitle: x\nstatus: zzz\nstatus: {second}"),
            5,
            "`status` is here for a second time, after line 4.",
            "remove the other.",
        );
    }
    assert_mistake(
        "id: D-012\ntitle: x\nstatus: open\npaths:\n  - a\npaths:\n  - b",
        7,
        "`paths` is here for a second time, after line 5.",
        "remove the other.",
    );
}

#[test]
fn a_list_over_several_lines_is_not_told_to_quote_its_bracket() {
    for items in ["\"src/**\",\n  *.md", "\"a\"\n  \"b\"", "src/[id]/x.md"] {
        assert_mistake(
            &format!("id: D-012\ntitle: x\nstatus: open\npaths: [\n  {items}\n]"),
            5,
            "the list that starts here is not valid YAML.",
            "Put quotes around each item, a comma between items and a closing bracket after the \
             last one.",
        );
    }
}

/// A config may have any number of them.
#[test]
fn only_the_first_statuses_are_listed() {
    let table = |number| {
        let all: Vec<_> = (1..=number).map(|own| format!("\"s{own}\"")).collect();
        format!(
            "{TABLE}[records.bug]\nopen = [{}]\nretired = []\n",
            all.join(", ")
        )
    };
    let bugs = [
        ("docs/bugs/B-001-x.md", &*decision("B-001", "other", "")),
        ("docs/bugs/B-002-x.md", "# x"),
    ];
    let ten = "s1, s2, s3, s4, s5, s6, s7, s8, s9, s10";
    let quoted = format!("`{}`", ten.replace(", ", "`, `"));
    for (number, more) in [(10, ""), (100_000, " and 99,990 more")] {
        let run = check_files(&table(number), &bugs);
        for text in [
            format!("Write one of {quoted}{more}."),
            format!("a `status:` ({ten}{more}) on"),
        ] {
            assert!(run.stdout.contains(&text), "{text:?} is not in {run:?}");
        }
    }
    let long = format!(
        "{TABLE}[records.bug]\nopen = [\"{}\"]\n",
        "x".repeat(100_000)
    );
    assert!(check_files(&long, &bugs).stdout.len() < 5_000);
}

#[test]
fn missing_fields_are_named_together() {
    assert_errors(
        &[("docs/decisions/D-012-x.md", "---\ntitle: x\n---\n")],
        &[(
            "decisions/D-012-x.md lacks `id` and `status` in its frontmatter.",
            "Add `id: D-012` and `status: open` above the second line `---`.",
        )],
    );
}

#[test]
fn a_file_named_after_an_id_must_have_frontmatter() {
    let text = decision("D-012", "open", "");
    let conflict = format!("<<<<<<< HEAD\n{text}=======\n{text}>>>>>>> other\n");
    assert_errors(
        &[
            ("docs/decisions/D-001-x.md", "# x\n"),
            ("docs/decisions/D-002-x.md", &format!("\n{text}")),
            ("docs/decisions/D-012-x.md", &conflict),
        ],
        &[
            (
                "decisions/D-001-x.md has a name that starts with the ID D-001, but",
                "else.",
            ),
            (
                "decisions/D-002-x.md has a name that starts with the ID D-002, but",
                "else.",
            ),
            (
                "decisions/D-012-x.md:1: a merge conflict starts here",
                "`>>>>>>>`.",
            ),
        ],
    );
}

#[test]
fn a_file_must_be_named_after_its_id_and_be_in_the_folder_of_its_type() {
    let text = decision("D-012", "accepted", "");
    let bug = decision("B-012", "fixed", "");
    assert_errors(
        &[
            // A longer ID, which only starts with the same characters.
            ("docs/decisions/D-0123-x.md", &text),
            ("docs/bugs/B-012-x.md", &decision("B-013", "fixed", "")),
            // The name says that it is a bug, so its status is fine.
            ("docs/bugs/B-014-x.md", &decision("D-014", "fixed", "")),
        ],
        &[
            (
                "bugs/B-012-x.md:2: the ID is B-013, but",
                "which starts with B-012, or the `id`.",
            ),
            (
                "bugs/B-014-x.md:2: the ID is D-014, but",
                "which starts with B-014, or the `id`.",
            ),
            (
                "decisions/D-0123-x.md:2: the ID is D-012, but",
                "which starts with D-0123, or the `id`.",
            ),
        ],
    );
    assert_errors(
        &[
            ("docs/decisions/D-012.x.md", &text),
            ("docs/decisions/sessions.md", &decision("D-013", "open", "")),
            ("docs/decisions/B-012-x.md", &bug),
        ],
        &[
            (
                "decisions/B-012-x.md:2: B-012 is an ID of the type `bug`, but",
                "Move the file to docs/bugs, or give it an ID that starts with `D-`.",
            ),
            (
                "decisions/D-012.x.md:2: the ID is D-012, but",
                "or name it `D-012.md`.",
            ),
            (
                "decisions/sessions.md:2: the ID is D-013, but",
                "or name it `D-013.md`.",
            ),
        ],
    );
}

#[test]
fn two_records_with_one_id_are_an_error_once() {
    let text = decision("D-012", "accepted", "");
    assert_errors(
        &[
            ("docs/decisions/D-012-a.md", &text),
            ("docs/decisions/b/D-012-b.md", &text),
        ],
        &[(
            "decisions/b/D-012-b.md:2: D-012 is the ID of docs/decisions/D-012-a.md too.",
            "correct whatever mentions it.",
        )],
    );
    // Someone copied a record and forgot to change its ID.
    assert_errors(
        &[
            ("docs/decisions/D-012-a.md", &text),
            ("docs/decisions/D-013-b.md", &text),
        ],
        &[(
            "decisions/D-013-b.md:2: the ID is D-012, but",
            "or the `id`.",
        )],
    );
}

/// Nobody can tell which of the two IDs is right, so nothing may depend on it.
#[test]
fn a_file_with_another_id_than_its_name_causes_no_other_errors() {
    let old = decision("D-012", "superseded", "");
    // Copied from the one that it replaces, with the same ID.
    let copy = decision("D-012", "accepted", "supersedes: [D-012]\n");
    let wrong_name = (
        "decisions/D-013-b.md:2: the ID is D-012, but",
        "which starts with D-013, or the `id`.",
    );
    let paths = ["docs/decisions/D-012-a.md", "docs/decisions/D-013-b.md"];
    assert_errors(&[(paths[0], &old), (paths[1], &copy)], &[wrong_name]);
    // Another mistake, which is true whichever ID is right.
    assert_errors(
        &[
            (paths[0], &old.replace("superseded", "accepted")),
            (paths[1], &copy),
        ],
        &[
            wrong_name,
            (
                "decisions/D-012-a.md:4: the status of D-012 is `accepted`, but \
                 docs/decisions/D-013-b.md supersedes it.",
                "from `supersedes` in docs/decisions/D-013-b.md.",
            ),
        ],
    );
    // Only the name has the ID that another record supersedes.
    assert_errors(
        &[
            (paths[1], &decision("D-031", "superseded", "")),
            (
                "docs/decisions/D-014-c.md",
                &decision("D-014", "accepted", "supersedes: [D-013]\n"),
            ),
        ],
        &[("decisions/D-013-b.md:2: the ID is D-031, but", "")],
    );
    // This could be a loop, unless D-011 supersedes the second file.
    assert_errors(
        &[
            (
                "docs/decisions/D-011-x.md",
                &decision("D-011", "accepted", "supersedes: D-012\n"),
            ),
            (
                paths[0],
                &decision("D-012", "accepted", "supersedes: D-011\n"),
            ),
            (paths[1], &decision("D-012", "accepted", "")),
        ],
        &[wrong_name],
    );
}

#[test]
fn files_that_share_an_id_are_in_no_loop() {
    let path = |name| format!("docs/decisions/D-00{name}.md");
    let twice = [(
        "decisions/D-001-b.md:2: D-001 is the ID of docs/decisions/D-001-a.md too.",
        "",
    )];
    // From the oldest to the newest, which should have another ID.
    assert_errors(
        &[
            (&path("1-a"), &decision("D-001", "superseded", "")),
            (
                &path("2-c"),
                &decision("D-002", "superseded", "supersedes: D-001\n"),
            ),
            (
                &path("3-d"),
                &decision("D-003", "superseded", "supersedes: D-002\n"),
            ),
            (
                &path("1-b"),
                &decision("D-001", "accepted", "supersedes: D-003\n"),
            ),
        ],
        &twice,
    );
    // Whichever comes first.
    for status in ["superseded", "accepted"] {
        assert_errors(
            &[
                (
                    &path("1-a"),
                    &decision("D-001", "accepted", "supersedes: D-001\n"),
                ),
                (&path("1-b"), &decision("D-001", status, "")),
            ],
            &twice,
        );
    }
}

/// A list below the name of the field starts on a later line.
#[test]
fn a_loop_is_on_the_line_with_supersedes() {
    let two = decision("D-002", "superseded", "supersedes: [D-001]\n");
    let one = decision(
        "D-001",
        "superseded",
        "date:\nsupersedes:\n  # x\n  - D-002\n",
    );
    assert_errors(
        &[
            ("docs/decisions/D-001-x.md", &one),
            ("docs/decisions/D-002-x.md", &two),
        ],
        &[(
            "decisions/D-001-x.md:6: D-001 and D-002 supersede each other in a loop",
            "the IDs of newer ones.",
        )],
    );
}

#[test]
fn records_must_agree_on_what_supersedes_what() {
    let old = |status| decision("D-001", status, "");
    let new = decision("D-002", "accepted", "supersedes:\n  - D-001\n");
    let third = decision("D-003", "open", "supersedes: [D-001]\n");
    let path = |number| format!("docs/decisions/D-00{number}-x.md");
    let (one, two, three) = (&*path(1), &*path(2), &*path(3));
    assert_errors(&[(one, &old("superseded")), (two, &new)], &[]);
    // One mistake, however many records depend on it.
    assert_errors(
        &[(one, &old("accepted")), (two, &new), (three, &third)],
        &[(
            "decisions/D-001-x.md:4: the status of D-001 is `accepted`, but D-002 supersedes it.",
            "or remove D-001 from `supersedes` in docs/decisions/D-002-x.md.",
        )],
    );
    assert_errors(
        &[(one, &old("superseded"))],
        &[(
            "decisions/D-001-x.md:4: the status of D-001 is `superseded`, but no record",
            "or change the status.",
        )],
    );
    let both = decision("D-002", "accepted", "supersedes: [D-001, D-009, D-008]\n");
    assert_errors(
        &[(one, &old("superseded")), (two, &both)],
        &[(
            "decisions/D-002-x.md:5: D-002 supersedes D-009 and D-008, which do not exist.",
            "or remove it from `supersedes`.",
        )],
    );
    let itself = decision("D-001", "superseded", "supersedes: D-001\n");
    assert_errors(
        &[(one, &itself)],
        &[(
            "decisions/D-001-x.md:5: D-001 supersedes itself.",
            "from `supersedes`.",
        )],
    );
    let back = decision("D-001", "accepted", "supersedes: D-003\n");
    let last = decision("D-003", "superseded", "supersedes: D-002\n");
    assert_errors(
        &[(one, &back), (two, &new), (three, &last)],
        &[(
            "decisions/D-001-x.md:5: D-001, D-002 and D-003 supersede each other in a loop",
            "the IDs of newer ones.",
        )],
    );
}

/// The mistake that makes a record unreadable is enough to report.
#[test]
fn a_record_that_cannot_be_read_causes_no_errors_in_others() {
    let old = decision("D-001", "superseded", "");
    let broken = "---\nid: D-001\ntitle: a: b\nstatus: superseded\n---\n";
    let new = decision("D-002", "accepted", "supersedes: D-001\n");
    let path = |number| format!("docs/decisions/D-00{number}-x.md");
    let (one, two) = (&*path(1), &*path(2));
    for text in [broken, "---\nid: D-001\nstatus: superseded\n---\n", "# x"] {
        assert_errors(&[(one, text), (two, &new)], &[("decisions/D-001-x.md", "")]);
    }
    for (from, to) in [
        ("title: Keep", "title: a: b"),
        ("status: accepted", "status: x"),
        ("supersedes: D-001", "supersedes: [D-001, x]"),
        ("supersedes: D-001", "supersedes: [D-001]\nsupersedes: []"),
        ("title: Keep", "titel: Keep"),
    ] {
        let text = new.replace(from, to);
        assert_errors(
            &[(one, &old), (two, &text)],
            &[("decisions/D-002-x.md", "")],
        );
    }
}

#[test]
fn a_type_without_the_status_superseded_cannot_use_supersedes() {
    let bug = decision("B-001", "open", "supersedes: B-002\n");
    let other = decision("B-002", "fixed", "");
    assert_errors(
        &[
            ("docs/bugs/B-001-x.md", &bug),
            ("docs/bugs/B-002-x.md", &other),
        ],
        &[(
            "bugs/B-001-x.md:5: the type `bug` has no status `superseded`",
            "in the text.",
        )],
    );
    let new = decision("D-001", "accepted", "supersedes: B-002\n");
    assert_errors(
        &[
            ("docs/decisions/D-001-x.md", &new),
            ("docs/bugs/B-002-x.md", &other),
        ],
        &[(
            "decisions/D-001-x.md:5: D-001 supersedes B-002, but the type `bug` has no status",
            "in the text.",
        )],
    );
}

#[test]
fn a_custom_type_has_its_own_rules() {
    let config = "version = 1\n[records.adr]\nprefix = \"ADR\"\nfolder = \"docs/decisions/adr\"\n\
                  open = [\"proposed\"]\nactive = [\"in use\"]\nretired = [\"superseded\"]\n\
                  [records.decision]\nopen = [\"draft\"]\n";
    let run = check_files(
        config,
        &[
            // In both folders, so the deeper one decides.
            (
                "docs/decisions/adr/ADR-001-x.md",
                &decision("ADR-001", "in use", ""),
            ),
            (
                "docs/decisions/adr/ADR-002-x.md",
                &decision("ADR-002", "accepted", ""),
            ),
            (
                "docs/decisions/D-001-x.md",
                &decision("D-001", "accepted", ""),
            ),
            ("docs/decisions/D-002-x.md", &decision("D-002", "open", "")),
        ],
    );
    let lines: Vec<_> = run.stdout.lines().collect();
    assert_eq!(lines.len(), 3, "{lines:#?}");
    assert!(
        lines[0].ends_with(
            "D-002-x.md:4: `open` is not a status of the type `decision`. Write one of `draft`, \
             `accepted`, `superseded`, `withdrawn`."
        ),
        "{lines:#?}"
    );
    assert!(
        lines[1].ends_with(
            "ADR-002-x.md:4: `accepted` is not a status of the type `adr`. Write one of \
             `proposed`, `in use`, `superseded`."
        ),
        "{lines:#?}"
    );
}

#[test]
fn only_records_are_held_to_their_limit() {
    let long = |id| decision(id, "open", "") + &"x".repeat(6_000);
    let own_limit = format!("{TABLE}limit = 2000\n[limits]\n\"docs/decisions/D-002-*\" = 100\n");
    let files = [
        ("docs/decisions/D-001-x.md", &*long("D-001")),
        ("docs/decisions/D-002-x.md", &*long("D-002")),
        ("docs/decisions/README.md", &*"x".repeat(9_000)),
    ];
    let run = check_files(TABLE, &files);
    assert_problem(
        &run,
        &["docs/decisions/D-001-x.md is 1,515 tokens, over the limit of 1,500 (estimated)."],
    );
    assert_eq!(run.stdout.lines().last(), Some("failed: 2 problems"));
    // Any key that matches beats the limit for records.
    let run = check_files(&own_limit, &files);
    assert_problem(&run, &["D-002-x.md is 1,515 tokens, over the limit of 100"]);
    let last = "failed: 1 problem, within their limits: docs/decisions/D-001-x.md 1,515 of 2,000 \
                tokens";
    assert_eq!(run.stdout.lines().last(), Some(last));
}

/// Only a key that names one file is about a binary one, whether or not records
/// are checked. Otherwise a record is held to its own limit, like any other.
#[test]
fn a_binary_record_is_skipped_if_only_a_glob_matches_it() {
    let text = decision("D-012", "open", "") + "\0" + &"x".repeat(8_000);
    let files = [("docs/decisions/D-012-a.md", &*text)];
    let glob = "[limits]\n\"docs/**\" = 10\n";
    let exact = "[limits]\n\"docs/decisions/D-012-a.md\" = 10\n";
    for start in ["version = 1\n", TABLE] {
        let run = check_files(&format!("{start}{glob}"), &files);
        let last = run.stdout.lines().last().unwrap();
        assert!(last.starts_with(NOTHING), "{run:?}");
        assert!(last.ends_with(", 1 binary file skipped)"), "{run:?}");
        assert_eq!(run.code, Some(0));
        let run = check_files(&format!("{start}{exact}"), &files);
        assert_problem(&run, &["D-012-a.md is 2,015 tokens, over the limit of 10"]);
    }
    let run = check_files(TABLE, &files);
    assert_problem(
        &run,
        &["D-012-a.md is 2,015 tokens, over the limit of 1,500"],
    );
}

#[test]
fn line_endings_and_a_byte_order_mark_change_nothing() {
    let text = "---\nid: D-012\ntitle: é🚢\nstatus: opne\n---\n\nWhy.\n";
    let error = "decisions/D-012-x.md:4: `opne` is not a status";
    for text in [
        text.to_owned(),
        text.replace('\n', "\r\n"),
        format!("\u{feff}{text}"),
    ] {
        assert_errors(
            &[("docs/decisions/D-012-x.md", &text)],
            &[(error, "`open`?")],
        );
        let valid = text.replace("opne", "open");
        assert_errors(&[("docs/decisions/D-012-x.md", &valid)], &[]);
    }
}

#[test]
fn text_that_is_not_utf_8_is_only_an_error_in_frontmatter() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    write(&repo, "loadline.toml", TABLE);
    let path = "docs/decisions/D-012-x.md";
    write(
        &repo,
        path,
        b"---\nid: D-012\ntitle: caf\xe9\nstatus: open\n---\n",
    );
    let run = check(&sandbox, &repo);
    assert_problem(
        &run,
        &[
            "D-012-x.md:3: this line is not valid UTF-8",
            "Save the file as UTF-8",
        ],
    );
    write(
        &repo,
        path,
        b"---\nid: D-012\ntitle: cafe\nstatus: open\n---\ncaf\xe9",
    );
    assert_eq!(check(&sandbox, &repo).code, Some(0));
    // UTF-16, which looks like a record in an editor.
    write(&repo, path, b"\xff\xfe-\0-\0-\0\n\0");
    let run = check(&sandbox, &repo);
    assert_problem(&run, &["D-012-x.md:1: this line is not valid UTF-8"]);
}

/// E-006.
#[test]
fn text_from_records_is_safe_to_print() {
    let text = decision(
        "D-012",
        "\u{1b}[31m",
        "date: \u{202e}x\nsupersedes: \u{7}\n",
    );
    let run = check_files(TABLE, &[("docs/decisions/D-012-x.md", &text)]);
    assert!(
        !run.stdout.contains(['\u{1b}', '\u{202e}', '\u{7}']),
        "{run:?}"
    );
    assert!(
        run.stdout.contains(r"`\u{1b}[31m` is not a status"),
        "{run:?}"
    );
}

/// E-003. Not silence, because later commands would leave it out.
#[test]
fn a_record_too_large_to_read_is_an_error() {
    let text = decision("D-012", "open", "") + &"x".repeat(10 << 20);
    let run = check_files(TABLE, &[("docs/decisions/D-012-x.md", &text)]);
    assert_problem(&run, &["D-012-x.md cannot be measured: it is 10.1 MiB"]);
    assert_eq!(run.stdout.lines().last(), Some("failed: 1 problem"));
}

/// E-075.
#[test]
fn without_the_table_there_is_one_note_and_nothing_else() {
    let files = [
        ("docs/decisions/D-001-x.md", "---\nid: [\n"),
        ("docs/decisions/D-002-x.md", "---\nstatus: ours\n---\n"),
        ("docs/bugs/a.md", "---\nid: B-7\n---\n"),
        // Named like records, but without frontmatter.
        ("docs/decisions/D-003-x.md", &*"x".repeat(9_000)),
    ];
    let end = "The check then fails if any of them does not follow Loadline's format.";
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    for (path, text) in files {
        write(&repo, path, text);
    }
    assert_ok(
        &check(&sandbox, &repo),
        &format!(
            "note: 3 records in docs/bugs and docs/decisions are not checked. To check the \
             structure of records, create loadline.toml at the top of the repository with a line \
             `version = 1` and below it a line `[records]`. {end}\n\
             {NOTHING} (files that Git ignores are not checked)"
        ),
    );
    let strict = run(&mut sandbox.loadline(&repo, &["check", "--strict"]));
    assert_eq!(strict.code, Some(0));

    write(
        &repo,
        "loadline.toml",
        "version = 1\n[limits]\n\"docs/bugs/a.md\" = 9\n",
    );
    assert_ok(
        &check(&sandbox, &repo),
        &format!(
            "note: 3 records in docs/bugs and docs/decisions are not checked. To check the \
             structure of records, add a line `[records]` at the end of loadline.toml. {end}\n\
             ok: docs/bugs/a.md 4 tokens (limit 9, estimated)"
        ),
    );
}

/// E-075.
#[test]
fn decisions_in_another_format_are_left_alone() {
    for text in [
        "# 1. Use Rust\n",
        "---\nstatus: accepted\n---\n",
        "---\nid: 1\n---\n",
    ] {
        let run = check_files(
            "version = 1\n",
            &[
                ("docs/decisions/0001-use-rust.md", text),
                ("docs/decisions/D-001-x.md", "# x"),
            ],
        );
        assert!(run.stdout.starts_with(NOTHING), "{run:?}");
        // With the table, only the name that starts with an ID is one.
        let run = check_files(TABLE, &[("docs/decisions/0001-use-rust.md", text)]);
        assert!(run.stdout.starts_with(NOTHING), "{run:?}");
    }
}

#[test]
fn json_has_each_mistake_and_the_size_of_each_record() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    write(&repo, "loadline.toml", TABLE);
    write(
        &repo,
        "docs/decisions/D-001-x.md",
        decision("D-001", "x", ""),
    );
    write(&repo, "docs/decisions/D-002-x.md", "---\nid: [\n---\n");
    let run = run(&mut sandbox.loadline(&repo, &["check", "--json"]));
    let value: serde_json::Value = serde_json::from_str(&run.stdout).unwrap();
    let finding = |number: usize| {
        let finding = &value["findings"][number];
        let text = |name: &str| finding[name].as_str().unwrap().to_owned();
        (
            text("severity"),
            text("kind"),
            text("path"),
            finding["line"].as_u64(),
        )
    };
    let expected = |kind: &str, path: &str, line| {
        (
            "error".to_owned(),
            kind.to_owned(),
            path.to_owned(),
            Some(line),
        )
    };
    let (one, two) = ("docs/decisions/D-001-x.md", "docs/decisions/D-002-x.md");
    assert_eq!(finding(0), expected("record-invalid-field", one, 4));
    assert_eq!(finding(1), expected("record-invalid-frontmatter", two, 2));
    let file = |path, tokens| serde_json::json!({"path": path, "tokens": tokens, "limit": 1500, "import_count": 0});
    assert_eq!(
        value["files"],
        serde_json::json!([file(one, 14), file(two, 4)])
    );
}

/// Neither the time nor the text may grow with the square of the records.
#[test]
fn thousands_of_records_with_one_id_are_reported_quickly() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    write(&repo, "loadline.toml", TABLE);
    for number in 0..2_000 {
        let more = "supersedes: [D-001, D-002]\n";
        let path = format!("docs/decisions/D-001-{number}.md");
        write(&repo, path, decision("D-001", "accepted", more));
    }
    let started = Instant::now();
    let run = check(&sandbox, &repo);
    // About a tenth of a second on a computer that does nothing else.
    assert!(started.elapsed() < Duration::from_secs(20));
    assert_eq!(run.code, Some(1));
    assert!(
        run.stdout
            .contains("1,989 more of the kind record-duplicate-id"),
        "{run:?}"
    );
    assert!(run.stdout.len() < 10_000, "{run:?}");
}

/// Creating symlinks on Windows needs a privilege that a user may not have.
#[cfg(unix)]
mod symlinks {
    use super::*;
    use std::os::unix::fs::symlink;

    fn repo(sandbox: &Sandbox) -> std::path::PathBuf {
        let repo = sandbox.repo("repo");
        write(&repo, "loadline.toml", TABLE);
        repo
    }

    #[track_caller]
    fn assert_one_record(sandbox: &Sandbox, repo: &Path, path: &str) {
        let line = format!("ok: {path} 16 tokens (limit 1,500, estimated)");
        assert_ok(&check(sandbox, repo), &line);
    }

    #[test]
    fn a_record_with_several_paths_is_no_duplicate() {
        let sandbox = Sandbox::new();
        let repo = repo(&sandbox);
        let text = decision("D-012", "accepted", "");
        write(&repo, "docs/decisions/z/D-012-x.md", &text);
        symlink("z/D-012-x.md", repo.join("docs/decisions/D-012-x.md")).unwrap();
        symlink("z/D-012-x.md", repo.join("docs/decisions/D-011-other.md")).unwrap();
        assert_one_record(&sandbox, &repo, "docs/decisions/z/D-012-x.md");
    }

    #[test]
    fn a_link_to_a_file_elsewhere_is_a_record() {
        let sandbox = Sandbox::new();
        let repo = repo(&sandbox);
        write(&repo, "notes/x.md", decision("D-012", "accepted", ""));
        std::fs::create_dir_all(repo.join("docs/decisions")).unwrap();
        symlink("../../notes/x.md", repo.join("docs/decisions/D-012-x.md")).unwrap();
        assert_one_record(&sandbox, &repo, "docs/decisions/D-012-x.md");
    }

    #[test]
    fn a_record_that_cannot_be_opened_is_an_error() {
        let sandbox = Sandbox::new();
        let repo = repo(&sandbox);
        write(
            &repo,
            "docs/decisions/D-002-x.md",
            decision("D-002", "open", "supersedes: D-001\n"),
        );
        symlink("gone.md", repo.join("docs/decisions/D-001-x.md")).unwrap();
        symlink("gone.md", repo.join("docs/decisions/other.md")).unwrap();
        let run = check(&sandbox, &repo);
        assert_problem(
            &run,
            &["docs/decisions/D-001-x.md cannot be measured: it is a symlink"],
        );
        let last = run.stdout.lines().last().unwrap();
        assert!(last.starts_with("failed: 1 problem, "), "{run:?}");
    }
}

/// E-087. Linux only, because this limits the memory with a shell, and macOS does
/// not support that.
#[cfg(target_os = "linux")]
#[test]
fn many_huge_records_do_not_fill_the_memory() {
    let sandbox = Sandbox::new();
    let start = "---\nid: D-001\ntitle: x\nstatus: open\n";
    let size = 9 << 20;
    for (name, text) in [
        ("body", format!("{start}---\n{}", "word ".repeat(size / 5))),
        (
            "frontmatter",
            format!("{start}{}", "D-001 ".repeat(size / 6)),
        ),
    ] {
        let repo = sandbox.repo(name);
        let first = "docs/decisions/D-001-0.md";
        write(&repo, first, text);
        // These take no space on the disk.
        for number in 1..60 {
            let path = format!("docs/decisions/D-001-{number}.md");
            std::fs::hard_link(repo.join(first), repo.join(path)).unwrap();
        }
        let mut command = sandbox.command("sh", &repo);
        let limited = "ulimit -v 400000 && exec \"$0\" check";
        command.args(["-c", limited, env!("CARGO_BIN_EXE_loadline")]);
        let run = run(&mut command);
        assert_eq!((run.code, &*run.stderr), (Some(0), ""), "{run:?}");
        assert!(run.stdout.starts_with("note: 60 records in "), "{run:?}");
        assert!(
            run.stdout
                .contains("60 Markdown files without a limit have"),
            "{run:?}"
        );
    }
}
