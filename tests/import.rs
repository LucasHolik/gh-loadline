//! What `loadline import` says about a log, in temporary repositories.

mod common;

use std::collections::BTreeMap;
use std::fmt::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use common::{Run, Sandbox, assert_failure, logs, run, write};

/// How a preview starts and ends its first line.
const ONE: &str = "log.md has 1 entry that would become a record. Nothing was written.\n";

fn import(sandbox: &Sandbox, folder: &Path, args: &[&str]) -> Run {
    run(&mut sandbox.loadline(folder, &[&["import"], args].concat()))
}

/// A repository with one file, and the preview of it, which must work.
#[track_caller]
fn preview(log: &str, more: &[(&str, &str)], args: &[&str]) -> String {
    let sandbox = Sandbox::new();
    let repo = repo_with(&sandbox, log, more);
    let before = sandbox.git(&repo, &["status", "--porcelain", "--untracked-files=all"]);
    let run = import(&sandbox, &repo, &[&["log.md"], args].concat());
    assert_eq!((run.code, run.stderr.as_str()), (Some(0), ""), "{run:?}");
    let after = sandbox.git(&repo, &["status", "--porcelain", "--untracked-files=all"]);
    assert_eq!(before, after);
    run.stdout
}

/// The preview of a hostile log with one entry, which must take less than this. Each log has
/// a time of its own, so that a slow runner has enough for all, and a slow log is named.
#[track_caller]
fn preview_within(seconds: u64, log: &str) -> String {
    let started = Instant::now();
    let found = preview(log, &[], &[]);
    let took = started.elapsed();
    let start: String = log.chars().take(40).collect();
    assert!(took < Duration::from_secs(seconds), "{took:.1?}: {start:?}");
    assert!(found.starts_with(ONE), "{found}");
    found
}

fn repo_with(sandbox: &Sandbox, log: &str, more: &[(&str, &str)]) -> PathBuf {
    let repo = sandbox.repo("repo");
    write(&repo, "log.md", log);
    for (path, text) in more {
        write(&repo, path, text);
    }
    repo
}

#[track_caller]
fn assert_has(text: &str, expected: &[&str]) {
    for part in expected {
        assert!(text.contains(part), "{part:?} is not in {text}");
    }
}

#[track_caller]
fn assert_lacks(text: &str, unexpected: &[&str]) {
    for part in unexpected {
        assert!(!text.contains(part), "{part:?} is in {text}");
    }
}

#[test]
fn a_log_with_headings_is_listed_as_records() {
    let log = "# Decisions\n\nWhat we chose.\n\n## Open\n\nNone.\n\n## Closed\n\n\
               ### D-001. Keep sessions in cookies\n\nWhy.\n\n- **Decided by**: us, 2026-12-24.\n\n\
               ---\n\n### D-002. Use `Git`\n\nWhy.\n";
    let expected = "\
log.md has 2 entries that would become records. Nothing was written.

decision, accepted: 2 in docs/decisions
  D-001-keep-sessions-in-cookies.md: Keep sessions in cookies (32 tokens, 2026-12-24)
  D-002-use-git.md: Use `Git` (15 tokens)

In no record, so only in the log:
  line 3: What we chose.
  line 7: None.

The headings of the log and its sections, and what separates entries, are in no record either \
                    (lines 1, 5, 9, 17).

To write the records, add --write to the same command.
";
    assert_eq!(preview(log, &[], &[]), expected);
    // The sizes ignore the line endings too.
    assert_eq!(preview(&log.replace('\n', "\r\n"), &[], &[]), expected);
}

#[test]
fn a_log_with_a_list_is_listed_as_records() {
    let log = "- **E-001. Empty files.** Fine.\n  Handled.\n- **E-002. No files.**\n\nAfter.\n";
    let expected = "\
log.md has 2 entries that would become records. Nothing was written.

edge-case, handled: 2 in docs/edge-cases
  E-001-empty-files.md: Empty files (18 tokens)
  E-002-no-files.md: No files (13 tokens)

In no record, so only in the log:
  line 5: After.

To write the records, add --write to the same command.
";
    assert_eq!(preview(log, &[], &["--status", "handled"]), expected);
}

/// The size in the preview is that of the file that `check` would measure.
#[test]
fn the_size_is_that_of_the_whole_file() {
    // `---`, the ID, title and status with their names, `---` and a blank line.
    let start = "---\nid: B-001\ntitle: A\nstatus: open\n---\n\n";
    let text = "x".repeat(4 * 1_484 - start.len() - 1);
    let log = format!("## Open\n### B-001. A\n\n{text}\n\n### B-002. B\n\n{text}x\n");
    let expected = "B-001-a.md: A (1,484 tokens)\n  B-002-b.md: B (1,485 tokens)\n";
    assert_has(&preview(&log, &[], &[]), &[expected]);
    let config = "version = 1\n[records]\nlimit = 1484\n";
    let found = preview(&log, &[("loadline.toml", config)], &[]);
    let expected = [
        "B-001-a.md: A (1,484 tokens)\n  B-002-b.md: B (1,485 tokens, over the limit)\n",
        "1 is over the limit of 1,484 tokens for a record: B-002.\n",
    ];
    assert_has(&found, &expected);
}

/// The logs are written again from the records (D-046).
#[test]
fn the_logs_of_this_repository_are_understood() {
    let top = Path::new(env!("CARGO_MANIFEST_DIR"));
    for (folder, record_type, given) in [
        ("decisions", "decision", None),
        ("bugs", "bug", None),
        (logs::EDGE_CASES, "edge-case", Some("handled")),
    ] {
        let records = logs::records(top, folder);
        let args = given.map_or(vec![], |own| vec!["--status", own]);
        let found = preview(&logs::log(folder, &records), &[], &args);
        let number = records.len();
        let entries = if number == 1 { "entry" } else { "entries" };
        assert_has(&found, &[&format!("log.md has {number} {entries} that ")]);
        assert_lacks(&found, &["To settle", "The title is", "No title"]);
        let mut numbers = BTreeMap::new();
        for own in &records {
            *numbers.entry(given.unwrap_or(&own.status)).or_insert(0) += 1;
            let start = format!("  {}-", own.id);
            let line = found.lines().find(|line| line.starts_with(&start));
            let line = line.unwrap_or_else(|| panic!("{} is not in {found}", own.id));
            // A long title is cut.
            let title: String = own.title.chars().take(40).collect();
            assert_has(line, &[&format!(".md: {title}")]);
            if logs::has_date_in_text(own) {
                assert_has(line, &[own.date.as_deref().unwrap()]);
            }
        }
        for (status, number) in numbers {
            let expected = format!("{record_type}, {status}: {number} in docs/{folder}\n");
            assert_has(&found, &[&expected]);
        }
    }
}

#[test]
fn an_entry_without_a_status_is_listed_until_one_is_given() {
    let log = "## Files\n- **E-001. A.** x\n## Open\n- **E-002. B.** x\n";
    let found = preview(log, &[], &[]);
    let expected = [
        "edge-case, no status: 1 in docs/edge-cases\n  E-001-a.md",
        "edge-case, open: 1 in docs/edge-cases\n  E-002-b.md",
        "To settle before it can be split:\n  1 entry has no status, because the heading \"## Files\" on \
         line 1 gives none. A heading gives one if it is a status of the type, alone or before a \
         word such as `bugs`, with at most a number or a date in brackets after it. Give all of \
         them one with --status, or add a heading such as `## handled` \
         above those of the type `edge-case`. The type has `open`, `handled`, `accepted`, \
         `withdrawn`.\n",
    ];
    assert_has(&found, &expected);
    let found = preview(log, &[], &["--status", "accepted"]);
    assert_has(&found, &["edge-case, accepted: 1", "edge-case, open: 1"]);
    assert_lacks(&found, &["To settle", "--status"]);
    // It is not for those that have one.
    let log = "## Open\n- **E-002. B.** x\n";
    let found = preview(log, &[], &["--status", "accepted"]);
    assert_has(&found, &["edge-case, open: 1", "--status changes nothing"]);
}

