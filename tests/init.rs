//! Runs `loadline init` in real repositories, and checks what it writes and what it says.

mod common;

use std::collections::BTreeMap;
use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::Stdio;

use common::{Run, Sandbox, assert_failure, assert_ok, check, run, write};

const AGENTS: &str = "AGENTS.md";
const CLAUDE: &str = "CLAUDE.md";
const CONFIG: &str = "loadline.toml";
const BASELINE: &str = "loadline-baseline.toml";
const TABLE: &str = "version = 1\n[records]\n";
const START: &str = "<!-- loadline start";
const END: &str = "<!-- loadline end -->";
const NOTHING: &str = "Loadline is set up here already, and there was nothing to write.";
const BLANK_LINES: &str = "- AGENTS.md: only blank lines in the block of Loadline were changed, \
                           and its text is the same\n";
const OTHER_TEXT: &str = "- AGENTS.md: its block had other text, from somebody who edited it or \
                          from another version of Loadline. All of it was replaced, as its start \
                          mark says.\n";
/// The whole block that 0.4.0 wrote.
const BLOCK_OF_0_4_0: &str = "\
<!-- loadline start. `loadline init` writes this block and replaces it whole. Text outside it is safe. -->
## Loadline

The command `loadline` keeps the documents that agents rely on here small, linked and current. If it is missing, use `gh loadline` instead, or see https://github.com/LucasHolik/gh-loadline for how to install it.

- Before you write a change, run `loadline context <path>` for each file or folder and read the decisions, bugs and edge cases that apply there.
- Before you commit, run `loadline check`, and correct what it reports.
- To record a decision that is made, run `loadline new decision \"<title>\" --path \"<file>\" --status accepted`. For a bug or edge case, use `bug` or `edge-case`, without `--status`. Then write the text in the file that it prints.
- If a file is too long, shorten it. Never raise a limit in loadline.toml or a number in loadline-baseline.toml unless a person agrees.
<!-- loadline end -->";

fn init(sandbox: &Sandbox, folder: &Path, args: &[&str]) -> Run {
    run(&mut sandbox.loadline(folder, &[&["init"], args].concat()))
}

fn repo_with(sandbox: &Sandbox, files: &[(&str, &str)]) -> PathBuf {
    let repo = sandbox.repo("repo");
    for (path, contents) in files {
        write(&repo, path, contents);
    }
    repo
}

/// Runs it, first with `--dry-run`, which must say the same and change nothing. Returns what
/// goes to stdout.
#[track_caller]
fn set_up(sandbox: &Sandbox, repo: &Path) -> String {
    let before = snapshot(repo);
    let dry = init(sandbox, repo, &["--dry-run"]);
    assert_eq!((dry.code, dry.stderr.as_str()), (Some(0), ""), "{dry:?}");
    assert_eq!(snapshot(repo), before);
    let run = init(sandbox, repo, &[]);
    assert_eq!((run.code, run.stderr.as_str()), (Some(0), ""), "{run:?}");
    let is_changed = snapshot(repo) != before;
    let start = "Nothing was written, because of --dry-run. This is what `loadline init` would \
                 say:\n\n";
    let start = if is_changed { start } else { "" };
    assert_eq!(dry.stdout, start.to_owned() + &run.stdout);
    assert_eq!(is_changed, !run.stdout.starts_with(NOTHING), "{run:?}");
    run.stdout
}

/// Runs it, and then again with nothing left to write.
#[track_caller]
fn set_up_twice(sandbox: &Sandbox, repo: &Path) -> String {
    let text = set_up(sandbox, repo);
    let after = snapshot(repo);
    assert_has(&set_up(sandbox, repo), &[NOTHING]);
    assert_eq!(snapshot(repo), after);
    text
}

#[track_caller]
fn assert_refused(sandbox: &Sandbox, repo: &Path, expected: &[&str]) {
    let before = snapshot(repo);
    let run = init(sandbox, repo, &[]);
    assert_failure(&run, expected);
    let dry = init(sandbox, repo, &["--dry-run"]);
    assert_eq!(format!("{dry:?}"), format!("{run:?}"));
    assert_eq!(snapshot(repo), before);
}

#[track_caller]
fn assert_passes(sandbox: &Sandbox, repo: &Path) -> String {
    let run = check(sandbox, repo);
    assert_eq!((run.code, run.stderr.as_str()), (Some(0), ""), "{run:?}");
    run.stdout
}

/// Every file outside `.git`, with its contents. A symlink has its target.
fn snapshot(repo: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut found = BTreeMap::new();
    let mut folders = vec![repo.to_owned()];
    while let Some(folder) = folders.pop() {
        for entry in fs::read_dir(folder).unwrap() {
            let entry = entry.unwrap();
            let kind = entry.file_type().unwrap();
            if kind.is_symlink() {
                let target = fs::read_link(entry.path()).unwrap();
                found.insert(entry.path(), target.to_string_lossy().as_bytes().to_vec());
            } else if !kind.is_dir() {
                found.insert(entry.path(), fs::read(entry.path()).unwrap());
            } else if entry.file_name() != ".git" {
                folders.push(entry.path());
            }
        }
    }
    found
}

#[track_caller]
fn assert_has(text: &str, expected: &[&str]) {
    for own in expected {
        assert!(text.contains(own), "{own:?} is not in {text}");
    }
}

#[track_caller]
fn assert_lacks(text: &str, unexpected: &[&str]) {
    for own in unexpected {
        assert!(!text.contains(own), "{own:?} is in {text}");
    }
}

fn read(repo: &Path, path: &str) -> String {
    fs::read_to_string(repo.join(path)).unwrap()
}

/// The lines with indent that come after a line with this end, which are to be used as they
/// are.
#[track_caller]
fn lines_after(text: &str, end: &str) -> String {
    let mut lines = text.lines().skip_while(|own| !own.ends_with(end)).skip(1);
    let first = lines.find(|own| !own.is_empty()).expect(end);
    let rest = lines.take_while(|own| !own.is_empty());
    let lines = std::iter::once(first).chain(rest);
    lines
        .map(|own| own.trim_start().to_owned() + "\n")
        .collect()
}

/// The command between backticks that starts with this.
#[track_caller]
fn command_in<'t>(text: &'t str, start: &str) -> &'t str {
    let mut parts = text.split('`').skip(1).step_by(2);
    parts.find(|own| own.starts_with(start)).expect(start)
}

/// The entries of the baseline, without its comments.
fn entries(repo: &Path) -> Vec<(String, usize)> {
    let text = read(repo, BASELINE);
    let lines = text.lines().filter(|own| own.starts_with('"'));
    let entry = |line: &str| {
        let (path, tokens) = line.split_once(" = ").unwrap();
        let tokens = tokens.split(' ').next().unwrap();
        (path.trim_matches('"').to_owned(), tokens.parse().unwrap())
    };
    lines.map(entry).collect()
}

/// The size that `check` gives a file.
fn tokens(sandbox: &Sandbox, repo: &Path, path: &str) -> usize {
    let json = run(&mut sandbox.loadline(repo, &["check", "--json"])).stdout;
    let start = format!("{{\"path\":\"{path}\",\"tokens\":");
    let own = json
        .split(&start)
        .last()
        .unwrap()
        .split(',')
        .next()
        .unwrap();
    own.trim().parse().unwrap_or_else(|_| panic!("{json}"))
}

fn text_of(tokens: usize) -> String {
    "word".repeat(tokens - 1) + "end\n"
}

fn block(sandbox: &Sandbox) -> String {
    let repo = sandbox.repo("only-the-block");
    init(sandbox, &repo, &[]);
    let text = read(&repo, AGENTS);
    fs::remove_dir_all(&repo).unwrap();
    text
}

#[test]
fn an_empty_repository_gets_everything() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    let text = set_up_twice(&sandbox, &repo);
    let expected = [
        "Loadline is set up here:\n- AGENTS.md: created, ",
        "- CLAUDE.md: created, with the line `@AGENTS.md`",
        "- loadline.toml: created, with the `[records]` table",
        "- loadline-baseline.toml: created, without entries, because no file is over its limit\n",
        "What to do next:\n1. Run `loadline check`, and commit AGENTS.md, CLAUDE.md, \
         loadline-baseline.toml and loadline.toml.\n",
        "git config --global alias.loadline '!gh loadline'",
    ];
    assert_has(&text, &expected);
    assert_eq!(read(&repo, CLAUDE), "@AGENTS.md\n");
    assert_eq!(snapshot(&repo).len(), 4);
    assert_has(&read(&repo, CONFIG), &["\n[records]\n"]);
    assert_has(
        &read(&repo, BASELINE),
        &["# Files that were over", "\n[files]\n"],
    );
    assert_passes(&sandbox, &repo);
    let again = init(&sandbox, &repo, &[]);
    assert_eq!(again.stdout, format!("{NOTHING}\n"));
    // It is all still right once it is committed.
    sandbox.commit(&repo);
    assert_eq!(init(&sandbox, &repo, &[]).stdout, again.stdout);
}

/// Every agent loads it in every session, and it must be true and harmless from the start.
#[test]
fn the_block_is_small_and_gives_no_finding() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    set_up(&sandbox, &repo);
    let block = read(&repo, AGENTS);
    assert!(block.starts_with(START) && block.ends_with(&format!("\n{END}\n")));
    assert!(block.lines().count() <= 12, "{block}");
    let size = tokens(&sandbox, &repo, AGENTS);
    assert!(size <= 300, "{size}");
    for id in [None, Some("D-001"), Some("B-001"), Some("E-001")] {
        if let Some(id) = id {
            let (kind, status) = match &id[..1] {
                "D" => ("decisions", "accepted"),
                "B" => ("bugs", "open"),
                _ => ("edge-cases", "open"),
            };
            let record = format!("---\nid: {id}\ntitle: A\nstatus: {status}\n---\n\nText.\n");
            write(&repo, format!("docs/{kind}/{id}-a.md"), record);
        }
        let run = run(&mut sandbox.loadline(&repo, &["check", "--strict"]));
        assert_eq!(run.code, Some(0), "{run:?}");
        assert_eq!(run.stdout.lines().count(), 1, "{run:?}");
    }
    // What it says to run is there.
    for command in ["context", "check", "new"] {
        assert_has(&block, &[&format!("`loadline {command}")]);
        let run = run(&mut sandbox.loadline(&repo, &[command, "--help"]));
        assert_eq!(run.code, Some(0), "{run:?}");
    }
    let args = ["new", "decision", "<title>", "--path", "AGENTS.md"];
    assert_has(&block, &["loadline new decision \"<title>\" --path \""]);
    assert_eq!(run(&mut sandbox.loadline(&repo, &args)).code, Some(0));
}

/// Agents ran `context` in the same step as their first edit, too late to read it.
#[test]
fn the_block_says_to_read_what_applies_before_writing() {
    let sandbox = Sandbox::new();
    let block = block(&sandbox);
    let line = block.lines().find(|own| own.contains("`loadline context"));
    let line = line.unwrap();
    assert!(line.starts_with("- Before you write a change, "), "{line}");
    assert_has(line, &[" and read the decisions, bugs and edge cases"]);
}

/// Whoever pastes it only fills in the two names.
#[test]
fn the_command_of_the_block_records_a_decision_that_is_made() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    set_up(&sandbox, &repo);
    let block = read(&repo, AGENTS);
    let command = command_in(&block, "loadline new decision");
    let command = command
        .replace("<title>", "Use X")
        .replace("<file>", AGENTS);
    // Every second part is between quotes.
    let parts = command.split('"').enumerate();
    let args: Vec<_> = parts
        .flat_map(|(index, own)| match index % 2 {
            0 => own.split_whitespace().collect(),
            _ => vec![own],
        })
        .collect();
    assert_eq!(args[0], "loadline");
    let made = run(&mut sandbox.loadline(&repo, &args[1..]));
    assert_eq!((made.code, &*made.stderr), (Some(0), ""), "{made:?}");
    let record = read(&repo, made.stdout.trim_end());
    let expected = ["title: Use X\nstatus: accepted\n", "  - AGENTS.md\n"];
    assert_has(&record, &expected);
    // The other two, as it says.
    assert_has(&block, &["`bug`", "`edge-case`", "without `--status`"]);
    for kind in ["bug", "edge-case"] {
        let made = run(&mut sandbox.loadline(&repo, &["new", kind, "A", "--path", AGENTS]));
        assert_eq!((made.code, &*made.stderr), (Some(0), ""), "{made:?}");
        assert_has(&read(&repo, made.stdout.trim_end()), &["status: open\n"]);
    }
    assert_passes(&sandbox, &repo);
    // Where a decision has other statuses, the answer names them.
    let own = "version = 1\n[records.decision]\nopen = [\"open\"]\nactive = [\"ruled\"]\n\
               retired = [\"superseded\"]\n";
    let own = [(CONFIG, own)];
    let other = Sandbox::new();
    let repo = repo_with(&other, &own);
    let refused = run(&mut other.loadline(&repo, &args[1..]));
    let expected = "`accepted` is not a status of the type `decision`. It has `open`, `ruled`";
    assert_eq!(refused.code, Some(2), "{refused:?}");
    assert_has(&refused.stderr, &[expected]);
}

