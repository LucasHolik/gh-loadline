//! How serious each finding is, how many the text shows, and findings about files
//! that are large.

mod common;

use std::fs;
use std::path::Path;

use common::{Run, Sandbox, assert_failure, assert_ok, assert_problem, check, run, write};

/// The largest file that Loadline reads.
const MAX_SIZE: u64 = 10 * 1024 * 1024;

fn check_strict(sandbox: &Sandbox, folder: &Path) -> Run {
    run(&mut sandbox.loadline(folder, &["check", "--strict"]))
}

fn limits(repo: &Path, table: &str) {
    let config = format!("version = 1\n[limits]\n{table}\n");
    write(repo, "loadline.toml", config);
}

/// Writes a file of this size. It starts with enough text to pass for a text
/// file, or with a zero, and the rest is zeros. They take no time to write, and
/// no space on most file systems.
fn write_huge(repo: &Path, path: &str, is_text: bool, size: u64) {
    write(repo, path, if is_text { &[b'x'; 8_000][..] } else { b"" });
    let file = fs::File::options().write(true).open(repo.join(path));
    file.unwrap().set_len(size).unwrap();
}

#[test]
fn warnings_fail_only_a_strict_check() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    write(&repo, "AGENTS.md", "@gone.md");
    let lenient = check(&sandbox, &repo);
    assert_eq!(lenient.code, Some(0));
    let lines: Vec<_> = lenient.stdout.lines().collect();
    assert_eq!(lines.len(), 2, "{lines:?}");
    assert_eq!(lines[1], "ok: AGENTS.md 2 tokens (limit 4,000, estimated)");

    let strict = check_strict(&sandbox, &repo);
    assert_problem(&strict, &[lines[0]]);
    assert_eq!(
        strict.stdout.lines().last(),
        Some("failed: 1 warning (--strict), within the limit: AGENTS.md 2 tokens")
    );

    limits(&repo, "\"*.txt\" = 1\n\"AGENTS.md\" = 1");
    assert_eq!(
        check(&sandbox, &repo).stdout.lines().last(),
        Some("failed: 1 problem")
    );
    let both = check_strict(&sandbox, &repo);
    assert_problem(&both, &["error: AGENTS.md is 2 tokens"]);
    assert_eq!(
        both.stdout.lines().last(),
        Some("failed: 1 problem and 2 warnings (--strict)")
    );
}

#[test]
fn notes_never_fail_a_check() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    write(&repo, "logo.png", b"\x89PNG\0");
    write(&repo, "large.md", "x".repeat(120_000));
    write(&repo, "AGENTS.md", "@logo.png @~/a.md @../outside.md");
    sandbox.commit(&repo);
    let run = check_strict(&sandbox, &repo);
    assert_eq!(run.code, Some(0), "{run:?}");
    let lines: Vec<_> = run.stdout.lines().collect();
    let (last, notes) = lines.split_last().unwrap();
    assert_eq!(notes.len(), 4, "{run:?}");
    assert!(notes.iter().all(|line| line.starts_with("note: ")));
    assert_eq!(*last, "ok: AGENTS.md 8 tokens (limit 4,000, estimated)");
}

/// Every spelling of an import that is there passes the strictest check.
#[test]
fn spellings_that_lead_to_a_file_give_no_warning() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    write(&repo, "docs/a.md", "x".repeat(400));
    let imports = "@docs/a.md @./docs/a.md @gone/../docs/a.md, @docs/a.md#part @../repo/docs/a.md";
    write(&repo, "AGENTS.md", imports);
    assert_ok(
        &check_strict(&sandbox, &repo),
        "ok: AGENTS.md 120 tokens with 1 import (limit 4,000, estimated)",
    );
}

