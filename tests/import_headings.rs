//! What `loadline import` makes of links to headings in the log (B-011).

mod common;

use std::fs;
use std::path::{Path, PathBuf};

use common::{Run, Sandbox, check, run, write};

const LOG: &str = "docs/log.md";
const FIRST: &str = "docs/decisions/D-001-a.md";
const SECOND: &str = "docs/decisions/D-002-b.md";

fn import(sandbox: &Sandbox, repo: &Path, args: &[&str]) -> Run {
    run(&mut sandbox.loadline(repo, &[&["import", LOG], args].concat()))
}

/// A repository whose log was imported, and what was printed.
#[track_caller]
fn imported(sandbox: &Sandbox, log: &str) -> (PathBuf, String) {
    let repo = sandbox.repo("repo");
    write(&repo, "loadline.toml", "version = 1\n[records]\n");
    write(&repo, LOG, log);
    let run = import(sandbox, &repo, &["--write", "--status", "accepted"]);
    assert_eq!((run.code, run.stderr.as_str()), (Some(0), ""), "{run:?}");
    (repo, run.stdout)
}

/// The text of a record, without its frontmatter and the lines around it.
fn body(repo: &Path, path: &str) -> String {
    let text = fs::read_to_string(repo.join(path)).unwrap();
    let (_, body) = text[3..].split_once("---").unwrap();
    body.trim().to_owned()
}

/// The two entries of a log with these texts become records with these.
#[track_caller]
fn assert_bodies(log: &str, first: &str, second: &str) -> String {
    let sandbox = Sandbox::new();
    let (repo, printed) = imported(&sandbox, log);
    assert_eq!(body(&repo, FIRST), first, "{log}");
    assert_eq!(body(&repo, SECOND), second, "{log}");
    // Once the log is gone, only what was named can lead nowhere.
    if !printed.contains("lead to the log itself") {
        fs::remove_file(repo.join(LOG)).unwrap();
        let run = check(&sandbox, &repo);
        assert_eq!(run.code, Some(0), "{run:?}");
    }
    // A second run knows both.
    write(&repo, LOG, log);
    let again = import(&sandbox, &repo, &["--write"]);
    assert_eq!(again.code, Some(0), "{again:?}");
    assert!(again.stdout.contains("are records already"), "{again:?}");
    printed
}

#[test]
fn a_link_to_a_heading_in_the_same_entry_stays_in_the_record() {
    let first = "[own](#context)\n\n#### Context\n\nWhy.";
    let printed = assert_bodies(
        &format!("# Log\n\n### D-001. A\n\n{first}\n\n### D-002. B\n\nb\n"),
        first,
        "b",
    );
    assert!(!printed.contains("become"), "{printed}");
    assert!(!printed.contains("the log itself"), "{printed}");
}

/// In the record, the second `Context` of the log is the first.
#[test]
fn headings_get_the_numbers_that_they_have_in_the_record() {
    let first = "[1](#context) [2](#context-1)\n\n#### Context\n\n#### Context\n\n#### Context 1";
    let log = format!(
        "# Log\n\n### D-001. A\n\n{first}\n\n### D-002. B\n\n#### Context\n\n#### Context\n\n\
         [1](#context) [2](#context-1) [3](#context-2) [4](#context-3) [5](#context-1-1)\n"
    );
    let printed = assert_bodies(
        &log,
        first,
        "#### Context\n\n#### Context\n\n[1](../log.md#context) [2](../log.md#context-1) \
         [3](#context) [4](#context-1) [5](../log.md#context-1-1)",
    );
    let named = "once it is gone: D-002 (#context, #context-1, #context-1-1).";
    assert!(printed.contains(named), "{printed}");
}