#[test]
fn a_repository_with_everything_stays_as_it_is() {
    let sandbox = Sandbox::new();
    let agents = format!("# Ours\n\n{}\nMore.\n", block(&sandbox));
    let repo = repo_with(
        &sandbox,
        &[
            (AGENTS, &agents),
            (CLAUDE, "Read @AGENTS.md\n"),
            (CONFIG, TABLE),
            (BASELINE, "version = 1\n"),
        ],
    );
    assert_eq!(set_up(&sandbox, &repo), format!("{NOTHING}\n"));
}

/// A person's own text is never changed, whatever its line endings and its end are.
#[test]
fn the_text_of_a_person_stays_as_it_is() {
    let sandbox = Sandbox::new();
    let block = block(&sandbox);
    let with_returns = block.replace('\n', "\r\n");
    for (own, expected) in [
        ("# A\r\n\r\nB\r\n", format!("\r\n{with_returns}")),
        ("\u{feff}# A\n", format!("\n{block}")),
        ("# A", format!("\n\n{}", block.trim_end())),
        ("# A\n\n\n", block.clone()),
    ] {
        let repo = repo_with(&sandbox, &[(AGENTS, own), (CLAUDE, "@AGENTS.md\r\n")]);
        set_up_twice(&sandbox, &repo);
        assert_eq!(read(&repo, AGENTS), own.to_owned() + &expected);
        assert_eq!(read(&repo, CLAUDE), "@AGENTS.md\r\n");
        assert_passes(&sandbox, &repo);
        fs::remove_dir_all(repo).unwrap();
    }
}

#[test]
fn a_block_that_somebody_edited_is_replaced_and_its_lines_are_named() {
    let sandbox = Sandbox::new();
    let repo = repo_with(&sandbox, &[(AGENTS, "# Ours\n")]);
    set_up(&sandbox, &repo);
    let whole = read(&repo, AGENTS) + "\nBelow.\n";
    let edited = whole.replace("## Loadline\n", "## Ours\n\nRun \u{1b}[31mthis.\n");
    write(&repo, AGENTS, edited);
    let text = set_up_twice(&sandbox, &repo);
    let expected = [
        "- AGENTS.md: its block had other text, from somebody who edited it or from another version",
        "`git diff` shows the old text if it was committed or staged",
        "These lines are gone:\n    ## Ours\n    Run \\u{1b}[31mthis.\n",
    ];
    assert_has(&text, &expected);
    assert_eq!(read(&repo, AGENTS), whole);
    // Only the block was written.
    assert_has(&text, &["and commit AGENTS.md.\n"]);
}

/// Prettier wants one on each side, and would add them (B-015).
#[test]
fn the_block_has_one_blank_line_inside_each_mark() {
    let sandbox = Sandbox::new();
    let block = block(&sandbox);
    let lines: Vec<_> = block.lines().collect();
    let [start, "", first, .., last, "", end] = lines[..] else {
        panic!("{block}");
    };
    assert!(start.starts_with(START) && end == END, "{block}");
    assert!(!first.is_empty() && !last.is_empty(), "{block}");
}

#[test]
fn the_block_of_0_4_0_only_gets_its_blank_lines() {
    let sandbox = Sandbox::new();
    let block = block(&sandbox);
    for line_end in ["\n", "\r\n"] {
        let file_with = |block: &str| {
            let text = format!("# Ours\n\n\nAbove.  \n\n{block}\n\n\n* Below.\n\tEnd");
            text.replace('\n', line_end)
        };
        let repo = repo_with(&sandbox, &[(AGENTS, &file_with(BLOCK_OF_0_4_0))]);
        let text = set_up_twice(&sandbox, &repo);
        assert_has(&text, &[BLANK_LINES]);
        assert_lacks(&text, &["somebody", "git diff"]);
        assert_eq!(read(&repo, AGENTS), file_with(block.trim_end()));
        assert_passes(&sandbox, &repo);
        fs::remove_dir_all(repo).unwrap();
    }
}

#[test]
fn the_block_as_prettier_writes_it_is_left_alone() {
    let sandbox = Sandbox::new();
    let block = BLOCK_OF_0_4_0
        .replace("\n## Loadline\n", "\n\n## Loadline\n")
        .replace(END, &format!("\n{END}"));
    let agents = format!("# Ours\n\n{block}\n");
    for agents in [agents.replace('\n', "\r\n"), agents] {
        let files = [
            (AGENTS, &*agents),
            (CLAUDE, "@AGENTS.md\n"),
            (CONFIG, TABLE),
            (BASELINE, "version = 1\n"),
        ];
        let repo = repo_with(&sandbox, &files);
        assert_eq!(set_up(&sandbox, &repo), format!("{NOTHING}\n"));
        fs::remove_dir_all(repo).unwrap();
    }
}

/// Nothing that somebody wrote is gone from any of them, but more than blank lines differ.
#[test]
fn a_block_with_a_line_deleted_moved_or_doubled_had_other_text() {
    let sandbox = Sandbox::new();
    let block = block(&sandbox);
    let line_with = |own: &str| {
        let line = block.lines().find(|line| line.contains(own)).unwrap();
        format!("{line}\n")
    };
    let (first, second) = (
        line_with("`loadline context"),
        line_with("`loadline check`"),
    );
    for edited in [
        block.replace(&first, ""),
        block.replace(&format!("{first}{second}"), &format!("{second}{first}")),
        block.replace(&first, &first.repeat(2)),
    ] {
        assert_ne!(edited, block);
        let repo = repo_with(&sandbox, &[(AGENTS, &edited)]);
        let text = set_up_twice(&sandbox, &repo);
        assert_has(&text, &[OTHER_TEXT]);
        assert_lacks(&text, &["only blank lines"]);
        assert_eq!(read(&repo, AGENTS), block);
        fs::remove_dir_all(repo).unwrap();
    }
}

#[test]
fn a_block_without_both_marks_stops_everything() {
    let sandbox = Sandbox::new();
    let block = block(&sandbox);
    let repo = sandbox.repo("repo");
    let without_end = block.replace(END, "");
    let without_start = block.lines().skip(1).collect::<Vec<_>>().join("\n");
    let twice = format!("{block}\n{block}");
    let in_code = format!("A\n\n~~~\n{block}~~~\n");
    for (own, expected) in [
        (without_end, "This file has the start mark on line 1. "),
        (without_start, "This file has the end mark on line 11"),
        (
            twice,
            "the start mark on line 1, the end mark on line 12, the start mark on line 14 ",
        ),
        (
            in_code,
            "the start mark on line 4, which is in a code block",
        ),
        (
            format!("{END}\n{START} -->\n"),
            "the end mark on line 1 and the start mark on line 2.",
        ),
    ] {
        write(&repo, AGENTS, &own);
        assert_refused(
            &sandbox,
            &repo,
            &["error: AGENTS.md:", expected, "Nothing was changed."],
        );
    }
}

/// An agent would read a block there as code, or not at all.
#[test]
fn a_file_that_ends_in_open_code_is_refused() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    for own in ["# A\n\n```sh\nls\n", "# A\n\n<!-- later\nB\n"] {
        write(&repo, AGENTS, own);
        assert_refused(
            &sandbox,
            &repo,
            &["AGENTS.md:3: something starts here and never ends"],
        );
    }
}

#[test]
fn a_file_that_is_no_text_is_refused() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    for own in [&b"caf\xe9\n"[..], b"\xff\xfeA\0B\0", b"a\0b"] {
        write(&repo, AGENTS, own);
        assert_refused(
            &sandbox,
            &repo,
            &["AGENTS.md is not valid UTF-8", "Save it as UTF-8."],
        );
    }
    write(&repo, AGENTS, vec![b'x'; (10 << 20) + 1]);
    assert_refused(
        &sandbox,
        &repo,
        &["AGENTS.md cannot be read: it is 10.1 MiB"],
    );
    fs::remove_file(repo.join(AGENTS)).unwrap();
    fs::create_dir(repo.join(AGENTS)).unwrap();
    assert_refused(
        &sandbox,
        &repo,
        &["AGENTS.md cannot be read: it is a folder"],
    );
}

/// The first thing that anybody does with the file.
#[test]
fn the_example_in_the_config_works_without_its_comment_marks() {
    let sandbox = Sandbox::new();
    for agents in ["Ours.\n", "See D-404.\n"] {
        let repo = repo_with(&sandbox, &[(AGENTS, agents), ("docs/plan.md", "Ours.\n")]);
        set_up(&sandbox, &repo);
        let old = read(&repo, CONFIG);
        let lines = old.lines().map(|own| {
            let bare = own.strip_prefix("# ").unwrap_or_default();
            let is_example = bare.starts_with(['[', '"']);
            if is_example { bare } else { own }.to_owned() + "\n"
        });
        let new: String = lines.collect();
        assert_eq!(old.len() - new.len(), 4, "{new}");
        assert_eq!(old.contains("\n[records]\n"), agents == "Ours.\n");
        for more in ["", "[records]\n"] {
            if more.is_empty() || !old.contains("\n[records]\n") {
                write(&repo, CONFIG, new.clone() + more);
                let run = run(&mut sandbox.loadline(&repo, &["check", "--json"]));
                assert_has(
                    &run.stdout,
                    &["\"path\":\"docs/plan.md\"", "\"limit\":5000"],
                );
            }
        }
        fs::remove_dir_all(repo).unwrap();
    }
}

#[test]
fn a_mistake_in_the_config_stops_it() {
    let sandbox = Sandbox::new();
    let repo = repo_with(&sandbox, &[(CONFIG, "version = 1\n[limit]\n")]);
    assert_refused(&sandbox, &repo, &["loadline.toml:2: "]);
    write(&repo, CONFIG, TABLE);
    write(&repo, BASELINE, "version = 1\nfiles = 3\n");
    assert_refused(&sandbox, &repo, &["loadline-baseline.toml:2: "]);
}

mod baseline {
    use super::*;

    #[test]
    fn the_first_one_has_every_file_that_is_too_long() {
        let sandbox = Sandbox::new();
        let record = format!(
            "---\nid: D-001\ntitle: A\nstatus: accepted\n---\n\n{}",
            text_of(1_600)
        );
        let repo = repo_with(
            &sandbox,
            &[
                (AGENTS, &text_of(3_900)),
                ("app/CLAUDE.md", &text_of(5_000)),
                ("lib/GEMINI.md", "@../AGENTS.md\n"),
                ("docs/decisions/D-001-a.md", &record),
                ("docs/plan.md", &text_of(9_000)),
            ],
        );
        let text = set_up_twice(&sandbox, &repo);
        let now = assert_passes(&sandbox, &repo);
        assert_has(&now, &["5 files in the baseline"]);
        assert_lacks(&now, &["can lower"]);
        let own = entries(&repo);
        let paths: Vec<_> = own.iter().map(|(path, _)| path.as_str()).collect();
        let expected = [
            AGENTS,
            CLAUDE,
            "app/CLAUDE.md",
            "docs/decisions/D-001-a.md",
            "lib/GEMINI.md",
        ];
        assert_eq!(paths, expected);
        assert_eq!(own[2].1, 5_000);
        for (path, size) in &own {
            assert_eq!(tokens(&sandbox, &repo, path), *size);
        }
        // Only the block took this one over its limit.
        let grown = own[0].1 - 3_900;
        let size = own[0].1 % 1_000;
        let expected = format!(
            "\n    AGENTS.md: 4,{size} tokens, {grown} of them from this, over the limit of 4,000\n"
        );
        assert_has(
            &text,
            &[
                &expected,
                "app/CLAUDE.md: 5,000 tokens, over the limit of 4,000",
            ],
        );
    }