/// Whatever order they are found in, so that the first line matters most.
#[test]
fn the_most_severe_come_first() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    write(&repo, "a/AGENTS.md", "@~/a.md @gone.md");
    write(&repo, "b/AGENTS.md", "x".repeat(20_000));
    limits(&repo, "\"*.txt\" = 5");
    let run = check(&sandbox, &repo);
    let starts = [
        "error: b/AGENTS.md is 5,000 tokens",
        "warning: loadline.toml:3: ",
        "warning: a/AGENTS.md imports @gone.md",
        "note: a/AGENTS.md imports @~/a.md",
        "failed: 1 problem, within the limit: a/AGENTS.md 4 tokens",
    ];
    assert_eq!(run.stdout.lines().count(), starts.len(), "{run:?}");
    for (line, start) in run.stdout.lines().zip(starts) {
        assert!(line.starts_with(start), "{start:?} does not start {line:?}");
    }
}

/// E-039.
#[test]
fn the_text_shows_ten_findings_of_each_kind() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    let imports = |range: std::ops::Range<usize>, folder: &str| {
        let imports = range.map(|number| format!("@{folder}{number}.md\n"));
        imports.collect::<String>()
    };
    write(&repo, "AGENTS.md", imports(0..10, ""));
    let run = check(&sandbox, &repo);
    assert_eq!(run.stdout.lines().count(), 11, "{run:?}");
    assert!(!run.stdout.contains(" more"), "{run:?}");

    // Another kind has ten of its own.
    let text = imports(0..1_211, "") + &imports(0..11, "~/");
    write(&repo, "AGENTS.md", text);
    let run = check(&sandbox, &repo);
    let lines: Vec<_> = run.stdout.lines().collect();
    assert_eq!(lines.len(), 23, "{run:?}");
    assert!(lines[9].contains("imports @9.md"), "{run:?}");
    assert_eq!(
        lines[10],
        "warning: 1,201 more of the kind import-missing. `loadline check --json` shows all of them."
    );
    assert!(lines[20].contains("imports @~/9.md"), "{run:?}");
    assert_eq!(
        lines[21],
        "note: 1 more of the kind import-from-home. `loadline check --json` shows all of them."
    );
    assert_eq!(run.code, Some(0));
    let strict = check_strict(&sandbox, &repo);
    let last = strict.stdout.lines().last().unwrap();
    assert!(last.starts_with("failed: 1,211 warnings (--strict), "));
}

/// E-039. They come after the rest of their severity, in the order found.
#[test]
fn the_kinds_that_were_cut_are_in_a_fixed_order() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    let eleven = |line: &dyn Fn(usize) -> String| (0..11).map(line).collect::<String>();
    for number in 0..11 {
        write(&repo, format!("folder{number}/a.txt"), "x");
        write(&repo, format!("{number}.png"), b"\0");
    }
    limits(
        &repo,
        &(eleven(&|number| format!("\"gone{number}\" = 5\n"))
            + &eleven(&|number| format!("\"folder{number}\" = 5\n"))),
    );
    let imports = eleven(&|number| format!("@{number}.png\n@../{number}.md\n"))
        + &eleven(&|number| format!("@~/{number}.md\n@a\\{number}.md\n"))
        + &eleven(&|number| format!("@gone{number}.md\n"));
    write(&repo, "AGENTS.md", imports);
    let run = check(&sandbox, &repo);
    let lines: Vec<_> = run.stdout.lines().collect();
    assert_eq!(lines.len(), 78, "{run:?}");
    let cut = |severity: &str, kinds: &[&str]| -> Vec<String> {
        let lines = kinds.iter().map(|kind| {
            format!(
                "{severity}: 1 more of the kind {kind}. `loadline check --json` shows all of them."
            )
        });
        lines.collect()
    };
    let warnings = [
        "limit-matches-nothing",
        "limit-on-folder",
        "import-backslash",
        "import-missing",
    ];
    assert_eq!(lines[40..44], cut("warning", &warnings));
    // Whether a file is binary is known only once it is read, after the others.
    let notes = ["import-from-outside", "import-from-home", "import-binary"];
    assert_eq!(lines[74..77], cut("note", &notes));
}

/// E-039. The last line counts them all.
#[test]
fn problems_that_are_not_shown_still_count() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    for number in 0..12 {
        write(&repo, format!("{number:02}/AGENTS.md"), "x".repeat(20_000));
    }
    let run = check(&sandbox, &repo);
    let lines: Vec<_> = run.stdout.lines().collect();
    assert_eq!(lines.len(), 12, "{run:?}");
    assert!(lines[9].starts_with("error: 09/AGENTS.md"), "{run:?}");
    assert!(lines[10].starts_with("error: 2 more of the kind file-over-limit."));
    assert_eq!(lines[11], "failed: 12 problems");
    assert_eq!(run.code, Some(1));
}