#[test]
fn a_status_that_a_type_does_not_have_is_an_error() {
    let sandbox = Sandbox::new();
    let repo = repo_with(&sandbox, "- D-001: a\n", &[]);
    let run = import(&sandbox, &repo, &["log.md", "--status", "acepted"]);
    let expected = [
        "log.md:1: the headings give D-001 no status, and `acepted` is not a status of the type \
         `decision`. Did you mean `accepted`? It has `open`, `accepted`, `superseded`, \
         `withdrawn`.",
    ];
    assert_failure(&run, &expected);
}

/// A status that is right for one type may be wrong for the next, so what is said about
/// it has to work for all of them.
#[test]
fn entries_of_several_types_get_a_status_that_all_of_these_have() {
    let log = "- D-001: a\n- B-001: b\n";
    let advice = "The entries without one are of the types `decision` and `bug`, so --status has \
                  to be one that all of these have: `open`. For any other, add a heading such as \
                  `## accepted` above those of the type `decision`.";
    let found = preview(log, &[], &[]);
    let expected = format!(
        "  2 entries have no status, because the headings above do not name one. {advice}\n"
    );
    assert_has(&found, &[&expected]);
    let sandbox = Sandbox::new();
    let repo = repo_with(&sandbox, log, &[]);
    for (status, line, id, name) in [
        ("accepted", 2, "B-001", "bug"),
        ("fixed", 1, "D-001", "decision"),
    ] {
        let run = import(&sandbox, &repo, &["log.md", "--status", status]);
        let expected = format!(
            "log.md:{line}: the headings give {id} no status, and `{status}` is not a status of \
             the type `{name}`. {advice}"
        );
        assert_failure(&run, &[&expected]);
    }
    // Both ways out work.
    assert_lacks(&preview(log, &[], &["--status", "open"]), &["To settle"]);
    let log = format!("## accepted\n{log}");
    let found = preview(&log, &[], &["--status", "fixed"]);
    assert_has(&found, &["decision, accepted: 1", "bug, fixed: 1"]);
    assert_lacks(&found, &["To settle"]);
}

#[test]
fn types_that_share_no_status_need_headings() {
    let config = "version = 1\n[records.risk]\nprefix = \"RISK\"\nfolder = \"docs/risks\"\n\
                  open = [\"Seen\"]\nactive = []\nretired = []\n";
    let more = [("loadline.toml", config)];
    let log = "- D-001: a\n- RISK-001: b\n";
    let advice = "The entries without one are of the types `decision` and `risk`, which share no \
                  status, so --status cannot give them one. Add a heading such as `## accepted` \
                  above those of the type `decision`.";
    assert_has(&preview(log, &more, &[]), &[advice]);
    let log = format!("## accepted\n{log}");
    // The only type that is left, which has nothing but an open status.
    let found = preview(&log, &more, &[]);
    assert_has(
        &found,
        &["add a heading such as `## Seen` above those of the type `risk`. The type has `Seen`."],
    );
    assert_lacks(&preview(&log, &more, &["--status", "Seen"]), &["To settle"]);
}

/// A heading that is deeper than an entry says nothing about it.
#[test]
fn the_heading_that_is_advised_gives_a_status_to_entries_of_any_level() {
    for (log, line, mark) in [
        ("# D-001. A\n# D-002. B\n", 0, "#"),
        ("## D-001. A\n", 0, "##"),
        ("#### D-001. A\n", 0, "##"),
        ("- D-001: a\n", 0, "##"),
        ("# Log\n- D-001: a\n# D-002. B\n", 1, "#"),
        ("# D-001. A\n## D-002. B\n### D-003. C\n", 0, "#"),
        // A deeper one would be a part of B-001, which has one.
        ("# Fixed\n# B-001. A\n## D-002. B\n", 2, "#"),
    ] {
        let found = preview(log, &[], &[]);
        let heading = format!("{mark} accepted");
        let advice =
            format!("add a heading such as `{heading}` above those of the type `decision`.");
        assert_has(&found, &[&advice]);
        let mut lines: Vec<_> = log.lines().collect();
        lines.insert(line, &heading);
        let found = preview(&lines.join("\n"), &[], &[]);
        assert_has(&found, &["decision, accepted: "]);
        assert_lacks(&found, &["To settle"]);
    }
    // The error with a status that not all have says the same.
    let sandbox = Sandbox::new();
    let repo = repo_with(&sandbox, "# D-001. A\n# B-001. B\n", &[]);
    let run = import(&sandbox, &repo, &["log.md", "--status", "fixed"]);
    assert_failure(&run, &["add a heading such as `# accepted` above"]);
}

#[test]
fn types_of_the_config_have_their_own_ids_statuses_and_folders() {
    let config = "version = 1\n[records.risk]\nprefix = \"RISK\"\nfolder = \"docs/risks\"\n\
                  open = [\"open\"]\nretired = [\"Gone away\", \"closed\"]\n\
                  [records.decision]\nprefix = \"ADR\"\n";
    let log = "## Gone away\n### RISK-001: A\n## Closed\n### RISK-002: B\n### ADR-0001: C\n\
               ### D-001: D\n### D-002: E\n";
    let found = preview(log, &[("loadline.toml", config)], &[]);
    let expected = [
        "risk, Gone away: 1 in docs/risks\n  RISK-001-a.md: A",
        "risk, closed: 1 in docs/risks\n  RISK-002-b.md: B",
        "decision, accepted: 1 in docs/decisions\n  ADR-0001-c.md: C",
        "2 headings or items start like D-001 on line 6, but no type of record has the prefix `D`.",
    ];
    assert_has(&found, &expected);
}

#[test]
fn a_repeated_id_is_named_with_both_lines() {
    let log = "## Open\n### D-001. A\n### D-002. B\n### D-001. C\n### D-001. A\n";
    let found = preview(log, &[], &[]);
    let expected = [
        "To settle before it can be split:",
        "  D-001 on line 4 is on line 2 too.",
        "  D-001 on line 5 is on line 2 too.",
    ];
    assert_has(&found, &expected);
    assert_lacks(&found, &["D-002 on"]);
}

/// A table of contents has the ID of every entry too.
#[test]
fn a_list_of_the_entries_does_not_repeat_them() {
    let log = "# Log\n- [D-001. A](#d-001-a)\n- D-002: B\n\n## Open\n### D-001. A\n\n\
               - **D-002** says more\n- D-003 is only here\n\n#### D-001 in detail\n\n### D-002. B\n";
    let found = preview(log, &[], &[]);
    let expected = [
        "log.md has 2 entries",
        "  lines 2-3: - [D-001. A](#d-001-a)\n",
        "IDs that have no entry in this log. If one should, start a heading with it, or an \
         item outside other entries:\n  line 9: D-003, in the text of D-001\n",
    ];
    assert_has(&found, &expected);
    assert_lacks(&found, &["too.", "To settle"]);
}

#[test]
fn an_id_that_a_file_has_already_is_named_with_the_file() {
    let record = |id: &str| format!("---\nid: {id}\ntitle: Old\nstatus: open\n---\n");
    let log = "## Open\n- D-001: a\n- D-002: b\n- D-003: c\n- D-004: d\n";
    let more = [
        ("docs/decisions/D-001-x.md", &*record("D-001")),
        // It lacks a status, and this one may not be a record at all.
        ("docs/decisions/D-002-x.md", "---\nid: D-002\n---\n"),
        ("docs/decisions/D-003-x.md", "Text."),
    ];
    let found = preview(log, &more, &[]);
    for number in 1..4 {
        let expected = format!(
            "D-00{number} on line {} is the ID of docs/decisions/D-00{number}-x.md already. If it was \
             imported before, that file has all of its text, and only the file has changed since, \
             remove the entry from the log. If the log is right, remove that file. If they are \
             different things, give the entry another ID in the log, and correct what cites it.\n",
            number + 1
        );
        assert_has(&found, &[&expected]);
    }
    assert_lacks(&found, &["D-004 on"]);
}