    /// Whoever adds the table later gets no error about length.
    #[test]
    fn records_have_entries_even_without_the_table() {
        let sandbox = Sandbox::new();
        let record = format!(
            "---\nid: D-001\ntitle: A\nstatus: accepted\n---\n\n{}",
            text_of(1_600)
        );
        let files = [
            (CONFIG, "version = 1\n[limits]\n\"docs/a.md\" = 10\n"),
            ("docs/a.md", "x"),
            ("docs/decisions/D-001-a.md", &record),
        ];
        let repo = repo_with(&sandbox, &files);
        let text = set_up_twice(&sandbox, &repo);
        assert_eq!(entries(&repo).len(), 1);
        assert_lacks(&text, &["- loadline.toml"]);
        assert_eq!(lines_after(&text, "citations and links:"), "[records]\n");
        assert_passes(&sandbox, &repo);
        write(&repo, CONFIG, read(&repo, CONFIG) + "[records]\n");
        assert_has(&assert_passes(&sandbox, &repo), &["1 file in the baseline"]);
        // Then there is nothing left to say.
        assert_eq!(set_up(&sandbox, &repo), format!("{NOTHING}\n"));
    }

    /// Otherwise a second run would be a way round the limits.
    #[test]
    fn a_file_that_became_too_long_between_two_runs_gets_no_entry() {
        let sandbox = Sandbox::new();
        let repo = sandbox.repo("repo");
        set_up(&sandbox, &repo);
        let old = snapshot(&repo);
        let agents = text_of(5_000) + &read(&repo, AGENTS);
        write(&repo, AGENTS, &agents);
        write(&repo, "app/AGENTS.md", text_of(6_000));
        let before = check(&sandbox, &repo);
        assert_eq!(before.code, Some(1));
        let text = set_up(&sandbox, &repo);
        assert_has(
            &text,
            &[
                NOTHING,
                "1. Correct this, on which `loadline check` fails. It is no new problem",
                "error: AGENTS.md is 5,",
                "error: app/AGENTS.md is 6,000 tokens",
            ],
        );
        // Nor if the block has to be written again.
        write(&repo, AGENTS, agents.replace("## Loadline", "## Old"));
        set_up(&sandbox, &repo);
        assert_eq!(read(&repo, AGENTS), agents);
        assert_eq!(check(&sandbox, &repo).stdout, before.stdout);
        let baseline = repo.join(BASELINE);
        assert_eq!(fs::read(&baseline).unwrap(), old[&baseline]);
    }

    /// The one way in which a command raises an entry: for what `init` itself wrote.
    #[test]
    fn a_block_that_has_grown_gets_room_and_nothing_else_does() {
        let sandbox = Sandbox::new();
        let block = block(&sandbox);
        let old_block = format!("{START} (old) -->\nShort.\n{END}\n");
        let own = |tokens| text_of(tokens) + "\n" + &old_block;
        let sizes = |repo: &Path| {
            let size = |path| tokens(&sandbox, repo, path);
            (size(AGENTS), size(CLAUDE))
        };
        for (first, comment) in [(5_000, " # why"), (3_900, "")] {
            let repo = repo_with(
                &sandbox,
                &[
                    (AGENTS, &own(first)),
                    (CLAUDE, "@AGENTS.md\n@other.md\n"),
                    ("other.md", "Text of ours.\n"),
                    ("GEMINI.md", &text_of(6_000)),
                    (CONFIG, TABLE),
                ],
            );
            let (agents, claude) = sizes(&repo);
            let mut baseline = "version = 1\r\n[files]\r\n\"GEMINI.md\" = 7000\r\n".to_owned();
            if first > 4_000 {
                baseline += &format!("\"AGENTS.md\" = {agents}{comment}\r\n");
                baseline += &format!("\"CLAUDE.md\" = {claude}\r\n");
            }
            write(&repo, BASELINE, &baseline);
            assert_passes(&sandbox, &repo);
            let text = set_up_twice(&sandbox, &repo);
            assert_eq!(read(&repo, AGENTS), text_of(first) + "\n" + &block);
            assert_passes(&sandbox, &repo);
            let (new_agents, new_claude) = sizes(&repo);
            assert_eq!(new_agents - agents, new_claude - claude);
            let expected = [
                ("GEMINI.md".to_owned(), 7_000),
                (AGENTS.to_owned(), new_agents),
                (CLAUDE.to_owned(), new_claude),
            ];
            assert_eq!(entries(&repo), expected);
            assert_eq!(
                read(&repo, BASELINE).matches("# why").count(),
                comment.len() / 6
            );
            assert_eq!(read(&repo, BASELINE).lines().count(), 5);
            assert_has(
                &text,
                &["loadline-baseline.toml: room for what this wrote, and for nothing else:"],
            );
            let plain = text.replace(',', "");
            let expected = if first > 4_000 {
                format!("AGENTS.md: raised from {agents} to {new_agents} tokens")
            } else {
                format!("AGENTS.md: a new entry of {new_agents} tokens")
            };
            assert_has(&plain, &[&expected]);
            fs::remove_dir_all(repo).unwrap();
        }
    }

    /// What is wrong stays wrong, and gets no worse for other files.
    #[test]
    fn an_error_from_before_is_not_hidden() {
        let sandbox = Sandbox::new();
        for (baseline, limit, most) in [
            ("version = 1\n", 4_000, 4_000),
            ("version = 1\n[files]\n\"AGENTS.md\" = 4500\n", 4_000, 4_500),
            // The new file has a lower limit, and an entry from before.
            ("version = 1\n[files]\n\"CLAUDE.md\" = 4100\n", 4_600, 4_600),
        ] {
            let config = format!("{TABLE}[limits]\n\"AGENTS.md\" = {limit}\n");
            let files = [
                (AGENTS, text_of(5_000)),
                ("lib/GEMINI.md", text_of(3_999)),
                (CONFIG, config),
                (BASELINE, baseline.to_owned()),
            ];
            let files: Vec<_> = files.iter().map(|(path, own)| (*path, &**own)).collect();
            let repo = repo_with(&sandbox, &files);
            let count = |run: Run| {
                assert_eq!(run.code, Some(1), "{run:?}");
                let lines = run.stdout.lines().filter(|own| own.starts_with("error: "));
                lines.count()
            };
            assert_eq!(count(check(&sandbox, &repo)), 1);
            let text = set_up_twice(&sandbox, &repo);
            assert_has(
                &text,
                &["`init` never hides one:\n\n     error: AGENTS.md is 5,"],
            );
            assert_eq!(count(check(&sandbox, &repo)), 1);
            // CLAUDE.md gets no room for what AGENTS.md may not have.
            let import = tokens(&sandbox, &repo, CLAUDE) - tokens(&sandbox, &repo, AGENTS);
            let room = entries(&repo).into_iter().find(|own| own.0 == CLAUDE);
            assert_eq!(room.map(|own| own.1), Some(most + import));
            let own = entries(&repo).into_iter().find(|own| own.0 == AGENTS);
            assert_eq!(own.map(|own| own.1), (most == 4_500).then_some(4_500));
            // Once somebody shortens the file to what it may have, all is well, although
            // CLAUDE.md loads it too.
            let block = tokens(&sandbox, &repo, AGENTS) - 5_000;
            let own = read(&repo, AGENTS).replacen(&text_of(5_000), &text_of(most - block), 1);
            write(&repo, AGENTS, own);
            assert_passes(&sandbox, &repo);
            fs::remove_dir_all(repo).unwrap();
        }
    }

    /// The new CLAUDE.md must not pay for what is right by now.
    #[test]
    fn a_shorter_block_can_correct_an_error() {
        let sandbox = Sandbox::new();
        let block = format!("{START} (old) -->\n{}{END}\n", text_of(1_000));
        let agents = text_of(5_000) + "\n" + &block;
        for entry in ["\"AGENTS.md\" = 5500", "\"other.md\" = 1"] {
            let is_named = entry.contains(AGENTS);
            let limit = if is_named { 4_000 } else { 5_500 };
            let config = format!("{TABLE}[limits]\n\"AGENTS.md\" = {limit}\n");
            let baseline = format!("version = 1\n[files]\n{entry}\n");
            let files = [(AGENTS, &*agents), (CONFIG, &config), (BASELINE, &baseline)];
            let repo = repo_with(&sandbox, &files);
            assert_eq!(check(&sandbox, &repo).code, Some(1));
            set_up_twice(&sandbox, &repo);
            assert_passes(&sandbox, &repo);
            let size = tokens(&sandbox, &repo, CLAUDE);
            assert!(entries(&repo).contains(&(CLAUDE.to_owned(), size)));
            fs::remove_dir_all(repo).unwrap();
        }
    }

    /// The new CLAUDE.md loads all of AGENTS.md, and may have a lower limit.
    #[test]
    fn a_new_claude_file_gets_an_entry() {
        let sandbox = Sandbox::new();
        let repo = repo_with(
            &sandbox,
            &[
                (AGENTS, &text_of(6_000)),
                (
                    CONFIG,
                    "version = 1\n[records]\n[limits]\n\"AGENTS.md\" = 9000\n",
                ),
                (BASELINE, "version = 1\n"),
            ],
        );
        let text = set_up_twice(&sandbox, &repo);
        assert_has(&text, &["\n    CLAUDE.md: a new entry of 6,"]);
        let size = tokens(&sandbox, &repo, CLAUDE);
        assert_eq!(entries(&repo), [(CLAUDE.to_owned(), size)]);
        assert_passes(&sandbox, &repo);
    }

    /// The block takes both files over, and neither was too long before.
    #[test]
    fn a_new_claude_file_has_room_for_a_block_that_takes_both_over() {
        let sandbox = Sandbox::new();
        let files = [
            (AGENTS, &*text_of(3_900)),
            (CONFIG, TABLE),
            (BASELINE, "version = 1\n"),
        ];
        let repo = repo_with(&sandbox, &files);
        assert_passes(&sandbox, &repo);
        set_up_twice(&sandbox, &repo);
        assert_passes(&sandbox, &repo);
        let expected = [AGENTS, CLAUDE].map(|own| (own.to_owned(), tokens(&sandbox, &repo, own)));
        assert!(expected[0].1 > 4_000);
        assert_eq!(entries(&repo), expected);
    }

    /// Limits lower than Loadline's own text are met only by what it wrote itself, so they
    /// must give no new error, whether or not there is a baseline.
    #[test]
    fn files_that_it_creates_have_room_whatever_their_limits_are() {
        let sandbox = Sandbox::new();
        let limits = [
            "\"AGENTS.md\" = 200\n",
            "\"CLAUDE.md\" = 200\n",
            "\"AGENTS.md\" = 200\n\"CLAUDE.md\" = 100\n",
        ];
        for limits in limits {
            for baseline in [
                None,
                Some("version = 1\n[files]\n"),
                Some("version = 1\n[files]\n\"AGENTS.md\" = 210\n"),
            ] {
                let config = format!("{TABLE}[limits]\n{limits}");
                let repo = repo_with(&sandbox, &[(CONFIG, &config)]);
                if let Some(baseline) = baseline {
                    write(&repo, BASELINE, baseline);
                }
                assert_passes(&sandbox, &repo);
                let text = set_up_twice(&sandbox, &repo);
                assert_passes(&sandbox, &repo);
                assert_lacks(&text, &["Correct this"]);
                let limited = |name: &&str| limits.contains(*name);
                let expected = [AGENTS, CLAUDE].into_iter().filter(limited);
                let expected =
                    expected.map(|name| (name.to_owned(), tokens(&sandbox, &repo, name)));
                let mut expected: Vec<_> = expected.collect();
                if baseline.is_some_and(|own| own.contains(AGENTS)) && !limited(&AGENTS) {
                    expected.insert(0, (AGENTS.to_owned(), 210));
                }
                assert_eq!(entries(&repo), expected, "{limits}, {baseline:?}");
                fs::remove_dir_all(repo).unwrap();
            }
        }
    }