/// None of this may take quadratic time (E-039).
#[test]
fn tens_of_thousands_of_findings_are_reported_quickly() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    let imports = (0..20_000).map(|number| format!("@gone/{number}.md\n"));
    write(&repo, "AGENTS.md", imports.collect::<String>());
    let keys = (0..20_000).map(|number| format!("\"gone/{number}.md\" = 5\n"));
    limits(&repo, &keys.collect::<String>());
    let started = std::time::Instant::now();
    let run = check_strict(&sandbox, &repo);
    assert!(started.elapsed().as_secs() < 20);
    assert_eq!(run.stdout.lines().count(), 24, "{run:?}");
    let last = run.stdout.lines().last().unwrap();
    assert_eq!(last, "failed: 1 problem and 40,000 warnings (--strict)");
}

/// Only one or two mistakes make a key similar to a valid one.
#[test]
fn a_key_that_is_not_similar_enough_gets_no_suggestion() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    for (key, is_similar) in [
        ("limit_s", true),
        ("lumitss", true),
        // Three and four letters from `limits`.
        ("limited_", false),
        ("limitless", false),
        ("limits____", false),
    ] {
        write(&repo, "loadline.toml", format!("version = 1\n[{key}]"));
        let run = check(&sandbox, &repo);
        assert_failure(&run, &[&format!("unknown key `{key}`")]);
        let suggests = run.stderr.contains("Did you mean `limits`?");
        assert_eq!(suggests, is_similar, "{run:?}");
        assert_eq!(run.stderr.contains("The only keys are"), !is_similar);
    }
}

mod large_markdown_files {
    use super::*;

    #[test]
    fn the_largest_three_are_named_on_one_line() {
        let sandbox = Sandbox::new();
        let repo = sandbox.repo("repo");
        // Exactly at the threshold, which is not over it.
        write(&repo, "at.md", "x".repeat(100_000));
        // Large on disk, but not in characters.
        write(&repo, "é.md", "é".repeat(100_000));
        write(&repo, "source.rs", "x".repeat(400_000));
        write(&repo, ".gitignore", "ignored.md");
        write(&repo, "ignored.md", "x".repeat(400_000));
        write(&repo, "binary.md", [&[0][..], &[b'x'; 400_000]].concat());
        assert!(check(&sandbox, &repo).stdout.starts_with("ok: "));

        write(&repo, "docs/a.MD", "x".repeat(100_001));
        assert_eq!(
            check(&sandbox, &repo).stdout.lines().next(),
            Some(
                "note: 1 Markdown file without a limit has over 25,000 tokens (estimated): \
                 docs/a.MD 25,001 tokens. Split it into smaller files, so that agents open only \
                 the part they need, or set a limit for it in loadline.toml."
            )
        );
        write(&repo, "b.markdown", "x".repeat(200_000));
        write(&repo, "c.md", "x".repeat(120_000));
        write(&repo, "d.md", "x".repeat(120_000));
        write_huge(&repo, "huge.md", true, MAX_SIZE + 1);
        let run = check(&sandbox, &repo);
        assert_eq!(run.stdout.lines().count(), 2, "{run:?}");
        assert_eq!(
            run.stdout.lines().next(),
            Some(
                "note: 5 Markdown files without a limit have over 25,000 tokens (estimated): \
                 huge.md 10.1 MiB, b.markdown 50,000 tokens, c.md 30,000 tokens and 2 more. Split \
                 each into smaller files, so that agents open only the part they need, or set a \
                 limit for each in loadline.toml."
            )
        );
        assert_eq!(run.code, Some(0));

        let json = super::run(&mut sandbox.loadline(&repo, &["check", "--json"]));
        let json: serde_json::Value = serde_json::from_str(&json.stdout).unwrap();
        let findings = json["findings"].as_array().unwrap();
        let named = findings.iter().map(|finding| {
            assert_eq!(finding["kind"], "large-file");
            assert_eq!(finding["severity"], "note");
            finding["path"].as_str().unwrap()
        });
        let named: Vec<_> = named.collect();
        assert_eq!(
            named,
            ["huge.md", "b.markdown", "c.md", "d.md", "docs/a.MD"]
        );
        assert_eq!(
            findings[4]["message"],
            "docs/a.MD is large, at 25,001 tokens (estimated), and has no limit."
        );
    }