#[test]
fn a_path_where_something_else_is_is_named() {
    let log = "## Open\n- D-001: a\n- D-002: b\n";
    let more = [("docs/decisions/D-001-a.md/x.txt", "x")];
    let found = preview(log, &more, &[]);
    let expected = ["D-001 on line 2 would become docs/decisions/D-001-a.md, but it is a folder."];
    assert_has(&found, &expected);
    assert_lacks(&found, &["D-002 on"]);
}

#[test]
fn a_superseded_entry_is_listed_unless_a_record_says_that_it_replaced_it() {
    let log = "## Superseded\n### D-001. A\n### D-002. B\n";
    let newer = "---\nid: D-009\ntitle: New\nstatus: accepted\nsupersedes: D-002\n---\n";
    let more = [("docs/decisions/D-009-new.md", newer)];
    let found = preview(log, &more, &[]);
    let expected = [
        "decision, superseded: 2",
        "`loadline check` fails on a record that is superseded until",
        "added by hand: D-001.\n",
    ];
    assert_has(&found, &expected);
}

#[test]
fn what_looks_like_an_entry_comes_before_the_other_lines() {
    let log = "Intro.\n\nMore of it.\n\n## Open\n### D-12. Short\n\nIts text.\n\n### D-001. A\n\n\
               ```\n### D-002. In code that never ends\n";
    let found = preview(log, &[], &[]);
    let expected = "
Like entries, but not split:
  lines 6-8: `D-12` is not an ID, which is `D-` and 3 or more digits, such as `D-012`: ### D-12. Short

IDs that have no entry in this log. If one should, start a heading with it, or an item outside other entries:
  line 13: D-002, in the text of D-001

In no record, so only in the log:
  lines 1-3: Intro.
";
    assert_has(&found, &[ONE, expected]);
}

/// A repository may have records already, and a log that is a list of them.
#[test]
fn an_id_that_a_record_has_is_not_missing_from_the_log() {
    let record = "---\nid: D-001\ntitle: Old\nstatus: open\n---\n";
    let log = "See D-001 and D-002.\n\n## Open\n### D-003. A\n";
    let found = preview(log, &[("docs/decisions/D-001-x.md", record)], &[]);
    let expected = "entries:\n  line 1: D-002, not at the start of a heading or an item\n";
    assert_has(&found, &[expected]);
}

/// An index at the top has the ID too, but the heading is what somebody has to correct.
#[test]
fn a_heading_that_is_almost_an_entry_is_named_before_what_mentions_it() {
    let log = "# Bugs\n\n| ID | T |\n| -- | - |\n| B-001 | Crash |\n| B-002 | Slow |\n\n\
               ## Open\n### \u{1f41b} B-001. Crash\n### B-003. C\n";
    let expected = "entries:\n  line 6: B-002, in a table\n  line 9: B-001, after something else in \
                    a heading\n\n";
    assert_has(&preview(log, &[], &[]), &[expected]);
}

/// One reason is given of several: what is nearly an entry comes first, then one with a
/// prefix that no type has, and then an ID somewhere else.
#[test]
fn a_log_without_entries_names_what_is_most_like_one() {
    let sandbox = Sandbox::new();
    let repo = repo_with(&sandbox, "", &[]);
    for (log, expected) in [
        (
            "See D-001 first.\n\n- See D-001\n\n### Decision D-001: A\n### Decision D-002: B\n",
            "Line 5 has D-001, but after something else in a heading.",
        ),
        (
            "See D-001 first.\n\n- See D-002\n",
            "Line 3 has D-002, but after something else in an item.",
        ),
        (
            "### A D-001\n### ADR-001. A\n### D-12. B\n",
            "On line 3, `D-12` is not an ID",
        ),
        (
            "### A D-001\n### ADR-001. A\n",
            "Line 2 starts with ADR-001",
        ),
    ] {
        write(&repo, "log.md", log);
        let run = import(&sandbox, &repo, &["log.md"]);
        assert_failure(&run, &[expected]);
    }
}

/// A table of hundreds of bugs needs no line for each.
#[test]
fn ids_in_one_kind_of_place_share_a_line() {
    let rows: String = (100..161).map(|own| format!("| B-{own} | x |\n")).collect();
    let log = format!(
        "## Open\n| ID | T |\n| -- | - |\n{rows}\n### \u{1f41b} B-001. A\n### [2024-01-02] B-002. B\n\n\
         - B-003: C\n"
    );
    // As many as other lines name.
    let named: Vec<_> = (100..120).map(|own| format!("B-{own}")).collect();
    let expected = format!(
        "entries:\n  lines 4-64: {} and 41 more, in a table\n  lines 66-67: B-001, B-002, after \
         something else in a heading\n\n",
        named.join(", ")
    );
    assert_has(&preview(&log, &[], &[]), &[&expected]);
}

/// Somebody deletes the log in the end, so all words in it that no record has are shown,
/// and not only counted among the headings.
#[test]
fn text_that_markdown_reads_as_a_heading_is_named() {
    let log = "\
# Log

## Closed

### D-001. Use Git

We chose Git because it is there,
and everybody knows it.
---

### D-002. Use make

Run this:
# make install

## Storage

### D-003. C
";
    let more = "
In no record, so only in the log:
  lines 7-9, read as a heading: We chose Git because it is there,
  line 14: # make install
  line 16: ## Storage
  Markdown reads text as a heading if a line such as `---` is right below it. A blank line above \
                that line makes it text again.

The headings of the log and its sections, and what separates entries, are in no record either \
                (lines 1, 3).
";
    // The heading above no longer counts, so this may be why there is no status.
    let hint = "2 entries have no status, because these headings give none: \"# make install\" on \
                line 14, \"## Storage\" on line 16. A heading gives one if it is a status of the \
                type, alone or before a word such as `bugs`, with at most a number or a date in \
                brackets after it. The text on lines 7-8 counts as a heading above D-002, because of line 9. If it is none, a blank \
                line above line 9 makes it text again. Give all of them one";
    for eol in ["\n", "\r\n"] {
        let found = preview(&log.replace('\n', eol), &[], &[]);
        assert_has(&found, &[more, hint]);
        // The way out works.
        let found = preview(
            &log.replace("\n---", "\n\n---").replace('\n', eol),
            &[],
            &[],
        );
        assert_lacks(
            &found,
            &["read as", "reads text as", "We chose Git", "counts as"],
        );
        assert_has(&found, &["(lines 1, 3, 10)", "decision, accepted: 2"]);
    }
}