    /// What CLAUDE.md loads has one import more on its way, so it may be far less than what
    /// AGENTS.md is over its limit.
    #[test]
    fn a_new_claude_file_may_load_less_than_the_agents_file() {
        let sandbox = Sandbox::new();
        let long = text_of(50_000);
        let files = [
            (AGENTS, "@1.md\n"),
            ("1.md", "@2.md\n"),
            ("2.md", "@3.md\n"),
            ("3.md", "@4.md\n"),
            ("4.md", &long),
            (CONFIG, TABLE),
            (BASELINE, "version = 1\n"),
        ];
        let repo = repo_with(&sandbox, &files);
        assert_eq!(check(&sandbox, &repo).code, Some(1));
        set_up_twice(&sandbox, &repo);
        assert!(tokens(&sandbox, &repo, AGENTS) > 50_000);
        assert!(tokens(&sandbox, &repo, CLAUDE) < 1_000);
        assert_eq!(entries(&repo), []);
    }

    #[cfg(unix)]
    #[track_caller]
    fn kill_at_the_first_long_file(sandbox: &Sandbox, repo: &Path) {
        let mut command = sandbox.command("sh", repo);
        // A file may have 4 KiB, or 8 in some shells. One that is longer ends the process.
        command.args(["-c", "ulimit -c 0; ulimit -f 8; exec \"$@\"", "sh"]);
        let killed = run(command.args([env!("CARGO_BIN_EXE_loadline"), "init"]));
        assert_eq!(killed.code, None, "{killed:?}");
    }

    /// B-007. Of two runs at the same moment, only one can create a file. The other must stop
    /// there, before it changes a file that it would then undo for both.
    #[cfg(unix)]
    #[test]
    fn new_files_come_before_one_that_is_changed() {
        let sandbox = Sandbox::new();
        let agents = text_of(3_950);
        let repo = repo_with(&sandbox, &[(AGENTS, &agents)]);
        kill_at_the_first_long_file(&sandbox, &repo);
        assert_eq!(read(&repo, AGENTS), agents);
        assert_has(&read(&repo, CONFIG), &["[records]"]);
        assert_has(&read(&repo, BASELINE), &[AGENTS]);
        assert_eq!(read(&repo, CLAUDE), "@AGENTS.md\n");
        set_up_twice(&sandbox, &repo);
        assert_passes(&sandbox, &repo);
        // Only the text for AGENTS.md needs room in the baseline, so CLAUDE.md is there first.
        let sandbox = Sandbox::new();
        let baseline = format!("version = 1\n# {}\n[files]\n", "x".repeat(20_000));
        let repo = repo_with(&sandbox, &[(AGENTS, &agents), (BASELINE, &baseline)]);
        kill_at_the_first_long_file(&sandbox, &repo);
        assert_eq!(read(&repo, BASELINE), baseline);
        assert_has(&read(&repo, CONFIG), &["[records]"]);
        assert_eq!(read(&repo, CLAUDE), "@AGENTS.md\n");
        assert_eq!(read(&repo, AGENTS), agents);
        set_up_twice(&sandbox, &repo);
        assert_passes(&sandbox, &repo);
    }

    /// The baseline is written first (D-043). If it came last, the next run would find an
    /// AGENTS.md that is over its limit, and nothing would show that it is Loadline's text.
    #[cfg(unix)]
    #[test]
    fn a_run_that_is_killed_can_be_completed() {
        let sandbox = Sandbox::new();
        let config = format!("{TABLE}[limits]\n\"AGENTS.md\" = 200\n");
        // Longer than a file may be here, which AGENTS.md is not.
        let baseline = format!("version = 1\n# {}\n[files]\n", "x".repeat(20_000));
        let repo = repo_with(&sandbox, &[(CONFIG, &config), (BASELINE, &baseline)]);
        kill_at_the_first_long_file(&sandbox, &repo);
        assert_eq!(read(&repo, BASELINE), baseline);
        assert!(!repo.join(AGENTS).exists());
        set_up_twice(&sandbox, &repo);
        assert_passes(&sandbox, &repo);
        let size = tokens(&sandbox, &repo, AGENTS);
        assert_eq!(entries(&repo), [(AGENTS.to_owned(), size)]);
    }

    #[test]
    fn one_that_cannot_be_changed_stops_everything() {
        let sandbox = Sandbox::new();
        let repo = repo_with(
            &sandbox,
            &[
                (AGENTS, &text_of(3_950)),
                (BASELINE, "version = 1\nfiles = { \"a.md\" = 9 }\n"),
            ],
        );
        assert_refused(
            &sandbox,
            &repo,
            &["written in a way to which Loadline cannot add"],
        );
    }
}

mod records_table {
    use super::*;

    /// An index would become records without text, and `check` would pass.
    #[test]
    fn a_log_comes_before_a_list_of_its_entries() {
        let sandbox = Sandbox::new();
        let index = "# Mine\n\n- D-001: A\n- D-002: B\n- D-003: C\n- D-004: D\n";
        let old = "## Closed\n\n### D-001. A\n\nWhy.\n\n### D-002. B\n\nWhy.\n";
        let new = "## Closed\n\n### D-003. C\n\nLike D-001.\n";
        let files = [(AGENTS, index), ("docs/new.md", new), ("docs/old.md", old)];
        let repo = repo_with(&sandbox, &files);
        let expected = "     loadline import docs/old.md (2 entries)\n     loadline import \
                        docs/new.md (1 entry)\n     loadline import AGENTS.md (4 entries)\n";
        assert_has(&set_up(&sandbox, &repo), &[expected]);
        // Nothing but an index has D-004. Without it, nobody needs one.
        write(
            &repo,
            AGENTS,
            read(&repo, AGENTS).replace("- D-004: D\n", ""),
        );
        let text = set_up(&sandbox, &repo);
        assert_has(&text, &["import docs/old.md", "import docs/new.md"]);
        assert_lacks(&text, &["import AGENTS.md"]);
    }

    /// Follows the steps that are the same each time, and returns the text of the config.
    fn add_table(repo: &Path, text: &str) {
        let table = lines_after(text, "citations and links:");
        assert_eq!(table, "[records]\n");
        write(repo, CONFIG, read(repo, CONFIG) + &table);
    }

    #[test]
    fn it_is_left_out_if_check_would_fail_with_it() {
        let sandbox = Sandbox::new();
        let own = "See [this](gone.md).\n";
        let repo = repo_with(&sandbox, &[(AGENTS, own)]);
        let text = set_up_twice(&sandbox, &repo);
        assert_has(
            &text,
            &[
                "- loadline.toml: created, without the `[records]` table, because `loadline \
                 check` would find 1 problem with it\n",
                "1. Correct this, on which `loadline check` fails once it looks at records:\n\n     \
                 error: AGENTS.md:1: the link to gone.md is broken",
                "\n2. Add this line at the end of loadline.toml.",
            ],
        );
        assert_lacks(&read(&repo, CONFIG), &["records]"]);
        assert_passes(&sandbox, &repo);
        write(&repo, "gone.md", "x");
        add_table(&repo, &text);
        assert_passes(&sandbox, &repo);
        assert_eq!(set_up(&sandbox, &repo), format!("{NOTHING}\n"));
    }

    /// E-082. `check` would pass with it, but fail as soon as there is a record.
    #[test]
    fn it_is_left_out_if_a_document_cites_what_is_no_record() {
        let sandbox = Sandbox::new();
        let repo = repo_with(
            &sandbox,
            &[
                (CLAUDE, "@AGENTS.md\n\nSee D-002 and `D-003`.\n"),
                ("src/a.rs", "// E-404\n"),
            ],
        );
        let text = set_up_twice(&sandbox, &repo);
        assert_has(
            &text,
            &[
                "without the `[records]` table, because documents cite D-002 that no record has\n",
                "1. Correct these IDs, which no record has, or put backticks around those that \
                 mean no record: D-002 (CLAUDE.md:3).\n",
            ],
        );
        assert_lacks(&text, &["import", "E-404", "D-003"]);
        write(&repo, CLAUDE, "@AGENTS.md\n\nSee `D-002` and `D-003`.\n");
        add_table(&repo, &text);
        assert_passes(&sandbox, &repo);
        let args = ["new", "decision", "First"];
        assert_eq!(run(&mut sandbox.loadline(&repo, &args)).code, Some(0));
        assert_passes(&sandbox, &repo);
    }

    /// Code may have what only looks like an ID, so this does not stop it.
    #[test]
    fn a_warning_that_it_brings_is_named() {
        let sandbox = Sandbox::new();
        let record = "---\nid: E-001\ntitle: A\nstatus: open\n---\n\nText.\n";
        let files = [
            ("src/a.rs", "// E-404\n"),
            ("docs/edge-cases/E-001-a.md", record),
        ];
        let repo = repo_with(&sandbox, &files);
        let text = set_up_twice(&sandbox, &repo);
        let expected = [
            "with the `[records]` table",
            "1. Look at this, which `loadline check` did not find before",
            "     warning: src/a.rs:1: this cites E-404, but no record has that ID.",
        ];
        assert_has(&text, &expected);
        assert_has(&assert_passes(&sandbox, &repo), &["warning: src/a.rs:1:"]);
    }

    /// A baseline that exists gets no entry for a record, so the table would bring an error.
    #[test]
    fn a_long_record_without_room_is_a_reason_too() {
        let sandbox = Sandbox::new();
        let record = format!(
            "---\nid: D-001\ntitle: A\nstatus: accepted\n---\n\n{}",
            text_of(1_600)
        );
        let path = "docs/decisions/D-001-a.md";
        let repo = repo_with(&sandbox, &[(path, &record), (BASELINE, "version = 1\n")]);
        let text = set_up_twice(&sandbox, &repo);
        assert_has(
            &text,
            &[
                "would find 1 problem with it",
                "error: docs/decisions/D-001-a.md is 1,",
            ],
        );
        assert_eq!(read(&repo, BASELINE), "version = 1\n");
        assert_passes(&sandbox, &repo);
        write(&repo, path, record.replacen(&text_of(1_600), "Short.\n", 1));
        add_table(&repo, &text);
        assert_passes(&sandbox, &repo);
    }

    const LOG: &str = "# Decisions\n\n## Open\n\n### D-003. Later\n\nText.\n\n## Closed\n\n### \
                       D-001. A\n\nReplaces nothing.\n\n### D-002. Long\n\n";

    /// Runs what an output names after a word, without the arguments that follow.
    fn follow_import(sandbox: &Sandbox, repo: &Path, text: &str) -> String {
        let line = lines_after(text, "without `--write`:");
        let command = line.split(" (").next().unwrap();
        let mut args: Vec<_> = command.split(' ').skip(1).collect();
        assert_eq!(
            run(&mut sandbox.loadline(repo, &args)).code,
            Some(0),
            "{line}"
        );
        args.push("--write");
        let run = run(&mut sandbox.loadline(repo, &args));
        assert_eq!((run.code, run.stderr.as_str()), (Some(0), ""), "{run:?}");
        run.stdout
    }

    #[test]
    fn a_log_is_imported_after_init() {
        let sandbox = Sandbox::new();
        let log = LOG.to_owned() + &text_of(1_600);
        let files = [
            ("docs/log.md", log.as_str()),
            (AGENTS, "See [log](docs/log.md) and D-002.\n"),
            // A list of IDs is no log.
            ("docs/other.md", "D-001, D-002\n"),
        ];
        let repo = repo_with(&sandbox, &files);
        let text = set_up_twice(&sandbox, &repo);
        assert_has(
            &text,
            &["because documents cite D-002 and 2 more IDs that no record has"],
        );
        assert_has(
            &text,
            &[
                "1. Turn this log into records, because documents cite the IDs of its entries.",
                "docs/log.md (3 entries)\n\n   Then run it with `--write`, and do what that says.",
                "\n2. Run `loadline check`",
            ],
        );
        // Only the last run of `init` says so, or two of them would each have it added.
        assert_lacks(&text, &["[records]\n"]);
        assert_passes(&sandbox, &repo);
        let text = follow_import(&sandbox, &repo, &text);
        assert_has(
            &text,
            &[
                "loadline-baseline.toml has entries for them now",
                "2. Run `loadline init`, and do what it says. It has the line",
            ],
        );
        assert_lacks(&text, &["[records]\n"]);
        assert_passes(&sandbox, &repo);
        fs::remove_file(repo.join("docs/log.md")).unwrap();
        let own = read(&repo, AGENTS).replace("[log](docs/log.md)", "docs/decisions");
        write(&repo, AGENTS, own);
        add_table(&repo, &set_up(&sandbox, &repo));
        assert_lacks(&assert_passes(&sandbox, &repo), &["warning", "note"]);
        assert_eq!(set_up(&sandbox, &repo), format!("{NOTHING}\n"));
    }