    #[test]
    fn a_file_with_a_limit_or_that_an_entry_file_imports_is_not_noted() {
        let sandbox = Sandbox::new();
        let repo = sandbox.repo("repo");
        write(&repo, "log.md", "x".repeat(120_000));
        write(&repo, "rules.md", "x".repeat(120_000));
        write(&repo, "AGENTS.md", "@rules.md");
        limits(&repo, "\"AGENTS.md\" = 40000\n\"log.md\" = 40000");
        assert_ok(
            &check(&sandbox, &repo),
            "ok: AGENTS.md 30,003 tokens with 1 import, log.md 30,000 tokens \
             (limit 40,000, estimated)",
        );
    }

    /// D-024. Those are meant to grow, and agents search them.
    #[test]
    fn changelogs_are_left_out() {
        let sandbox = Sandbox::new();
        let repo = sandbox.repo("repo");
        let large = "x".repeat(120_000);
        for path in [
            "CHANGELOG.md",
            "a/changelog-1.2.x.markdown",
            "a/Changes.md",
            "a/HISTORY.md",
            "a/news.MD",
            "a/RELEASES.md",
            "a/Release-Notes.md",
            "docs/changelogs/v1.md",
            "docs/Release-Notes/2026/index.md",
            "docs/releases/1.0.md",
        ] {
            write(&repo, path, &large);
        }
        assert!(check(&sandbox, &repo).stdout.starts_with("ok: "));

        // These only have such a word in them, or are about something else.
        let others = [
            "docs/changes/plan.md",
            "docs/exchanges.md",
            "docs/history/design.md",
            "docs/releasing.md",
            "news/a.md",
        ];
        for path in others {
            write(&repo, path, &large);
        }
        let json = super::run(&mut sandbox.loadline(&repo, &["check", "--json"]));
        let json: serde_json::Value = serde_json::from_str(&json.stdout).unwrap();
        let findings = json["findings"].as_array().unwrap().iter();
        let named: Vec<_> = findings.map(|finding| &finding["path"]).collect();
        assert_eq!(named, others);

        // One with a limit is checked like any other file.
        limits(&repo, "\"CHANGELOG.md\" = 5");
        let expected = "error: CHANGELOG.md is 30,000 tokens, over the limit of 5";
        assert_problem(&check(&sandbox, &repo), &[expected]);
    }

    /// Creating symlinks on Windows needs a privilege that a user may not have.
    #[cfg(unix)]
    #[test]
    fn a_file_with_two_paths_is_noted_once() {
        use std::os::unix::fs::symlink;

        let sandbox = Sandbox::new();
        let repo = sandbox.repo("repo");
        write(&repo, "docs/log.md", "x".repeat(120_000));
        // This path comes first, but it is not the file's own.
        symlink("docs/log.md", repo.join("a.md")).unwrap();
        write(&repo, "docs/agents.md", "x".repeat(120_000));
        symlink("docs/agents.md", repo.join("AGENTS.md")).unwrap();
        // None of these can be read.
        fs::write(sandbox.path("outside.md"), "x".repeat(120_000)).unwrap();
        symlink("../outside.md", repo.join("outside.md")).unwrap();
        symlink("gone.md", repo.join("broken.md")).unwrap();
        symlink("docs", repo.join("folder.md")).unwrap();
        limits(&repo, "\"AGENTS.md\" = 40000");
        let run = check(&sandbox, &repo);
        let lines: Vec<_> = run.stdout.lines().collect();
        assert_eq!(lines.len(), 2, "{run:?}");
        let expected = "note: 1 Markdown file without a limit has over 25,000 tokens (estimated): \
                        docs/log.md 30,000 tokens. ";
        assert!(lines[0].starts_with(expected), "{run:?}");
    }
}