/// An underlined title or status is what it looks like.
#[test]
fn an_underlined_heading_of_the_log_is_no_text() {
    let log =
        "Decisions\n===\n\nClosed\n------\n\n### D-001. A\n\nStorage\n-------\n\n### D-002. B\n";
    let found = preview(log, &[], &[]);
    let expected = [
        "In no record, so only in the log:\n  lines 9-10, read as a heading: Storage\n  Markdown",
        "(lines 1, 4).",
        "The text on line 9 counts as a heading above D-002, because of line 10.",
    ];
    assert_has(&found, &expected);
    // More than one line is no title.
    let found = preview(&format!("We chose\nthis.\n===\n\n{log}"), &[], &[]);
    let expected = "log:\n  lines 1-3, read as a heading: We chose\n  lines 5-6, read as a heading: \
                    Decisions\n";
    assert_has(&found, &[expected]);
    // One with several IDs may be to blame too.
    let log = "## Closed\n\n### D-001. A\n\nD-002 and D-003 are alike.\n---\n\n### D-002. B\n";
    let found = preview(log, &[], &[]);
    let expected = "The text on line 5 counts as a heading above D-002, because of line 6.";
    assert_has(&found, &[expected, "D-002 and D-003 are alike."]);
    // It is not to blame for an entry that is not below it.
    let log = "We chose\nthis.\n===\n\n## Open\n\n### D-001. A\n\n# More\n\n### D-002. B\n";
    let found = preview(log, &[], &[]);
    assert_has(
        &found,
        &[
            "1 entry has no status",
            "\"# More\" on line 9 gives none",
            "after it. Give",
        ],
    );
    assert_lacks(&found, &["counts as a heading"]);
}

/// Only two levels of headings can be underlined, so such a log has others too. Nothing is
/// odd about it as long as those of one kind look the same.
#[test]
fn a_log_with_underlined_entries_or_sections_is_no_problem() {
    for (log, expected) in [
        (
            "Bugs\n====\n\nOpen\n----\n\n### B-001. A\n\nFixed\n-----\n\n### B-002. B\n",
            ["bug, open: 1", "bug, fixed: 1"],
        ),
        // A section in one with a status, and what is no section at all.
        (
            "Open\n===\n\n#### B-001. A\n\n##### Fixed\n\n## Fixed\n\n#### B-002. B\n",
            ["bug, open: 1", "bug, fixed: 1"],
        ),
        // Entries, with a list of them, a mention and a heading in one.
        (
            "# Open\n\n- B-001: A\n- B-002: B\n\nB-001. A\n---\n\n### B-002 is alike\n\n### B-001 \
             again\n\nB-002. B\n---\n\nText.\n",
            ["bug, open: 2", "B-002-b.md: B"],
        ),
    ] {
        let found = preview(log, &[], &[]);
        assert_has(&found, &expected);
        assert_lacks(&found, &["To settle"]);
    }
}

/// Only the first heading of all, on the first level, says nothing but what the log is.
#[test]
fn only_a_heading_at_the_top_is_the_title_of_the_log() {
    let entry = "\n\n## Open\n\n### B-001. A\n";
    for (log, expected) in [
        (format!("## Notes{entry}"), "line 1: ## Notes"),
        (
            format!("Text.\n\n# Notes{entry}"),
            "line 1: Text.\n  line 3: # Notes",
        ),
        (format!("# Log\n\n# Notes{entry}"), "line 3: # Notes"),
        // Nothing but an entry is above it.
        ("### B-001. A\n# make".to_owned(), "line 2: # make"),
    ] {
        let expected = format!("In no record, so only in the log:\n  {expected}\n");
        assert_has(&preview(&log, &[], &[]), &[&expected]);
    }
    for log in ["# Notes", "---\na: b\n---\n\n# Notes"] {
        assert_lacks(&preview(&format!("{log}{entry}"), &[], &[]), &["# Notes"]);
    }
}

/// What a log starts with may only look like frontmatter.
#[test]
fn text_between_two_lines_at_the_start_is_named() {
    let log = "---\n\nOur team decided all of this.\n\n---\n\n## Open\n\n### D-001. A\n";
    let expected = "log:\n  lines 1-5, the frontmatter: Our team decided all of this.\n\n";
    assert_has(&preview(log, &[], &[]), &[expected]);
}

/// Records that cannot be seen may have the ID of an entry.
#[test]
fn records_that_may_be_missing_are_noted() {
    let sandbox = Sandbox::new();
    let record = "---\nid: D-001\ntitle: Old\nstatus: open\n---\n";
    let more = [("docs/decisions/D-001-x.md", record), ("src/a.rs", "")];
    let repo = repo_with(&sandbox, "## Open\n### D-001. A\n", &more);
    sandbox.commit(&repo);
    sandbox.git(&repo, &["sparse-checkout", "set", "--cone", "src"]);
    let run = import(&sandbox, &repo, &["log.md"]);
    let expected = "\n\nA sparse checkout left out 1 file in docs/decisions that may be a record.";
    assert_has(&run.stdout, &[expected]);
    assert_lacks(&run.stdout, &["Git gave"]);
}

/// Git warns about a `.gitignore` that is a symlink, even if root reads it.
#[cfg(unix)]
#[test]
fn a_warning_from_git_is_noted() {
    let sandbox = Sandbox::new();
    let repo = repo_with(&sandbox, "## Open\n### D-001. A\n", &[("a/x", "")]);
    std::os::unix::fs::symlink(".gitignore", repo.join("a/.gitignore")).unwrap();
    let run = import(&sandbox, &repo, &["log.md"]);
    let expected = "\n\nGit gave 1 warning when it listed the files";
    assert_has(&run.stdout, &[expected]);
}

/// Every kind of thing that somebody could give instead of a log.
#[test]
fn a_file_that_is_no_log_is_an_error_with_a_next_step() {
    let sandbox = Sandbox::new();
    let record = "---\nid: D-001\ntitle: Old\nstatus: open\n---\n";
    let more = [
        ("docs/decisions/D-001-x.md", record),
        ("docs/decisions/D-002-x.md", "### D-002. X\n"),
        ("a.txt", "### D-001. A\n"),
        ("plain.md", "# Notes\n\nNothing here.\n"),
        ("adr.md", "Text\n### ADR-001. A\n### ADR-002. B\n"),
        ("short.md", "Text\n### D-1. A\n"),
        ("table.md", "| D-001 | A |\n| ----- | - |\n"),
        ("bold.md", "# Log\n\n**D-001. A**\n\nText.\n"),
        ("emoji.md", "# Log\n\n### \u{1f41b} D-001. A\n"),
        ("empty.md", ""),
    ];
    let repo = repo_with(&sandbox, "### D-001. A\n", &more);
    write(&repo, "binary.md", b"### D-001. A\0");
    write(&repo, "latin.md", b"### D-001. A\n\nCaf\xe9\n");
    write(&repo, "large.md", vec![b'a'; (10 << 20) + 1]);
    write(&sandbox.path(""), "outside.md", "### D-001. A\n");
    let looks_like = "An entry is a heading such as `### D-012. Title`, with its text below, or an \
                      item of a list such as `- **E-073. Title.** Text`. The prefixes are D \
                      (decision), B (bug), E (edge-case).";
    for (path, expected) in [
        (
            "missing.md",
            &["missing.md does not exist. Write the path"][..],
        ),
        ("docs", &["docs is a folder. Name one Markdown file"]),
        ("a.txt", &["a.txt is not a Markdown file. ", "`.md`"]),
        ("binary.md", &["binary.md is not text", "Save it as UTF-8."]),
        ("latin.md", &["line 3 of latin.md is not valid UTF-8. Save"]),
        (
            "large.md",
            &["large.md cannot be read: it is 10.1 MiB", "Split it into"],
        ),
        (
            "../outside.md",
            &["outside.md is not in this repository. Copy"],
        ),
        (
            "docs/decisions/D-001-x.md",
            &["is one record already", "Name a log"],
        ),
        (
            "docs/decisions/D-002-x.md",
            &["is one record already", "Name a log"],
        ),
        ("plain.md", &["plain.md has no entries", looks_like]),
        ("empty.md", &["empty.md has no entries", looks_like]),
        (
            "adr.md",
            &[
                looks_like,
                "Line 2 starts with ADR-001",
                "`prefix = \"ADR\"`",
            ],
        ),
        ("short.md", &[looks_like, "On line 2, `D-1` is not an ID"]),
        (
            "table.md",
            &[looks_like, "Line 1 has D-001, but in a table."],
        ),
        (
            "bold.md",
            &[
                looks_like,
                "Line 3 has D-001, but not at the start of a heading or an item.",
            ],
        ),
        (
            "emoji.md",
            &["Line 3 has D-001, but after something else in a heading."],
        ),
    ] {
        let run = import(&sandbox, &repo, &[path]);
        assert_failure(&run, expected);
        assert_eq!(run.stderr.lines().count(), 1, "{run:?}");
    }
}

