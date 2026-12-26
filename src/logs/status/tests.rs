use super::*;
use crate::config::default_types;

fn heading(text: &str, status: &str) -> bool {
    Reader::new(&default_types()).heading(text).names(status)
}

#[test]
fn a_heading_may_have_a_noun_and_a_number_after_the_status() {
    for text in [
        "Fixed",
        "FIXED",
        "**Fixed**",
        "✅ Fixed",
        "Fixed bugs",
        "Fixed Bug",
        "Fixed issues:",
        "Fixed edge cases",
        "Fixed entries",
        "Fixed (2026)",
        "Fixed [12]",
        "**Fixed (3)**:",
        "Fixed Bugs (2026-01-07)",
        "Fixed (24 December 2026)",
        "Fixed (Dec 2026)",
        // A mark at the end says as little as it always did.
        "Fixed?",
        "Fixed ()",
    ] {
        assert!(heading(text, "fixed"), "{text}");
    }
    for text in [
        "Recently fixed",
        "Resolved",
        "Not fixed",
        "Fixed costs",
        "Fixed -- Low Severity",
        "Fixed - bugs",
        "Fixed bugs issues",
        "Fixed bugs?",
        "❌ Fixed bugs",
        "❌ Fixed",
        "~~Fixed~~",
        "Fixed (in 2026)",
        "Fixed (mostly)",
        "Fixed (May)",
        "Fixed (2026) bugs",
        "Fixed (2026) (3)",
        "Fixed (2026) ❌",
        "Fixedbugs",
        "Bugs",
        "",
    ] {
        assert!(!heading(text, "fixed"), "{text}");
    }
    assert!(heading("Won't fix", "wontfix"));
    assert!(heading("In progress", "in-progress"));
    // One that has a noun itself.
    assert!(heading("Open item", "open item"));
}

/// Only this can give a status, so anything else on the line is one thing too many.
#[test]
fn a_line_states_a_status_with_nothing_else() {
    for (line, value) in [
        ("Status: Superseded", "Superseded"),
        ("- **Status:** fixed.", "fixed."),
        ("* **Status**: ✅ Fixed\r\n", "✅ Fixed"),
        ("status : `open`", "open"),
        ("__Status:__ wont_fix", "wont_fix"),
        ("_Status_: open", "open"),
        ("Status: Tentative (a proposal)", "Tentative (a proposal)"),
        ("Status: fixed (2026-05-05)", "fixed"),
        ("**Status: fixed (12)**", "fixed"),
        ("Status: fixed (2026) ❌", "fixed (2026) ❌"),
    ] {
        assert_eq!(stated(line).as_deref(), Some(value), "{line}");
    }
    for line in [
        "Status:",
        "Statuses: a",
        "HTTP status: 404",
        "The status: a",
        "Status",
        "Status： open",
        "1) Status: open",
    ] {
        assert_eq!(stated(line), None, "{line}");
    }
}

#[test]
fn a_status_is_the_same_with_other_marks_but_not_with_other_symbols() {
    for words in ["✅ Fixed", "✔\u{fe0f} fixed", "fixed", " FIXED ", "Fixed."] {
        assert!(is_same("fixed", words), "{words}");
    }
    for words in [
        "❓ fixed",
        "⬜ fixed",
        "☐ fixed",
        "⏳ fixed",
        "👎 fixed",
        "❌ fixed",
        "fixed ⛔",
        "¬fixed",
        "Fixed？",
        "Fixed?",
        "~~Fixed~~",
        "fixed (2026)",
        "not fixed",
        "",
        "✅",
    ] {
        assert!(!is_same("fixed", words), "{words}");
    }
    assert!(is_same("wontfix", "Won’t fix"));
    // A status may have no letters at all.
    assert!(is_same("✅", "✅") && !is_same("✅", "🐛"));
}

/// What an entry with this title and this text says about its status.
fn said(title: &str, text: &str) -> Vec<Said> {
    Reader::new(&default_types()).said(title, text.lines())
}