/// E-003.
mod files_too_large_to_read {
    use super::*;

    const REASON: &str = "it is 10.1 MiB, and Loadline reads no file over 10 MiB";

    #[test]
    fn the_largest_size_allowed_is_read() {
        let sandbox = Sandbox::new();
        let repo = sandbox.repo("repo");
        write_huge(&repo, "AGENTS.md", true, MAX_SIZE);
        assert_problem(&check(&sandbox, &repo), &["AGENTS.md is 2,621,440 tokens"]);
    }

    #[test]
    fn a_file_with_a_limit_is_a_problem() {
        let sandbox = Sandbox::new();
        let repo = sandbox.repo("repo");
        let line = |path: &str| format!("error: {path} cannot be measured: {REASON}. Shorten it.");
        // Even if it is binary, because agents always load it.
        for is_text in [true, false] {
            write_huge(&repo, "AGENTS.md", is_text, MAX_SIZE + 1);
            let run = check(&sandbox, &repo);
            let lines: Vec<_> = run.stdout.lines().collect();
            assert_eq!(lines, [&line("AGENTS.md"), "failed: 1 problem"]);
            assert_eq!(run.code, Some(1));
        }
        fs::remove_file(repo.join("AGENTS.md")).unwrap();
        write(&repo, "docs/a.md", "x");
        write_huge(&repo, "docs/text.log", true, MAX_SIZE + 1);
        write_huge(&repo, "docs/video.mp4", false, MAX_SIZE + 1);
        limits(&repo, "\"docs/**\" = 9");
        let run = check(&sandbox, &repo);
        assert_problem(&run, &[&line("docs/text.log")]);
        assert_eq!(
            run.stdout.lines().last(),
            Some("failed: 1 problem, within the limit: docs/a.md 1 token (1 binary file skipped)")
        );
        // A key that names a binary file asks for its size.
        limits(&repo, "\"docs/video.mp4\" = 9");
        assert_problem(&check(&sandbox, &repo), &[&line("docs/video.mp4")]);
    }

    #[test]
    fn an_import_is_a_problem_for_every_file_that_loads_it() {
        let sandbox = Sandbox::new();
        let repo = sandbox.repo("repo");
        write_huge(&repo, "docs/huge.md", true, MAX_SIZE + 1);
        write(&repo, "docs/shared.md", "@huge.md");
        write(&repo, "AGENTS.md", "@docs/shared.md");
        write(&repo, "CLAUDE.md", "@docs/shared.md");
        write(&repo, "GEMINI.md", "x");
        let run = check(&sandbox, &repo);
        let line = |entry: &str| {
            format!(
                "error: docs/shared.md imports @huge.md, which is not counted: {REASON}, so the \
                 size of {entry} is unknown. Shorten it, or put backticks around its path, so \
                 that agents open it only when they need it."
            )
        };
        let lines: Vec<_> = run.stdout.lines().collect();
        assert_eq!(
            lines,
            [
                &line("AGENTS.md"),
                &line("CLAUDE.md"),
                "failed: 2 problems, within the limit: GEMINI.md 1 token"
            ]
        );
        assert_eq!(run.code, Some(1));
        // A size that is not known is not given as if it were.
        let json = super::run(&mut sandbox.loadline(&repo, &["check", "--json"]));
        let json: serde_json::Value = serde_json::from_str(&json.stdout).unwrap();
        assert_eq!(json["findings"][0]["kind"], "import-too-large-to-read");
        assert_eq!(json["findings"][0]["path"], "docs/shared.md");
        assert_eq!(json["files"].as_array().unwrap().len(), 1);
    }