#[test]
fn a_log_in_another_repository_is_not_read() {
    let sandbox = Sandbox::new();
    let repo = repo_with(&sandbox, "", &[]);
    sandbox.git(&repo, &["init", "--quiet", "inner"]);
    write(&repo, "inner/log.md", "### D-001. A\n");
    sandbox.commit(&repo.join("inner"));
    let run = import(&sandbox, &repo, &["inner/log.md"]);
    assert_failure(
        &run,
        &["is in another repository inside this one. Run this command there."],
    );
    assert_eq!(
        import(&sandbox, &repo.join("inner"), &["log.md"]).code,
        Some(0)
    );
}

#[test]
fn a_path_is_taken_from_the_current_folder() {
    let sandbox = Sandbox::new();
    let repo = repo_with(&sandbox, "", &[("docs/log.md", "## Open\n### D-001. A\n")]);
    let run = import(&sandbox, &repo.join("docs"), &["log.md"]);
    assert_has(
        &run.stdout,
        &["docs/log.md has 1 entry", "1 in docs/decisions\n"],
    );
    let full = repo.join("docs/log.md");
    assert_eq!(
        import(&sandbox, &sandbox.path("repo"), &[full.to_str().unwrap()]).stdout,
        run.stdout
    );
}

/// A link that leads out of the repository is not followed.
#[cfg(unix)]
#[test]
fn a_symlink_leads_to_the_log_only_inside_the_repository() {
    use std::os::unix::fs::symlink;
    let sandbox = Sandbox::new();
    let repo = repo_with(&sandbox, "## Open\n### D-001. A\n", &[]);
    write(&sandbox.path(""), "outside.md", "### D-001. A\n");
    symlink("log.md", repo.join("in.md")).unwrap();
    symlink("../outside.md", repo.join("out.md")).unwrap();
    assert!(import(&sandbox, &repo, &["in.md"]).stdout.starts_with(ONE));
    let run = import(&sandbox, &repo, &["out.md"]);
    assert_failure(
        &run,
        &["out.md cannot be read: it is a symlink that leads out"],
    );
}

#[test]
fn text_from_the_log_cannot_alter_the_terminal() {
    let log = "\x1b[31mIntro\u{202e}\n\n## Open\n### D-001. \x1b[2JA\u{202e}\n### D-1 \x1b[2J\n\
               ### D-002. \x07\n";
    let found = preview(log, &[], &[]);
    let is_safe = |letter: char| letter == '\n' || !letter.is_control() && letter != '\u{202e}';
    assert!(found.chars().all(is_safe), "{found:?}");
    let expected = [
        "D-001.md: [2JA (",
        "D-002.md: D-002 (",
        r"line 1: \u{1b}[31mIntro\u{202e}",
        "The text of the record starts with all of it: D-001, D-002.",
    ];
    assert_has(&found, &expected);
}

/// A line for each entry, and no work that grows with the square of their number.
#[test]
fn a_log_of_thousands_of_entries_is_read_quickly() {
    let mut log = String::from("# Log\n");
    for number in 0..5_000 {
        let part = if number % 100 == 0 {
            "\n## Open\n\nIntro.\n\n"
        } else {
            ""
        };
        let id = 1_000 + number;
        let _ = match number / 2_500 {
            0 => write!(
                log,
                "{part}### D-{id}. Title {id}\n\nText with `code`.\n\n- item\n\n"
            ),
            _ => writeln!(log, "{part}- **B-{id}. Title {id}.** Text.\n  - more"),
        };
    }
    let started = Instant::now();
    let found = preview(&log, &[], &[]);
    // About a quarter of a second here without optimisation.
    assert!(started.elapsed() < Duration::from_secs(20));
    let expected = [
        "log.md has 5,000 entries",
        "decision, open: 2,500",
        "bug, open: 2,500",
        "  D-3499-title-3499.md: Title 3499 (",
        "  B-5999-title-5999.md: Title 5999 (",
    ];
    assert_has(&found, &expected);
    // The entries, 50 introductions and little else.
    assert!(found.lines().count() < 5_100);
}

#[test]
fn hostile_logs_are_read_quickly() {
    let ids = |number: usize| -> String {
        let ids = 1_000..1_000 + number;
        ids.map(|own| format!("D-{own} ")).collect()
    };
    for log in [
        format!("### D-001. {}", "x ".repeat(500_000)),
        format!("### D-001. a\n{}D-002", "- ".repeat(100_000)),
        format!("{}D-002\n### D-001. a\n", "> ".repeat(100_000)),
        format!("### D-001. {}", "[a](b) ".repeat(100_000)),
        format!("- D-001: {}", "a. b ".repeat(200_000)),
        format!("### D-001. a\n{}", "---\n".repeat(200_000)),
        format!("### D-001. a\n\n{}", "- D-002 [D-002 ".repeat(100_000)),
        format!("### D-001. a\n### {}\n", "[".repeat(300_000)),
        format!("- D-001: {}", "\u{201c} a. b".repeat(500_000)),
        format!("- D-001: a\n- {}{}", "~ ".repeat(250_000), ids(20_000)),
        format!("### D-001. a\n\n{}\n{}", "~ ".repeat(250_000), ids(20_000)),
        format!("### D-001. a\n{}x", "\n".repeat(500_000)),
        format!("### D-001. a\n\n{}", "Date: *x* ".repeat(200_000)),
        format!("## {}\n- D-001: a\n", "Open ".repeat(200_000)),
        format!("## a {}\n### D-001. a\n", "D-003 ".repeat(200_000)),
        format!(
            "### D-001. a\n{}",
            (0..1_000)
                .map(|own| " ".repeat(own) + "- b\n")
                .collect::<String>()
        ),
    ] {
        let found = preview_within(30, &log);
        assert!(found.len() < 2_000, "{found}");
    }
}

#[test]
fn the_help_shows_what_an_entry_is_and_how_to_write() {
    let sandbox = Sandbox::new();
    let run = import(&sandbox, &sandbox.path(""), &["--help"]);
    let expected = [
        "### D-012. Title",
        "- **E-073. Title.** Text",
        "--status",
        "--write",
        "Exit codes: 0",
    ];
    assert_has(&run.stdout, &expected);
}

/// What an entry says about its own status, which may contradict everything else.
mod own_status {
    use super::*;

    /// Every line, and every word of a title, may be one that has a status.
    #[test]
    fn hostile_logs_with_statuses_are_read_quickly() {
        let different: String = (0..100_000).map(|own| format!("Fixed {own}\n")).collect();
        for log in [
            format!("### D-001. a\n\n{}", "Status open ".repeat(100_000)),
            format!("### D-001. a\n\n{}", "Status: open\n".repeat(100_000)),
            format!("### D-001. a\n\n{different}"),
            format!("### D-001. {}", "(open) ".repeat(100_000)),
            format!("- D-001: {}", "open - ".repeat(100_000)),
            format!("### D-001. a\n\n{}", "Status\n\n".repeat(100_000)),
            format!(
                "### D-001. a\n\n| a | Status |\n| - | - |\n{}",
                "| a | open |\n".repeat(50_000)
            ),
            format!("## {}\n### D-001. a\n", "open bugs ".repeat(100_000)),
        ] {
            let found = preview_within(50, &log);
            assert!(found.len() < 12_000, "{found}");
        }
    }