#[test]
fn every_way_to_write_such_a_link_is_understood() {
    let headings = "#### What *is* `a_b` ![x](https://a.b/c.png)?\n\n##### Über [us](https://a.b)\n\n\
                    Two\nlines\n---";
    for (old, new) in [
        ("[x](#what-is-a_b-)", "[x](#what-is-a_b-)"),
        ("[x](#What-Is-A_B-)", "[x](#What-Is-A_B-)"),
        ("[x](#%C3%BCber-us)", "[x](#%C3%BCber-us)"),
        ("[x](#twolines)", "[x](#twolines)"),
        ("[x](log.md#über-us \"T\")", "[x](#über-us \"T\")"),
        ("[x](<../docs/log.md#%C3%9Cber-us>)", "[x](<#über-us>)"),
        ("[x][y]\n\n[y]: #über-us", "[x][y]\n\n[y]: #über-us"),
        ("[y]\n\n[y]: log.md#über-us", "[y]\n\n[y]: #über-us"),
        // It is a record now, also if it has a heading for another.
        ("[x](#d-001-a)", "[x](D-001-a.md)"),
        ("[x](#d-002)", "[x](D-002-b.md)"),
        (
            "#### D-002 x\n\n[x](#d-002-x)",
            "#### D-002 x\n\n[x](#d-002-x)",
        ),
    ] {
        for end in ["\n", "\r\n"] {
            let log =
                format!("---\na: b\n---\n# D-001. A\n\n{old}\n\n{headings}\n\n# D-002. B\n\nb\n");
            let first = format!("{new}\n\n{headings}").replace('\n', end);
            assert_bodies(&log.replace('\n', end), &first, "b");
        }
    }
}

/// Each entry gets a copy, which leads where that entry needs it.
#[test]
fn a_definition_that_entries_share_is_right_in_each() {
    let printed = assert_bodies(
        "# Log\n\n[why]: #context\n\n### D-001. A\n\n[why]\n\n#### Context\n\n### D-002. B\n\n[why]\n\n\
         #### Context\n",
        "[why]\n\n#### Context\n\n[why]: #context",
        "[why]\n\n#### Context\n\n[why]: ../log.md#context",
    );
    assert!(printed.contains("gone: D-002 (#context)."), "{printed}");
}

#[test]
fn an_entry_that_is_an_item_keeps_its_headings_too() {
    assert_bodies(
        "# Log\n\n- **D-001. A.** [x](#context)\n\n  #### Context\n\n- **D-002. B.** [x](#context-1)\n\n  > \
         #### Context\n",
        "[x](#context)\n\n#### Context",
        "[x](#context)\n\n> #### Context",
    );
}

/// What is not a heading in Markdown is as it was: the link leads to the log, or is named.
#[test]
fn other_places_in_the_log_are_named() {
    let printed = assert_bodies(
        "# Log\n\n### D-001. A\n\n<a id=\"here\"></a> [1](#here) <a href=\"#here\">2</a>\n\n```\n#### Code\n```\n\n\
         [3](#code) [4](#d-003-c) [5](?plain=1#why) [6](#)\n\n#### Why\n\n### D-002. B\n\nb\n",
        "<a id=\"here\"></a> [1](../log.md#here) <a href=\"#here\">2</a>\n\n```\n#### Code\n```\n\n\
         [3](../log.md#code) [4](../log.md#d-003-c) [5](../log.md?plain=1#why) [6](../log.md#)\n\n\
         #### Why",
        "b",
    );
    let named = "D-001 (#here, #code, #d-003-c and 2 more).";
    assert!(printed.contains(named), "{printed}");
    assert!(printed.contains("Do that by hand: D-001 (#here)."));
}

/// Version 0.3.0 had such links lead to the log. Those records are not new entries.
#[test]
fn a_record_that_an_older_version_wrote_is_known() {
    let sandbox = Sandbox::new();
    let log = "### D-001. A\n\n[own](#context) [b](log.md)\n\n#### Context\n";
    let (repo, _) = imported(&sandbox, log);
    let new = fs::read_to_string(repo.join(FIRST)).unwrap();
    assert!(new.contains("[own](#context) [b](../log.md)"), "{new}");
    let old = new.replace("(#context)", "(../log.md#context)");
    write(&repo, FIRST, &old);
    let run = import(&sandbox, &repo, &["--write"]);
    assert_eq!(run.code, Some(0), "{run:?}");
    assert!(
        run.stdout.contains("already, with the same text"),
        "{run:?}"
    );
    assert_eq!(fs::read_to_string(repo.join(FIRST)).unwrap(), old);
    // Any other text is still another one.
    write(&repo, FIRST, new.replace("(#context)", "(#other)"));
    let run = import(&sandbox, &repo, &["--write"]);
    assert_eq!(run.code, Some(2), "{run:?}");
}
