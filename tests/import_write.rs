//! What `loadline import --write` makes of a log, in temporary repositories.

mod common;

use std::collections::BTreeMap;
use std::fmt::Write;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, Instant};

use common::{Run, Sandbox, assert_failure, check, logs, run, write};

const TABLE: &str = "version = 1\n[records]\n";
const LOG: &str = "docs/log.md";

fn import(sandbox: &Sandbox, repo: &Path, args: &[&str]) -> Run {
    run(&mut sandbox.loadline(repo, &[&["import", LOG], args].concat()))
}

/// A repository with a log in `docs`.
fn repo_with(sandbox: &Sandbox, log: &str, more: &[(&str, &str)]) -> PathBuf {
    let repo = sandbox.repo("repo");
    write(&repo, LOG, log);
    for (path, text) in more {
        write(&repo, path, text);
    }
    repo
}

/// Writes the records of a log, about which `check` must have nothing new to say.
#[track_caller]
fn written(sandbox: &Sandbox, repo: &Path, args: &[&str]) -> String {
    let log = fs::read(repo.join(LOG)).unwrap();
    let run = import(sandbox, repo, &[args, &["--write"]].concat());
    assert_eq!((run.code, run.stderr.as_str()), (Some(0), ""), "{run:?}");
    assert_eq!(fs::read(repo.join(LOG)).unwrap(), log);
    run.stdout
}

/// Every file but those of Git, with its contents.
fn snapshot(repo: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut found = BTreeMap::new();
    let mut folders = vec![repo.to_owned()];
    while let Some(folder) = folders.pop() {
        for entry in fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            if path.symlink_metadata().unwrap().is_dir() {
                if path.file_name().unwrap() != ".git" {
                    // An empty one counts too.
                    found.insert(path.clone(), Vec::new());
                    folders.push(path);
                }
            } else {
                found.insert(path.clone(), fs::read(path).unwrap_or_default());
            }
        }
    }
    found
}

/// Asserts that this fails with each of these, and changes nothing.
#[track_caller]
fn assert_refused(sandbox: &Sandbox, repo: &Path, args: &[&str], expected: &[&str]) {
    let before = snapshot(repo);
    let run = import(sandbox, repo, &[args, &["--write"]].concat());
    assert_failure(&run, expected);
    assert!(snapshot(repo) == before, "{run:?}");
}