    #[test]
    fn hostile_logs_that_deny_statuses_are_read_quickly() {
        let different: String = (0..2_000).map(|own| format!("Not open {own}. ")).collect();
        for log in [
            "Not open ".repeat(4_000),
            "Not ".repeat(4_000),
            "Not\nopen\n".repeat(2_000),
            different.replace(". ", ".\n"),
            different,
            "`a` <!-- b --> Not open. ".repeat(1_000),
        ] {
            let found = preview_within(25, &format!("### D-001. a\n\n{log}"));
            assert!(found.len() < 12_000, "{found}");
        }
    }

    #[test]
    fn a_line_of_the_entry_decides_before_headings_and_the_option() {
        for line in [
            "Status: Superseded",
            "**Status**: superseded",
            "- **Status:** Superseded.",
            "**Status: superseded**",
            "Status: superseded (2026-05-05)",
        ] {
            for eol in ["\n", "\r\n"] {
                let log = format!(
                    "## Closed\n\n### D-001. A\n\n{line}\n\nWhy.\n\n### D-002. B\n\nWhy.\n\n\
                     ## Notes\n\n### D-003. C\n\n{line}\n"
                );
                let found = preview(&log.replace('\n', eol), &[], &["--status", "withdrawn"]);
                let expected = [
                    "decision, accepted: 1 in docs/decisions\n  D-002-b.md: B (",
                    "decision, superseded: 2 in docs/decisions\n  D-001-a.md: A (",
                    "\n  D-003-c.md: C (",
                ];
                assert_has(&found, &expected);
                assert_lacks(&found, &["says", "withdrawn: "]);
            }
        }
    }

    /// The title has its ID before it, and a list may have it beside that.
    #[test]
    fn a_status_anywhere_in_a_title_is_named() {
        for (entry, says) in [
            ("## D-001. Draft: use X", "Draft: use X"),
            ("### D-001. Rejected: x", "Rejected: x"),
            ("### D-001. Deprecated \u{2013} x", "Deprecated \u{2013} x"),
            ("### [D-001] Rejected: x", "Rejected: x"),
            (
                "### D-001. Use X. RULED, then largely retired by D-052",
                "retired by D-052",
            ),
            ("- **D-001. Draft: use X.** Text", "Draft: use X"),
            (
                "- **D-001. Use X** (High, dropped) Text",
                "(High, dropped) Text",
            ),
            ("- **D-001. Use X** (High, fixed)", "(High, fixed)"),
            (
                "- **D-001. Use X** [High] \u{b7} fixed",
                "[High] \u{b7} fixed",
            ),
            ("- **D-001. Use X** \u{b7} fixed", "fixed"),
        ] {
            let found = preview(&format!("{entry}\n"), &[], &["--status", "accepted"]);
            let expected = [
                "decision, accepted: 1 in",
                &format!("    \"{says}\": D-001\n"),
            ];
            assert_has(&found, &expected);
        }
    }

    /// Each of these counts only where a date would, and a status that is not certain is worse
    /// than none. So nothing decides, but everything is named.
    #[test]
    fn what_does_not_decide_is_named() {
        for (title, text, says) in [
            ("A", "Status: Tentative", "says \"Status: Tentative\""),
            (
                "A",
                "Status: superseded by D-002",
                "says \"Status: superseded by D-002\"",
            ),
            (
                "A",
                "Status: Accepted, but later overturned",
                "says \"Status: Accepted, but later overturned\"",
            ),
            ("A", "- x\n  - Status: open", "says \"Status: open\""),
            (
                "A",
                "Status: open\n\nStatus: withdrawn",
                "says \"Status: open\"",
            ),
            (
                "A",
                "| Status | open |\n| --- | --- |",
                "says \"Status | open\"",
            ),
            ("A [proposed]", "x", "says \"proposed\""),
            ("A is still OPEN", "x", "says \"still OPEN\""),
        ] {
            for (heading, args) in [
                ("## Accepted", &[][..]),
                ("## Notes", &["--status", "accepted"][..]),
            ] {
                let log = format!("{heading}\n\n### D-001. {title}\n\n{text}\n");
                let found = preview(&log, &[], args);
                let more = "These look like another status than the one that the entry gets";
                assert_has(&found, &["decision, accepted: 1 in", says, more]);
            }
            let log = format!("## Notes\n\n### D-001. {title}\n\n{text}\n");
            let found = preview(&log, &[], &[]);
            assert_has(&found, &["decision, no status: 1 in", says]);
        }
    }

    #[test]
    fn what_agrees_or_is_an_example_is_not_named() {
        for (title, text) in [
            ("A [accepted]", "Status: Accepted"),
            ("A", "```\nStatus: open\n```"),
            ("A", "<!-- Status: open -->"),
            ("A", "Accepted on 2026-01-01, after the exit status was 2."),
            ("Keep `OPEN` as it is", "Files stay open."),
        ] {
            let log = format!("## Accepted\n\n### D-001. {title}\n\n{text}\n");
            let found = preview(&log, &[], &[]);
            assert_has(&found, &["decision, accepted: 1 in"]);
            assert_lacks(&found, &["says", "another status"]);
        }
    }

    /// Nothing may be left out, or somebody would take the list for all there is.
    #[test]
    fn many_that_say_the_same_are_all_named() {
        let mut log = "## Notes\n".to_owned();
        for index in 1..=60 {
            let _ = write!(log, "\n### D-{index:03}. A\n\nStatus: Tentative\n");
        }
        let found = preview(&log, &[], &["--status", "accepted"]);
        for index in 1..=60 {
            let id = format!("D-{index:03}");
            assert!(found.matches(&id).count() > 1, "{id} is not in {found}");
        }
    }

    /// Items of a list have their status beside the title most often.
    #[test]
    fn what_stands_beside_the_title_of_an_item_is_named() {
        let log = "# Bugs\n\n## Open\n\n- **B-001. A** (fixed)\n- **B-002. B** text\n\n## Fixed\n\n\
                   - **B-003. C** - WONTFIX: no\n- **B-004. D** [superseded] Because.\n\
                   - **B-005. E.** SUPERSEDED. Why.\n- **B-006. F** \u{2014} SUPERSEDED\n\
                   - **B-007. G.** Fixed in 1.2.\n";
        let found = preview(log, &[], &[]);
        let expected = "Only English words are known:\n    \"(fixed)\": B-001\n    \"WONTFIX: no\": \
                        B-003\n    \"[superseded] Because\": B-004\n    \"SUPERSEDED\": B-005, \
                        B-006\n";
        let groups = ["bug, open: 2 in", "bug, fixed: 5 in"];
        assert_has(&found, &[groups[0], groups[1], expected]);
        assert_eq!(found.matches("B-002").count(), 1, "{found}");
        assert_eq!(found.matches("B-007").count(), 1, "{found}");
    }

    /// Nobody can tell what another language says, so whoever gives a status has to look.
    #[test]
    fn a_log_in_another_language_is_no_silent_agreement() {
        const NOTE: &str = "only English words are known";
        const GIVEN: [&str; 2] = ["--status", "accepted"];
        let log = "## Notizen\n\n### D-001. Größe\n\n**Zustand**: ersetzt\n";
        let found = preview(log, &[], &GIVEN);
        assert_eq!(found.matches(NOTE).count(), 1, "{found}");
        // Once is enough, and it is only about what somebody gives.
        let found = preview(&log.replace("Zustand", "Status"), &[], &GIVEN);
        let expected = "Only English words are known:\n    \"Status: ersetzt\": D-001\n";
        assert_has(&found, &[expected]);
        assert_lacks(&found, &[NOTE]);
        let found = preview(&log.replace("Notizen", "Open"), &[], &[]);
        assert_lacks(&found, &["nglish"]);
    }