    /// What was counted is enough to know that there is more to shorten.
    #[test]
    fn a_file_already_over_its_limit_is_told_so_too() {
        let sandbox = Sandbox::new();
        let repo = sandbox.repo("repo");
        write_huge(&repo, "huge.md", true, MAX_SIZE + 1);
        write(&repo, "rules.md", "x".repeat(400));
        write(&repo, "AGENTS.md", "@huge.md @rules.md");
        write(&repo, "CLAUDE.md", "@huge.md");
        let unknown = |entry: &str| {
            format!(
                "error: {entry} imports @huge.md, which is not counted: {REASON}, so the size of \
                 {entry} is unknown. "
            )
        };
        // Exactly at the limit, which is not over it.
        limits(&repo, "\"AGENTS.md\" = 105\n\"CLAUDE.md\" = 2");
        let run = check(&sandbox, &repo);
        let lines: Vec<_> = run.stdout.lines().collect();
        assert_eq!(lines.len(), 3, "{run:?}");
        assert!(lines[0].starts_with(&unknown("AGENTS.md")), "{run:?}");
        assert!(lines[1].starts_with(&unknown("CLAUDE.md")), "{run:?}");
        assert_eq!(lines[2], "failed: 2 problems");

        limits(&repo, "\"AGENTS.md\" = 104\n\"CLAUDE.md\" = 1");
        let run = check(&sandbox, &repo);
        let lines: Vec<_> = run.stdout.lines().collect();
        assert_eq!(lines.len(), 5, "{run:?}");
        assert!(lines[0].starts_with(&unknown("AGENTS.md")), "{run:?}");
        assert_eq!(
            lines[1],
            "error: AGENTS.md is at least 105 tokens, over the limit of 104 (estimated, without \
             what is too large to read). It loads rules.md 100 tokens, AGENTS.md 5 tokens. Shorten \
             them, or put backticks around the path of an import that is not needed for every \
             task, so that agents open it only when they need it."
        );
        assert!(lines[2].starts_with(&unknown("CLAUDE.md")), "{run:?}");
        assert_eq!(
            lines[3],
            "error: CLAUDE.md is at least 2 tokens, over the limit of 1 (estimated, without what \
             is too large to read). Shorten it, or move detail that is not needed for every task \
             into other files and mention them by path."
        );
        assert_eq!(lines[4], "failed: 4 problems");
        assert_eq!(run.code, Some(1));
        let json = super::run(&mut sandbox.loadline(&repo, &["check", "--json"]));
        let json: serde_json::Value = serde_json::from_str(&json.stdout).unwrap();
        assert_eq!(json["findings"][1]["kind"], "file-over-limit");
        assert_eq!(json["files"], serde_json::json!([]));
    }

    #[test]
    fn a_binary_import_is_like_any_other() {
        let sandbox = Sandbox::new();
        let repo = sandbox.repo("repo");
        write_huge(&repo, "video.mp4", false, MAX_SIZE + 1);
        write(&repo, "AGENTS.md", "@video.mp4");
        let run = check(&sandbox, &repo);
        let note = "note: AGENTS.md imports @video.mp4, which is not counted: it is a binary file.";
        assert!(run.stdout.starts_with(note), "{run:?}");
        assert_eq!(run.code, Some(0));
    }

    /// Agents do not load it either, so the size is still right.
    #[test]
    fn an_import_that_is_too_deep_is_not_a_problem() {
        let sandbox = Sandbox::new();
        let repo = sandbox.repo("repo");
        write(&repo, "AGENTS.md", "@1.md");
        for step in 1..5 {
            write(&repo, format!("{step}.md"), format!("@{}.md", step + 1));
        }
        write_huge(&repo, "5.md", true, MAX_SIZE + 1);
        let run = check(&sandbox, &repo);
        assert!(run.stdout.contains("5 imports away"), "{run:?}");
        assert_eq!(run.code, Some(0));
        // One of the files in between makes it reachable from this one.
        write(&repo, "CLAUDE.md", "@2.md");
        let run = check(&sandbox, &repo);
        assert_problem(
            &run,
            &["4.md imports @5.md", "the size of CLAUDE.md is unknown"],
        );
        let last = run.stdout.lines().last().unwrap();
        assert!(
            last.contains("AGENTS.md 10 tokens with 4 imports"),
            "{run:?}"
        );
    }