    #[test]
    fn a_log_is_imported_before_init() {
        let sandbox = Sandbox::new();
        let log = LOG.to_owned() + &text_of(1_600);
        let files = [("docs/log.md", log.as_str()), (AGENTS, "See D-002.\n")];
        let repo = repo_with(&sandbox, &files);
        let run = run(&mut sandbox.loadline(&repo, &["import", "docs/log.md", "--write"]));
        assert_has(
            &run.stdout,
            &[
                "1. Look at the records, then delete docs/log.md.",
                "\n2. Run `loadline init`",
            ],
        );
        fs::remove_file(repo.join("docs/log.md")).unwrap();
        let text = set_up_twice(&sandbox, &repo);
        assert_has(
            &text,
            &[
                "with the `[records]` table",
                "What to do next:\n1. Run `loadline check`",
            ],
        );
        assert_eq!(entries(&repo)[0].0, "docs/decisions/D-002-long.md");
        assert_lacks(&assert_passes(&sandbox, &repo), &["warning", "note"]);
    }

    /// A log is one wherever its IDs are cited first.
    #[test]
    fn a_log_is_named_if_all_of_its_ids_are_cited_elsewhere_first() {
        let sandbox = Sandbox::new();
        let files = [
            (AGENTS, "Known bugs: B-001 and B-002 in docs/bugs.md.\n"),
            ("docs/bugs.md", "## Open\n### B-001. A\n### B-002. B\n"),
            ("docs/decisions.md", "## Open\n### D-001. A\n\nSee D-002.\n"),
            ("docs/archive.md", "## Closed\n### D-002. A\n"),
            // It has the ID only as an example.
            ("docs/style.md", "## Open\n### `D-009`: how to write one\n"),
        ];
        let repo = repo_with(&sandbox, &files);
        let text = set_up(&sandbox, &repo);
        let expected = "1. Turn these logs into records, because documents cite the IDs of their \
                        entries. Each command shows what would become of one, and writes nothing \
                        without `--write`:\n\n     loadline import docs/bugs.md (2 entries)\n     \
                        loadline import docs/archive.md (1 entry)\n     loadline import \
                        docs/decisions.md (1 entry)\n\n   Then run the first one with `--write`";
        assert_has(&text, &[expected]);
        assert_lacks(&text, &["Correct", "style.md"]);
    }

    /// Whoever corrects what is listed needs every place, and each only once.
    #[test]
    fn an_unknown_id_is_listed_once_for_each_document() {
        let sandbox = Sandbox::new();
        let record = "---\nid: D-001\ntitle: A\nstatus: accepted\n---\n\nText.\n";
        let files = [
            (AGENTS, "D-404.\n\nD-404, D-404 and [a](gone.md).\n"),
            ("docs/a.md", "D-404\n"),
            ("docs/decisions/D-001-a.md", record),
        ];
        let repo = repo_with(&sandbox, &files);
        let text = set_up_twice(&sandbox, &repo);
        let expected = [
            "because documents cite D-404 that no record has, and `loadline check` would find 1 \
             problem with it\n",
            "1. Correct these IDs, which no record has, or put backticks around those that mean no \
             record: D-404 (AGENTS.md:1 and 2 more times below), D-404 (docs/a.md:1).\n2. Correct \
             this, on which `loadline check` fails once it looks at records:\n\n     error: \
             AGENTS.md:3: the link to gone.md",
        ];
        assert_has(&text, &expected);
        assert_eq!(text.matches("error: ").count(), 1, "{text}");
        for path in [AGENTS, "docs/a.md"] {
            let own = read(&repo, path).replace("D-404", "`D-404`");
            write(&repo, path, own.replace("gone.md", "docs/a.md"));
        }
        add_table(&repo, &text);
        assert_lacks(&assert_passes(&sandbox, &repo), &["warning"]);
    }

    /// Backticks make a file longer, which one in the baseline may not become, and neither may
    /// what it loads.
    #[test]
    fn a_file_in_the_baseline_must_not_grow_by_backticks() {
        let sandbox = Sandbox::new();
        let long = text_of(5_000);
        for (agents, other, is_named) in [
            ("D-404\n\n", "Ours.\n", true),
            ("@docs/a.md\n\n", "D-404\n", true),
            ("Ours.\n\n", "D-404\n", false),
        ] {
            let agents = agents.to_owned() + &long;
            // So that no CLAUDE.md with an import is created.
            let files = [
                (AGENTS, &*agents),
                ("docs/a.md", other),
                ("a/AGENTS.md", "Ours.\n"),
            ];
            let repo = repo_with(&sandbox, &files);
            let text = set_up_twice(&sandbox, &repo);
            let expected = "A file in loadline-baseline.toml may not grow, not even by backticks, so \
                            shorten something else in it.\n";
            assert_eq!(text.contains(expected), is_named, "{text}");
            fs::remove_dir_all(repo).unwrap();
        }
    }

    /// A list that is cut short does not lead to the table.
    #[test]
    fn many_unknown_ids_are_corrected_in_several_runs() {
        let sandbox = Sandbox::new();
        let cited: String = (100..125).map(|own| format!("D-{own}\n")).collect();
        let repo = repo_with(&sandbox, &[(AGENTS, &cited)]);
        let text = set_up_twice(&sandbox, &repo);
        let expected = "D-119 (AGENTS.md:20) and 5 more.\n2. Run `loadline init` again, and do what \
                        it says. It names the rest of these IDs.\n3. Run `loadline check`";
        assert_has(&text, &[expected]);
        assert_lacks(&text, &["[records]\n"]);
        let own = read(&repo, AGENTS);
        write(&repo, AGENTS, own.replacen(&cited, "Ours.\n", 1));
        add_table(&repo, &set_up(&sandbox, &repo));
        assert_passes(&sandbox, &repo);
    }

    /// `import` would refuse these, so naming them would lead nowhere.
    #[test]
    fn only_a_log_that_import_accepts_is_named() {
        let sandbox = Sandbox::new();
        let repo = repo_with(
            &sandbox,
            &[
                ("a.md", "D-001 is what we chose.\n"),
                ("docs/my log.md", "## Open\n### D-002. A\n\nSee D-001.\n"),
            ],
        );
        let text = set_up(&sandbox, &repo);
        assert_has(
            &text,
            &[
                "\n     loadline import \"docs/my log.md\" (1 entry)\n",
                "1. Correct these IDs, which no record has and no entry of the logs below, or put \
                 backticks around those that mean no record: D-001 (a.md:1), D-001 (docs/my \
                 log.md:4).\n2. Turn this log into records",
            ],
        );
    }
}

/// Does what the output says, one step after the other and to the letter, as somebody does
/// who knows nothing else.
mod steps {
    use super::*;

    /// A step that this does not know is a mistake in the test, or in the step.
    #[track_caller]
    fn follow(sandbox: &Sandbox, repo: &Path, output: &str, depth: usize) {
        assert!(depth < 12, "it goes round in circles: {output}");
        let (_, steps) = output.split_once("What to do next:\n").expect(output);
        let steps = steps.split("\n\nIf you use Loadline as").next().unwrap();
        let mut starts: Vec<_> = Vec::new();
        for number in 1.. {
            let start = format!("{number}. ");
            let from = starts.last().map_or(0, |&(_, end)| end);
            let is_first = steps[from..].starts_with(&start);
            let place = steps[from..].find(&format!("\n{start}")).map(|own| own + 1);
            let Some(place) = is_first.then_some(0).or(place) else {
                break;
            };
            starts.push((from + place, from + place + start.len()));
        }
        for (index, &(_, start)) in starts.iter().enumerate() {
            let end = starts.get(index + 1).map_or(steps.len(), |own| own.0);
            follow_one(sandbox, repo, steps[start..end].trim_end(), depth);
        }
    }

    #[track_caller]
    fn follow_one(sandbox: &Sandbox, repo: &Path, step: &str, depth: usize) {
        let edit = |path: &str, old: &str, new: &str| {
            let text = read(repo, path);
            assert!(text.contains(old), "{old:?} is not in {path}: {step}");
            write(repo, path, text.replace(old, new));
        };
        if step.starts_with("Correct these IDs") {
            let (_, places) = step.split_once("no record: ").unwrap();
            for own in places.trim_end_matches('.').split("), ") {
                let (id, place) = own.split_once(" (").unwrap();
                let path = place.split(':').next().unwrap();
                edit(path, id, &format!("`{id}`"));
                if step.contains("may not grow") && read(repo, path).contains("word") {
                    write(repo, path, read(repo, path).replacen("word", "", 1));
                }
            }
        } else if step.starts_with("Correct this, on which") {
            for own in step.lines().filter_map(|own| own.split_once("error: ")) {
                let (path, _) = own.1.split_once(':').expect(step);
                let link = own.1.split_once("the link to ").expect(step).1;
                let link = link.split(' ').next().unwrap();
                // The folder of its records has the name of the log here.
                let folder = link.trim_end_matches(".md");
                edit(path, &format!("({link})"), &format!("({folder})"));
            }
        } else if step.starts_with("Turn th") {
            let line = lines_after(step, "without `--write`:");
            let command = line.split(" (").next().unwrap();
            let args: Vec<_> = command.split(' ').skip(1).collect();
            assert_eq!(run(&mut sandbox.loadline(repo, &args)).code, Some(0));
            import(sandbox, repo, args[1], depth);
        } else if step.starts_with("Look at the records, then delete ") {
            let path = step.split(' ').nth(6).unwrap().trim_end_matches('.');
            fs::remove_file(repo.join(path)).unwrap();
        } else if step.starts_with("Run `loadline init`") {
            follow(sandbox, repo, &set_up(sandbox, repo), depth + 1);
        } else if step.starts_with("Claude Code reads ") {
            let line = lines_after(step, "outside of code:");
            let (_, path) = step.split_once("Add this line to ").unwrap();
            let path = path.split([' ', ',']).next().unwrap();
            write(repo, path, read(repo, path) + "\n" + &line);
            if step.contains("more than allowed") {
                let entry = lines_after(step, "for the same file:");
                let name = entry.split(" = ").next().unwrap();
                let old = read(repo, BASELINE);
                let kept = old.lines().filter(|own| !own.starts_with(name));
                let kept: Vec<_> = kept.collect();
                let new = kept.join("\n") + "\n";
                write(
                    repo,
                    BASELINE,
                    new.replace("[files]\n", &format!("[files]\n{entry}")),
                );
            }
        } else if step.starts_with("Add this line at the end of loadline.toml.") {
            let line = lines_after(step, "citations and links:");
            write(repo, CONFIG, read(repo, CONFIG) + &line);
        } else if step.starts_with("Run `loadline check`") {
            let run = check(sandbox, repo);
            assert_eq!((run.code, &*run.stderr), (Some(0), ""), "{step}: {run:?}");
        } else {
            panic!("nobody knows how to do this: {step}");
        }
    }

    #[track_caller]
    fn import(sandbox: &Sandbox, repo: &Path, path: &str, depth: usize) {
        let run = run(&mut sandbox.loadline(repo, &["import", path, "--write"]));
        assert_eq!(run.code, Some(0), "{run:?}");
        follow(sandbox, repo, &run.stdout, depth + 1);
    }

