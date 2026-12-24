//! One text gets one error, however many files load it (D-025).

mod common;

use std::path::{Path, PathBuf};

use common::{Sandbox, assert_problem, check, run, write};
use serde_json::{Value, json};

/// This many tokens.
fn text(tokens: usize) -> String {
    "x".repeat(tokens * 4)
}

/// A repository with these files, and these limits for `loadline.toml`.
fn repo(sandbox: &Sandbox, files: &[(&str, String)], limits: &str) -> PathBuf {
    let repo = sandbox.repo("repo");
    for (path, contents) in files {
        write(&repo, path, contents);
    }
    write(
        &repo,
        "loadline.toml",
        format!("version = 1\n[limits]\n{limits}"),
    );
    repo
}

/// Every error, as the path of its file and the others that it covers. Checks
/// that each file over its limit is in exactly one, whatever else was found.
#[track_caller]
fn errors(sandbox: &Sandbox, repo: &Path) -> Vec<(String, Vec<String>)> {
    let run = run(&mut sandbox.loadline(repo, &["check", "--json"]));
    let value: Value = serde_json::from_str(&run.stdout).unwrap();
    let findings = value["findings"].as_array().unwrap().iter();
    let errors = findings
        .filter(|finding| finding["kind"] == "file-over-limit")
        .map(|finding| {
            let others = finding["also_loaded_by"].as_array();
            assert!(others.is_none_or(|others| !others.is_empty()), "{run:?}");
            let others = others.into_iter().flatten();
            (
                finding["path"].as_str().unwrap().to_owned(),
                others
                    .map(|path| path.as_str().unwrap().to_owned())
                    .collect(),
            )
        });
    let errors: Vec<(String, Vec<String>)> = errors.collect();
    let named = errors
        .iter()
        .flat_map(|(path, others)| [path].into_iter().chain(others));
    let mut named: Vec<_> = named.map(String::as_str).collect();
    named.sort_unstable();
    let files = value["files"].as_array().unwrap().iter();
    let over = files.filter(|file| file["tokens"].as_u64() > file["limit"].as_u64());
    let mut over: Vec<_> = over.map(|file| file["path"].as_str().unwrap()).collect();
    over.sort_unstable();
    assert_eq!(named, over, "{run:?}");
    assert_eq!(run.code, Some(i32::from(!over.is_empty())));
    errors
}

/// What `errors` should give.
fn expected(errors: &[(&str, &[&str])]) -> Vec<(String, Vec<String>)> {
    let owned = |others: &[&str]| others.iter().map(|&path| path.to_owned()).collect();
    let errors = errors.iter();
    errors
        .map(|&(path, others)| (path.to_owned(), owned(others)))
        .collect()
}

#[test]
fn a_file_that_only_imports_another_gets_no_error_of_its_own() {
    let sandbox = Sandbox::new();
    let files = [
        ("AGENTS.md", text(5_000)),
        ("CLAUDE.md", "@AGENTS.md\n".to_owned()),
        ("web/AGENTS.md", text(10)),
    ];
    let repo = repo(&sandbox, &files, "");
    let run = check(&sandbox, &repo);
    let lines: Vec<_> = run.stdout.lines().collect();
    assert_eq!(
        lines,
        [
            "error: AGENTS.md is 5,000 tokens, over the limit of 4,000 (estimated). CLAUDE.md \
             loads it too. Shorten it, or move detail that is not needed for every task into other \
             files and mention them by path.",
            "failed: 1 problem, within the limit: web/AGENTS.md 10 tokens",
        ]
    );
    assert_eq!(run.code, Some(1));

    let json = common::run(&mut sandbox.loadline(&repo, &["check", "--json"]));
    let json: Value = serde_json::from_str(&json.stdout).unwrap();
    assert_eq!(json["status"], "failed");
    assert_eq!(json["findings"][0]["also_loaded_by"], json!(["CLAUDE.md"]));
    // Each still has its own size and limit.
    assert_eq!(
        json["files"],
        json!([
            {"path": "AGENTS.md", "tokens": 5_000, "limit": 4_000, "import_count": 0},
            {"path": "CLAUDE.md", "tokens": 5_003, "limit": 4_000, "import_count": 1},
            {"path": "web/AGENTS.md", "tokens": 10, "limit": 4_000, "import_count": 0},
        ])
    );
}

