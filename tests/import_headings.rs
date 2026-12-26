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
    write(&repo, "docs/o.md", "Another file.\n");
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

/// The heading of the entry has the same name, but these lead to other pages, or to one that
/// has no headings.
#[test]
fn a_link_to_such_a_heading_elsewhere_still_leads_there() {
    let sandbox = Sandbox::new();
    let (repo, printed) = imported(
        &sandbox,
        "# Log\n\n### D-001. A\n\n[1](o.md#context) [2](https://example.com/#context) [3][o] \
         [4](log.md?plain=1#context)\n\n#### Context\n\n[o]: o.md#context\n",
    );
    assert_eq!(
        body(&repo, FIRST),
        "[1](../o.md#context) [2](https://example.com/#context) [3][o] \
         [4](../log.md?plain=1#context)\n\n#### Context\n\n[o]: ../o.md#context"
    );
    let named = "D-001 (log.md?plain=1#context).";
    assert!(printed.contains(named), "{printed}");
}

/// An entry with a heading `Context` and a link to it, after another entry and before
/// something else in the log.
#[track_caller]
fn assert_link(before: &str, after: &str, stays: bool) {
    let link = if stays { "" } else { "../log.md" };
    let log = format!(
        "# Log\n\n### D-001. A\n\n{before}\n\n### D-002. B\n\n[x](#context)\n\n#### Context\n\n\
         # More\n\n{after}\n"
    );
    let second = format!("[x]({link}#context)\n\n#### Context");
    let printed = assert_bodies(&log, before, &second);
    let is_named = printed.contains("D-002 (#context).");
    assert_eq!(is_named, !stays, "{log}\n{printed}");
}

/// GitHub counts headings in HTML too, and `id` and `name` are places to link to.
#[test]
fn html_that_may_have_the_name_of_a_heading_makes_it_uncertain() {
    for html in [
        "<h4>Context</h4>",
        "<H2 align=\"center\">\n\nContext\n\n</H2>",
        "Text <h4>Con<b>text</b></h4>",
        "<a id=\"context\"></a>",
        "Text <a name = 'Context'></a>",
        "<div\nid=\ncontext>\n</div>",
        "<a id=\"&#99;ontext\"></a>",
    ] {
        assert_link(html, "c", false);
        assert_link("a", html, false);
    }
    for html in [
        "a<br>b",
        "<hr>",
        "<!-- Context -->",
        "<details>\n<summary>Context</summary>\n\nText\n\n</details>",
        "<a id=\"d-001\"></a> <img alt=\"Context\" src=\"https://a.b/c.png\">",
        "`<h4>Context</h4>`",
    ] {
        assert_link(html, "c", true);
        assert_link("a", html, true);
    }
}

/// The heading is the first of its name in the record, where HTML has that name.
#[test]
fn html_may_have_the_name_that_a_heading_would_get_in_the_record() {
    let text = "<a id=\"context\"></a>\n\n#### Context\n\n[x]";
    assert_bodies(
        &format!("### D-001. A\n\n#### Context\n\n### D-002. B\n\n{text}(#context-1)\n"),
        "#### Context",
        &format!("{text}(../log.md#context-1)"),
    );
}

/// GitHub drops the question mark, so it gives the name to the first heading. Nothing tells
/// it from a mark on a letter, which GitHub keeps.
#[test]
fn punctuation_that_may_be_dropped_makes_a_heading_uncertain() {
    assert_bodies(
        "### D-001. A\n\n#### لماذا؟\n\n### D-002. B\n\n[x](#لماذا)\n\n#### لماذا\n",
        "#### لماذا؟",
        "[x](../log.md#لماذا)\n\n#### لماذا",
    );
    // No other heading is like it.
    let second = "[x](#ก่า) [y](#هدف)\n\n#### ก่า\n\n#### هدف";
    assert_bodies(
        &format!("### D-001. A\n\n#### لماذا؟\n\n### D-002. B\n\n{second}\n"),
        "#### لماذا؟",
        second,
    );
}