fn words(title: &str, text: &str) -> Vec<String> {
    let said = said(title, text).into_iter();
    said.map(|own| own.words).collect()
}

/// The first line of each text, and what is quoted of it.
#[test]
fn whatever_looks_like_a_status_in_a_line_is_quoted() {
    for (text, expected) in [
        ("Status: shipped", "Status: shipped"),
        ("Status： open", "Status： open"),
        ("**Status** — open", "Status — open"),
        ("**Status** shipped", "Status shipped"),
        ("Status = shipped", "Status = shipped"),
        ("Status - shipped", "Status - shipped"),
        ("1) Status: open", "1) Status: open"),
        ("- [x] Status: open", "[x] Status: open"),
        ("> **Status:** open", "Status: open"),
        ("Decision status: open", "Decision status: open"),
        (
            "**Date:** 2026-01-01 **Status:** x",
            "Date: 2026-01-01 Status: x",
        ),
        ("Its status is now open", "Its status is now open"),
        ("Status: open. Fixed in 1.2", "Status: open. Fixed in 1.2"),
        ("Status: ❓\n\nText", "Status: ❓"),
        // A label and what it is about need not be on one line.
        ("#### Status\n\nShipped", "Shipped"),
        ("**Status:**\n- Shipped", "Shipped"),
        // In a table.
        ("| **Status:** | shipped |", "Status: | shipped"),
        ("| Status: open | x |", "Status: open | x"),
        ("| Date | Status |\n| - | - |\n| x | Shipped |", "Shipped"),
        (
            "| A | Status |\n| - | - |\n| 1 | |\n\n| A | B |\n| - | - |\n| x | y |\n| x | Open |",
            "x | Open",
        ),
        ("| Date | Now |\n| - | - |\n| x | Open |", "x | Open"),
        // Without a label.
        ("**SUPERSEDED** by D-002", "SUPERSEDED by D-002"),
        ("Superseded by: D-027", "Superseded by: D-027"),
        ("wontfix: no", "wontfix: no"),
        ("open", "open"),
        ("- [x] Fixed it", "[x] Fixed it"),
        // Beside the title of an item.
        ("(High, fixed)", "(High, fixed)"),
        ("[P1] [fixed]", "[P1] [fixed]"),
        // The same is said once.
        ("Fixed it.\nFixed it.", "Fixed it"),
        ("Not fixed yet", "Not fixed yet"),
        ("In progress. We will see.", "In progress"),
        ("2026-01-01: Fixed in part", "2026-01-01: Fixed in part"),
        ("It is still OPEN here", "It is still OPEN here"),
        ("This one was superseded", "This one was superseded"),
        ("This one was superceded", "This one was superceded"),
    ] {
        assert_eq!(words("A", text), [expected], "{text}");
    }
    // The first line may go on after the title, and later ones may be a part of a sentence.
    assert_eq!(words("A", "open for now"), ["open for now"]);
    assert_eq!(words("A", "Some are\nopen for now"), [""; 0]);
    assert_eq!(words("A", "Text.\n\nOpen for now"), ["Open for now"]);
    assert_eq!(words("A", "Text.\nfixed"), ["fixed"]);
    for own in [
        "Not",
        "Never",
        "Now",
        "Still",
        "Partially",
        "Partly",
        "Mostly",
        "Already",
    ] {
        let text = format!("{own} fixed in 1.2");
        assert_eq!(words("A", &format!("Text.\n{text}")), [text]);
    }
    let long = format!("{} and Status: open", "word ".repeat(20));
    assert_eq!(words("A", &long), ["Status: open"]);
    let long = format!("Status: {}", "word ".repeat(20));
    let [own] = &words("A", &long)[..] else {
        panic!("nothing is quoted");
    };
    assert_eq!(own.chars().count(), LONGEST_WORDS + 1);
    assert!(own.ends_with('…'));
}