    /// The order of the commands must not matter, and neither must what is there already.
    #[test]
    fn whoever_follows_them_ends_with_a_check_that_passes() {
        let sandbox = Sandbox::new();
        let agents = "Known bugs: B-001 and B-002 in docs/bugs.md. Not D-404.\n";
        let bugs = "## Open\n### B-001. A\n### B-002. B\n\nSee D-002.\n";
        let long = format!("{agents}\n{}", text_of(5_000));
        let record = format!("## Closed\n### D-001. A\n\n{}", text_of(1_600));
        let one = [(AGENTS, agents), ("docs/bugs.md", bugs)];
        let three = [
            (AGENTS, long.as_str()),
            (CLAUDE, "See [bugs](docs/bugs.md).\n"),
            ("docs/bugs.md", bugs),
            ("docs/decisions.md", record.as_str()),
            ("docs/old.md", "## Closed\n### D-002. B\n\nSee D-001.\n"),
        ];
        let empty = Some("version = 1\n");
        for (files, config, baseline) in [
            (&one[..], None, None),
            (&one, empty, None),
            (&one, empty, empty),
            (&three, None, None),
            (&three, empty, None),
        ] {
            for first in ["init", "docs/bugs.md"] {
                let repo = repo_with(&sandbox, files);
                for (name, text) in [(CONFIG, config), (BASELINE, baseline)] {
                    if let Some(text) = text {
                        write(&repo, name, text);
                    }
                }
                if first == "init" {
                    follow(&sandbox, &repo, &set_up_twice(&sandbox, &repo), 0);
                } else {
                    import(&sandbox, &repo, first, 0);
                }
                assert_passes(&sandbox, &repo);
                let table = read(&repo, CONFIG).matches("\n[records]\n").count();
                assert_eq!(table, 1, "{first}, {config:?}");
                assert!(!repo.join("docs/bugs.md").exists());
                // Of three logs, `init` names the others too.
                assert_eq!(repo.join("docs/decisions").exists(), files.len() > 2);
                assert_eq!(set_up(&sandbox, &repo), format!("{NOTHING}\n"));
                fs::remove_dir_all(repo).unwrap();
            }
        }
    }
}

mod claude {
    use super::*;

    /// Claude Code reads AGENTS.md only if there is no CLAUDE.md, or if that imports it.
    #[test]
    fn one_that_does_not_load_the_block_is_left_alone_and_named() {
        let sandbox = Sandbox::new();
        for (path, line) in [
            (CLAUDE, "@AGENTS.md\n"),
            (".claude/CLAUDE.md", "@../AGENTS.md\n"),
        ] {
            let repo = repo_with(&sandbox, &[(path, "Ours. See `@AGENTS.md`.\n")]);
            let text = set_up_twice(&sandbox, &repo);
            assert_eq!(read(&repo, path), "Ours. See `@AGENTS.md`.\n");
            assert_eq!(snapshot(&repo).len(), 4);
            assert_has(
                &text,
                &[&format!(
                    "1. Claude Code reads {path}, and then no AGENTS.md"
                )],
            );
            assert_lacks(&text, &["more than allowed"]);
            assert_eq!(lines_after(&text, "outside of code:"), line);
            write(&repo, path, read(&repo, path) + "\n" + line);
            assert_passes(&sandbox, &repo);
            assert_eq!(set_up(&sandbox, &repo), format!("{NOTHING}\n"));
            fs::remove_dir_all(repo).unwrap();
        }
    }

    /// What people change on the way belongs in the same commit, but not what is their own.
    #[test]
    fn what_a_step_has_people_edit_is_to_be_committed() {
        let sandbox = Sandbox::new();
        let others = "AGENTS.md, loadline-baseline.toml and loadline.toml";
        let all = "AGENTS.md, CLAUDE.md, loadline-baseline.toml and loadline.toml";
        for (path, text, expected) in [
            (CLAUDE, "Ours.\n", format!("{all}.\n")),
            (
                CLAUDE,
                "D-404\n",
                format!("{all}, and what else you changed.\n"),
            ),
            (PERSONAL, "Mine.\n", format!("{others}.\n")),
        ] {
            // Because of the second one, no CLAUDE.md is created.
            let repo = repo_with(&sandbox, &[(path, text), ("a/AGENTS.md", "Ours.\n")]);
            let text = set_up(&sandbox, &repo);
            assert_has(
                &text,
                &[&format!("Run `loadline check`, and commit {expected}")],
            );
            // A second run says what is left.
            let expected = if path == CLAUDE {
                ", and commit CLAUDE.md"
            } else {
                ".\n"
            };
            let text = set_up(&sandbox, &repo);
            assert_has(&text, &[&format!("Run `loadline check`{expected}")]);
            fs::remove_dir_all(repo).unwrap();
        }
    }

    /// Following the step must not make `check` fail.
    #[test]
    fn what_the_import_makes_too_long_is_said() {
        let sandbox = Sandbox::new();
        for size in [3_900, 6_000] {
            let repo = repo_with(&sandbox, &[(CLAUDE, &text_of(size))]);
            let text = set_up_twice(&sandbox, &repo);
            let line = lines_after(&text, "outside of code:");
            assert_passes(&sandbox, &repo);
            write(&repo, CLAUDE, read(&repo, CLAUDE) + "\n" + &line);
            assert_eq!(check(&sandbox, &repo).code, Some(1));
            let entry = lines_after(&text, "for the same file:");
            assert!(entry.starts_with("\"CLAUDE.md\" = "), "{entry}");
            let old = read(&repo, BASELINE);
            let kept = old.lines().filter(|own| !own.starts_with("\"CLAUDE.md\""));
            let kept: Vec<_> = kept.collect();
            write(&repo, BASELINE, kept.join("\n") + "\n" + &entry);
            assert_passes(&sandbox, &repo);
            assert_eq!(set_up(&sandbox, &repo), format!("{NOTHING}\n"));
            fs::remove_dir_all(repo).unwrap();
        }
    }

    /// The baseline may have room for the line already.
    #[test]
    fn an_import_that_the_baseline_allows_is_no_problem() {
        let sandbox = Sandbox::new();
        let baseline = "version = 1\n[files]\n\"CLAUDE.md\" = 5000\n";
        let files = [
            (CLAUDE, &*text_of(3_900)),
            (CONFIG, TABLE),
            (BASELINE, baseline),
        ];
        let repo = repo_with(&sandbox, &files);
        let text = set_up_twice(&sandbox, &repo);
        assert_lacks(&text, &["more than allowed"]);
        let line = lines_after(&text, "outside of code:");
        write(&repo, CLAUDE, read(&repo, CLAUDE) + "\n" + &line);
        assert!(tokens(&sandbox, &repo, CLAUDE) > 4_000);
        assert_passes(&sandbox, &repo);
        assert_eq!(set_up(&sandbox, &repo), format!("{NOTHING}\n"));
    }

    #[test]
    fn one_that_loads_it_through_another_file_is_enough() {
        let sandbox = Sandbox::new();
        let files = [
            (CLAUDE, "@docs/all.md\n"),
            ("docs/all.md", "@../AGENTS.md\n"),
        ];
        let repo = repo_with(&sandbox, &files);
        let text = set_up_twice(&sandbox, &repo);
        assert_lacks(&text, &["CLAUDE.md"]);
        assert_passes(&sandbox, &repo);
    }

    /// With a CLAUDE.md at the top, Claude Code would stop reading the others.
    #[test]
    fn none_is_created_above_other_files_for_agents() {
        let sandbox = Sandbox::new();
        let repo = repo_with(&sandbox, &[("app/AGENTS.md", "Ours.\n")]);
        let text = set_up_twice(&sandbox, &repo);
        assert!(!repo.join(CLAUDE).exists());
        assert_has(
            &text,
            &[
                "CLAUDE.md: not created",
                "would no longer read app/AGENTS.md",
            ],
        );
        assert_passes(&sandbox, &repo);
        // Where a folder has a file of its own, that is read, and AGENTS.md is not, either way.
        for own in ["app/CLAUDE.md", "app/.claude/CLAUDE.md"] {
            write(&repo, own, "Ours.\n");
            set_up_twice(&sandbox, &repo);
            assert_eq!(read(&repo, CLAUDE), "@AGENTS.md\n");
            fs::remove_file(repo.join(own)).unwrap();
            fs::remove_file(repo.join(CLAUDE)).unwrap();
        }
    }

    const PERSONAL: &str = "CLAUDE.local.md";

    /// Claude Code reads no AGENTS.md by itself for whoever has it, so what the output says
    /// has to be true for them too.
    #[test]
    fn a_personal_file_that_keeps_the_block_away_is_named() {
        let sandbox = Sandbox::new();
        for (path, ignored, line) in [
            (PERSONAL, true, "@AGENTS.md\n"),
            (PERSONAL, false, "@AGENTS.md\n"),
            (".claude/CLAUDE.md", true, "@../AGENTS.md\n"),
        ] {
            let files = [
                (path, "Mine.\n"),
                (".gitignore", if ignored { path } else { "" }),
                (AGENTS, "Ours.\n"),
                ("a/AGENTS.md", "Ours.\n"),
            ];
            let repo = repo_with(&sandbox, &files);
            sandbox.commit(&repo);
            let text = set_up_twice(&sandbox, &repo);
            // What others get does not depend on it.
            assert!(!repo.join(CLAUDE).exists());
            let step = format!(
                "1. For whoever has {path}, Claude Code reads that, and then no AGENTS.md by \
                 itself, so it does not see the block."
            );
            let expected = [
                "Without one, version 2.1.277 and later read every AGENTS.md, except for people \
                 with a CLAUDE.local.md of their own\n",
                &step,
                "It then still does not read any other, such as a/AGENTS.md.",
            ];
            assert_has(&text, &expected);
            assert_eq!(lines_after(&text, "outside of code:"), line);
            assert_eq!(read(&repo, path), "Mine.\n");
            write(&repo, path, format!("Mine.\n\n{line}"));
            assert_passes(&sandbox, &repo);
            assert_eq!(set_up(&sandbox, &repo), format!("{NOTHING}\n"));
            fs::remove_dir_all(repo).unwrap();
        }
    }

    /// Of two files that only one person has, either is enough, whichever comes first.
    #[test]
    fn one_personal_file_that_loads_it_is_enough() {
        let sandbox = Sandbox::new();
        let files = [
            (".claude/CLAUDE.md", "@../AGENTS.md\n"),
            (PERSONAL, "@AGENTS.md\n"),
        ];
        for loads in files {
            let own = files.map(|file| {
                if file == loads {
                    file
                } else {
                    (file.0, "Mine.\n")
                }
            });
            // Because of the last one, no CLAUDE.md is created.
            let more = [
                (".gitignore", ".claude\n*.local.md\n"),
                ("a/AGENTS.md", "Ours.\n"),
            ];
            let repo = repo_with(&sandbox, &[own, more].concat());
            let text = set_up_twice(&sandbox, &repo);
            assert_lacks(&text, &["Claude Code reads that"]);
            fs::remove_dir_all(repo).unwrap();
        }
    }

    /// A CLAUDE.md that loads the block does so for everybody, and one that does not has to
    /// be corrected for everybody.
    #[test]
    fn a_personal_file_does_not_matter_next_to_a_claude_file() {
        let sandbox = Sandbox::new();
        let repo = repo_with(&sandbox, &[(PERSONAL, "Mine.\n")]);
        let text = set_up_twice(&sandbox, &repo);
        assert_lacks(&text, &[PERSONAL]);
        assert_eq!(read(&repo, CLAUDE), "@AGENTS.md\n");
        write(&repo, CLAUDE, "Ours.\n");
        write(&repo, PERSONAL, "@AGENTS.md\n");
        let text = set_up(&sandbox, &repo);
        assert_has(&text, &["1. Claude Code reads CLAUDE.md, and then no"]);
    }

    /// Next to another AGENTS.md, it counts only if everybody has it.
    #[test]
    fn a_personal_file_decides_for_others_only_if_it_is_tracked() {
        let sandbox = Sandbox::new();
        let path = "a/CLAUDE.local.md";
        for ignored in ["*.local.md\n", ""] {
            let files = [
                (path, "Mine.\n"),
                ("a/AGENTS.md", "Ours.\n"),
                (".gitignore", ignored),
            ];
            let repo = repo_with(&sandbox, &files);
            set_up_twice(&sandbox, &repo);
            assert!(!repo.join(CLAUDE).exists(), "{ignored:?}");
            sandbox.git(&repo, &["add", "--force", path]);
            set_up_twice(&sandbox, &repo);
            assert_eq!(read(&repo, CLAUDE), "@AGENTS.md\n");
            fs::remove_dir_all(repo).unwrap();
        }
    }
}

mod places {
    use super::*;