    /// Hundreds of things that are all different would bury the rest, but no ID is left out.
    #[test]
    fn a_long_list_of_what_is_said_is_cut_short() {
        let entry = |own| format!("### D-{own:03}. A\n\nStatus: open since {own}\n\n");
        let log = "## Closed\n\n".to_owned() + &(1..=103).map(entry).collect::<String>();
        let found = preview(&log, &[], &[]);
        let expected = "\"Status: open since 100\": D-100\n    and 3 more: D-101, D-102, D-103\n";
        assert_has(&found, &[expected]);
    }

    const GIVEN: [&str; 2] = ["--status", "handled"];
    const LIST: &str = "Only English words are known:\n";

    /// Whoever gives all entries one status has to see each that denies it, wherever it does.
    #[test]
    fn a_sentence_that_denies_a_status_is_quoted_wherever_it_is() {
        const LOW: &str = "Not handled, low priority";
        for (text, says) in [
            ("Text. Not handled, low priority.", LOW),
            ("Text. Not handled, low priority. More.", LOW),
            // What comes before it does not matter.
            ("As in (D-033). Not handled, low priority.", LOW),
            ("**It is `x`.** Not handled, low priority.", LOW),
            ("Text. **Not handled**, low priority.", LOW),
            ("Text (Not handled, low priority). More.", LOW),
            ("Text \u{2014} Not handled, low priority", LOW),
            ("| a | Not handled, low priority |", LOW),
            ("See <!-- x --> Not handled, low priority.", LOW),
            ("<!-- x --> Not handled, low priority.", LOW),
            (
                "<!-- x --> a <!-- Not open --> Not handled, low priority.",
                LOW,
            ),
            ("See [Not handled, low priority](spec.md).", LOW),
            ("It is NOT handled, on purpose.", "NOT handled, on purpose"),
            (
                "Text. Not yet handled, phase 4.",
                "Not yet handled, phase 4",
            ),
            (
                "Text. Not yet\nhandled, phase 4.",
                "Not yet handled, phase 4",
            ),
            // Nor does another status before it.
            ("Handled by hand. Not handled, low priority.", LOW),
            ("The status is open. Not handled, low priority.", LOW),
            // Lines may end anywhere, also in code.
            ("Text goes\non. Not handled, low priority.", LOW),
            ("Text goes on.\r\nNot handled, low priority.\r\nMore.", LOW),
            ("Text goes on. Not\nhandled, low priority.", LOW),
            ("Text goes on. Not\r\nhandled, low priority.", LOW),
            ("> Text goes on. Not\n> handled, low priority.", LOW),
            ("- Text goes on. Not\n  handled, low priority.\n- More", LOW),
            ("Then `git\ncommit` fails. Not handled, low priority.", LOW),
            ("Such as `` ` ``. Not handled, low priority.", LOW),
        ] {
            let found = preview(&format!("### E-001. A\n\n{text}\n"), &[], &GIVEN);
            assert_has(&found, &[&format!("{LIST}    \"{says}\": E-001\n")]);
            assert_has(&found, &["edge-case, handled: 1 in", ", says \""]);
            // An item of a list has its text beside the title.
            if !text.starts_with(['|', '>', '-', '<']) {
                let text = text.replace('\n', "\n  ");
                let found = preview(&format!("- **E-001. A.** {text}\n"), &[], &GIVEN);
                assert_has(&found, &[&format!("    \"{says}\": E-001\n")]);
            }
        }
        // However long the line is.
        let log = format!("### E-001. A\n\n{}Not handled.\n", "Text. ".repeat(1_000));
        let expected = format!("{LIST}    \"Not handled\": E-001\n");
        assert_has(&preview(&log, &[], &GIVEN), &[&expected]);
        // Nor does the end of the title matter, if it is a part of the text.
        let log = "- E-001: An open file. Not handled, low priority.\n";
        assert_has(&preview(log, &[], &GIVEN), &[LOW]);
    }

    #[test]
    fn what_only_looks_as_if_it_denies_a_status_is_not_quoted() {
        for text in [
            "It is not handled on Windows.",
            "It is not yet handled on Windows. It prints `Not yet handled` then.",
            "It prints `Not handled` then.",
            "It prints `error: Not\nhandled` then.",
            "It prints ``a ` Not handled`` then.",
            "Text.\n\n```\nText. Not handled.\n```",
            "> ```\n> Text. Not handled.\n> ```",
            "Text. <!-- Not handled. --> More.",
            "Text. <!-- a\nb. Not handled. --> More.",
            "Not easy, but handled.",
            "Did it? Not\n\nhandled by us.",
            "Does it stay? Not. Handled by hand.",
            "Nothing handled it. Note handled files.",
        ] {
            let found = preview(&format!("### E-001. A\n\n{text}\n"), &[], &GIVEN);
            assert_has(&found, &["edge-case, handled: 1 in"]);
            assert_lacks(&found, &["says", "another status"]);
        }
    }

    /// What agrees with the status in the same line is not shown, so it must not hide this.
    #[test]
    fn a_sentence_that_denies_a_status_is_quoted_beside_one_that_states_it() {
        let log = "### E-001. A\n\n**Windows**: Not handled. **Status**: handled\n\n\
                   ### E-002. B\n\nIn 1.0: Not handled. **Status**: handled (2026-02-01)\n\n\
                   ### E-003. C\n\n| Windows: Not handled | Linux: HANDLED |\n\n\
                   ### E-004. D\n\nText: Not handled. **Status**: open\n";
        let expected = "    \"Not handled\": E-001, E-002\n    \"Not handled | Linux: HANDLED\": \
                        E-003\n    \"Text: Not handled. Status: open\": E-004\n\n";
        assert_has(&preview(log, &[], &GIVEN), &[&format!("{LIST}{expected}")]);
    }

    /// It never says which status it is instead, so somebody has to look.
    #[test]
    fn a_sentence_that_denies_any_status_is_quoted_once_for_each_entry() {
        let log = "## Withdrawn\n\n### D-001. A\n\nText. Not accepted, too slow.\n\n## Accepted\n\n\
                   ### D-002. B\n\n2026-01-01: Not superseded yet. Text. Not decided by us. Not \
                   decided by us.\n\n### D-003. Not open to all. More\n\nStatus: Not accepted, too \
                   slow. Why.\n";
        let expected = "\n    \"Not accepted, too slow\": D-001\n    \"Not decided by us\": \
                        D-002\n    \"2026-01-01: Not superseded yet\": D-002\n    \"Not open to all. \
                        More\": D-003\n    \"Status: Not accepted, too slow. Why\": D-003\n";
        assert_has(&preview(log, &[], &[]), &[expected]);
        let log = "### E-001. A\n\nStatus: Not handled, low priority\n";
        let expected = format!("{LIST}    \"Status: Not handled, low priority\": E-001\n\n");
        assert_has(&preview(log, &[], &GIVEN), &[&expected]);
    }

    /// A type may have a status that starts with "Not" itself, and any other word for one.
    #[test]
    fn a_sentence_that_denies_a_status_may_name_one_of_the_type() {
        let config = "version = 1\n[records.edge-case]\nprefix = \"E\"\nopen = [\"open\"]\n\
                      active = [\"not-planned\", \"live\"]\nretired = [\"noted\"]\n";
        let log = "### E-001. A\n\nText. Not live.\n\n### E-002. B\n\nText. Not planned.\n\n\
                   ### E-003. C (Not planned)\n\nText.\n\n### E-004. D\n\nText. Noted by us.\n";
        for (status, expected) in [
            (
                "live",
                "    \"Not live\": E-001\n    \"Not planned\": E-002, E-003\n\n",
            ),
            ("not-planned", "    \"Not live\": E-001\n\n"),
        ] {
            let config = [("loadline.toml", config)];
            let found = preview(log, &config, &["--status", status]);
            assert_has(&found, &[&format!("{LIST}{expected}")]);
        }
    }