#[test]
fn three_others_are_named_and_the_rest_counted() {
    let sandbox = Sandbox::new();
    let import = || "@../AGENTS.md".to_owned();
    let files = [
        ("AGENTS.md", format!("@rules.md {}", text(100))),
        ("rules.md", text(4_000)),
        ("a/AGENTS.md", import()),
        ("b/AGENTS.md", import()),
        ("c/AGENTS.md", import()),
    ];
    let repo = repo(&sandbox, &files, "");
    let names = "rules.md 4,000 tokens, AGENTS.md 103 tokens. a/AGENTS.md, b/AGENTS.md and \
                 c/AGENTS.md load it too. Shorten them";
    assert_problem(&check(&sandbox, &repo), &[names]);
    write(&repo, "d/AGENTS.md", import());
    write(&repo, "e/AGENTS.md", import());
    let names = "a/AGENTS.md, b/AGENTS.md, c/AGENTS.md and 2 more load it too.";
    assert_problem(&check(&sandbox, &repo), &[names]);
    let all = ["a", "b", "c", "d", "e"].map(|folder| format!("{folder}/AGENTS.md"));
    let all = all.each_ref().map(String::as_str);
    assert_eq!(errors(&sandbox, &repo), expected(&[("AGENTS.md", &all)]));
}

/// Without the other file, it would still be over its limit.
#[test]
fn a_file_with_too_much_of_its_own_gets_an_error() {
    let sandbox = Sandbox::new();
    // The import is 3 tokens.
    let claude = |own: usize| format!("@AGENTS.md  {}", text(own - 3));
    let files = [("AGENTS.md", text(5_000)), ("CLAUDE.md", claude(4_000))];
    let repo = repo(&sandbox, &files, "");
    let one = expected(&[("AGENTS.md", &["CLAUDE.md"])]);
    let two = expected(&[("AGENTS.md", &[]), ("CLAUDE.md", &[])]);
    assert_eq!(errors(&sandbox, &repo), one);
    write(&repo, "CLAUDE.md", claude(4_001));
    assert_eq!(errors(&sandbox, &repo), two);
    // Two that are over by themselves are two problems, although one loads both.
    write(&repo, "CLAUDE.md", text(4_001));
    write(&repo, "GEMINI.md", "@AGENTS.md @CLAUDE.md");
    let three = expected(&[("AGENTS.md", &[]), ("CLAUDE.md", &[]), ("GEMINI.md", &[])]);
    assert_eq!(errors(&sandbox, &repo), three);
}

/// What the other file brings in goes with it, unless this one has it too.
#[test]
fn only_what_nothing_else_brings_in_goes_with_the_other_file() {
    let sandbox = Sandbox::new();
    let files = [
        ("AGENTS.md", "@rules.md".to_owned()),
        ("rules.md", text(5_000)),
        ("CLAUDE.md", "@AGENTS.md".to_owned()),
    ];
    let repo = repo(&sandbox, &files, "");
    let one = expected(&[("AGENTS.md", &["CLAUDE.md"])]);
    assert_eq!(errors(&sandbox, &repo), one);
    // This has more text of its own, but not more in all.
    write(&repo, "CLAUDE.md", format!("@AGENTS.md {}", text(3_900)));
    assert_eq!(errors(&sandbox, &repo), one);
    write(&repo, "CLAUDE.md", "@AGENTS.md @rules.md");
    let two = expected(&[("AGENTS.md", &[]), ("CLAUDE.md", &[])]);
    assert_eq!(errors(&sandbox, &repo), two);
}

#[test]
fn a_stricter_limit_needs_an_error_of_its_own() {
    for (agents, claude, is_covered) in [
        (4_000, 4_000, true),
        (4_000, 4_500, true),
        (4_000, 3_999, false),
    ] {
        let sandbox = Sandbox::new();
        let files = [
            ("AGENTS.md", text(5_000)),
            ("CLAUDE.md", "@AGENTS.md".to_owned()),
        ];
        let limits = format!("\"AGENTS.md\" = {agents}\n\"CLAUDE.md\" = {claude}\n");
        let repo = repo(&sandbox, &files, &limits);
        let one = expected(&[("AGENTS.md", &["CLAUDE.md"])]);
        let two = expected(&[("AGENTS.md", &[]), ("CLAUDE.md", &[])]);
        let expected = if is_covered { one } else { two };
        assert_eq!(errors(&sandbox, &repo), expected, "{agents} {claude}");
    }
}