    #[test]
    fn a_config_is_an_error() {
        let sandbox = Sandbox::new();
        let repo = sandbox.repo("repo");
        write_huge(&repo, "loadline.toml", true, MAX_SIZE + 1);
        let expected = format!("loadline.toml cannot be read: {REASON}. Shorten it.");
        assert_failure(&check(&sandbox, &repo), &[&expected]);
    }

    /// E-008. A file this long cannot stand in for a link, whatever Git has.
    #[test]
    fn a_huge_file_that_replaced_a_link_is_not_followed() {
        let sandbox = Sandbox::new();
        let repo = sandbox.repo("repo");
        // Git does not check that this object exists.
        let entry = format!("120000,{},CLAUDE.md", "1".repeat(40));
        sandbox.git(&repo, &["update-index", "--add", "--cacheinfo", &entry]);
        write_huge(&repo, "CLAUDE.md", true, MAX_SIZE + 1);
        let expected = format!("CLAUDE.md cannot be measured: {REASON}");
        assert_problem(&check(&sandbox, &repo), &[&expected]);
    }

    /// E-008. The object that Git has for the link is far longer than the file.
    #[test]
    fn a_link_recorded_as_a_huge_object_is_compared_safely() {
        let sandbox = Sandbox::new();
        let repo = sandbox.repo("repo");
        write_huge(&repo, "huge", true, MAX_SIZE + 1);
        let object = sandbox.git(&repo, &["hash-object", "-w", "huge"]);
        fs::remove_file(repo.join("huge")).unwrap();
        let entry = format!("120000,{object},CLAUDE.md");
        sandbox.git(&repo, &["update-index", "--add", "--cacheinfo", &entry]);
        write(&repo, "CLAUDE.md", "xxxxxxxx");
        assert_ok(
            &check(&sandbox, &repo),
            "ok: CLAUDE.md 2 tokens (limit 4,000, estimated)",
        );
    }
}

/// E-031. Unix only, because these ways to make Git warn need symlinks or
/// permissions.
#[cfg(unix)]
mod warnings_from_git {
    use super::*;
    use std::os::unix::fs::{PermissionsExt, symlink};

    const MESSAGE: &str = "note: Git gave a warning when it listed the files of this repository: ";

    /// Asserts that there is one note, which has this text from Git.
    #[track_caller]
    fn assert_one_note(run: &Run, name: &str) {
        let lines: Vec<_> = run.stdout.lines().collect();
        assert_eq!(lines.len(), 2, "{run:?}");
        assert!(lines[0].starts_with(MESSAGE), "{run:?}");
        assert!(lines[0].contains(name), "{run:?}");
        assert_eq!(lines[1], "ok: AGENTS.md 1 token (limit 4,000, estimated)");
        assert_eq!((run.code, run.stderr.as_str()), (Some(0), ""));
    }

    #[test]
    fn an_ignore_file_that_cannot_be_read_is_noted() {
        let sandbox = Sandbox::new();
        let repo = sandbox.repo("repo");
        write(&repo, "AGENTS.md", "x");
        fs::create_dir(repo.join("a\u{202e}b")).unwrap();
        write(&repo, "a\u{202e}b/c", "x");
        // Even root cannot read this.
        symlink(".gitignore", repo.join("a\u{202e}b/.gitignore")).unwrap();
        let run = check_strict(&sandbox, &repo);
        assert_one_note(&run, ".gitignore");
        // E-006.
        assert!(!run.stdout.contains('\u{202e}'), "{run:?}");
    }

    #[test]
    fn a_folder_that_cannot_be_read_is_noted() {
        let sandbox = Sandbox::new();
        let repo = sandbox.repo("repo");
        write(&repo, "AGENTS.md", "x");
        write(&repo, "closed/CLAUDE.md", "x");
        let closed = repo.join("closed");
        let allow = |mode| fs::set_permissions(&closed, fs::Permissions::from_mode(mode)).unwrap();
        allow(0o000);
        let is_root = fs::read_dir(&closed).is_ok();
        let run = check(&sandbox, &repo);
        // Otherwise the temporary folder could not be deleted.
        allow(0o755);
        if is_root {
            eprintln!("skipped, because permissions do not stop root from reading a folder");
            return;
        }
        assert_one_note(&run, "closed");
    }
}