/// Logs of software are full of these.
#[test]
fn a_status_of_something_else_is_not_quoted() {
    for text in [
        "The exit status is 2.",
        "The HTTP status: 404",
        "It returns status 500, and the page stays empty.",
        "The `status` field holds `open`.",
        "A status page.",
        "Status quo is fine.",
        "The status of what the parser reads is most often open.",
        "Note: Open files leak",
        "We leave the files open.",
        "Two states: open and closed.",
        "It was rejected by the server.",
        "`Closed += handler` in the constructor.",
        "**Decision:** Fixed the size at 8",
        "High · Fixed 2026-01-01",
        "**Decided by**: us, 2026-01-01",
        "Decided on: 2026-01-01",
        "Openings are closed-source",
        "| ID | Owner |\n| - | - |\n| 1 | Ann |",
    ] {
        assert_eq!(words("A", &format!("Text.\n{text}")), [""; 0], "{text}");
    }
}

/// Most say something about what the entry is for, but a status may be anywhere.
#[test]
fn a_title_with_a_status_anywhere_is_quoted_from_there_on() {
    for (title, expected) in [
        ("D-001. Draft: use X", "Draft: use X"),
        ("[D-001] Rejected: x", "Rejected: x"),
        ("D-001. Deprecated – x", "Deprecated – x"),
        ("A · [proposed] · 2026", "proposed"),
        ("A (Superseded by D-002)", "Superseded by D-002"),
        ("A (partly fixed)", "partly fixed"),
        ("A (status: shipped)", ""),
        ("A (Status: shipped) x", "Status: shipped"),
        ("**A** (**fixed**)", "fixed"),
        ("A. OPEN (now) — a risk", "OPEN (now) — a risk"),
        ("A is RULED, then retired by D-052", "retired by D-052"),
        ("Parser: open files leak", "open files leak"),
        ("How it was fixed", "fixed"),
        ("Use `OPEN` and [Nell]", ""),
        ("Opened (or not)", ""),
    ] {
        let found = words(title, "");
        assert_eq!(found.concat(), expected, "{title}");
    }
}

#[test]
fn a_title_agrees_if_it_names_no_other_status() {
    // A status may have no letters at all.
    assert!(!said("Fixed?", "")[0].agrees_with("✅"));
    let agrees = |title: &str| said(title, "")[0].agrees_with("fixed");
    for title in [
        "Fixed: a leak",
        "A (fixed in 1.2)",
        "Fixed widths are fixed",
    ] {
        assert!(agrees(title), "{title}");
    }
    for title in [
        "Fixed, then dropped",
        "Not fixed",
        "A (fixed?)",
        "Open: fixed widths",
    ] {
        assert!(!agrees(title), "{title}");
    }
}

/// Whoever compares them should not have to read what agrees. After a label, only a few
/// things do, because nobody can list all that take a status back.
#[test]
fn what_says_the_same_and_nothing_else_agrees() {
    let agrees = |text: &str| {
        let said = said("A", text);
        assert_eq!(said.len(), 1, "{text}");
        said[0].agrees_with("fixed")
    };
    for text in [
        "Status: Fixed",
        "**Status:** fixed (2026-01-01)",
        "Status: ✅ Fixed, 24 Dec 2026, by Ann and others",
        "Status: fixed, 1 March 2026",
        "Status: fixed (in 1.2) [#12]",
        "Status: `fixed` — 2026-01-01.",
        "| Status | `fixed` |",
        "Fixed: 2026-01-01",
        "Fixed in 1.2. It was a wrong index.",
        "Fixed – it stays “fixed”…",
        "Fixed the `open` flag",
    ] {
        assert!(agrees(text), "{text}");
    }
    for text in [
        "Status: ❌ fixed",
        "Status: fixed?",
        "Status: ~~fixed~~",
        "Status: open",
        "Status: fixed, then reopened",
        "Status: Fixed, but later overturned",
        "Status: Fixed — overturned by D-009",
        "Status: fixed 2026-01-01, on hold since March",
        "Status: `fixed` (was `open`)",
        "Status: `fixed` (was open)",
        "Fixed in 1.2, but not in 1.3",
        "Status: fixed by Ann, then dropped",
        "Status:\nfixed, then overturned",
        "| A | Status |\n| - | - |\n| x | fixed, then overturned |",
        "Status: shipped (fixed)",
        "Status: fixed. Still in 1.2.",
        "Status: not fixed",
        "The status is not fixed",
        "Partly fixed",
        "Fixed, then dropped",
        "Fixed: no",
    ] {
        assert!(!agrees(text), "{text}");
    }
}