/// The error must be one that is shown, so it cannot be that of the file between.
#[test]
fn a_chain_is_covered_by_the_file_at_its_end() {
    let sandbox = Sandbox::new();
    let files = [
        ("a/AGENTS.md", "@../b/AGENTS.md".to_owned()),
        ("b/AGENTS.md", "@../c/AGENTS.md".to_owned()),
        ("c/AGENTS.md", text(5_000)),
    ];
    let repo = repo(&sandbox, &files, "");
    let one = expected(&[("c/AGENTS.md", &["a/AGENTS.md", "b/AGENTS.md"])]);
    assert_eq!(errors(&sandbox, &repo), one);
    // Together, the first two are over without the third.
    let padded = |import: &str| format!("{import} {}", text(3_000));
    write(&repo, "a/AGENTS.md", padded("@../b/AGENTS.md"));
    write(&repo, "b/AGENTS.md", padded("@../c/AGENTS.md"));
    let two = expected(&[("a/AGENTS.md", &[]), ("c/AGENTS.md", &["b/AGENTS.md"])]);
    assert_eq!(errors(&sandbox, &repo), two);
}

#[test]
fn a_loop_keeps_the_error_of_the_file_with_the_most_text() {
    let sandbox = Sandbox::new();
    let files = |agents: usize, claude: usize| {
        [
            ("AGENTS.md", format!("@CLAUDE.md {}", text(agents))),
            ("CLAUDE.md", format!("@AGENTS.md {}", text(claude))),
        ]
    };
    let repo = repo(&sandbox, &files(5_000, 10), "");
    for ((agents, claude), errors_expected) in [
        ((5_000, 10), expected(&[("AGENTS.md", &["CLAUDE.md"])])),
        ((10, 5_000), expected(&[("CLAUDE.md", &["AGENTS.md"])])),
        // Neither is over by itself.
        ((3_000, 3_000), expected(&[("AGENTS.md", &["CLAUDE.md"])])),
        (
            (5_000, 4_100),
            expected(&[("AGENTS.md", &[]), ("CLAUDE.md", &[])]),
        ),
    ] {
        for (path, contents) in files(agents, claude) {
            write(&repo, path, contents);
        }
        assert_eq!(
            errors(&sandbox, &repo),
            errors_expected,
            "{agents} {claude}"
        );
    }
}

/// Each has to be edited.
#[test]
fn copies_are_separate_problems() {
    let sandbox = Sandbox::new();
    let files = [("AGENTS.md", text(5_000)), ("CLAUDE.md", text(5_000))];
    let repo = repo(&sandbox, &files, "");
    let two = expected(&[("AGENTS.md", &[]), ("CLAUDE.md", &[])]);
    assert_eq!(errors(&sandbox, &repo), two);
}

/// Neither imports the other, so there is nothing that stands for both.
#[test]
fn files_that_share_an_import_without_a_limit_are_separate_problems() {
    let sandbox = Sandbox::new();
    let import = || "@rules.md".to_owned();
    let files = [
        ("rules.md", text(5_000)),
        ("AGENTS.md", import()),
        ("CLAUDE.md", import()),
    ];
    let repo = repo(&sandbox, &files, "");
    let two = expected(&[("AGENTS.md", &[]), ("CLAUDE.md", &[])]);
    assert_eq!(errors(&sandbox, &repo), two);
    // With a limit, that file is the one to shorten.
    write(
        &repo,
        "loadline.toml",
        "version = 1\nlimits.'rules.md' = 4000",
    );
    let one = expected(&[("rules.md", &["AGENTS.md", "CLAUDE.md"])]);
    assert_eq!(errors(&sandbox, &repo), one);
}