    #[test]
    fn it_works_on_the_whole_repository_from_a_subfolder() {
        let sandbox = Sandbox::new();
        let repo = repo_with(&sandbox, &[("src/a.rs", "")]);
        let run = init(&sandbox, &repo.join("src"), &[]);
        assert_eq!((run.code, run.stderr.as_str()), (Some(0), ""), "{run:?}");
        assert_has(
            &run.stdout,
            &["What to do next, from the top of the repository:"],
        );
        assert_eq!(snapshot(&repo).len(), 5);
        assert!(repo.join(AGENTS).exists());
    }

    #[test]
    fn a_folder_without_a_working_tree_is_refused() {
        let sandbox = Sandbox::new();
        let bare = sandbox.path("bare");
        fs::create_dir(&bare).unwrap();
        assert_failure(&init(&sandbox, &bare, &[]), &["not in a Git repository"]);
        sandbox.git(&bare, &["init", "--quiet", "--bare"]);
        let before = snapshot(&bare);
        assert_failure(&init(&sandbox, &bare, &[]), &["bare repository"]);
        assert_eq!(snapshot(&bare), before);
    }

    #[test]
    fn files_that_git_ignores_are_named() {
        let sandbox = Sandbox::new();
        let long = text_of(5_000);
        let files = [
            (".gitignore", "CLAUDE.md\nAGENTS.md\n*.toml\n"),
            (AGENTS, &long),
        ];
        let repo = repo_with(&sandbox, &files);
        let text = set_up_twice(&sandbox, &repo);
        let expected = "1. Git ignores AGENTS.md, CLAUDE.md, loadline-baseline.toml, loadline.toml, \
                        so nobody else gets them.";
        assert_has(&text, &[expected]);
        let names = [AGENTS, CLAUDE, CONFIG, BASELINE];
        sandbox.git(&repo, &[&["add", "--force"], &names[..]].concat());
        assert_lacks(&assert_passes(&sandbox, &repo), &["warning"]);
        assert_eq!(set_up(&sandbox, &repo), format!("{NOTHING}\n"));
    }

    /// Whoever has the old one gets a conflict with a new one, or loses text.
    #[test]
    fn a_file_that_was_deleted_but_is_tracked_is_not_created_anew() {
        let sandbox = Sandbox::new();
        for name in [AGENTS, CLAUDE, CONFIG, BASELINE] {
            let repo = sandbox.repo(format!("of-{name}"));
            set_up(&sandbox, &repo);
            sandbox.commit(&repo);
            fs::remove_file(repo.join(name)).unwrap();
            let expected = format!("{name} was deleted, but Git still tracks it.");
            assert_refused(&sandbox, &repo, &[&expected]);
            // Either way out works, as it is printed.
            let error = init(&sandbox, &repo, &[]).stderr;
            assert_has(&error, &["At the top of the repository, bring it back"]);
            let follow = |start: &str| {
                let command = command_in(&error, start);
                sandbox.git(&repo, &command.split(' ').skip(1).collect::<Vec<_>>());
            };
            follow("git restore");
            assert_eq!(set_up(&sandbox, &repo), format!("{NOTHING}\n"));
            fs::remove_file(repo.join(name)).unwrap();
            follow("git rm");
            set_up_twice(&sandbox, &repo);
            assert!(repo.join(name).exists());
        }
    }

    #[test]
    fn a_file_that_a_sparse_checkout_left_out_is_not_created() {
        let sandbox = Sandbox::new();
        let files = [(AGENTS, "Ours.\n"), ("src/a.rs", ""), ("b/AGENTS.md", "")];
        // What it prints works in both modes, and from a folder below the top.
        for mode in ["--cone", "--no-cone"] {
            for folder in ["", "src"] {
                let repo = repo_with(&sandbox, &files);
                sandbox.commit(&repo);
                sandbox.git(&repo, &["sparse-checkout", "set", mode, "src"]);
                if mode == "--cone" {
                    // It has every file at the top, unless something went wrong.
                    sandbox.git(&repo, &["update-index", "--skip-worktree", AGENTS]);
                    fs::remove_file(repo.join(AGENTS)).unwrap();
                }
                assert!(!repo.join(AGENTS).exists());
                let expected = "AGENTS.md is not here, because a sparse checkout left it out.";
                assert_refused(&sandbox, &repo, &[expected]);
                let error = init(&sandbox, &repo, &[]).stderr;
                let command = command_in(&error, "echo");
                let (line, git) = command.split_once(" | git ").unwrap();
                let args: Vec<_> = git.split(' ').collect();
                // Git Bash turns an argument with a slash first into a path of Windows.
                assert!(args.iter().all(|own| !own.starts_with('/')), "{command}");
                let mut child = sandbox
                    .command("git", &repo.join(folder))
                    .args(args)
                    .stdin(Stdio::piped())
                    .spawn()
                    .unwrap();
                let line = line.strip_prefix("echo ").unwrap().to_owned() + "\n";
                let mut input = child.stdin.take().unwrap();
                input.write_all(line.as_bytes()).unwrap();
                drop(input);
                assert!(child.wait().unwrap().success(), "{mode}, {folder:?}");
                set_up_twice(&sandbox, &repo);
                assert!(read(&repo, AGENTS).starts_with("Ours.\n\n"));
                assert!(!repo.join("b").exists());
                // Git takes the new text too.
                sandbox.git(&repo, &["add", AGENTS]);
                fs::remove_dir_all(repo).unwrap();
            }
        }
    }

    /// On macOS and Windows both names are one file. On Linux, agents find only the other.
    #[test]
    fn a_name_in_other_letter_case_is_refused() {
        let sandbox = Sandbox::new();
        for (name, own) in [
            ("agents.md", AGENTS),
            ("Claude.md", CLAUDE),
            ("Loadline.toml", CONFIG),
        ] {
            let repo = sandbox.repo(format!("with-{name}"));
            write(&repo, name, if own == CONFIG { TABLE } else { "Ours.\n" });
            sandbox.commit(&repo);
            let expected = format!("this repository has {name}, but the name has to be {own}");
            let command = format!("`git mv {name} {own}`");
            assert_refused(&sandbox, &repo, &[&expected, &command]);
            sandbox.git(&repo, &["mv", name, own]);
            set_up_twice(&sandbox, &repo);
        }
    }

    #[test]
    fn a_read_only_file_stops_everything() {
        let sandbox = Sandbox::new();
        let repo = repo_with(&sandbox, &[(AGENTS, "Ours.\n")]);
        let path = repo.join(AGENTS);
        let old = fs::metadata(&path).unwrap().permissions();
        let mut read_only = old.clone();
        read_only.set_readonly(true);
        fs::set_permissions(&path, read_only).unwrap();
        assert_refused(
            &sandbox,
            &repo,
            &["AGENTS.md is read-only", "Nothing was changed."],
        );
        fs::set_permissions(&path, old).unwrap();
    }
}

/// Git checks a symlink out as a small text file where the system has none (E-008).
mod links {
    use super::*;

    /// A repository in which one name is a symlink, as Git checks it out with or without
    /// support for them. Other files are as given.
    fn repo_with_link(
        sandbox: &Sandbox,
        name: &str,
        target: &str,
        files: &[(&str, &str)],
        is_real: bool,
    ) -> PathBuf {
        let repo = sandbox.repo(format!("{}-{is_real}", name.replace('/', "-")));
        for (path, contents) in files {
            write(&repo, path, contents);
        }
        sandbox.commit(&repo);
        write(&repo, "target", target);
        let object = sandbox.git(&repo, &["hash-object", "-w", "--no-filters", "target"]);
        fs::remove_file(repo.join("target")).unwrap();
        let entry = format!("120000,{object},{name}");
        sandbox.git(&repo, &["update-index", "--add", "--cacheinfo", &entry]);
        let is_real = if is_real { "true" } else { "false" };
        sandbox.git(&repo, &["config", "core.symlinks", is_real]);
        sandbox.git(&repo, &["checkout-index", "--force", name]);
        repo
    }

    /// Creating symlinks on Windows needs a privilege that a user may not have.
    fn kinds() -> &'static [bool] {
        if cfg!(unix) { &[true, false] } else { &[false] }
    }

    #[test]
    fn the_block_goes_into_the_real_file() {
        let sandbox = Sandbox::new();
        let block = block(&sandbox);
        for &is_real in kinds() {
            for (link, file) in [
                (AGENTS, CLAUDE),
                (CLAUDE, AGENTS),
                (AGENTS, "docs/agents.md"),
            ] {
                let repo = repo_with_link(&sandbox, link, file, &[(file, "Ours.\n")], is_real);
                let old = snapshot(&repo)[&repo.join(link)].clone();
                let text = set_up_twice(&sandbox, &repo);
                assert_eq!(read(&repo, file), format!("Ours.\n\n{block}"));
                assert_eq!(snapshot(&repo)[&repo.join(link)], old);
                if link == AGENTS {
                    let expected = format!("- {file} (which AGENTS.md leads to): the block");
                    assert_has(&text, &[&expected]);
                }
                // Nobody has to import what is the same file.
                assert!(repo.join(CLAUDE).exists());
                assert_lacks(&text, &["Claude Code reads"]);
                assert_passes(&sandbox, &repo);
                fs::remove_dir_all(repo).unwrap();
            }
        }
    }

    /// All of what it leads to is Loadline's own text.
    #[test]
    fn a_link_to_a_file_that_is_created_has_room_too() {
        let sandbox = Sandbox::new();
        for &is_real in kinds() {
            let config = format!("{TABLE}[limits]\n\"CLAUDE.md\" = 100\n");
            let files = [(CONFIG, &*config), (BASELINE, "version = 1\n")];
            let repo = repo_with_link(&sandbox, CLAUDE, AGENTS, &files, is_real);
            set_up_twice(&sandbox, &repo);
            assert_passes(&sandbox, &repo);
            let size = tokens(&sandbox, &repo, AGENTS);
            assert_eq!(entries(&repo), [(CLAUDE.to_owned(), size)]);
        }
    }

    /// An import starts in the folder of the file itself, not in that of a link to it (D-015).
    #[test]
    fn the_line_to_add_is_right_for_the_real_file() {
        let sandbox = Sandbox::new();
        let long = text_of(3_900);
        for &is_real in kinds() {
            for (link, target, file, line) in [
                (
                    CLAUDE,
                    ".claude/CLAUDE.md",
                    ".claude/CLAUDE.md",
                    "@../AGENTS.md\n",
                ),
                (
                    "CLAUDE.local.md",
                    "docs/c.md",
                    "docs/c.md",
                    "@../AGENTS.md\n",
                ),
                (
                    ".claude/CLAUDE.md",
                    "../docs/ai/c.md",
                    "docs/ai/c.md",
                    "@../../AGENTS.md\n",
                ),
                (".claude/CLAUDE.md", "../c.md", "c.md", "@AGENTS.md\n"),
            ] {
                // Because of the second one, no CLAUDE.md is created.
                let files = [(file, &*long), ("a/AGENTS.md", "Ours.\n")];
                let repo = repo_with_link(&sandbox, link, target, &files, is_real);
                let text = set_up_twice(&sandbox, &repo);
                let expected = format!("line to {file} (which {link} leads to), outside of code:");
                assert_has(&text, &[&expected]);
                assert_eq!(lines_after(&text, "outside of code:"), line);
                // The size with the line is right only if the line is.
                let is_shared = link != "CLAUDE.local.md";
                assert_eq!(text.contains("more than allowed"), is_shared, "{text}");
                write(&repo, file, line.to_owned() + &long);
                let text = set_up(&sandbox, &repo);
                assert_lacks(&text, &["does not see the block"]);
                fs::remove_dir_all(repo).unwrap();
            }
        }
    }

    /// Whoever has to correct an ID needs the file, not one of the names that lead to it.
    #[test]
    fn an_unknown_id_is_named_in_the_real_file() {
        let sandbox = Sandbox::new();
        for &is_real in kinds() {
            let files = [("docs/agents.md", "See D-002.\n")];
            let repo = repo_with_link(&sandbox, AGENTS, "docs/agents.md", &files, is_real);
            let text = set_up_twice(&sandbox, &repo);
            assert_has(&text, &["mean no record: D-002 (docs/agents.md:1).\n"]);
        }
    }

    /// It leads somewhere as soon as the file is created.
    #[test]
    fn a_link_to_a_file_that_is_created_is_no_problem() {
        let sandbox = Sandbox::new();
        for &is_real in kinds() {
            let repo = repo_with_link(&sandbox, CLAUDE, AGENTS, &[("a", "")], is_real);
            let text = set_up_twice(&sandbox, &repo);
            assert_lacks(&text, &[CLAUDE]);
            assert_passes(&sandbox, &repo);
        }
    }

    #[test]
    fn nothing_is_written_through_a_link_that_leads_nowhere_or_out() {
        let sandbox = Sandbox::new();
        fs::write(sandbox.path("out.md"), "Ours.\n").unwrap();
        for &is_real in kinds() {
            for (target, expected) in [
                (
                    "gone.md",
                    "it is a symlink to something that does not exist",
                ),
                (
                    "../out.md",
                    "it is a symlink that leads out of the repository",
                ),
            ] {
                let repo = repo_with_link(&sandbox, AGENTS, target, &[("a", "")], is_real);
                assert_refused(&sandbox, &repo, &["AGENTS.md cannot be read: ", expected]);
                fs::remove_dir_all(repo).unwrap();
            }
        }
        assert_eq!(
            fs::read_to_string(sandbox.path("out.md")).unwrap(),
            "Ours.\n"
        );
    }

    #[test]
    fn a_file_in_the_place_of_a_link_is_explained() {
        let sandbox = Sandbox::new();
        let repo = repo_with_link(&sandbox, AGENTS, "gone.md", &[("a", "")], false);
        sandbox.commit(&repo);
        write(&repo, AGENTS, "Ours now.\n");
        let expected = "AGENTS.md is a file now, but Git still has it as a symlink. Run `git rm \
                        --cached` and then `git add` with AGENTS.md";
        assert_refused(&sandbox, &repo, &[expected]);
        sandbox.git(&repo, &["rm", "--quiet", "--cached", AGENTS]);
        sandbox.git(&repo, &["add", AGENTS]);
        set_up_twice(&sandbox, &repo);
    }
}