/// Each stands in a line of its own, so all of them are quoted.
#[test]
fn every_word_for_a_status_is_known() {
    let more = [
        "Won't do",
        "On hold",
        "Canceled",
        "Superceded",
        "in-progress",
    ];
    for word in WORDS.iter().map(|(_, own)| *own).chain(more) {
        assert_eq!(words("A", &format!("Text.\n{word}")), [word]);
    }
}

/// Where each starts does not matter, but it is one sentence, with a capital.
#[test]
fn a_sentence_that_denies_a_status_is_found_anywhere() {
    let reader = Reader::new(&default_types());
    let denied = |text: &str, from: usize| -> Vec<String> {
        let found = reader.denied(text, |at| at >= from).into_iter();
        found.map(|own| own.words).collect()
    };
    for (text, expected) in [
        ("Not fixed", &["Not fixed"][..]),
        (
            "a.Not fixed. Not open yet. b",
            &["Not fixed", "Not open yet"],
        ),
        (
            "Not fixed (as in B-001). Not fixed",
            &["Not fixed (as in B-001)", "Not fixed"],
        ),
        ("(Not fixed.) Not fixed.", &["Not fixed"]),
        ("_Not_ **in\nprogress** at\nall", &["Not in progress at"]),
        ("NOT FIXED", &["NOT FIXED"]),
        (
            "a. Not yet fixed. **Not** yet\nopen, b",
            &["Not yet fixed", "Not yet open, b"],
        ),
        (
            "Not yet\n\nfixed. Not yet: fixed. Not yet, but fixed. Not",
            &[],
        ),
        (
            "not yet fixed. Not currently fixed. Yet fixed. Not yet",
            &[],
        ),
        ("not fixed. Nota fixed. aNot fixed. Not `fixed`", &[]),
        ("Not yet. Not, fixed. Not\n- fixed. Not", &[]),
    ] {
        assert_eq!(denied(text, 0), expected, "{text}");
        let text = text.replace('\n', "\r\n");
        assert_eq!(denied(&text, 0), expected, "{text}");
    }
    assert_eq!(denied("Not open. Not fixed.", 1), ["Not fixed"]);
    let long = format!("Not fixed {}", "ä".repeat(1_000));
    let words = &denied(&long, 0)[0];
    assert_eq!(words.chars().count(), LONGEST_WORDS + 1, "{words}");
    // Whatever the entry gets, it says no more than that it is not this one.
    for text in ["Not fixed", "Not yet fixed"] {
        let found = reader.denied(text, |_| true);
        assert!(!found[0].agrees_with("open") && !found[0].agrees_with("fixed"));
    }
}

/// It takes a status back like "not" alone, so the rules for titles and lines have it too.
#[test]
fn not_yet_counts_like_not() {
    assert_eq!(words("A (not yet fixed)", ""), ["not yet fixed"]);
    assert_eq!(
        words("A", "Text.\nNot yet fixed, but soon"),
        ["Not yet fixed, but soon"]
    );
    assert_eq!(words("A", "Text.\nIt is not yet fixed"), [""; 0]);
    for said in [
        said("A (not yet fixed)", ""),
        said("A", "Status: not yet fixed"),
    ] {
        assert_eq!(said.len(), 1);
        assert!(!said[0].agrees_with("fixed"));
    }
}