/// E-003. The unknown part may be far over the limit by itself.
#[test]
fn a_file_of_unknown_size_is_covered_only_if_the_other_brings_in_the_unknown_part() {
    let sandbox = Sandbox::new();
    let files = [
        ("AGENTS.md", text(5_000)),
        ("CLAUDE.md", "@AGENTS.md @huge.md".to_owned()),
        ("huge.md", "x".repeat((10 << 20) + 1)),
    ];
    let repo = repo(&sandbox, &files, "");
    let over = |run: &common::Run| {
        let lines = run.stdout.lines();
        lines.filter(|line| line.contains("over the limit")).count()
    };
    assert_eq!(over(&check(&sandbox, &repo)), 2);
    write(&repo, "AGENTS.md", format!("@huge.md {}", text(5_000)));
    write(&repo, "CLAUDE.md", "@AGENTS.md");
    let run = check(&sandbox, &repo);
    assert_eq!(over(&run), 1, "{run:?}");
    assert!(run.stdout.contains(" CLAUDE.md loads it too."), "{run:?}");
    // The unknown size is still a problem for each.
    assert!(run.stdout.contains("so the size of CLAUDE.md is unknown"));
    assert!(run.stdout.ends_with("failed: 3 problems\n"), "{run:?}");
}

/// E-039. No file over its limit is missing from the text without a word.
#[test]
fn files_covered_by_errors_that_are_not_shown_are_counted() {
    let sandbox = Sandbox::new();
    let repo = repo(&sandbox, &[], "");
    for number in 10..22 {
        write(&repo, format!("{number}/AGENTS.md"), text(5_000));
        write(&repo, format!("{number}/CLAUDE.md"), "@AGENTS.md");
    }
    let run = check(&sandbox, &repo);
    let lines: Vec<_> = run.stdout.lines().collect();
    assert_eq!(
        lines[10..],
        [
            "error: 2 more of the kind file-over-limit, which 2 other files load too. `loadline \
             check --json` shows all of them.",
            "failed: 12 problems",
        ]
    );
    assert_eq!(errors(&sandbox, &repo).len(), 12);
}

/// None of this may take quadratic time.
#[test]
fn thousands_of_files_are_compared_quickly() {
    let sandbox = Sandbox::new();
    let repo = repo(&sandbox, &[("AGENTS.md", text(5_000))], "");
    let mut all = String::new();
    for number in 0..1_500 {
        write(&repo, format!("{number}/CLAUDE.md"), "@../AGENTS.md");
        // Over by itself, and loaded by the next file along with many others.
        write(&repo, format!("{number}/AGENTS.md"), text(4_100));
        all += &format!("@{number}/AGENTS.md\n");
    }
    write(&repo, "GEMINI.md", all);
    let started = std::time::Instant::now();
    let errors = errors(&sandbox, &repo);
    assert!(started.elapsed().as_secs() < 30);
    assert_eq!(errors.len(), 1_502);
    assert_eq!(
        errors.iter().map(|(_, others)| others.len()).sum::<usize>(),
        1_500
    );
}

/// Any of the files that each of these loads might cover it, but none does. What
/// keeps it over its limit is found last. The imports are in one shared file,
/// because finding the files that they lead to can take longer than all the rest.
#[test]
fn files_that_load_many_others_with_errors_are_compared_quickly() {
    let sandbox = Sandbox::new();
    let files = [("between", "@shared".to_owned()), ("shared", text(20_100))];
    let repo = repo(
        &sandbox,
        &files,
        "\"**/AGENTS.md\" = 20000\n\"**/CLAUDE.md\" = 20000",
    );
    let mut all = String::new();
    for number in 0..1_000 {
        write(&repo, format!("{number}/AGENTS.md"), "@../between");
        all += &format!("@{number}/AGENTS.md\n");
    }
    write(&repo, "all", all);
    for number in 0..500 {
        write(&repo, format!("{number}/CLAUDE.md"), "@../all");
    }
    let started = std::time::Instant::now();
    assert_eq!(errors(&sandbox, &repo).len(), 1_500);
    assert!(started.elapsed().as_secs() < 20);
}

/// Neither counts for the size of the file, so neither may keep it over.
#[test]
fn what_agents_do_not_load_does_not_need_an_error() {
    let sandbox = Sandbox::new();
    let files = [
        ("AGENTS.md", text(5_000)),
        ("CLAUDE.md", "@AGENTS.md @1.md @logo.png".to_owned()),
        ("1.md", "@2.md".to_owned()),
        ("2.md", "@3.md".to_owned()),
        ("3.md", "@4.md".to_owned()),
        // Five imports away, which is one more than agents follow.
        ("4.md", "@5.md".to_owned()),
        ("5.md", text(5_000)),
        ("logo.png", format!("\0{}", text(5_000))),
    ];
    let repo = repo(&sandbox, &files, "");
    let one = expected(&[("AGENTS.md", &["CLAUDE.md"])]);
    assert_eq!(errors(&sandbox, &repo), one);
}