/// Several runs at the same moment leave what one alone does.
#[test]
fn runs_at_the_same_moment_do_no_harm() {
    let sandbox = Sandbox::new();
    let alone = sandbox.repo("alone");
    write(&alone, AGENTS, "Ours.\n");
    set_up(&sandbox, &alone);
    let repo = repo_with(&sandbox, &[(AGENTS, "Ours.\n")]);
    std::thread::scope(|scope| {
        let runs: Vec<_> = (0..4)
            .map(|_| scope.spawn(|| init(&sandbox, &repo, &[])))
            .collect();
        let runs: Vec<_> = runs.into_iter().map(|own| own.join().unwrap()).collect();
        assert!(runs.iter().any(|own| own.code == Some(0)), "{runs:?}");
        for own in runs.iter().filter(|own| own.code != Some(0)) {
            // Most are told to try again. But one may read a file that another has created
            // and not filled yet (E-153), and then it says what an empty file lacks. Either
            // way it stops before it writes, which the comparison below shows.
            assert_failure(own, &[]);
            // The files have fixed names, and no titles.
            assert_lacks(&own.stderr, &["title"]);
        }
    });
    let agents = read(&repo, AGENTS);
    assert_eq!(agents.matches(END).count(), 1);
    init(&sandbox, &repo, &[]);
    assert_eq!(read(&repo, AGENTS), agents);
    let files = |repo: &Path| -> Vec<_> {
        let all = snapshot(repo).into_iter();
        all.map(|(path, own)| (path.strip_prefix(repo).unwrap().to_owned(), own))
            .collect()
    };
    assert_eq!(files(&repo), files(&alone));
    assert_ok(&init(&sandbox, &repo, &[]), NOTHING);
    assert_passes(&sandbox, &repo);
}

/// Logs with IDs that no type of record has.
mod foreign_logs {
    use super::*;

    const NAMED: &str = "IDs that no type of record has";

    /// Entries with these numbers, each with a heading.
    fn log(prefix: &str, numbers: &[usize]) -> String {
        let entry = |own: &usize| format!("### {prefix}-{own:03}: Title\n\nSome text.\n\n");
        let entries: String = numbers.iter().map(entry).collect();
        format!("# Log\n\n## Open\n\n{entries}")
    }

    /// What `init` says about such logs, if it says anything.
    fn named(sandbox: &Sandbox, files: &[(&str, &str)]) -> Option<String> {
        let repo = repo_with(sandbox, files);
        let run = init(sandbox, &repo, &["--dry-run"]);
        assert_eq!((run.code, run.stderr.as_str()), (Some(0), ""), "{run:?}");
        fs::remove_dir_all(repo).unwrap();
        let start = run.stdout.find(NAMED)?;
        Some(run.stdout[start..].to_owned())
    }

    /// The lines and the commands do what they are for, in any order that people do it, and
    /// a second run says the same.
    #[test]
    fn they_are_named_with_a_way_to_import_them() {
        let sandbox = Sandbox::new();
        let bugs = log("BUG", &[1, 2, 3]);
        let old_bugs = log("BUG", &[6, 5, 4]);
        let choices = log("ADR", &[1, 2, 3, 5]).replace("## Open", "## Accepted");
        let files = [
            ("docs/bugs.md", bugs.as_str()),
            ("docs/old bugs.md", old_bugs.as_str()),
            ("DECISIONS.md", choices.as_str()),
        ];
        let repo = repo_with(&sandbox, &files);
        let text = set_up(&sandbox, &repo);
        let expected = "These logs have IDs that no type of record has: DECISIONS.md (4 entries, \
                        such as ADR-001), docs/bugs.md (3 entries, such as BUG-001), docs/old \
                        bugs.md (3 entries, such as BUG-006).";
        let commands = "without `--write`:\n\n     loadline import DECISIONS.md\n     loadline \
                        import docs/bugs.md\n     loadline import \"docs/old bugs.md\"\n";
        assert_has(&text, &[expected, commands]);
        let again = set_up(&sandbox, &repo);
        assert_has(&again, &[NOTHING, expected]);
        assert_passes(&sandbox, &repo);

        let (_, lines) = text.split_once("at the end of loadline.toml:\n\n").unwrap();
        let (lines, _) = lines.split_once("\n\nThen look").unwrap();
        let lines = lines.lines().map(|own| own.trim_start().to_owned() + "\n");
        let lines: String = lines.collect();
        write(&repo, CONFIG, read(&repo, CONFIG) + "\n" + &lines);
        assert_passes(&sandbox, &repo);
        for (name, _) in files {
            let run = run(&mut sandbox.loadline(&repo, &["import", name, "--write"]));
            assert_eq!((run.code, run.stderr.as_str()), (Some(0), ""), "{run:?}");
            fs::remove_file(repo.join(name)).unwrap();
        }
        assert_passes(&sandbox, &repo);
        assert_eq!(set_up(&sandbox, &repo), format!("{NOTHING}\n"));
    }

    /// A type for them would turn on `check` for records before that can pass.
    #[test]
    fn they_wait_until_check_looks_at_records() {
        let sandbox = Sandbox::new();
        let bugs = log("BUG", &[1, 2, 3]);
        let files = [
            (AGENTS, "See D-001.\n"),
            ("docs/decisions.md", "## Closed\n### D-001. A\n"),
            ("docs/bugs.md", bugs.as_str()),
        ];
        let text = named(&sandbox, &files).unwrap();
        assert_has(&text, &["run `loadline init` again after these steps"]);
        assert_lacks(&text, &["prefix = "]);
    }

    /// The built-in type for bugs would write to a folder that cannot be there.
    #[test]
    fn a_type_is_named_only_if_it_can_be_written() {
        let sandbox = Sandbox::new();
        let bugs = log("BUG", &[1, 2, 3]);
        let files = [("docs/known bugs.md", bugs.as_str()), ("docs/bugs", "x")];
        let text = named(&sandbox, &files).unwrap();
        let expected = "[records.bug-2]\n     prefix = \"BUG\"\n     folder = \"docs/bug-2\"\n";
        assert_has(&text, &[expected]);
        // Neither can this one.
        let more = [("docs/bug-2", "x"), ("docs/bug-3", "x")];
        assert_eq!(named(&sandbox, &[&files[..], &more].concat()), None);
    }

    /// Each prefix takes a while, so the rest has to wait for the next run.
    #[test]
    fn many_prefixes_are_named_a_few_at_a_time() {
        let sandbox = Sandbox::new();
        let logs = ('A'..='L').map(|own| {
            let prefix = format!("P{own}");
            (format!("docs/{prefix}/bugs.md"), log(&prefix, &[1, 2, 3]))
        });
        let logs: Vec<_> = logs.collect();
        let files: Vec<_> = logs.iter().map(|(path, own)| (&**path, &**own)).collect();
        let repo = repo_with(&sandbox, &files);
        let mut found = Vec::new();
        for _ in 0..3 {
            let text = set_up(&sandbox, &repo);
            found.push(text.matches("prefix = ").count());
            if let Some((_, lines)) = text.split_once("at the end of loadline.toml:\n\n") {
                let (lines, _) = lines.split_once("\n\nThen look").unwrap();
                write(&repo, CONFIG, format!("{}\n{lines}\n", read(&repo, CONFIG)));
            }
        }
        assert_eq!(found, [10, 2, 0]);
    }

    /// To name what is no log would be worse than to leave one out.
    #[test]
    fn what_is_no_clear_log_is_not_named() {
        let sandbox = Sandbox::new();
        let bugs = log("BUG", &[1, 2, 3]);
        let long = format!("{bugs}\n## Notes\n\n{}", "Other text. ".repeat(100));
        let text = "# Notes\n\nDo JIRA-123, JIRA-124 and JIRA-125, as in RFC-2119 and UTF-8.\n";
        let short = bugs.replace("-00", "-");
        for (name, text) in [
            ("docs/notes.md", text.to_owned()),
            ("CHANGELOG.md", bugs.clone()),
            ("docs/releases/v1.md", bugs.clone()),
            ("docs/work.md", log("JIRA", &[1, 2, 3])),
            ("docs/standards.md", log("RFC", &[2119, 8174, 9110])),
            ("docs/encodings.md", log("UTF", &[8, 16, 32])),
            ("docs/requirements.md", log("FR", &[1, 2, 3])),
            // Not this repository's own.
            ("tests/fixtures/bugs.md", bugs.clone()),
            ("docs/Examples/one/bugs.md", bugs.clone()),
            // Too few, too far apart, not from the start, and with too few digits.
            ("docs/bugs.md", log("BUG", &[1, 2])),
            ("docs/bugs.md", log("BUG", &[1, 200, 900])),
            ("docs/bugs.md", log("BUG", &[1201, 1202, 1203])),
            ("docs/bugs.md", short),
            // An ID twice, a document that has some entries, and examples.
            ("docs/bugs.md", log("BUG", &[1, 2, 3, 3])),
            ("docs/bugs.md", long),
            ("docs/bugs.md", format!("```\n{bugs}```\n")),
        ] {
            let found = named(&sandbox, &[(name, &text)]);
            assert_eq!(found, None, "{name}: {text}");
        }
        // Each of these is just clear enough.
        let part = format!("{bugs}\n## Notes\n\n{}", "x".repeat(bugs.len() / 2));
        let less = format!("{bugs}\n## Notes\n\n{}", "x".repeat(bugs.len()));
        assert_eq!(named(&sandbox, &[("docs/bugs.md", &less)]), None);
        for text in [part, log("BUG", &[2, 3, 30]), log("BUG", &[10, 11, 12])] {
            assert!(
                named(&sandbox, &[("docs/bugs.md", &text)]).is_some(),
                "{text}"
            );
        }
        for numbers in [[2, 3, 31], [11, 12, 13]] {
            let text = log("BUG", &numbers);
            assert_eq!(named(&sandbox, &[("docs/bugs.md", &text)]), None);
        }
        // The same IDs for different things in two files.
        let other = log("BUG", &[3, 4, 5]);
        let files = [("a/bugs.md", bugs.as_str()), ("b/bugs.md", &other)];
        assert_eq!(named(&sandbox, &files), None);
        assert!(named(&sandbox, &files[..1]).is_some());
    }
}