    /// With hundreds of them, somebody needs all the names, and only once.
    #[test]
    fn every_entry_that_denies_its_status_is_named() {
        let mut log = String::new();
        for index in 1..=300 {
            let _ = write!(
                log,
                "### E-{index:04}. A\n\nText. Not handled, no plan to.\n\n"
            );
        }
        // Too many that are all different to show each, and others that are less sure.
        for index in 301..=420 {
            let _ = write!(
                log,
                "### E-{index:04}. A\n\nStatus: since {index}\n\nText. Not handled in {index}. Not \
                 fixed in {index}.\n\n"
            );
        }
        let found = preview(&log, &[], &GIVEN);
        let list = found.split_once(LIST).unwrap().1;
        let list = list.split_once("\n\n").unwrap().0;
        assert_eq!(list.lines().count(), 101, "{list}");
        let first = list.lines().next().unwrap();
        assert!(first.starts_with("    \"Not handled, no plan to\": E-0001, E-0002,"));
        assert!(first.ends_with(", E-0300"), "{first}");
        let last = list.lines().last().unwrap();
        assert!(
            last.starts_with("    and 261 more: E-0350, E-0351,"),
            "{last}"
        );
        for index in 350..=420 {
            assert_eq!(last.matches(&format!("E-{index:04}")).count(), 1, "{last}");
        }
        let is_shown = |own: &str| own.starts_with("    \"Not ");
        assert_eq!(list.lines().filter(|own| is_shown(own)).count(), 100);
    }

    #[test]
    fn a_heading_may_have_a_noun_a_number_or_a_date() {
        for (heading, status) in [
            ("Fixed bugs", "fixed"),
            ("Open issues", "open"),
            ("Fixed (2026)", "fixed"),
            ("Fixed bugs (2026-01-07)", "fixed"),
            ("OPEN (3)", "open"),
        ] {
            let found = preview(&format!("## {heading}\n### B-001. A\n"), &[], &[]);
            assert_has(&found, &[&format!("bug, {status}: 1 in docs/bugs")]);
            assert_lacks(&found, &["To settle"]);
        }
    }

    /// The nearest heading may take back what one above it says.
    #[test]
    fn any_other_heading_gives_none_and_is_quoted() {
        for heading in [
            "Fixed in part",
            "Fixed (mostly)",
            "Not fixed",
            "Fixed bugs and ideas",
            "Fixed bug reports",
            "Bugs",
        ] {
            let found = preview(&format!("# Log\n\n## {heading}\n### B-001. A\n"), &[], &[]);
            let expected = format!(
                "1 entry has no status, because the heading \"## {heading}\" on line 3 gives none. \
                 A heading gives one if it is a status of the type, alone or before a word such as \
                 `bugs`"
            );
            assert_has(&found, &["bug, no status: 1 in", &expected]);
        }
    }
}

/// An ID needs three digits, so nothing in the config helps with these.
#[test]
fn an_id_with_too_few_digits_has_a_way_out() {
    let sandbox = Sandbox::new();
    let log = "# Known issues\n\n## Open\n\n### KI-1: Crash\n\n### KI-2: Hang\n";
    let repo = repo_with(&sandbox, log, &[]);
    let expected = [
        "Line 5 starts with KI-1, but an ID has 3 or more digits.",
        "write them as `KI-001` in the log and wherever something cites them",
    ];
    assert_failure(&import(&sandbox, &repo, &["log.md"]), &expected);
    // Then it is like any other.
    write(&repo, "log.md", log.replace("KI-", "KI-00"));
    let run = import(&sandbox, &repo, &["log.md"]);
    assert_failure(&run, &["prefix = \"KI\"\n"]);
}

/// The statuses that the log uses belong to the type, each where it is right.
#[test]
fn the_type_that_is_offered_has_the_statuses_of_the_log() {
    let sandbox = Sandbox::new();
    let repo = repo_with(&sandbox, "", &[]);
    let headings = [
        "Draft",
        "Mitigated",
        "Obsolete",
        "Abandoned",
        "Closed",
        "Notes",
    ];
    let log = |prefix: &str| {
        let entries = headings.iter().enumerate().map(|(index, own)| {
            let status = if *own == "Notes" {
                "Status: Reverted"
            } else {
                ""
            };
            format!("## {own}\n\n### {prefix}-00{index}: A\n\n{status}\n\n")
        });
        entries.collect::<String>()
    };
    for (prefix, expected) in [
        (
            "ADR",
            "     [records.adr]\n     prefix = \"ADR\"\n     folder = \"docs/adr\"\n     open = \
             [\"proposed\", \"draft\"]\n     active = [\"accepted\", \"mitigated\"]\n     retired = \
             [\"superseded\", \"deprecated\", \"rejected\", \"obsolete\", \"abandoned\", \"reverted\", \
             \"closed\"]\n",
        ),
        // Here, a bug that is closed counts as fixed (D-039).
        (
            "BUG",
            "     [records.bug]\n     prefix = \"BUG\"\n     open = [\"open\", \"draft\"]\n     \
             active = [\"mitigated\"]\n     retired = [\"fixed\", \"wontfix\", \"obsolete\", \
             \"abandoned\", \"reverted\"]\n",
        ),
    ] {
        write(&repo, "log.md", log(prefix));
        let run = import(&sandbox, &repo, &["log.md"]);
        assert_failure(&run, &[expected]);
    }
}

/// Another type gets the prefix, so that nothing that is there changes its meaning.
#[test]
fn a_type_that_is_in_use_keeps_its_prefix() {
    let sandbox = Sandbox::new();
    let own_type = "     [records.bug-2]\n     prefix = \"BUG\"\n     folder = \"docs/bug-2\"\n";
    let changed = "     [records.bug]\n     prefix = \"BUG\"\n";
    let record = "---\nid: B-001\ntitle: A\nstatus: open\n---\n";
    for (path, text, expected) in [
        ("docs/bugs/B-001-a.md", record, own_type),
        ("docs/bugs.md", "## Open\n\n### B-001. A\n", own_type),
        // This only mentions one.
        ("docs/bugs.md", "See B-001.\n", changed),
    ] {
        let more = [(path, text), ("loadline.toml", "version = 1\n[records]\n")];
        let log = "## Open\n\n### BUG-001. A\n\n### BUG-002. B\n\n### RFC-2119. C\n";
        let repo = repo_with(&sandbox, log, &more);
        let run = import(&sandbox, &repo, &["log.md"]);
        assert_failure(&run, &[expected]);
        // One heading alone is no log.
        assert_lacks(&run.stderr, &["prefix = \"RFC\""]);
        std::fs::remove_dir_all(repo).unwrap();
    }
}

/// A year is in no record, so whoever deletes the log should know.
#[test]
fn a_status_with_brackets_is_named_among_what_is_in_no_record() {
    let found = preview(
        "# Bugs\n\n## Fixed (2026)\n\n### B-001. A\n\n## Open\n",
        &[],
        &[],
    );
    let expected = "In no record, so only in the log:\n  line 3: ## Fixed (2026)\n\n";
    assert_has(&found, &[expected, "(lines 1, 7)"]);
}

/// Neither a standard nor a ticket is an entry of anybody.
#[test]
fn no_type_is_offered_for_what_only_looks_like_an_id() {
    let sandbox = Sandbox::new();
    let repo = repo_with(&sandbox, "", &[]);
    for log in [
        "We do JIRA-123 first, as in RFC-2119.\n",
        "### CVE-2026-1234 is fixed\n",
        "### UTF-8 everywhere\n",
    ] {
        write(&repo, "log.md", log);
        let run = import(&sandbox, &repo, &["log.md"]);
        assert_eq!(run.code, Some(2), "{run:?}");
        assert_lacks(&run.stderr, &["prefix = ", "or more digits. If these"]);
    }
}