/// Creating symlinks on Windows needs a privilege that a user may not have. The
/// tests in `links_checked_out_as_files` cover what Git creates there instead.
#[cfg(unix)]
mod with_symlinks {
    use super::*;
    use std::os::unix::fs::symlink;

    #[test]
    fn the_real_file_keeps_the_error_if_it_has_a_limit() {
        for (file, link) in [("AGENTS.md", "CLAUDE.md"), ("CLAUDE.md", "AGENTS.md")] {
            let sandbox = Sandbox::new();
            let repo = repo(&sandbox, &[(file, text(5_000))], "");
            symlink(file, repo.join(link)).unwrap();
            assert_eq!(errors(&sandbox, &repo), expected(&[(file, &[link])]));
            let names = format!(
                "{file} is 5,000 tokens, over the limit of 4,000 (estimated). \
                                 {link} loads it too."
            );
            assert_problem(&check(&sandbox, &repo), &[&names]);
        }
        let sandbox = Sandbox::new();
        let repo = repo(&sandbox, &[("docs/rules.md", text(5_000))], "");
        symlink("docs/rules.md", repo.join("AGENTS.md")).unwrap();
        symlink("docs/rules.md", repo.join("CLAUDE.md")).unwrap();
        let first = expected(&[("AGENTS.md", &["CLAUDE.md"])]);
        assert_eq!(errors(&sandbox, &repo), first);
        write(
            &repo,
            "loadline.toml",
            "version = 1\nlimits.'docs/**' = 4000",
        );
        let real = expected(&[("docs/rules.md", &["AGENTS.md", "CLAUDE.md"])]);
        assert_eq!(errors(&sandbox, &repo), real);
    }

    /// Shortening it for the strictest limit is enough for the rest.
    #[test]
    fn the_strictest_limit_keeps_the_error() {
        let sandbox = Sandbox::new();
        let files = [("AGENTS.md", text(5_000))];
        let repo = repo(&sandbox, &files, "\"CLAUDE.md\" = 3000");
        symlink("AGENTS.md", repo.join("CLAUDE.md")).unwrap();
        symlink("AGENTS.md", repo.join("GEMINI.md")).unwrap();
        let one = expected(&[("CLAUDE.md", &["AGENTS.md", "GEMINI.md"])]);
        assert_eq!(errors(&sandbox, &repo), one);
    }

    /// Copilot loads only the file itself, not what it imports.
    #[test]
    fn a_link_for_copilot_does_not_stand_for_imports() {
        let sandbox = Sandbox::new();
        let copilot = ".github/copilot-instructions.md";
        let files = [
            (copilot, text(1)),
            ("rules.md", text(4_500)),
            ("AGENTS.md", format!("@rules.md {}", text(5_000))),
        ];
        let repo = repo(&sandbox, &files, "");
        std::fs::remove_file(repo.join(copilot)).unwrap();
        symlink("../AGENTS.md", repo.join(copilot)).unwrap();
        // The smaller of the two, but it is only a link to the other.
        let one = expected(&[("AGENTS.md", &[copilot])]);
        assert_eq!(errors(&sandbox, &repo), one);
        // Shortening the text for Copilot leaves the imports over the limit.
        let limits = format!("version = 1\nlimits.'{copilot}' = 3000");
        write(&repo, "loadline.toml", limits);
        let two = expected(&[(copilot, &[]), ("AGENTS.md", &[])]);
        assert_eq!(errors(&sandbox, &repo), two);
        write(&repo, "rules.md", text(3_000));
        let one = expected(&[(copilot, &["AGENTS.md"])]);
        assert_eq!(errors(&sandbox, &repo), one);
    }

    #[test]
    fn a_link_and_an_import_of_it_are_one_text() {
        let sandbox = Sandbox::new();
        let files = [
            ("docs/rules.md", text(5_000)),
            ("GEMINI.md", "@CLAUDE.md".to_owned()),
            ("web/AGENTS.md", "@../docs/rules.md".to_owned()),
        ];
        let repo = repo(&sandbox, &files, "");
        symlink("docs/rules.md", repo.join("CLAUDE.md")).unwrap();
        let one = expected(&[("CLAUDE.md", &["GEMINI.md", "web/AGENTS.md"])]);
        assert_eq!(errors(&sandbox, &repo), one);
    }
}