/// Runs `loadline init`, which must succeed, and returns what it says.
#[track_caller]
fn init(sandbox: &Sandbox, repo: &Path) -> String {
    let run = run(&mut sandbox.loadline(repo, &["init"]));
    assert_eq!((run.code, run.stderr.as_str()), (Some(0), ""), "{run:?}");
    run.stdout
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

fn read(repo: &Path, path: &str) -> String {
    fs::read_to_string(repo.join(path)).unwrap()
}

#[test]
fn every_entry_becomes_a_file_with_its_text() {
    let log = "# Log\n\n## Closed\n\n### D-001. Use: `Git`\n\nWhy.  \n\n\n- **Date**: 2026-12-24\n\n---\n\n\
               ### B-002. Crash\n\n## Open\n\n### B-003. Hang\nLine\n";
    let sandbox = Sandbox::new();
    let repo = repo_with(&sandbox, log, &[("loadline.toml", TABLE)]);
    let expected = "\
3 records from docs/log.md written:
  decision, accepted: 1 in docs/decisions
  bug, open: 1 in docs/bugs
  bug, fixed: 1 in docs/bugs

The headings of the log and its sections, and what separates entries, are in no record either \
                    (lines 1, 3, 12, 16).

What to do next:
1. Look at the records, then delete docs/log.md. It has not changed, so its IDs are in two places \
                    until then, and what is in no record would be lost. Links to it lead nowhere \
                    from then on. `git grep --untracked -nF log.md` finds what mentions it, and \
                    `loadline check` names those in records, entry files and Markdown files with \
                    a limit.
2. Run `loadline check`, and commit the new files. They have no `paths`, so `loadline context` \
                    finds each only for files that cite its ID. For others, add some to its \
                    frontmatter.
";
    assert_eq!(written(&sandbox, &repo, &[]), expected);
    assert_eq!(
        read(&repo, "docs/decisions/D-001-use-git.md"),
        "---\nid: D-001\ntitle: \"Use: `Git`\"\nstatus: accepted\ndate: 2026-12-24\n---\n\nWhy.  \n\n\n\
         - **Date**: 2026-12-24\n"
    );
    assert_eq!(
        read(&repo, "docs/bugs/B-002-crash.md"),
        "---\nid: B-002\ntitle: Crash\nstatus: fixed\n---\n"
    );
    assert_eq!(
        read(&repo, "docs/bugs/B-003-hang.md"),
        "---\nid: B-003\ntitle: Hang\nstatus: open\n---\n\nLine\n"
    );
    fs::remove_file(repo.join(LOG)).unwrap();
    assert_eq!(check(&sandbox, &repo).code, Some(0));
}

/// The log may come from two systems. Only what is new gets one kind of line ending.
#[test]
fn line_endings_stay_as_they_are() {
    let log = "## Closed\n\n### D-001. A\r\n\r\na\r\nb\nc\r\n\r\n### D-002. B\n\na\nb\r\n\n### D-003. C\r\n\n";
    let sandbox = Sandbox::new();
    let repo = repo_with(&sandbox, log, &[]);
    written(&sandbox, &repo, &[]);
    let fields =
        |id: &str, title: &str| format!("---\nid: {id}\ntitle: {title}\nstatus: accepted\n---\n");
    for (path, expected) in [
        (
            "docs/decisions/D-001-a.md",
            (fields("D-001", "A") + "\n").replace('\n', "\r\n") + "a\r\nb\nc\r\n",
        ),
        (
            "docs/decisions/D-002-b.md",
            fields("D-002", "B") + "\na\nb\r\n",
        ),
        // Like the first line of the log.
        ("docs/decisions/D-003-c.md", fields("D-003", "C")),
    ] {
        assert_eq!(read(&repo, path), expected, "{path}");
    }
}

/// Links are correct if `check` finds none that is broken once the log is gone.
#[test]
fn links_lead_where_they_led_before() {
    let log = "[spec]: spec.md \"The spec\"\n\n## Closed\n\n### D-001. A\n\n\
               [a](spec.md#x), ![b](img/b%20c.png), [c][spec], [d](../src/a.rs), [e](#d-002-b),\n\
               [f](log.md#d-002), `[g](spec.md)` and [h](https://example.com/spec.md).\n\n\
               ### D-002. B\n\nSee [a](#d-001-a).\n";
    let sandbox = Sandbox::new();
    let more = [
        ("loadline.toml", TABLE),
        ("docs/spec.md", "# X\n"),
        ("docs/img/b c.png", "x"),
        ("src/a.rs", ""),
    ];
    let repo = repo_with(&sandbox, log, &more);
    let preview = import(&sandbox, &repo, &[]).stdout;
    let text = written(&sandbox, &repo, &[]);
    let corrections = "\
Links are relative to the log, so these are corrected for the records:
  spec.md#x becomes ../spec.md#x
  img/b%20c.png becomes ../img/b%20c.png
  spec.md becomes ../spec.md
  ../src/a.rs becomes ../../src/a.rs
  #d-002-b becomes D-002-b.md
  log.md#d-002 becomes D-002-b.md
  #d-001-a becomes D-001-a.md
";
    // Nothing about the result is a surprise.
    assert_has(&preview, &[corrections, "D-001 ([spec])"]);
    assert_has(&text, &[corrections, "D-001 ([spec])"]);
    let record = read(&repo, "docs/decisions/D-001-a.md");
    let expected = "\n\n[a](../spec.md#x), ![b](../img/b%20c.png), [c][spec], [d](../../src/a.rs), \
                    [e](D-002-b.md),\n[f](D-002-b.md), `[g](spec.md)` and \
                    [h](https://example.com/spec.md).\n\n[spec]: ../spec.md \"The spec\"\n";
    assert!(record.ends_with(expected), "{record}");
    fs::remove_file(repo.join(LOG)).unwrap();
    let run = check(&sandbox, &repo);
    assert_eq!((run.code, run.stderr.as_str()), (Some(0), ""), "{run:?}");
    assert_lacks(&run.stdout, &["warning"]);
}

/// Many links that are corrected in the same way share a line, and the rest are counted.
#[test]
fn hundreds_of_corrections_do_not_bury_the_rest() {
    let mut log = "## Closed\n".to_owned();
    for number in 100..400 {
        let _ = write!(
            log,
            "### D-{number}. A\n\n[a](spec.md) [b](b{number}.md) [c](#top)\n\n"
        );
    }
    let sandbox = Sandbox::new();
    let repo = repo_with(&sandbox, &log, &[]);
    let text = import(&sandbox, &repo, &[]).stdout;
    let expected = [
        "\n  spec.md becomes ../spec.md (300 times)\n",
        "\n  and 272 more, 900 links in all\n",
        "once it is gone: D-100 (#top), D-101 (#top)",
        "D-119 (#top) and 280 more.\n",
    ];
    assert_has(&text, &expected);
}

#[test]
fn running_it_twice_changes_nothing() {
    let log = "## Closed\n\n### D-001. A\n\n[a](#d-002) [b](b.md)\n\n### D-002. B\n";
    let sandbox = Sandbox::new();
    let repo = repo_with(&sandbox, log, &[]);
    written(&sandbox, &repo, &[]);
    // What somebody adds to a record is not in the log, and Git may change line endings.
    let path = "docs/decisions/D-001-a.md";
    let own = read(&repo, path);
    let own = own.replace("status: accepted", "status: superseded\npaths: src");
    let own = own
        .replace("title: A", "title: Another")
        .replace('\n', "\r\n");
    write(&repo, path, own);
    let before = snapshot(&repo);
    let expected = "All 2 entries of docs/log.md are records already, with the same text. There was \
                    nothing to write.\n";
    assert_eq!(written(&sandbox, &repo, &[]), expected);
    let preview = import(&sandbox, &repo, &[]);
    let expected = "docs/log.md has 2 entries, which are all records already. Nothing was written.";
    assert_has(&preview.stdout, &[expected, "There is nothing to write."]);
    assert!(snapshot(&repo) == before);

    // A new entry is the only one that is written.
    let more = "\n### D-003. C\n\nSee [a](#d-001).\n";
    write(&repo, LOG, log.to_owned() + more);
    let preview = import(&sandbox, &repo, &[]).stdout;
    let expected = [
        "docs/log.md has 3 entries, of which 1 would become a record. Nothing was written.",
        "2 entries are records already, with the same text, and stay as they are: D-001, D-002.",
    ];
    assert_has(&preview, &expected);
    let text = written(&sandbox, &repo, &[]);
    assert_has(&text, &["1 record from docs/log.md written:", expected[1]]);
    let mut after = snapshot(&repo);
    let new = after
        .remove(&repo.join("docs/decisions/D-003-c.md"))
        .unwrap();
    assert!(
        String::from_utf8(new)
            .unwrap()
            .ends_with("See [a](D-001-a.md).\n")
    );
    after.remove(&repo.join(LOG));
    let mut before = before;
    before.remove(&repo.join(LOG));
    assert!(after == before);
}

#[test]
fn one_entry_that_is_a_record_already_stays_as_it_is() {
    let log = "## Accepted\n\n### D-001. A\n\na\n";
    let sandbox = Sandbox::new();
    let repo = repo_with(&sandbox, log, &[]);
    written(&sandbox, &repo, &[]);
    write(&repo, LOG, log.to_owned() + "\n### D-002. B\n\nb\n");
    let expected = "1 entry is a record already, with the same text, and stays as it is: D-001.";
    assert_has(&written(&sandbox, &repo, &[]), &[expected]);
}

/// Up to 0.4.1, a record kept the blank lines and the tables of the log. It is the same
/// record, so nothing writes it again.
#[test]
fn a_record_of_an_older_version_stays_as_it_is() {
    let log = "[r]: r.md\n\n## Accepted\n\n- **D-001. A.** a [r]\n  - b\n\n  [s]: s.md\n\n\
               ### D-002. B\n\n| a         |\n| --------- |\n| [b](c.md) |\n";
    let new = [
        (
            "docs/decisions/D-001-a.md",
            "a [r]\n\n- b\n\n[s]: ../s.md\n[r]: ../r.md\n",
        ),
        (
            "docs/decisions/D-002-b.md",
            "| a            |\n| ------------ |\n| [b](../c.md) |\n",
        ),
    ];
    let older = [
        "a [r]\n- b\n\n[s]: ../s.md\n\n[r]: ../r.md\n",
        "| a         |\n| --------- |\n| [b](../c.md) |\n",
    ];
    let sandbox = Sandbox::new();
    let repo = repo_with(&sandbox, log, &[]);
    written(&sandbox, &repo, &[]);
    let nothing = "There was nothing to write.";
    assert_has(&written(&sandbox, &repo, &[]), &[nothing]);
    for ((path, new), older) in new.into_iter().zip(older) {
        let own = read(&repo, path);
        assert!(own.ends_with(&format!("---\n\n{new}")), "{own}");
        write(&repo, path, own.replace(new, older));
    }
    let before = snapshot(&repo);
    assert_has(&written(&sandbox, &repo, &[]), &[nothing]);
    assert!(snapshot(&repo) == before);

    // Any other text is still a clash.
    let (path, _) = new[0];
    write(&repo, path, read(&repo, path).replace("- b", "\n- b"));
    let expected = "D-001 on line 5 is the ID of docs/decisions/D-001-a.md already.";
    assert_refused(&sandbox, &repo, &[], &[expected]);
}

/// A record that somebody renamed or moved is still the one with the ID.
#[test]
fn a_record_that_was_renamed_is_still_the_same() {
    let log = "## Closed\n\n### D-001. A\n\n[b](b.md)\n";
    let sandbox = Sandbox::new();
    let repo = repo_with(&sandbox, log, &[]);
    written(&sandbox, &repo, &[]);
    let folder = repo.join("docs/decisions");
    fs::rename(folder.join("D-001-a.md"), folder.join("D-001-other.md")).unwrap();
    assert_has(&written(&sandbox, &repo, &[]), &["is a record already"]);

    // Links lead to the name that it has now.
    write(
        &repo,
        LOG,
        log.to_owned() + "\n### D-002. B\n\n[a](#d-001-a)\n",
    );
    written(&sandbox, &repo, &[]);
    let new = read(&repo, "docs/decisions/D-002-b.md");
    assert!(new.ends_with("[a](D-001-other.md)\n"), "{new}");
}

#[test]
fn a_record_with_another_text_is_a_clash() {
    let log = "## Closed\n\n### D-001. A\n\nText.\n\n### D-002. B\n";
    let sandbox = Sandbox::new();
    let repo = repo_with(&sandbox, log, &[]);
    written(&sandbox, &repo, &[]);
    write(
        &repo,
        LOG,
        log.replace("Text.", "Other text.") + "\n### D-003. C\n",
    );
    let expected = "D-001 on line 3 is the ID of docs/decisions/D-001-a.md already. If it was \
                    imported before, that file has all of its text, and only the file has changed \
                    since, remove the entry from the log. If the log is right, remove that file. If \
                    they are different things, give the entry another ID in the log, and correct \
                    what cites it.";
    assert_has(&import(&sandbox, &repo, &[]).stdout, &[expected]);
    assert_refused(&sandbox, &repo, &[], &["nothing was written", expected]);
    // If the log is right, the second way out that it names works.
    let old = read(&repo, "docs/decisions/D-001-a.md");
    fs::remove_file(repo.join("docs/decisions/D-001-a.md")).unwrap();
    assert_has(
        &written(&sandbox, &repo, &[]),
        &["2 records from docs/log.md"],
    );
    assert_ne!(read(&repo, "docs/decisions/D-001-a.md"), old);
}

/// The next steps ask for this: backticks around an ID that only looks like a citation.
#[test]
fn a_record_that_was_corrected_after_the_import_can_leave_the_log() {
    let log = "## Closed\n\n### D-001. A\n\nLike D-099.\n\n";
    let sandbox = Sandbox::new();
    let repo = repo_with(&sandbox, log, &[]);
    written(&sandbox, &repo, &[]);
    let path = "docs/decisions/D-001-a.md";
    let corrected = read(&repo, path).replace("D-099", "`D-099`");
    write(&repo, path, &corrected);
    let more = "### D-002. B\n\nSee [a](#d-001-a).\n";
    write(&repo, LOG, log.to_owned() + more);
    let expected = "only the file has changed since, remove the entry from the log.";
    assert_refused(&sandbox, &repo, &[], &[expected]);
    write(&repo, LOG, "## Closed\n\n".to_owned() + more);
    assert_has(&written(&sandbox, &repo, &[]), &["1 record from"]);
    assert_eq!(read(&repo, path), corrected);
    let new = read(&repo, "docs/decisions/D-002-b.md");
    assert!(new.ends_with("See [a](D-001-a.md).\n"), "{new}");
}

/// Only one of these is what the entry became, and nobody can tell which.
#[test]
fn an_id_that_two_files_or_two_entries_have_is_a_clash() {
    let log = "## Closed\n\n### D-001. A\n\nText.\n";
    let sandbox = Sandbox::new();
    let repo = repo_with(&sandbox, log, &[]);
    written(&sandbox, &repo, &[]);
    let own = read(&repo, "docs/decisions/D-001-a.md");
    write(&repo, "docs/decisions/D-001-b.md", own);
    assert_refused(&sandbox, &repo, &[], &["D-001 on line 3 is the ID of"]);
    fs::remove_file(repo.join("docs/decisions/D-001-b.md")).unwrap();

    write(&repo, LOG, log.to_owned() + "\n### D-001. A\n\nText.\n");
    let expected = "D-001 on line 7 is on line 3 too.";
    assert_refused(&sandbox, &repo, &[], &[expected]);
}

/// Such a log has only one line by most counts.
#[test]
fn lines_that_end_with_a_carriage_return_alone_are_read_too() {
    for (log, folder) in [
        (
            "## Closed\n\n### D-001. A\n\nText.\n\n### D-002. B\n\nMore.\n",
            "all",
        ),
        (
            "## Closed\r\n\r\n### D-001. A\r\n\r\nText.\n\n### D-002. B\r\r\nMore.\r",
            "mixed",
        ),
    ] {
        let log = if folder == "all" {
            log.replace('\n', "\r")
        } else {
            log.to_owned()
        };
        let sandbox = Sandbox::new();
        let repo = repo_with(&sandbox, &log, &[]);
        assert_has(&written(&sandbox, &repo, &[]), &["2 records"]);
        assert_has(&written(&sandbox, &repo, &[]), &["All 2 entries"]);
        write(&repo, LOG, log.replace("D-002", "D-001"));
        assert_refused(&sandbox, &repo, &[], &["too. Give one of them another ID"]);
    }
}

#[test]
fn nothing_is_written_until_everything_is_settled() {
    let log = "### D-001. A\n\n### D-002. B\n\n### D-002. C\n\n### B-001. D\n";
    let sandbox = Sandbox::new();
    let more = [("docs/bugs/B-001-d.md/x", "")];
    let repo = repo_with(&sandbox, log, &more);
    let expected = [
        "nothing was written, because this has to be settled in docs/log.md first:",
        "4 entries have no status",
        "D-002 on line 5 is on line 3 too. Give one of them another ID",
        "B-001 on line 7 would become docs/bugs/B-001-d.md, but it is a folder. Move or correct",
        "Without a status: D-001 on line 1, D-002 on line 3, D-002 on line 5, B-001 on line 7.",
    ];
    assert_refused(&sandbox, &repo, &[], &expected);
    // Everything else is right, so one alone is enough to stop it.
    write(&repo, LOG, log.replace("### D-002. C", "### D-003. C"));
    let args = ["--status", "open"];
    assert_refused(&sandbox, &repo, &args, &["B-001 on line 7 would become"]);
    fs::remove_dir_all(repo.join("docs/bugs")).unwrap();
    written(&sandbox, &repo, &args);
}

/// Hundreds of mistakes would push the first line off the screen.
#[test]
fn a_long_list_of_what_to_settle_is_cut_short() {
    let log = "## Closed\n".to_owned() + &"### D-001. A\n".repeat(100);
    let sandbox = Sandbox::new();
    let repo = repo_with(&sandbox, &log, &[]);
    let expected = "And 79 more, which the same command without --write lists.";
    assert_refused(&sandbox, &repo, &[], &[expected]);
    let run = import(&sandbox, &repo, &["--write"]);
    assert_eq!(run.stderr.lines().count(), 22, "{run:?}");
}

#[test]
fn text_that_belongs_to_no_entry_does_not_stop_it() {
    let log = "Intro.\n\n## Closed\n\n### D-001. A\n\n### Notes\n\nMore.\n";
    let sandbox = Sandbox::new();
    let repo = repo_with(&sandbox, log, &[]);
    let expected = "In no record, so only in the log:\n  line 1: Intro.\n";
    assert_has(&written(&sandbox, &repo, &[]), &[expected]);
}

/// The next step is to delete the log, so nothing may be missing in silence.
#[test]
fn text_that_markdown_reads_as_a_heading_is_named_before_the_log_goes() {
    let log = "## Closed\n\n### D-001. A\n\nWhy we\nchose it.\n---\n";
    let sandbox = Sandbox::new();
    let repo = repo_with(&sandbox, log, &[]);
    let expected = [
        "  lines 5-7, read as a heading: Why we\n",
        "A blank line above that line makes it text again.",
        "what is in no record would be lost",
    ];
    assert_has(&written(&sandbox, &repo, &[]), &expected);
    // The way out works for whoever sees this only now, too.
    write(&repo, LOG, log.replace("\n---", "\n\n---"));
    let expected = "If the log is right, remove that file.";
    assert_refused(&sandbox, &repo, &[], &[expected]);
    let path = "docs/decisions/D-001-a.md";
    fs::remove_file(repo.join(path)).unwrap();
    written(&sandbox, &repo, &[]);
    assert!(read(&repo, path).ends_with("Why we\nchose it.\n"));
}

/// Text that was meant to be separated from the next entry can look like an entry or a
/// status, which would make a false record, or give a false status to all that follow.
mod underlined {
    use super::*;

    const ENTRY: &str = "D-002 replaced this.\n---\n";
    const REAL: &str = "\n### D-002. Use make\n\nMore.\n";

    /// The log with a blank line above a line.
    fn as_text(log: &str, line: usize) -> String {
        let mut lines: Vec<_> = log.split('\n').collect();
        lines.insert(line - 1, "");
        lines.join("\n")
    }

    /// The log with these marks before a line, and without the next one.
    fn with_marks(log: &str, line: usize, marks: &str) -> String {
        let mut lines: Vec<_> = log.split('\n').collect();
        let marked = format!("{marks} {}", lines[line - 1]);
        lines[line - 1] = &marked;
        lines.remove(line);
        lines.join("\n")
    }

    /// Asserts that this alone has to be settled, for the preview too, and returns the
    /// preview.
    #[track_caller]
    fn assert_only(sandbox: &Sandbox, repo: &Path, args: &[&str], expected: &str) -> String {
        let run = import(sandbox, repo, args);
        assert_eq!((run.code, run.stderr.as_str()), (Some(0), ""), "{run:?}");
        let first = "To settle before it can be split:\n  ";
        assert_has(&run.stdout, &[&format!("{first}{expected}\n\n")]);
        assert_lacks(&run.stdout, &["To write the", "There is nothing"]);
        let only = format!("settled in {LOG} first:\n  {expected}\n");
        assert_refused(sandbox, repo, args, &[&only]);
        run.stdout
    }

    #[test]
    fn text_that_looks_like_an_entry_is_settled_first() {
        let expected = "The text on line 7 starts with \"D-002 replaced this.\" and would be an entry, \
                        but only because line 8 below it makes it a heading. Other entries, such as \
                        the one on line 3, start with `###`. If it is text, put a blank line above \
                        line 8. If it is an entry, write it on one line with `### ` before it, and \
                        remove line 8.";
        let start = format!("## Closed\n\n### D-001. Use Git\n\nText.\n\n{ENTRY}");
        // The entry that has the ID comes at once, later, or not at all.
        for rest in [REAL, &format!("\n### D-003. C\n\n[a](#d-002)\n{REAL}"), ""] {
            let sandbox = Sandbox::new();
            let log = format!("{start}{rest}");
            let repo = repo_with(&sandbox, &log, &[]);
            let found = assert_only(&sandbox, &repo, &[], expected);
            if rest.contains("D-003") {
                assert_has(&found, &["#d-002 becomes D-002-use-make.md"]);
            }

            write(&repo, LOG, as_text(&log, 8));
            written(&sandbox, &repo, &[]);
            let first = read(&repo, "docs/decisions/D-001-use-git.md");
            assert!(
                first.ends_with("\n\nText.\n\nD-002 replaced this.\n"),
                "{first}"
            );
            let second = repo.join("docs/decisions/D-002-use-make.md");
            assert_eq!(second.exists(), !rest.is_empty());
            fs::remove_dir_all(repo.join("docs/decisions")).unwrap();

            write(&repo, LOG, with_marks(&log, 7, "###"));
            if rest.is_empty() {
                written(&sandbox, &repo, &[]);
                let second = read(&repo, "docs/decisions/D-002-replaced-this.md");
                assert_has(&second, &["title: replaced this\nstatus: accepted\n"]);
            } else {
                // Now they really have the same ID.
                assert_refused(&sandbox, &repo, &[], &["is on line 7 too."]);
            }
        }
    }

    #[test]
    fn text_below_items_that_looks_like_an_entry_is_settled_first() {
        let log = "## Closed\n\n- **D-001. A.** Text\n\nD-002 replaced\nthis.\n---\n\nMore.\n\n- \
                   **D-003. B.** Text\n";
        let sandbox = Sandbox::new();
        let repo = repo_with(&sandbox, log, &[]);
        let expected = "The text on lines 5-6 starts with \"D-002 replaced\" and would be an entry, \
                        but only because line 7 below it makes it a heading. Other entries, such as \
                        the one on line 3, are items of a list. If it is text, put a blank line above \
                        line 7. If it is an entry, write it on one line with `- ` before it, remove \
                        line 7, and put two spaces before each line of its text.";
        assert_only(&sandbox, &repo, &[], expected);
        write(&repo, LOG, as_text(log, 7));
        let text = written(&sandbox, &repo, &[]);
        assert_has(&text, &["2 records", "  lines 5-6: D-002 replaced\n"]);
        fs::remove_dir_all(repo.join("docs/decisions")).unwrap();
        let one_line = log.replace("replaced\nthis", "replaced this");
        let one_line = one_line.replace("More.", "  More.");
        write(&repo, LOG, with_marks(&one_line, 5, "-"));
        assert_has(&written(&sandbox, &repo, &[]), &["3 records"]);
        let second = read(&repo, "docs/decisions/D-002-replaced-this.md");
        assert!(second.ends_with("---\n\nMore.\n"), "{second}");
    }

    #[test]
    fn text_that_looks_like_a_status_is_settled_first() {
        // The status is one that the others have, or not.
        for (id, own, status) in [("B", "bugs", "fixed"), ("D", "decisions", "withdrawn")] {
            let log = format!(
                "## Open\n\n### {id}-001. A\n\nText.\n\nFixed\n---\n\n### {id}-002. B\n\n## \
                 {status}\n\n### {id}-003. C\n"
            );
            let sandbox = Sandbox::new();
            let repo = repo_with(&sandbox, &log, &[]);
            let expected = "The text on line 7 starts with \"Fixed\" and would be the status of what \
                            is below it, but only because line 8 below it makes it a heading. Other \
                            statuses, such as the one on line 1, start with `##`. If it is text, put \
                            a blank line above line 8. If it is a status, write it on one line with \
                            `## ` before it, and remove line 8.";
            assert_only(&sandbox, &repo, &[], expected);
            // One that is wrong for this type may be right without the text.
            assert_only(&sandbox, &repo, &["--status", "handled"], expected);

            write(&repo, LOG, as_text(&log, 8));
            written(&sandbox, &repo, &[]);
            let path = |number, name| format!("docs/{own}/{id}-00{number}-{name}.md");
            let first = read(&repo, &path(1, "a"));
            assert!(first.ends_with("\n\nText.\n\nFixed\n"), "{first}");
            assert_has(&read(&repo, &path(2, "b")), &["status: open\n"]);
            fs::remove_dir_all(repo.join("docs").join(own)).unwrap();

            write(&repo, LOG, with_marks(&log, 7, "##"));
            if id == "B" {
                written(&sandbox, &repo, &[]);
                assert_has(&read(&repo, &path(2, "b")), &["status: fixed\n"]);
            } else {
                assert_refused(&sandbox, &repo, &[], &["1 entry has no status"]);
            }
        }
        // Even where it is the last line, nobody may lose the word.
        let sandbox = Sandbox::new();
        let repo = repo_with(&sandbox, "## Open\n\n### B-001. A\n\nFixed\n===\n", &[]);
        assert_refused(&sandbox, &repo, &[], &["The text on line 5 starts with"]);
        // Nor if the rest was imported before.
        write(&repo, LOG, "## Open\n\n### B-001. A\n");
        written(&sandbox, &repo, &[]);
        write(&repo, LOG, "## Open\n\n### B-001. A\n\nFixed\n===\n");
        assert_refused(&sandbox, &repo, &[], &["The text on line 5 starts with"]);
        let preview = import(&sandbox, &repo, &[]).stdout;
        assert_lacks(&preview, &["nothing to write"]);
    }

    /// An ID belongs to the heading that has it, so nothing else is an entry here.
    #[test]
    fn text_that_hides_the_only_entry_is_settled_first() {
        for (log, line, marks) in [
            (
                "## Open\n\n- **B-001. A.** Text\n\nB-001 is all.\n---\n",
                6,
                "are items of a list",
            ),
            (
                "## Open\n\nB-001 is all.\n---\n\n### B-001. A\n\nText.\n",
                4,
                "start with `###`",
            ),
        ] {
            let sandbox = Sandbox::new();
            let repo = repo_with(&sandbox, log, &[]);
            let expected = ["starts with \"B-001 is all.\" and", marks];
            assert_refused(&sandbox, &repo, &[], &expected);
            write(&repo, LOG, as_text(log, line));
            written(&sandbox, &repo, &[]);
            assert_has(&read(&repo, "docs/bugs/B-001-a.md"), &["\nText"]);
        }
    }

    /// The advice is to look like the others, and a list of all entries has none.
    #[test]
    fn the_marks_are_those_of_what_it_would_be() {
        for (log, expected) in [
            (
                "## Open\n\n- B-002: B\n\n### B-001. A\n\nB-002 is alike.\n---\n\n### B-002. B\n",
                "line 5, start with `###`",
            ),
            // The nearest one above has the right number.
            (
                "## Open\n\n#### B-001. A\n\n### B-002. B\n\nB-009 is alike.\n---\n",
                "line 5, start with `###`",
            ),
            (
                "# Open\n\n### B-001. A\n\nFixed\n---\n\n### B-002. B\n",
                "line 1, start with `#`",
            ),
        ] {
            let sandbox = Sandbox::new();
            let repo = repo_with(&sandbox, log, &[]);
            assert_refused(&sandbox, &repo, &[], &[expected]);
        }
    }

    /// What is wrong above the text has nothing to do with it.
    #[test]
    fn an_entry_above_it_still_needs_a_status() {
        let log = format!("### D-001. A\n\n{ENTRY}\n## Closed\n\n### D-003. C\n");
        let sandbox = Sandbox::new();
        let repo = repo_with(&sandbox, &log, &[]);
        let expected = [
            "The text on line 3 starts with",
            "1 entry has no status",
            "Without a status: D-001 on line 1.\n",
        ];
        assert_refused(&sandbox, &repo, &[], &expected);
    }

    /// The records have all of the text already, so nothing can be lost.
    #[test]
    fn entries_that_were_imported_before_stay_as_they_are() {
        let log = "# Closed\n\nD-001. A\n---\n\nText.\n\nD-002. B\n---\n";
        let sandbox = Sandbox::new();
        let repo = repo_with(&sandbox, log, &[]);
        assert_has(&written(&sandbox, &repo, &[]), &["2 records"]);
        write(&repo, LOG, log.to_owned() + "\n## D-003. C\n");
        assert_has(&written(&sandbox, &repo, &[]), &["1 record from"]);
    }
}

mod folders {
    use super::*;

    const ONE: &str = "## Closed\n### D-001. A\n\n### D-002. B\n";

    #[test]
    fn a_file_in_the_place_of_a_folder_is_named_once() {
        let sandbox = Sandbox::new();
        let repo = repo_with(&sandbox, ONE, &[("docs/decisions", "x")]);
        let expected = "2 records cannot be written. docs/decisions/D-001-a.md needs a folder at \
                        docs/decisions, but that is a file. Move it, or set another folder in \
                        loadline.toml.";
        assert_has(&import(&sandbox, &repo, &[]).stdout, &[expected]);
        assert_refused(&sandbox, &repo, &[], &[expected]);
        let config = "version = 1\n[records.decision]\nfolder = \"adr/new\"\n";
        write(&repo, "loadline.toml", config);
        written(&sandbox, &repo, &[]);
        assert!(repo.join("adr/new/D-002-b.md").is_file());
    }

    #[cfg(unix)]
    #[test]
    fn a_symlink_is_never_followed() {
        use std::os::unix::fs::symlink;

        let sandbox = Sandbox::new();
        let repo = repo_with(&sandbox, ONE, &[]);
        fs::create_dir(sandbox.path("outside")).unwrap();
        for target in [sandbox.path("outside"), PathBuf::from("..")] {
            symlink(target, repo.join("docs/decisions")).unwrap();
            let expected = "docs/decisions/D-001-a.md is in docs/decisions, which is a symlink, and \
                            Loadline never writes through one.";
            assert_has(&import(&sandbox, &repo, &[]).stdout, &[expected]);
            assert_refused(&sandbox, &repo, &[], &[expected]);
            fs::remove_file(repo.join("docs/decisions")).unwrap();
        }
        assert_eq!(fs::read_dir(sandbox.path("outside")).unwrap().count(), 0);
    }

    /// Where letter case makes no difference, the records would get into a folder that
    /// Loadline does not look in.
    #[test]
    fn a_folder_with_other_letter_case_is_not_used() {
        let sandbox = Sandbox::new();
        let repo = repo_with(&sandbox, ONE, &[("docs/Decisions/x.txt", "")]);
        if repo.join("docs/decisions").exists() {
            let expected = "the name of that folder is docs/Decisions on disk";
            assert_refused(&sandbox, &repo, &[], &[expected]);
        } else {
            written(&sandbox, &repo, &[]);
            assert!(repo.join("docs/decisions/D-001-a.md").is_file());
        }
    }

    #[test]
    fn files_that_git_ignores_are_named() {
        let sandbox = Sandbox::new();
        let repo = repo_with(&sandbox, ONE, &[(".gitignore", "docs/decisions\n")]);
        let expected = "Git ignores docs/decisions/D-001-a.md and docs/decisions/D-002-b.md, so";
        assert_has(&import(&sandbox, &repo, &[]).stdout, &[expected]);
        let run = import(&sandbox, &repo, &["--write"]);
        assert_eq!(run.code, Some(0), "{run:?}");
        let expected = format!("warning: {expected} Loadline will not see them");
        assert_has(&run.stderr, &[&expected]);
        assert_eq!(run.stderr.lines().count(), 1, "{run:?}");
        assert_lacks(&run.stdout, &["Git ignores"]);
    }
}

/// Windows gives some names to devices, whatever comes after them, and no system takes
/// very long ones.
#[test]
fn titles_that_make_bad_names_are_no_problem() {
    let mut log = "## Closed\n".to_owned();
    let long = "Lange Wörter ".repeat(100);
    let titles = [
        "CON",
        "nul.txt",
        "a/b\\c:d*?",
        "..",
        "日本",
        long.trim_end(),
    ];
    for (index, title) in titles.iter().enumerate() {
        let _ = write!(log, "### D-00{index}. {title}\n\nText {index}.\n\n");
    }
    let sandbox = Sandbox::new();
    let repo = repo_with(&sandbox, &log, &[("loadline.toml", TABLE)]);
    written(&sandbox, &repo, &[]);
    let names = fs::read_dir(repo.join("docs/decisions")).unwrap();
    let names: Vec<_> = names.map(|own| own.unwrap().file_name()).collect();
    assert_eq!(names.len(), titles.len(), "{names:?}");
    let is_short = |name: &std::ffi::OsString| name.len() < 100;
    assert!(names.iter().all(is_short), "{names:?}");
    assert_has(&written(&sandbox, &repo, &[]), &["All 6 entries"]);
    assert_eq!(check(&sandbox, &repo).code, Some(0));
}

mod baseline {
    use super::*;

    const FILE: &str = "loadline-baseline.toml";

    /// The first and the last entry are too long, the second is just short enough.
    fn log() -> String {
        // `---`, the ID, title and status with their names, `---` and a blank line.
        let start = "---\nid: D-002\ntitle: B\nstatus: accepted\n---\n\n";
        let fits = "x".repeat(4 * 1_500 - start.len() - 1);
        format!(
            "## Closed\n### D-001. A\n\n{fits}xx\n\n### D-002. B\n\n{fits}\n\n### D-003. C\n\n{fits}{fits}\n"
        )
    }

    #[test]
    fn long_records_get_an_entry() {
        let sandbox = Sandbox::new();
        let old =
            "# Ours.\r\nversion = 1\r\n\r\n[files]\r\n\"CLAUDE.md\" = 5000 # soon\r\n# End.\r\n";
        let long = "x".repeat(20_000);
        let more = [
            (FILE, old),
            ("loadline.toml", TABLE),
            ("CLAUDE.md", long.as_str()),
        ];
        let repo = repo_with(&sandbox, &log(), &more);
        let preview = import(&sandbox, &repo, &[]).stdout;
        let expected = [
            "2 are over the limit of 1,500 tokens for a record: D-001, D-003.",
            "Each of these gets an entry in loadline-baseline.toml",
        ];
        assert_has(&preview, &expected);
        let text = written(&sandbox, &repo, &[]);
        let expected = "Over their limits: D-001 (1,501 tokens), D-003 (2,989 tokens). \
                        loadline-baseline.toml has entries for them now.";
        assert_has(&text, &[expected]);
        let new = old.replace(
            "# soon\r\n",
            "# soon\r\n\"docs/decisions/D-001-a.md\" = 1501\r\n\
             \"docs/decisions/D-003-c.md\" = 2989\r\n",
        );
        assert_eq!(read(&repo, FILE), new);
        assert_eq!(check(&sandbox, &repo).code, Some(0));
        // Nothing is left to do, so it has no reason to change.
        written(&sandbox, &repo, &[]);
        assert_eq!(read(&repo, FILE), new);
    }

    /// Somebody may have written one by hand, which has no table yet.
    #[test]
    fn a_file_with_only_a_version_is_enough() {
        let sandbox = Sandbox::new();
        let repo = repo_with(&sandbox, &log(), &[("loadline.toml", TABLE)]);
        let preview = import(&sandbox, &repo, &[]).stdout;
        assert_has(&preview, &["run `loadline init` afterwards"]);
        assert_lacks(&preview, &[FILE]);
        write(&repo, FILE, "version = 1");
        written(&sandbox, &repo, &[]);
        let expected = "version = 1\n\n[files]\n\"docs/decisions/D-001-a.md\" = 1501\n\
                        \"docs/decisions/D-003-c.md\" = 2989\n";
        assert_eq!(read(&repo, FILE), expected);
        assert_eq!(check(&sandbox, &repo).code, Some(0));
    }

    /// The file may be what other people hold to, so nobody gets one without asking. Lines to
    /// write by hand would keep `init` from accepting any other file that is too long.
    #[test]
    fn without_a_file_init_is_named() {
        let sandbox = Sandbox::new();
        let repo = repo_with(&sandbox, &log(), &[("loadline.toml", TABLE)]);
        let text = written(&sandbox, &repo, &[]);
        assert!(!repo.join(FILE).exists());
        assert_eq!(check(&sandbox, &repo).code, Some(1));
        let expected = "2. Run `loadline init`, and do what it says. It writes \
                        loadline-baseline.toml, so that the 2 records that are over the limit may \
                        stay as long as now, but not grow.\n3. Run `loadline check`";
        assert_has(&text, &["1. Look at the records, then delete", expected]);
        assert_lacks(&text, &["[files]"]);
        fs::remove_file(repo.join(LOG)).unwrap();
        init(&sandbox, &repo);
        assert_eq!(check(&sandbox, &repo).code, Some(0));
    }

    /// A long file that is no record needs `init` as much as a long record does. Without any,
    /// nobody is sent there: `every_entry_becomes_a_file_with_its_text`.
    #[test]
    fn init_is_named_for_a_long_file_that_is_no_record() {
        let sandbox = Sandbox::new();
        let long = "x".repeat(20_000);
        let more = [("loadline.toml", TABLE), ("AGENTS.md", &*long)];
        let repo = repo_with(&sandbox, "## Closed\n### D-001. A\n", &more);
        let text = written(&sandbox, &repo, &[]);
        let expected = "2. Run `loadline init`, and do what it says. It writes \
                        loadline-baseline.toml, so that every file that is over its limit may stay";
        assert_has(&text, &[expected]);
        fs::remove_file(repo.join(LOG)).unwrap();
        init(&sandbox, &repo);
        assert_eq!(check(&sandbox, &repo).code, Some(0));
    }

    /// The order of the two commands must not matter, whatever is there already.
    #[test]
    fn import_and_init_can_be_run_in_either_order() {
        let long = "x".repeat(20_000);
        for config in [None, Some("version = 1\n"), Some(TABLE)] {
            for is_init_first in [false, true] {
                let sandbox = Sandbox::new();
                let repo = repo_with(&sandbox, &log(), &[("AGENTS.md", &long)]);
                if let Some(config) = config {
                    write(&repo, "loadline.toml", config);
                }
                let follow = |text: &str| {
                    if text.contains("the end of loadline.toml") {
                        let table = lines_after(text, "citations and links:");
                        write(
                            &repo,
                            "loadline.toml",
                            read(&repo, "loadline.toml") + &table,
                        );
                    }
                };
                if is_init_first {
                    let text = init(&sandbox, &repo);
                    assert!(!text.contains("the end of loadline.toml"), "{text}");
                }
                let text = written(&sandbox, &repo, &[]);
                fs::remove_file(repo.join(LOG)).unwrap();
                // With the table and a baseline, nothing is left for `init`.
                let is_ready = is_init_first && config == Some(TABLE);
                assert_eq!(text.contains("Run `loadline init`"), !is_ready);
                if !is_ready {
                    follow(&init(&sandbox, &repo));
                }
                let run = check(&sandbox, &repo);
                assert_eq!(run.code, Some(0), "{config:?}, {is_init_first}: {run:?}");
                assert_has(&run.stdout, &["4 files in the baseline"]);
                assert_has(&read(&repo, "loadline.toml"), &["[records]"]);
            }
        }
    }

    #[test]
    fn a_limit_of_the_config_for_the_path_counts() {
        let sandbox = Sandbox::new();
        let config = "version = 1\n[records]\nlimit = 2000\n[limits]\n\"docs/**/D-001*\" = 10\n";
        let more = [("loadline.toml", config), (FILE, "version = 1\n[files]\n")];
        let repo = repo_with(&sandbox, &log(), &more);
        let preview = import(&sandbox, &repo, &[]).stdout;
        assert_has(&preview, &["D-001 (10), D-003 (2,000)"]);
        written(&sandbox, &repo, &[]);
        assert_eq!(read(&repo, FILE).lines().count(), 4);
        assert_eq!(check(&sandbox, &repo).code, Some(0));
    }

    /// It says what the file may be, so it never changes, whether or not that is enough.
    #[test]
    fn an_entry_that_is_there_already_stays() {
        let sandbox = Sandbox::new();
        let old = "version = 1\n[files]\n\"docs/decisions/D-001-a.md\" = 1500\n\
                   \"docs/decisions/D-003-c.md\" = 2980\n";
        let more = [("loadline.toml", TABLE), (FILE, old)];
        let repo = repo_with(&sandbox, &log(), &more);
        write(&repo, FILE, old.replace("2980", "2970"));
        let preview = import(&sandbox, &repo, &[]).stdout;
        assert_has(&preview, &["not 1,500), D-003 (2,989 tokens, not 2,970)."]);
        write(&repo, FILE, old);
        let small = "loadline-baseline.toml has for these are too small: D-001 (1,501 tokens, not \
                     1,500).";
        let preview = import(&sandbox, &repo, &[]).stdout;
        let expected = "has entries for these already, which stay as they are.";
        assert_has(&preview, &[small, expected]);
        let run = import(&sandbox, &repo, &["--write"]);
        assert_eq!(run.code, Some(0), "{run:?}");
        // Not all of the frontmatter counts, so the other is large enough.
        let expected = "Over their limits: D-003 (2,989 tokens). loadline-baseline.toml has entries \
                        for them. They may";
        assert_has(&run.stdout, &[small, expected]);
        assert_eq!(read(&repo, FILE), old);
        let check = check(&sandbox, &repo);
        assert_eq!(check.code, Some(1), "{check:?}");
        let errors = check
            .stdout
            .lines()
            .filter(|own| own.starts_with("error: "));
        let errors: Vec<_> = errors.collect();
        assert!(
            errors.len() == 1 && errors[0].contains("D-001"),
            "{errors:?}"
        );
    }

    /// Records and entries are one change.
    #[test]
    fn a_file_that_cannot_be_changed_stops_everything() {
        let sandbox = Sandbox::new();
        let more = [(FILE, "version = 1\nfiles = { \"a.md\" = 9 }\n")];
        let repo = repo_with(&sandbox, &log(), &more);
        let expected = [
            FILE,
            "Write each entry on a line of its own",
            "Nothing was changed.",
        ];
        assert_refused(&sandbox, &repo, &[], &expected);
        write(&repo, FILE, "version = 1\n");
        let permissions = fs::metadata(repo.join(FILE)).unwrap().permissions();
        let mut read_only = permissions.clone();
        read_only.set_readonly(true);
        fs::set_permissions(repo.join(FILE), read_only).unwrap();
        let expected = [FILE, "is read-only", "Nothing was changed."];
        assert_refused(&sandbox, &repo, &[], &expected);
        // Windows cannot remove the folder otherwise.
        fs::set_permissions(repo.join(FILE), permissions).unwrap();
    }
}

/// The lines with more indent that come after a line with this end.
fn lines_after(text: &str, end: &str) -> String {
    let mut lines = text.lines().skip_while(|own| !own.ends_with(end)).skip(1);
    let first = lines.find(|own| !own.is_empty()).unwrap();
    let rest = lines.take_while(|own| !own.is_empty());
    let lines = std::iter::once(first).chain(rest);
    lines
        .map(|own| own.trim_start().to_owned() + "\n")
        .collect()
}

mod next_steps {
    use super::*;

    /// Nobody is told that a file may stay as long as it is, or that `check` looks at records
    /// one day, where that is not so.
    #[test]
    fn what_init_is_for_is_true() {
        let sandbox = Sandbox::new();
        let short = "## Closed\n### D-001. A\n".to_owned();
        let long = format!("{short}\n{}\n", "x".repeat(8_000));
        let only_version = Some("version = 1\n");
        let room = "writes loadline-baseline.toml, so that the record that is over the limit";
        let last = "says what comes before that.";
        for (log, config, baseline, expected) in [
            (
                &short,
                None,
                None,
                "links, or says what comes before that.\n".to_owned(),
            ),
            (&short, only_version, None, format!("{last}\n")),
            (&short, only_version, only_version, format!("{last}\n")),
            (&long, only_version, None, format!("{last} It also {room}")),
            (
                &long,
                Some(TABLE),
                None,
                format!("do what it says. It {room}"),
            ),
        ] {
            let files = [
                ("loadline.toml", config),
                ("loadline-baseline.toml", baseline),
            ];
            let more = files
                .iter()
                .filter_map(|(name, own)| Some((*name, (*own)?)));
            let repo = repo_with(&sandbox, log, &more.collect::<Vec<_>>());
            let when = "too long once it looks at records.";
            let preview = import(&sandbox, &repo, &[]).stdout;
            assert_eq!(
                preview.contains(when),
                *log == long && config != Some(TABLE)
            );
            let text = written(&sandbox, &repo, &[]);
            assert_has(&text, &["2. Run `loadline init`", &expected]);
            fs::remove_dir_all(repo).unwrap();
        }
        let more = [
            ("loadline.toml", TABLE),
            ("AGENTS.md", &*"x".repeat(20_000)),
        ];
        let repo = repo_with(&sandbox, &long, &more);
        let text = written(&sandbox, &repo, &[]);
        assert_has(
            &text,
            &["so that every file that is over its limit may stay"],
        );
        fs::remove_dir_all(repo).unwrap();
        // With the table, nothing is left for `init` if all files are short.
        let repo = repo_with(&sandbox, &short, &[("loadline.toml", TABLE)]);
        assert_lacks(&written(&sandbox, &repo, &[]), &["loadline init"]);
    }

    /// Agents load it, and it has more than its entries.
    #[test]
    fn nobody_is_told_to_delete_a_file_for_agents() {
        let sandbox = Sandbox::new();
        let own = "# Ours\n\nUse tabs.\n\n";
        let log = "## Closed\n### D-001. A\n\nText.\n";
        for name in ["AGENTS.md", "app/CLAUDE.md", "readme.md"] {
            let repo = sandbox.repo("repo");
            write(&repo, name, own.to_owned() + log);
            let run = run(&mut sandbox.loadline(&repo, &["import", name, "--write"]));
            assert_eq!((run.code, run.stderr.as_str()), (Some(0), ""), "{run:?}");
            let expected = format!("and nothing else, from {name}. ");
            assert_has(
                &run.stdout,
                &["1. Look at the records, then remove", &expected],
            );
            assert_lacks(&run.stdout, &["delete"]);
            write(&repo, name, own);
            let text = init(&sandbox, &repo);
            assert_has(&text, &["with the `[records]` table"]);
            assert_eq!(check(&sandbox, &repo).code, Some(0));
            fs::remove_dir_all(repo).unwrap();
        }
    }

    /// Everything that it says is done exactly as it says. The log is like those of this
    /// repository.
    #[test]
    fn following_every_step_makes_check_pass() {
        let long = "word ".repeat(2_000);
        let log = format!(
            "# Decisions\n\nWhat we chose. See the [spec](spec.md).\n\n## Open\n\n### D-004. Later\n\n\
             ## Closed\n\n### D-001. Old\n\n- **Date**: 2026-12-24\n- **Status**: superseded by \
             D-002.\n\n### D-002. New\n\nReplaces D-001. See [spec](spec.md), [D-003](#d-003-long) \
             and D-099.\n\n### D-003. Long\n\n{long}\n"
        );
        let log = log.replace("### D-001", "## Superseded\n\n### D-001");
        let log = log.replace("### D-002", "## Accepted\n\n### D-002");
        let sandbox = Sandbox::new();
        let more = [
            ("docs/spec.md", "x\n"),
            ("CLAUDE.md", "See [decisions](docs/log.md).\n"),
        ];
        let repo = repo_with(&sandbox, &log, &more);
        let text = written(&sandbox, &repo, &[]);
        // Before `init`, `check` does not look.
        assert_eq!(check(&sandbox, &repo).code, Some(0));
        let new = "docs/decisions/D-002-new.md";
        let own = read(&repo, new);
        assert_has(
            &text,
            &["`supersedes: [D-001]`", "D-001: its text names D-002\n"],
        );
        write(
            &repo,
            new,
            own.replacen("\n---", "\nsupersedes: [D-001]\n---", 1),
        );

        let command = "`git grep --untracked -nF log.md`";
        assert_has(&text, &[command, "then delete docs/log.md"]);
        let arguments: Vec<_> = command.trim_matches('`').split(' ').skip(1).collect();
        assert_has(&sandbox.git(&repo, &arguments), &["CLAUDE.md:1:"]);
        fs::remove_file(repo.join(LOG)).unwrap();

        let expected = "3. Run `loadline init`, and do what it says. ";
        let room = "so that the record that is over the limit may stay as long as now";
        assert_has(&text, &[expected, room, "`loadline init` names those in"]);
        let run = run(&mut sandbox.loadline(&repo, &["init"]));
        assert_eq!((run.code, run.stderr.as_str()), (Some(0), ""), "{run:?}");
        let text = run.stdout;
        assert_has(
            &text,
            &[
                "docs/decisions/D-003-long.md: 2,",
                "over the limit of 1,500",
            ],
        );
        let line = lines_after(&text, "outside of code:");
        assert_eq!(line, "@AGENTS.md\n");
        // Only `init` can tell whether a log has it.
        assert_has(
            &text,
            &["mean no record: D-099 (docs/decisions/D-002-new.md:8).\n"],
        );
        write(&repo, new, read(&repo, new).replace("D-099", "`D-099`"));
        let named = lines_after(&text, "once it looks at records:");
        assert_has(&named, &["CLAUDE.md:1: the link to docs/log.md"]);
        assert_eq!(named.lines().count(), 1, "{named}");
        let own = format!("See [decisions](docs/decisions).\n{line}");
        write(&repo, "CLAUDE.md", own);
        let table = lines_after(&text, "citations and links:");
        assert_eq!(table, "[records]\n");
        let config = read(&repo, "loadline.toml") + &table;
        write(&repo, "loadline.toml", config);
        let run = check(&sandbox, &repo);
        assert_eq!((run.code, run.stderr.as_str()), (Some(0), ""), "{run:?}");
        assert_lacks(&run.stdout, &["warning", "note"]);
    }

    /// Without a config, the preview must not have anybody create a baseline by hand, because
    /// `init` would then add no other file that is too long.
    #[test]
    fn the_preview_names_init_for_long_records() {
        let sandbox = Sandbox::new();
        let long = "x".repeat(8_000);
        let log = format!("## Closed\n### D-001. A\n\n{long}\n");
        let repo = repo_with(&sandbox, &log, &[]);
        let preview = import(&sandbox, &repo, &[]).stdout;
        assert_has(&preview, &["run `loadline init` afterwards"]);
        assert_lacks(&preview, &["loadline-baseline.toml"]);
    }

    #[test]
    fn a_config_without_the_table_gets_only_a_line() {
        let config = "version = 1\n[limits]\n\"a.md\" = 10\n";
        let sandbox = Sandbox::new();
        let more = [("loadline.toml", config), ("a.md", "x")];
        let repo = repo_with(&sandbox, "## Closed\n### D-001. A\n", &more);
        let text = written(&sandbox, &repo, &[]);
        assert_has(
            &text,
            &["2. Run `loadline init`, and do what it says. It has the line"],
        );
        fs::remove_file(repo.join(LOG)).unwrap();
        let text = init(&sandbox, &repo);
        assert_has(&text, &["1. Add this line at the end of loadline.toml."]);
        let table = lines_after(&text, "citations and links:");
        assert_eq!(table, "[records]\n");
        write(&repo, "loadline.toml", config.to_owned() + &table);
        assert_eq!(check(&sandbox, &repo).code, Some(0));
    }

    /// What `check` finds is said at once if it looks at records already, but not what
    /// the steps explain better.
    #[test]
    fn what_check_finds_is_a_warning() {
        let log = "## Superseded\n### D-001. A\n\nSee D-050.\n\n### D-002. B\n";
        let sandbox = Sandbox::new();
        let repo = repo_with(&sandbox, log, &[("loadline.toml", TABLE)]);
        let run = import(&sandbox, &repo, &["--write"]);
        assert_eq!(run.code, Some(0), "{run:?}");
        assert_has(
            &run.stderr,
            &["now finds what it did not find before", "cites D-050"],
        );
        assert_lacks(&run.stderr, &["no record supersedes it"]);
        let expected = "`supersedes: [D-001]`, with every ID that it replaced:\n     D-001: its text \
                        names D-050\n     D-002: its text names no other\n";
        assert_has(&run.stdout, &[expected]);
    }
}

/// Copies what `import` and `check` need of this repository.
fn this_repository(sandbox: &Sandbox) -> PathBuf {
    let repo = sandbox.repo("copy");
    let top = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut folders = vec![PathBuf::new()];
    while let Some(folder) = folders.pop() {
        for entry in fs::read_dir(top.join(&folder)).unwrap() {
            let entry = entry.unwrap();
            let path = folder.join(entry.file_name());
            // In a worktree, `.git` is a file.
            if ["target", ".git"].iter().any(|own| path == Path::new(own)) {
                continue;
            }
            if entry.file_type().unwrap().is_dir() {
                folders.push(path);
            } else if entry.file_type().unwrap().is_file() {
                write(&repo, &path, fs::read(entry.path()).unwrap());
            }
        }
    }
    repo
}

/// Puts the logs back in place of the records (D-046), and imports them again. Everything
/// that a log can say must be in the new records, and the steps must name every error of
/// `check`. The records change with the project, so nothing here is about certain ones.
#[test]
fn the_logs_of_this_repository_become_records() {
    let sandbox = Sandbox::new();
    let repo = this_repository(&sandbox);
    let before = logs::FOLDERS.map(|folder| {
        let records = logs::records(&repo, folder);
        fs::remove_dir_all(repo.join("docs").join(folder)).unwrap();
        write(
            &repo,
            format!("docs/{folder}.md"),
            logs::log(folder, &records),
        );
        (folder, records)
    });
    let mut is_about_records = false;
    let config = read(&repo, "loadline.toml");
    let config = config.split_inclusive('\n').filter(|line| {
        if line.starts_with('[') {
            is_about_records = line.starts_with("[records");
        }
        !is_about_records
    });
    write(&repo, "loadline.toml", config.collect::<String>());
    // An entry may be too long one day.
    let baseline = fs::read_to_string(repo.join("loadline-baseline.toml"));
    let baseline = baseline.unwrap_or_else(|_| "version = 1\n".to_owned());
    let is_other = |line: &&str| {
        let mut folders = logs::FOLDERS.iter();
        !folders.any(|own| line.contains(&format!("docs/{own}/")))
    };
    let baseline = baseline.split_inclusive('\n').filter(is_other);
    write(
        &repo,
        "loadline-baseline.toml",
        baseline.collect::<String>(),
    );
    for (folder, records) in &before {
        let path = format!("docs/{folder}.md");
        let mut args = vec!["import", &path, "--write"];
        // The headings of the others have to say it.
        if *folder == logs::EDGE_CASES {
            args.extend(["--status", "handled"]);
        }
        let run = run(&mut sandbox.loadline(&repo, &args));
        assert_eq!(run.code, Some(0), "{run:?}");
        fs::remove_file(repo.join(path)).unwrap();
        logs::assert_same(folder, records, &logs::records(&repo, folder), "handled");
    }
    let text = init(&sandbox, &repo);
    let config = read(&repo, "loadline.toml");
    if !config.contains("[records") {
        write(&repo, "loadline.toml", config + "\n[records]\n");
    }
    let run = check(&sandbox, &repo);
    let errors = run.stdout.lines().filter(|own| own.starts_with("error: "));
    let is_explained = |own: &&str| {
        // `init` names these in a step of their own, such as `D-099 (a.md:3)`.
        let cited = own
            .strip_prefix("error: ")
            .and_then(|own| own.split_once(": this cites "));
        let cited = cited.map(|(place, own)| {
            let id = own.split([' ', ',']).next().unwrap();
            format!("{id} ({place}")
        });
        text.contains(*own)
            || own.contains("no record supersedes it")
            || cited.is_some_and(|own| text.contains(&own))
    };
    let left: Vec<_> = errors.filter(|own| !is_explained(own)).collect();
    assert_eq!(left, [""; 0], "{text}");
}

mod failures {
    use super::*;

    /// Two people or agents may run it at the same moment. There is no lock, so one may
    /// fail, but no file is lost or written twice, and trying again gets the rest.
    #[test]
    fn runs_at_the_same_moment_do_not_harm_each_other() {
        let mut log = "## Closed\n".to_owned();
        for number in 100..200 {
            let _ = write!(log, "### D-{number}. A\n\nText {number}.\n\n");
        }
        let sandbox = Sandbox::new();
        let repo = repo_with(&sandbox, &log, &[]);
        let start = |_| {
            let mut command = sandbox.loadline(&repo, &["import", LOG, "--write"]);
            let command = command.stdout(Stdio::piped()).stderr(Stdio::piped());
            command.spawn().unwrap()
        };
        let running: Vec<_> = (0..4).map(start).collect();
        for own in running {
            let run = Run::from(own.wait_with_output().unwrap());
            if run.code != Some(0) {
                assert_failure(&run, &["docs/decisions/D-"]);
            }
        }
        import(&sandbox, &repo, &["--write"]);
        assert_has(&written(&sandbox, &repo, &[]), &["All 100 entries"]);
        let files = fs::read_dir(repo.join("docs/decisions")).unwrap();
        assert_eq!(files.count(), 100);
    }

    /// Each changes the baseline and may fail after that, but what it undoes must not be
    /// the work of another. Which one is first is a matter of luck, so this tries often.
    #[test]
    fn runs_at_the_same_moment_keep_the_entries_of_long_records() {
        let mut log = "## Closed\n".to_owned();
        for number in 100..130 {
            let text = "word ".repeat(if number % 7 == 0 { 5 } else { 1_500 });
            let _ = write!(log, "### D-{number}. A\n\n{text}\n\n");
        }
        let sandbox = Sandbox::new();
        let repo = repo_with(&sandbox, &log, &[("loadline.toml", TABLE)]);
        for _ in 0..15 {
            write(&repo, "loadline-baseline.toml", "version = 1\n");
            let start = |_| {
                let mut command = sandbox.loadline(&repo, &["import", LOG, "--write"]);
                let command = command.stdout(Stdio::null()).stderr(Stdio::null());
                command.spawn().unwrap()
            };
            let running: Vec<_> = (0..3).map(start).collect();
            for mut own in running {
                own.wait().unwrap();
            }
            import(&sandbox, &repo, &["--write"]);
            assert_has(&written(&sandbox, &repo, &[]), &["All 30 entries"]);
            let run = check(&sandbox, &repo);
            assert_eq!(run.code, Some(0), "{run:?}");
            fs::remove_dir_all(repo.join("docs/decisions")).unwrap();
        }
    }

    /// Runs it where no file may have more than 1 KiB, or 2 in some shells, after a
    /// command that says what then happens to the process.
    #[cfg(unix)]
    fn import_with_little_room(sandbox: &Sandbox, repo: &Path, first: &str) -> Run {
        let script = format!("{first}; ulimit -f 2; exec \"$@\"");
        let mut command = sandbox.command("sh", repo);
        command.args(["-c", &script, "sh", env!("CARGO_BIN_EXE_loadline")]);
        run(command.args(["import", LOG, "--write"]))
    }

    /// No file may have more than 1 KiB, as if the disk were full half way
    /// through a longer one.
    #[cfg(unix)]
    #[test]
    fn a_disk_that_is_full_half_way_leaves_nothing_behind() {
        let long = "x".repeat(10_000);
        let log = format!("## Closed\n### B-001. A\n\n### D-001. A\n\n### D-002. B\n\n{long}\n");
        let sandbox = Sandbox::new();
        let repo = repo_with(&sandbox, &log, &[]);
        let before = snapshot(&repo);
        let run = import_with_little_room(&sandbox, &repo, "trap '' XFSZ");
        let expected = ["D-002-b.md could not be created", "Nothing was changed."];
        assert_failure(&run, &expected);
        assert!(snapshot(&repo) == before, "{run:?}");
        // The baseline changes first, and is put back.
        write(&repo, "loadline-baseline.toml", "version = 1\n");
        let before = snapshot(&repo);
        let run = import_with_little_room(&sandbox, &repo, "trap '' XFSZ");
        assert_failure(&run, &expected);
        assert!(snapshot(&repo) == before, "{run:?}");
        written(&sandbox, &repo, &[]);
    }

    /// The next run takes the records that exist for imported and adds no entries for
    /// them, so a long record must never be there without one.
    #[cfg(unix)]
    #[test]
    fn long_records_have_their_entry_even_if_it_is_killed_half_way() {
        let long = "x".repeat(10_000);
        let log = format!("## Closed\n### D-001. A\n\n### D-002. B\n\n{long}\n");
        let sandbox = Sandbox::new();
        let more = [
            ("loadline.toml", TABLE),
            ("loadline-baseline.toml", "version = 1\n"),
        ];
        let repo = repo_with(&sandbox, &log, &more);
        // Without the trap, a file that is too long ends the process at once.
        let run = import_with_little_room(&sandbox, &repo, "ulimit -c 0");
        assert_eq!(run.code, None, "{run:?}");
        let path = "docs/decisions/D-002-b.md";
        assert!(read(&repo, path).len() < long.len());
        assert_has(&read(&repo, "loadline-baseline.toml"), &[path]);
        // It holds only the start of the text.
        let expected = "If the log is right, remove that file.";
        assert_refused(&sandbox, &repo, &[], &[expected]);
        fs::remove_file(repo.join(path)).unwrap();
        written(&sandbox, &repo, &[]);
        assert_eq!(check(&sandbox, &repo).code, Some(0));
    }

    /// A short record comes before the baseline, so that only one of two runs gets that
    /// far, and no long one does. If all are long, the baseline is first.
    #[cfg(unix)]
    #[test]
    fn it_can_be_killed_at_the_baseline() {
        let long = "x".repeat(10_000);
        let entries = [("A", &*long), ("B", "Text."), ("C", &*long)];
        let baseline = format!("version = 1\n# {}\n", "x".repeat(4_000));
        for is_long in [false, true] {
            let mut log = "## Closed\n".to_owned();
            for (title, text) in entries {
                let text = if is_long { &long } else { text };
                let _ = write!(
                    log,
                    "\n### D-00{}. {title}\n\n{text}\n",
                    title.as_bytes()[0] - 64
                );
            }
            let sandbox = Sandbox::new();
            let more = [
                ("loadline.toml", TABLE),
                ("loadline-baseline.toml", &*baseline),
            ];
            let repo = repo_with(&sandbox, &log, &more);
            let run = import_with_little_room(&sandbox, &repo, "ulimit -c 0");
            assert_eq!(run.code, None, "{run:?}");
            assert_eq!(read(&repo, "loadline-baseline.toml"), baseline);
            let files = fs::read_dir(repo.join("docs/decisions"));
            let files = files.map_or(0, |own| own.count());
            assert_eq!(files, usize::from(!is_long));
            assert_eq!(repo.join("docs/decisions/D-002-b.md").exists(), !is_long);
            written(&sandbox, &repo, &[]);
            assert_eq!(check(&sandbox, &repo).code, Some(0));
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_folder_without_permission_is_an_error() {
        use std::os::unix::fs::PermissionsExt;

        let log = "## Closed\n### B-001. A\n\n### D-001. A\n";
        let sandbox = Sandbox::new();
        let repo = repo_with(&sandbox, log, &[("docs/decisions/x.md", "")]);
        let folder = repo.join("docs/decisions");
        fs::set_permissions(&folder, fs::Permissions::from_mode(0o555)).unwrap();
        if fs::write(folder.join("probe"), "").is_ok() {
            eprintln!("skipped, because permissions do not stop root from writing");
        } else {
            let expected = ["D-001-a.md could not be created", "Nothing was changed."];
            assert_refused(&sandbox, &repo, &[], &expected);
        }
        fs::set_permissions(&folder, fs::Permissions::from_mode(0o755)).unwrap();
    }
}

/// Each record is compared with its entry, and links in it with all others. With this much
/// other text, reading all of the log for each entry takes minutes.
#[test]
fn a_thousand_records_are_no_problem() {
    let mut log = "*Some* `words`. ".repeat(20_000) + "\n\n## Closed\n\n";
    for number in 1_000..2_000 {
        let next = 1_000 + (number + 1) % 1_000;
        let _ = write!(
            log,
            "### D-{number}. A\n\nSee [b](#d-{next}) and D-{next}.\n\n"
        );
    }
    let sandbox = Sandbox::new();
    let repo = repo_with(&sandbox, &log, &[("loadline.toml", TABLE)]);
    let started = Instant::now();
    let text = written(&sandbox, &repo, &[]);
    // It is about what to do, not a list of every record.
    assert!(text.len() < 5_000, "{text}");
    assert_has(&written(&sandbox, &repo, &[]), &["All 1,000 entries"]);
    assert!(started.elapsed() < Duration::from_secs(60));
}

/// What an import says about other logs, other prefixes and files that nobody sees.
/// B-006. The block of Loadline is no part of the entry above it, whatever that starts with,
/// and stays a block that `init` can replace.
#[test]
fn the_block_of_loadline_is_in_no_record() {
    let sandbox = Sandbox::new();
    for (start, before) in [("# ", ""), ("### ", "## Open\n\n"), ("- ", "## Open\n\n")] {
        let repo = sandbox.repo("repo");
        let log = format!("{before}{start}D-001: A\n\n{start}D-002: B. The last text.\n");
        write(&repo, "AGENTS.md", &log);
        init(&sandbox, &repo);
        let text = read(&repo, "AGENTS.md");
        let (_, block) = text.split_once("<!--").unwrap();
        write(
            &repo,
            "AGENTS.md",
            format!("{text}\nMore text.\n\n{start}D-003: C\n"),
        );
        let args = ["import", "AGENTS.md", "--write", "--status", "open"];
        let run = run(&mut sandbox.loadline(&repo, &args));
        assert_eq!((run.code, run.stderr.as_str()), (Some(0), ""), "{run:?}");
        assert_has(&run.stdout, &["3 records from AGENTS.md", ": More text.\n"]);
        assert_lacks(&run.stdout, &["loadline start", "D-002 already"]);
        let records = snapshot(&repo.join("docs/decisions"));
        assert_eq!(records.len(), 3);
        for (path, own) in records {
            let own = String::from_utf8(own).unwrap();
            assert_lacks(&own, &["oadline", "More text."]);
            assert_eq!(
                own.contains("The last text"),
                path.ends_with("D-002-b.md") || own.contains("title: B. The"),
                "{own}"
            );
        }
        write(&repo, "AGENTS.md", format!("<!--{block}"));
        init(&sandbox, &repo);
        assert_eq!(read(&repo, "AGENTS.md"), format!("<!--{block}"));
        fs::remove_dir_all(repo).unwrap();
    }
}

mod ways_out {
    use super::*;

    const CONFIG: &str = "loadline.toml";
    /// Shaped like the log of a real project.
    const LOG_OF_BUGS: &str = "# Bug tracker\n\n## Resolved\n\n### BUG-001: Crash at start\n\n\
                               It crashed.\n\n### BUG-002: Slow list\n\nLike BUG-001.\n\n\
                               ## Open issues\n\n### BUG-003: Window hangs\n\nIt hangs.\n";

    /// The lines for the config in this message.
    #[track_caller]
    fn lines_in(message: &str) -> String {
        let (_, lines) = message.split_once("run this again:\n\n").unwrap();
        let lines = lines.trim_end().lines();
        lines
            .map(|own| own.trim_start().to_owned() + "\n")
            .collect()
    }

    /// Does what the refusal says, and then what everything after it says.
    #[test]
    fn the_lines_for_another_prefix_lead_to_a_check_that_passes() {
        let sandbox = Sandbox::new();
        let decisions = "# Decisions\n\n## ADR-001: Use Git\n\n**Status**: Accepted\n\nWhy.\n\n\
                         ## ADR-002: Use make\n\n**Status**: Proposed\n\nWhy.\n";
        for (log, statuses) in [
            (LOG_OF_BUGS, ["status: resolved", "status: open"]),
            (decisions, ["status: accepted", "status: proposed"]),
        ] {
            for config in [None, Some("version = 1\n"), Some(TABLE)] {
                let more = config.map(|own| (CONFIG, own));
                let more: Vec<_> = more.into_iter().collect();
                let repo = repo_with(&sandbox, log, &more);
                let run = import(&sandbox, &repo, &[]);
                assert_eq!(run.code, Some(2), "{run:?}");
                let lines = lines_in(&run.stderr);
                // Without a config, it is the whole file.
                assert_eq!(lines.starts_with("version = 1\n"), config.is_none());
                write(
                    &repo,
                    CONFIG,
                    config.unwrap_or_default().to_owned() + &lines,
                );

                assert_lacks(&import(&sandbox, &repo, &[]).stdout, &["To settle"]);
                let text = written(&sandbox, &repo, &[]);
                assert_has(&text, &["1. Look at the records, then delete docs/log.md."]);
                assert_lacks(&text, &["loadline init"]);
                let all = snapshot(&repo.join("docs"));
                for status in statuses {
                    let has = |own: &Vec<u8>| String::from_utf8_lossy(own).contains(status);
                    assert!(all.values().any(has), "{status}");
                }
                fs::remove_file(repo.join(LOG)).unwrap();
                let run = check(&sandbox, &repo);
                assert_eq!((run.code, &*run.stderr), (Some(0), ""), "{run:?}");
                fs::remove_dir_all(repo).unwrap();
            }
        }
    }

    /// Nothing is wrong with the IDs, so nobody should correct them.
    #[test]
    fn the_other_log_with_the_missing_ids_is_named() {
        let sandbox = Sandbox::new();
        let log = "## Closed\n\n### D-003. C\n\nReplaces nothing. See D-001 and D-002.\n";
        let other = "## Closed\n\n### D-001. A\n\nWhy.\n\n### D-002. B\n\nAs in D-001.\n";
        let more = [
            (CONFIG, TABLE),
            ("docs/old log.md", other),
            // This one only mentions them.
            ("docs/notes.md", "D-001 is old.\n"),
        ];
        let repo = repo_with(&sandbox, log, &more);
        let run = import(&sandbox, &repo, &["--write"]);
        assert_eq!((run.code, run.stderr.as_str()), (Some(0), ""), "{run:?}");
        let expected = "\
1. Import this log too, which has 2 cited IDs, such as D-001. `loadline check` misses them until \
                        then. Without `--write`, it only shows what would become of it:\n\n     \
                        loadline import \"docs/old log.md\"\n\n2. Look at the records";
        assert_has(&run.stdout, &[expected]);
        assert_lacks(&run.stdout, &["Correct"]);
        fs::remove_file(repo.join(LOG)).unwrap();
        let args = ["import", "docs/old log.md", "--write"];
        let run = common::run(&mut sandbox.loadline(&repo, &args));
        assert_eq!((run.code, run.stderr.as_str()), (Some(0), ""), "{run:?}");
        assert_lacks(&run.stdout, &["Import this log"]);
        fs::remove_file(repo.join("docs/old log.md")).unwrap();
        assert_eq!(check(&sandbox, &repo).code, Some(0));
    }

    /// An index would become records without text, and `check` would pass.
    #[test]
    fn a_log_comes_before_a_list_of_its_entries() {
        let sandbox = Sandbox::new();
        let log = "## Closed\n\n### D-003. C\n\nSee D-001 and D-002.\n";
        let old = "## Closed\n\n### D-001. A\n\nOld text.\n\n### D-002. B\n\nOld text.\n";
        let index = "# Mine\n\n- D-001: A\n- D-002: B\n";
        let more = [(CONFIG, TABLE), ("docs/old.md", old), ("AGENTS.md", index)];
        let repo = repo_with(&sandbox, log, &more);
        let run = import(&sandbox, &repo, &["--write"]);
        assert_eq!(run.code, Some(0), "{run:?}");
        assert_has(
            &run.stdout,
            &["1. Import this log too", "import docs/old.md\n"],
        );
        assert_lacks(&run.stdout, &["import AGENTS.md"]);
        let args = ["import", "docs/old.md", "--write"];
        let run = common::run(&mut sandbox.loadline(&repo, &args));
        assert_eq!((run.code, run.stderr.as_str()), (Some(0), ""), "{run:?}");
        for name in ["D-001-a.md", "D-002-b.md"] {
            let text = read(&repo, &format!("docs/decisions/{name}"));
            assert!(text.ends_with("Old text.\n"), "{text}");
        }
        fs::remove_file(repo.join(LOG)).unwrap();
        fs::remove_file(repo.join("docs/old.md")).unwrap();
        assert_eq!(check(&sandbox, &repo).code, Some(0));
    }

    #[test]
    fn a_long_list_of_other_logs_is_cut_short() {
        let sandbox = Sandbox::new();
        let ids: Vec<_> = (2..=24).map(|own| format!("D-{own:03}")).collect();
        let log = format!("## Closed\n\n### D-001. A\n\nSee {}.\n", ids.join(", "));
        let repo = repo_with(&sandbox, &log, &[(CONFIG, TABLE)]);
        for id in &ids {
            let text = format!("## Closed\n\n### {id}. A\n\nWhy.\n");
            write(&repo, format!("docs/{id} old.md"), text);
        }
        let run = import(&sandbox, &repo, &["--write"]);
        assert_eq!(run.code, Some(0), "{run:?}");
        assert_has(
            &run.stdout,
            &[
                "Import these logs too, which have 23 cited IDs, such as D-002.",
                "\n     and 3 more\n",
            ],
        );
        assert_eq!(run.stdout.matches("     loadline import ").count(), 20);
    }

    /// An ID that no log has is still one to correct.
    #[test]
    fn an_id_that_no_log_has_is_one_to_correct() {
        let sandbox = Sandbox::new();
        let log = "## Closed\n\n### D-003. C\n\nSee D-404.\n";
        let more = [(CONFIG, TABLE), ("docs/notes.md", "D-404 is gone.\n")];
        let repo = repo_with(&sandbox, log, &more);
        let run = import(&sandbox, &repo, &["--write"]);
        assert_eq!(run.code, Some(0), "{run:?}");
        assert_has(&run.stderr, &["D-404"]);
        assert_lacks(&run.stdout, &["Import this log"]);
    }

    /// Otherwise the last step would fail.
    #[test]
    fn an_error_is_a_step_too() {
        let sandbox = Sandbox::new();
        let old = "Correct this, on which `loadline check` failed before already:\n\n     \
                   error: AGENTS.md:1: the link to gone.md is broken";
        let both = "Correct each error in the warning, and this, on which `loadline check` failed \
                    before already:\n\n     error: AGENTS.md:1: the link";
        for (agents, expected) in [
            ("See [x](gone.md).\n", old),
            ("See D-404.\n", "Correct each error in the warning.\n"),
            ("See [x](gone.md) and D-404.\n", both),
        ] {
            let more = [(CONFIG, TABLE), ("AGENTS.md", agents)];
            let repo = repo_with(&sandbox, "## Closed\n\n### D-003. C\n", &more);
            let run = import(&sandbox, &repo, &["--write"]);
            assert_eq!(run.code, Some(0), "{run:?}");
            assert_eq!(run.stderr.contains("D-404"), agents.contains("D-404"));
            let expected = format!("\n2. {expected}");
            assert_has(&run.stdout, &[&expected, "\n3. Run `loadline check`"]);
            write(&repo, "AGENTS.md", "See D-003.\n");
            fs::remove_file(repo.join(LOG)).unwrap();
            assert_eq!(check(&sandbox, &repo).code, Some(0));
            fs::remove_dir_all(repo).unwrap();
        }
    }

    /// The records are there, and only Git hides them. To move them would lead nowhere.
    #[test]
    fn a_second_import_of_records_that_git_ignores_says_so() {
        let sandbox = Sandbox::new();
        let log = "## Closed\n\n### D-001. A\n\nWhy.\n\n### D-002. B\n\nWhy.\n";
        let more = [(CONFIG, TABLE), (".gitignore", "docs/decisions\n")];
        let repo = repo_with(&sandbox, log, &more);
        let run = import(&sandbox, &repo, &["--write"]);
        assert_eq!(run.code, Some(0), "{run:?}");
        assert_has(
            &run.stdout,
            &["1. Correct the .gitignore, as the warning says."],
        );

        let expected = "2 files such as docs/decisions/D-001-a.md are there already, perhaps from \
                        an earlier import, but Git ignores them.";
        assert_refused(&sandbox, &repo, &[], &[expected, "Correct the .gitignore"]);
        for args in [&[][..], &["--write"]] {
            let run = import(&sandbox, &repo, args);
            let all = run.stdout + &run.stderr;
            assert_has(&all, &[expected]);
            assert_lacks(&all, &["Move"]);
        }
        fs::remove_file(repo.join(".gitignore")).unwrap();
        let run = import(&sandbox, &repo, &["--write"]);
        assert_has(
            &run.stdout,
            &["All 2 entries of docs/log.md are records already"],
        );
        assert_eq!(check(&sandbox, &repo).code, Some(0));
    }
}
