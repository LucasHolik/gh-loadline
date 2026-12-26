//! Limits from `loadline.toml`, in temporary repositories.

mod common;

use std::fs;
use std::path::Path;

use common::{Sandbox, assert_failure, assert_ok, assert_problem, check, run, write};

/// Writes a config with this `[limits]` table.
fn limits(repo: &Path, table: &str) {
    write(
        repo,
        "loadline.toml",
        format!("version = 1\n\n[limits]\n{table}\n"),
    );
}

/// The limit that applies to one file, given by its path from the top. It is
/// read from the problem reported when the file is far too large.
#[track_caller]
fn limit_of(path: &str, table: &str) -> String {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    write(&repo, path, "x".repeat(400_000));
    limits(&repo, table);
    let run = check(&sandbox, &repo);
    let problem = format!("error: {path} is 100,000 tokens, over the limit of ");
    let found = run
        .stdout
        .lines()
        .find_map(|line| line.strip_prefix(&problem));
    match found {
        Some(rest) => rest.split(' ').next().unwrap().to_owned(),
        None => {
            assert_eq!(run.code, Some(0), "{run:?}");
            "none".to_owned()
        }
    }
}

#[test]
fn a_file_is_held_to_its_own_limit() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    write(&repo, "AGENTS.md", "x".repeat(400));
    write(&repo, "docs/plan.md", "x".repeat(20_000));
    write(&repo, "src/main.rs", "x".repeat(804));
    limits(&repo, "\"docs/plan.md\" = 5_000\n\"src/*.rs\" = 200");
    let run = check(&sandbox, &repo);
    assert_problem(
        &run,
        &["src/main.rs is 201 tokens, over the limit of 200 (estimated). Shorten it"],
    );
    assert!(!run.stdout.contains("raise"), "{run:?}");
    assert_eq!(
        run.stdout.lines().last(),
        Some(
            "failed: 1 problem, within their limits: docs/plan.md 5,000 of 5,000 tokens, \
             AGENTS.md 100 of 4,000 tokens"
        )
    );
}

#[test]
fn files_with_different_limits_are_listed_nearest_to_the_limit_first() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    write(&repo, "AGENTS.md", "x".repeat(8_000));
    write(&repo, "CLAUDE.md", "@AGENTS.md\n");
    write(&repo, "a.txt", "x");
    write(&repo, "small.md", "x".repeat(360));
    limits(&repo, "\"small.md\" = 100\n\"a.txt\" = 1000000");
    assert_ok(
        &check(&sandbox, &repo),
        "ok: small.md 90 of 100 tokens, CLAUDE.md 2,003 of 4,000 tokens with 1 import, \
         AGENTS.md 2,000 of 4,000 tokens and 1 more (estimated)",
    );
}

#[test]
fn one_limit_for_every_file_is_named_once() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    write(&repo, "AGENTS.md", "x".repeat(8_000));
    limits(&repo, "\"AGENTS.md\" = 2000");
    assert_ok(
        &check(&sandbox, &repo),
        "ok: AGENTS.md 2,000 tokens (limit 2,000, estimated)",
    );
}

#[test]
fn a_config_without_limits_keeps_the_defaults() {
    for config in ["version = 1", "version = 1\n[limits]\n"] {
        let sandbox = Sandbox::new();
        let repo = sandbox.repo("repo");
        write(&repo, "loadline.toml", config);
        write(&repo, "sub/AGENTS.md", "x");
        write(&repo, "README.md", "x".repeat(20_000));
        assert_ok(
            &check(&sandbox, &repo),
            "ok: sub/AGENTS.md 1 token (limit 4,000, estimated)",
        );
    }
}

#[test]
fn nothing_to_check_mentions_the_config() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    limits(&repo, "\"docs/**\" = 100");
    assert_ok(
        &check(&sandbox, &repo),
        "warning: loadline.toml:4: \"docs/**\" matches no file. Correct it, including upper and \
         lower case, or remove the line. `*` stays within one file or folder name, and `**` is \
         any number of folders. Files that Git ignores, and those in submodules or symlinked \
         folders, are not checked.\n\
         ok: nothing to check, because this repository has no AGENTS.md, CLAUDE.md, GEMINI.md \
         or .github/copilot-instructions.md, and no text file matches a limit in loadline.toml \
         (files that Git ignores are not checked)",
    );
}

#[test]
fn the_most_specific_key_wins() {
    let path = "docs/api/plan.md";
    for (table, limit) in [
        // An exact path, even against a smaller limit.
        ("\"docs/api/plan.md\" = 9\n\"docs/api/*lan.md\" = 5", "9"),
        ("\"docs/api/plan.md\" = 9\n\"docs/*/plan.md\" = 5", "9"),
        // A glob that names the file, even against a longer one, wherever the
        // lines are.
        ("\"**/plan.md\" = 9\n\"docs/api/**\" = 5", "9"),
        ("\"docs/api/*lan.md\" = 5\n\"**/plan.md\" = 9", "9"),
        // More characters that are not wildcards, among globs of either kind.
        ("\"docs/**/plan.md\" = 9\n\"**/plan.md\" = 5", "9"),
        ("\"docs/**\" = 9\n\"**/*.md\" = 5", "9"),
        ("\"**/*.md\" = 5\n\"docs/**\" = 9", "9"),
        // The smaller limit, if both are as specific.
        ("\"docs/**/plan.md\" = 9\n\"docs/*/plan.md\" = 5", "5"),
        ("\"docs/*/p*.md\" = 5\n\"docs/*/*n.md\" = 9", "5"),
        ("\"docs/*/p*.md\" = 9\n\"docs/*/*n.md\" = 5", "5"),
    ] {
        assert_eq!(limit_of(path, table), limit, "{table}");
    }
    // The first key has fewer characters, but more bytes.
    let table = "\"été/**\" = 9\n\"**/a*.md\" = 5";
    assert_eq!(limit_of("été/a.md", table), "5");
}

#[test]
fn defaults_follow_the_same_rule() {
    for (path, table, limit) in [
        // The default names the file, and these do not.
        ("AGENTS.md", "\"**/*.md\" = 8000", "4,000"),
        ("web/AGENTS.md", "\"web/**\" = 8000", "4,000"),
        ("web/AGENTS.md", "\"**\" = 8", "4,000"),
        (
            "packages/frontend/AGENTS.md",
            "\"packages/frontend/**\" = 8000",
            "4,000",
        ),
        // This one is for another file.
        ("web/AGENTS.md", "\"AGENTS.md\" = 8000", "4,000"),
        // A key as specific as the default beats it, whether larger or smaller.
        ("web/AGENTS.md", "\"**/AGENTS.md\" = 8000", "8,000"),
        ("web/AGENTS.md", "\"**/AGENTS.md\" = 80", "80"),
        // So does a more specific one.
        (
            "packages/frontend/AGENTS.md",
            "\"packages/frontend/**/AGENTS.md\" = 8000",
            "8,000",
        ),
        ("AGENTS.md", "\"AGENTS.md\" = 8000", "8,000"),
        // The default for this file is an exact path.
        (
            ".github/copilot-instructions.md",
            "\"**/copilot-instructions.md\" = 8000",
            "4,000",
        ),
        (
            ".github/copilot-instructions.md",
            "\".github/copilot-instructions.md\" = 8000",
            "8,000",
        ),
    ] {
        assert_eq!(limit_of(path, table), limit, "{path} with {table}");
    }
}

#[test]
fn globs_mean_the_same_on_every_platform() {
    for (path, key, matches) in [
        ("a.md", "*.md", true),
        ("docs/a.md", "*.md", false),
        ("docs/a.md", "docs/*", true),
        ("docs/sub/a.md", "docs/*", false),
        ("docs/sub/a.md", "docs/**", true),
        ("docs/a.md", "docs/**/a.md", true),
        ("docs/one/two/a.md", "docs/**/a.md", true),
        ("olddocs/a.md", "**/docs/a.md", false),
        ("docs/a.md", "docs*a.md", false),
        // Letter case, even where the disk ignores it.
        ("docs/a.md", "docs/A.md", false),
        ("docs/a.md", "docs/*.MD", false),
        // Names that are not in English, and spaces.
        ("日本語/été 1.md", "日本語/été 1.md", true),
        ("日本語/été 1.md", "日*/ét* 1.md", true),
        ("日本語/été 1.md", "**/été 1.md", true),
        ("日本語/été 1.md", "日本語/**", true),
    ] {
        let expected = if matches { "7" } else { "none" };
        let table = format!("\"{key}\" = 7");
        assert_eq!(limit_of(path, &table), expected, "{path} with {key}");
    }
}

/// Some frameworks use such names for folders, as in `app/[id]`.
#[test]
fn brackets_are_ordinary_characters() {
    for (path, key, matches) in [
        ("app/[id]/page.md", "app/[id]/page.md", true),
        ("app/i/page.md", "app/[id]/page.md", false),
        ("app/[id]/page.md", "app/[id]/*.md", true),
        ("app/[id]/page.md", "**/[id]/**", true),
        ("app/i/page.md", "app/[id]/*.md", false),
        ("app/[[...id]]/a.md", "app/[[...id]]/*", true),
        // These would not be valid, or would mean something else, in brackets
        // that stand for one character.
        ("a[b.md", "a[*.md", true),
        ("a]b.md", "a]*.md", true),
        ("[!é-a].md", "[!é-a]*", true),
    ] {
        let expected = if matches { "7" } else { "none" };
        let table = format!("\"{key}\" = 7");
        assert_eq!(limit_of(path, &table), expected, "{path} with {key}");
    }
    // They count towards how specific a key is.
    let table = "\"app/[id]/**\" = 9\n\"app/*/*.md\" = 5";
    assert_eq!(limit_of("app/[id]/page.md", table), "9");
}

#[test]
fn only_entry_files_include_their_imports() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    write(&repo, "rules.md", "x".repeat(400));
    write(&repo, "GEMINI.md", "@rules.md");
    write(&repo, "docs/plan.md", "@../rules.md and @missing.md");
    limits(&repo, "\"docs/plan.md\" = 4000");
    assert_ok(
        &check(&sandbox, &repo),
        "ok: GEMINI.md 103 tokens with 1 import, docs/plan.md 7 tokens (limit 4,000, estimated)",
    );
    limits(&repo, "\"GEMINI.md\" = 102");
    let run = check(&sandbox, &repo);
    assert_problem(&run, &["GEMINI.md is 103 tokens with 1 import", "102"]);
}

/// E-002.
#[test]
fn binary_files_are_skipped_unless_a_key_names_them() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    write(&repo, "docs/a.md", "x");
    write(&repo, "docs/a.png", b"\x89PNG\0".repeat(100));
    write(&repo, "docs/b.png", b"\x89PNG\0".repeat(100));
    limits(&repo, "\"docs/**\" = 10");
    assert_ok(
        &check(&sandbox, &repo),
        "ok: docs/a.md 1 token (limit 10, estimated, 2 binary files skipped)",
    );
    limits(&repo, "\"docs/**\" = 10\n\"docs/b.png\" = 10");
    let run = check(&sandbox, &repo);
    assert_problem(&run, &["docs/b.png is 125 tokens, over the limit of 10"]);
    assert_eq!(
        run.stdout.lines().last(),
        Some("failed: 1 problem, within the limit: docs/a.md 1 token (1 binary file skipped)")
    );
}

/// E-002. Such a key may match several files, so it does not name one.
#[test]
fn a_glob_that_ends_in_a_full_name_skips_binary_files() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    write(&repo, "a.md", "x");
    write(&repo, "docs/logo.png", b"\x89PNG\0".repeat(100));
    limits(&repo, "\"a.md\" = 10\n\"**/logo.png\" = 10");
    assert_ok(
        &check(&sandbox, &repo),
        "ok: a.md 1 token (limit 10, estimated, 1 binary file skipped)",
    );
}

/// Agents look for the exact name, so this is an ordinary file.
#[test]
fn an_entry_file_name_in_lower_case_follows_no_imports() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    write(&repo, "rules.md", "x".repeat(400));
    write(&repo, "agents.md", "@rules.md");
    limits(&repo, "\"agents.md\" = 10");
    assert_ok(
        &check(&sandbox, &repo),
        "ok: agents.md 3 tokens (limit 10, estimated)",
    );
}

/// E-010.
#[test]
fn a_subfolder_uses_the_config_at_the_top() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    write(&repo, "docs/plan.md", "x");
    limits(&repo, "\"docs/plan.md\" = 9");
    write(&repo, "docs/loadline.toml", "not a config");
    let expected = "ok: docs/plan.md 1 token (limit 9, estimated)";
    assert_ok(&check(&sandbox, &repo.join("docs")), expected);
    sandbox.commit(&repo);
    assert_ok(&check(&sandbox, &repo), expected);
    assert_ok(&check(&sandbox, &repo.join("docs")), expected);
}

#[test]
fn a_byte_order_mark_and_windows_line_endings_are_fine() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    write(&repo, "AGENTS.md", "x");
    let start = "\u{feff}version = 1\r\n[limits]\r\n";
    write(
        &repo,
        "loadline.toml",
        format!("{start}\"AGENTS.md\" = 9\r\n"),
    );
    assert_ok(
        &check(&sandbox, &repo),
        "ok: AGENTS.md 1 token (limit 9, estimated)",
    );
    write(
        &repo,
        "loadline.toml",
        format!("{start}\"AGENTS.md\" = 0\r\n"),
    );
    assert_failure(&check(&sandbox, &repo), &["loadline.toml:3: "]);
}

#[test]
fn a_key_that_matches_no_file_is_a_warning() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    write(&repo, "AGENTS.md", "x");
    write(&repo, "docs/plan.md", "x");
    write(&repo, "ignored.md", "x");
    write(&repo, ".gitignore", "ignored.md");
    // The last three match, although only one of them sets the limit.
    limits(
        &repo,
        "\"docs/plna.md\" = 9\n\"agents.md\" = 9\n\"ignored.md\" = 9\n\"docs\" = 9\n\
         \"doc/**\" = 9\n\"[later]/*.md\" = 9\n\
         \"docs/plan.md\" = 4000\n\"docs/**\" = 9\n\"**/plan.md\" = 9",
    );
    let run = check(&sandbox, &repo);
    assert_eq!(run.code, Some(0));
    let lines: Vec<_> = run.stdout.lines().collect();
    assert_eq!(lines.len(), 7, "{lines:?}");
    for (line, start) in lines.iter().zip([
        "warning: loadline.toml:4: \"docs/plna.md\" matches no file. Correct the path",
        "warning: loadline.toml:5: \"agents.md\" matches no file. ",
        "warning: loadline.toml:6: \"ignored.md\" matches no file. ",
        "warning: loadline.toml:7: \"docs\" is a folder, so its limit applies to no file. \
         Write \"docs/**\"",
        "warning: loadline.toml:8: \"doc/**\" matches no file. Correct it, ",
        "warning: loadline.toml:9: \"[later]/*.md\" matches no file. ",
        "ok: AGENTS.md 1 token, docs/plan.md 1 token (limit 4,000, estimated)",
    ]) {
        assert!(line.starts_with(start), "{start:?} does not start {line:?}");
    }
}

/// Other machines have these files, so removing the line would harm them.
#[test]
fn a_key_for_what_a_sparse_checkout_left_out_is_no_warning() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    write(&repo, "src/AGENTS.md", "x");
    write(&repo, "docs/plan.md", "x");
    limits(
        &repo,
        "\"docs/plan.md\" = 9\n\"docs/**\" = 9\n\"docs/plna.md\" = 9",
    );
    sandbox.commit(&repo);
    sandbox.git(&repo, &["sparse-checkout", "set", "--cone", "src"]);
    assert!(!repo.join("docs").exists());
    let run = check(&sandbox, &repo);
    let lines: Vec<_> = run.stdout.lines().collect();
    assert_eq!(lines.len(), 2, "{lines:?}");
    // Nobody has this one.
    assert!(lines[0].starts_with("warning: loadline.toml:6: \"docs/plna.md\" matches no file. "));
    assert_eq!(
        lines[1],
        "ok: src/AGENTS.md 1 token (limit 4,000, estimated)"
    );
}

/// Asserts that a key names a folder where `/**` would not help either.
#[track_caller]
fn assert_folder_without_files(sandbox: &Sandbox, repo: &Path, key: &str) {
    limits(repo, &format!("\"{key}\" = 9"));
    let run = check(sandbox, repo);
    let note = format!(
        "warning: loadline.toml:4: \"{key}\" is a folder, and Loadline checks no file under that path. "
    );
    assert!(run.stdout.starts_with(&note), "{run:?}");
    assert!(!run.stdout.contains("/**"), "{run:?}");
}

#[test]
fn a_folder_without_files_to_check_is_not_given_a_glob() {
    let sandbox = Sandbox::new();
    let library = sandbox.repo("library");
    write(&library, "AGENTS.md", "x");
    sandbox.commit(&library);
    let repo = sandbox.repo("repo");
    write(&repo, "AGENTS.md", "x");
    write(&repo, "ignored/a.md", "x");
    write(&repo, ".gitignore", "ignored");
    // By default, Git does not clone submodules from a local path.
    let allow = ["-c", "protocol.file.allow=always"];
    let add = ["submodule", "--quiet", "add", "../library", "module"];
    sandbox.git(&repo, &[&allow[..], &add[..]].concat());
    for key in ["ignored", "module"] {
        assert_folder_without_files(&sandbox, &repo, key);
    }
}

#[test]
fn a_config_that_git_ignores_applies_with_a_warning() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    write(&repo, "AGENTS.md", "x");
    limits(&repo, "\"AGENTS.md\" = 9");
    write(&repo, ".gitignore", "loadline.toml");
    let run = check(&sandbox, &repo);
    assert_eq!(run.code, Some(0));
    let lines: Vec<_> = run.stdout.lines().collect();
    assert_eq!(lines.len(), 2, "{lines:?}");
    assert!(lines[0].starts_with("warning: Git ignores loadline.toml"));
    assert_eq!(lines[1], "ok: AGENTS.md 1 token (limit 9, estimated)");
    // Once it is tracked, it is the same for everyone.
    sandbox.git(&repo, &["add", "--force", "loadline.toml"]);
    assert_ok(&check(&sandbox, &repo), lines[1]);
}

#[test]
fn mistakes_in_the_config_name_the_line_and_the_next_step() {
    for (config, expected) in [
        // The version.
        ("", &["loadline.toml has no version", "`version = 1`"][..]),
        ("[limits]\nversion = 1", &["no version", "first line"]),
        (
            "\nversion = 2\n[new]",
            &["toml:2: ", "version 2", "Update Loadline"],
        ),
        ("version = 0", &["toml:1: ", "`version = 1`"]),
        ("version = \"1\"", &["toml:1: ", "`version = 1`"]),
        ("version = 1.0", &["toml:1: ", "`version = 1`"]),
        // Keys, starting with the first mistake in the file.
        ("vresion = 1", &["toml:1: ", "`vresion`", "`version`?"]),
        (
            "version = 1\n[limit]\n[another]",
            &["toml:2: unknown key `limit`", "Did you mean `limits`?"],
        ),
        (
            "version = 1\n[rules]\nlimit = 1500",
            &["toml:2: unknown key `rules`", "update Loadline"],
        ),
        (
            "version = 1\n\"AGENTS.md\" = 5",
            &["toml:2: unknown key `AGENTS.md`", "under `[limits]`"],
        ),
        ("version = 1\nlimits = 5", &["toml:2: ", "`[limits]`"]),
        ("version = 1\n[[limits]]", &["toml:2: ", "`[limits]`"]),
        // The syntax.
        ("version = 1\n[limits", &["toml:2: ", "not valid TOML"]),
        (
            "version = 1\n[limits]\ndocs/plan.md = 5",
            &["toml:3: ", "not valid TOML", "with quotes"],
        ),
        (
            "version = 1\n[limits]\n\"a\" = 5\n\"a\" = 6",
            &["toml:4: ", "duplicate key"],
        ),
    ] {
        let sandbox = Sandbox::new();
        let repo = sandbox.repo("repo");
        write(&repo, "loadline.toml", config);
        assert_failure(&check(&sandbox, &repo), expected);
    }
}

#[test]
fn a_byte_order_mark_does_not_move_the_line_of_a_mistake() {
    for (config, line) in [
        ("version = = 1", 1),
        ("vresion = 1", 1),
        ("version = 1\n[limits", 2),
        ("version = 1\n[limits]\n\"a.md\" = 0", 3),
        ("version = 1\n[limits]\n\"a.md\" = 5,000", 3),
    ] {
        let sandbox = Sandbox::new();
        let repo = sandbox.repo("repo");
        write(&repo, "loadline.toml", format!("\u{feff}{config}"));
        let place = format!("loadline.toml:{line}: ");
        assert_failure(&check(&sandbox, &repo), &[&place]);
    }
}

#[test]
fn only_a_similar_key_is_suggested() {
    for (config, suggestion) in [
        ("VERSION = 1", Some("Did you mean `version`?")),
        ("version = 1\n[LIMITS]", Some("Did you mean `limits`?")),
        ("version = 1\n[Limit]", Some("Did you mean `limits`?")),
        ("version = 1\n[RECORDS]", Some("Did you mean `records`?")),
        ("version = 1\n[rules]", None),
        ("version = 1\n[RULES]", None),
    ] {
        let sandbox = Sandbox::new();
        let repo = sandbox.repo("repo");
        write(&repo, "loadline.toml", config);
        let run = check(&sandbox, &repo);
        assert_failure(&run, &["unknown key", suggestion.unwrap_or("only keys")]);
        assert_eq!(
            run.stderr.contains("Did you mean"),
            suggestion.is_some(),
            "{run:?}"
        );
    }
}

#[test]
fn a_number_with_commas_is_told_to_use_digits() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    for value in ["5,000", "5,000,000 # tokens"] {
        limits(&repo, &format!("\"a.md\" = {value}"));
        let expected = ["toml:4: ", "digits only, such as `5000` or `5_000`"];
        assert_failure(&check(&sandbox, &repo), &expected);
    }
    // Another mistake with a comma.
    limits(&repo, "\"a.md\" = 5, \"b.md\" = 6");
    let run = check(&sandbox, &repo);
    assert_failure(&run, &["toml:4: ", "A limit is a line such as"]);
}

#[test]
fn a_table_for_a_folder_is_told_to_use_full_paths() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    write(
        &repo,
        "loadline.toml",
        "version = 1\n[limits.\"docs\"]\n\"plan.md\" = 5",
    );
    let expected = ["toml:2: ", "\"docs\"", "full path as one key"];
    assert_failure(&check(&sandbox, &repo), &expected);
}

#[test]
fn mistakes_in_a_limit_name_the_key() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    for value in [
        "0",
        "-5",
        "4000.0",
        "\"4000\"",
        "true",
        "[4000]",
        "{ tokens = 4000 }",
        "99999999999999999999",
        "2026-12-24",
    ] {
        limits(
            &repo,
            &format!("\"fine.md\" = 5\n\"docs/plan.md\" = {value}"),
        );
        assert_failure(
            &check(&sandbox, &repo),
            &["toml:5: ", "\"docs/plan.md\"", "whole number"],
        );
    }
    limits(&repo, "docs.plan.md = 5");
    assert_failure(
        &check(&sandbox, &repo),
        &["toml:4: docs.plan.md is not in quotes"],
    );
}

#[test]
fn mistakes_in_a_path_name_the_key() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    for (key, expected) in [
        ("''", "empty path"),
        ("'./AGENTS.md'", "Remove the `./`"),
        ("'docs/./a.md'", "Remove the `./`"),
        ("'/AGENTS.md'", "starts with a slash. Remove it"),
        ("'../x'", "from the top of the repository"),
        ("'docs/../x'", "from the top of the repository"),
        ("'docs/'", "Write \"docs/**\""),
        ("'docs//a.md'", "two slashes"),
        (r"'docs\plan.md'", "forward slashes"),
        (r#""docs\\plan.md""#, "forward slashes"),
        // TOML reads these as an unknown escape and as a new line.
        (r#""docs\plan.md""#, "forward slashes"),
        (r#""docs\new.md""#, "forward slashes"),
        ("'docs/**.md'", "\"docs/**/*.md\""),
        ("'docs/{a,b}.md'", "one line for each choice"),
        ("'docs/{a.md'", "one line for each choice"),
        ("'docs/a}.md'", "one line for each choice"),
        ("'docs/pla?.md'", "Write `*` instead"),
    ] {
        limits(&repo, &format!("\"fine.md\" = 5\n{key} = 5"));
        assert_failure(&check(&sandbox, &repo), &["toml:5: ", expected]);
    }
}

/// Writes a config that has this after its version.
fn config(repo: &Path, text: &str) {
    write(repo, "loadline.toml", format!("version = 1\n{text}\n"));
}

#[test]
fn mistakes_in_the_records_table_name_the_line_and_the_next_step() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    let two = "[records.a]\nprefix = \"X\"\nfolder = \"a\"\nopen = [\"o\"]\n[records.b]\nopen = [\"o\"]\n";
    for (text, line, problem, next_step) in [
        ("records = 5", 2, "must be a table", "`[records]`"),
        ("[[records]]", 2, "must be a table", "`[records]`"),
        (
            "[records]\nlimit = 0",
            3,
            "the limit of records is 0",
            "such as 1500",
        ),
        (
            "[records]\nlimit = \"9\"",
            3,
            "text in quotes",
            "without quotes",
        ),
        (
            "[records]\nlimits = 9",
            3,
            "unknown key `limits`",
            "Did you mean `limit`?",
        ),
        (
            "[records]\ndecision = 9",
            3,
            "unknown key `decision`",
            "`[records.decision]`",
        ),
        (
            "[records.bug]\nprefx = \"B\"",
            3,
            "unknown key `prefx`",
            "Did you mean `prefix`?",
        ),
        (
            "[records.bug]\nlimit = 9",
            3,
            "unknown key `limit`",
            "The only keys are `prefix`",
        ),
        (
            "[records.bgu]\nopen = [\"x\"]",
            2,
            "`bgu` is a new type",
            "Did you mean `bug`?",
        ),
        (
            "[records.adr]\nopen = [\"x\"]",
            2,
            "`adr` is a new type",
            "`folder = \"docs/adr\"`",
        ),
        (
            "[records.\"a b\"]",
            2,
            "`a b` cannot be the name",
            "start with a letter",
        ),
        (
            "[records.adr]\nprefix = \"A\"\nfolder = \"adr\"",
            2,
            "`adr` has no status",
            "`open = [\"open\"]`",
        ),
        (
            "[records.bug]\nprefix = \"B-\"",
            3,
            "`prefix` must be letters",
            "without the hyphen",
        ),
        (
            "[records.bug]\nprefix = \"1B\"",
            3,
            "`prefix` must be letters",
            "starting with a letter",
        ),
        (
            "[records.bug]\nprefix = \"\"",
            3,
            "`prefix` must be letters",
            "`prefix = \"D\"`",
        ),
        (
            "[records.bug]\nprefix = 1",
            3,
            "`prefix` must be letters",
            "in quotes",
        ),
        (
            "[records.bug]\nfolder = 1",
            3,
            "`folder` must be a path",
            "in quotes",
        ),
        (
            "[records.bug]\nfolder = \"\"",
            3,
            "is an empty path",
            "\"docs/decisions\"",
        ),
        (
            "[records.bug]\nfolder = \"bugs/\"",
            3,
            "ends with a slash",
            "Remove it",
        ),
        (
            "[records.bug]\nfolder = \"bugs/**\"",
            3,
            "has a `*`",
            "without wildcards",
        ),
        (
            "[records.bug]\nfolder = \"../bugs\"",
            3,
            "has `..`",
            "top of the repository",
        ),
        (
            "[records.bug]\nfolder = 'docs\\bugs'",
            3,
            "has a backslash",
            "forward slashes",
        ),
        (
            "[records.bug]\nopen = \"open\"",
            3,
            "`open` must be a list",
            "`open = [\"open\"]`",
        ),
        (
            "[records.bug]\nopen = [\" \"]",
            3,
            "`open` must be a list",
            "each in quotes",
        ),
        (
            "[records.bug]\nopen = [\"\"]",
            3,
            "`open` must be a list",
            "each in quotes",
        ),
        (
            "[records.bug]\nretired = [\"fixed\", \"won't fix \"]",
            3,
            "`retired` has the status \"won't fix \", which starts or ends with a space",
            "Remove the space",
        ),
        (
            "[records.bug]\nopen = [\"\\topen\"]",
            3,
            r#"`open` has the status "\topen""#,
            "Remove the space",
        ),
        (
            "[records.bug]\nprefix = \"X\"\nactive = [\"open\"]",
            4,
            "`open` of the type `bug` is given more than once, in `open` and `active`",
            "Keep it in one",
        ),
        (
            "[records.bug]\nopen = []\nretired = []",
            2,
            "`bug` has no status",
            "at least one",
        ),
        (
            "[records.bug]\nprefix = \"D\"",
            2,
            "`bug` and `decision` both have the prefix `D`",
            "`[records.decision]`",
        ),
        (
            "[records.bug]\nfolder = \"docs/decisions\"",
            2,
            "`bug` and `decision` both have the folder \"docs/decisions\"",
            "Change one",
        ),
        (
            &format!("{two}prefix = \"X\"\nfolder = \"b\""),
            6,
            "`b` and `a` both have the prefix `X`",
            "Change one",
        ),
        (
            &format!("{two}prefix = \"Y\"\nfolder = \"a\""),
            6,
            "`b` and `a` both have the folder \"a\"",
            "Change one",
        ),
        // The table changes both, and the second comes first among the defaults.
        (
            "[records.bug]\nprefix = \"X\"\n[records.decision]\nprefix = \"X\"",
            4,
            "`decision` and `bug` both have the prefix `X`",
            "Change one",
        ),
    ] {
        config(&repo, text);
        let place = format!("toml:{line}: ");
        assert_failure(&check(&sandbox, &repo), &[&place, problem, next_step]);
    }
}

#[test]
fn types_of_record_may_swap_what_they_have() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    write(&repo, "AGENTS.md", "x");
    // Without a file in each folder, a note would say so.
    write(&repo, "docs/bugs/README.md", "x");
    write(&repo, "docs/decisions/README.md", "x");
    config(
        &repo,
        "[records.decision]\nprefix = \"B\"\nfolder = \"docs/bugs\"\n\
         [records.bug]\nprefix = \"D\"\nfolder = \"docs/decisions\"",
    );
    let expected = "ok: AGENTS.md 1 token (limit 4,000, estimated)";
    assert_ok(&check(&sandbox, &repo), expected);
    // An empty table is enough to ask for checks, and the order does not matter.
    config(&repo, "[records]\n[limits]\n\"AGENTS.md\" = 4000");
    assert_ok(&check(&sandbox, &repo), expected);
}

/// E-085. A mistyped folder would turn the checks off in silence.
#[test]
fn a_folder_for_records_without_any_file_is_a_note() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    write(&repo, "AGENTS.md", "x");
    write(&repo, "docs/adr/old/README.md", "x");
    let fine = "ok: AGENTS.md 1 token (limit 4,000, estimated)";
    let note = |line, folder, name| {
        format!(
            "note: loadline.toml:{line}: no file that Loadline checks is in \"{folder}\", the folder \
             for records of the type `{name}`. If there should be records in it, correct the path, \
             including upper and lower case. Files that Git ignores, and those in submodules or \
             symlinked folders, are not checked.\n{fine}"
        )
    };
    let adr = |folder| {
        format!("[records.adr]\nprefix = \"ADR\"\nopen = [\"open\"]\nfolder = \"{folder}\"")
    };
    for folder in ["docs/adrs", "docs/ADR", "adr", "docs/ad"] {
        config(&repo, &adr(folder));
        assert_ok(&check(&sandbox, &repo), &note(5, folder, "adr"));
    }
    let strict = run(&mut sandbox.loadline(&repo, &["check", "--strict"]));
    assert_eq!(strict.code, Some(0));
    config(&repo, "[records.bug]\nfolder = \"bugs\"");
    assert_ok(&check(&sandbox, &repo), &note(3, "bugs", "bug"));
    // No one chose any of these, or there is a file.
    for table in [
        "[records]",
        "[records.bug]\nprefix = \"X\"",
        "[records.bug]\nfolder = \"docs/bugs\"",
        &adr("docs/adr"),
        &adr("docs"),
    ] {
        config(&repo, table);
        assert_ok(&check(&sandbox, &repo), fine);
    }
}

/// Comparing each with every other would take minutes.
#[test]
fn thousands_of_types_are_read_quickly() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    write(&repo, "a/README.md", "x");
    let types: String = (0..5_000)
        .map(|n| format!("[records.t{n}]\nprefix = \"T{n}\"\nfolder = \"a/{n}\"\nopen = [\"o\"]\n"))
        .collect();
    config(&repo, &types);
    let started = std::time::Instant::now();
    let run = check(&sandbox, &repo);
    assert!(started.elapsed().as_secs() < 20);
    assert!(run.stdout.contains("4,990 more of the kind"), "{run:?}");
}

/// E-006.
#[test]
fn text_from_the_config_is_safe_to_print() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    for (table, expected) in [
        (r#""\u001b[31m" = 5"#, r"\u{1b}[31m"),
        ("\"\\u202Ea.md\" = 0", r"\u{202e}a.md"),
        ("\"\\u202E{a}\" = 5", r"\u{202e}{a}"),
    ] {
        limits(&repo, table);
        assert_failure(&check(&sandbox, &repo), &[expected]);
    }
    write(&repo, "loadline.toml", "version = 1\n\"\\u001b\" = 5");
    assert_failure(&check(&sandbox, &repo), &[r"unknown key `\u{1b}`"]);
    limits(&repo, "\"\\u202Ea.md\" = 5");
    let run = check(&sandbox, &repo);
    assert!(run.stdout.contains(r#""\u{202e}a.md" matches"#), "{run:?}");
}

#[test]
fn a_config_that_cannot_be_read_is_an_error() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    write(&repo, "loadline.toml", b"version = 1\n# caf\xe9\n");
    assert_failure(&check(&sandbox, &repo), &["toml:2: ", "UTF-8"]);
    // What older versions of PowerShell write.
    write(&repo, "loadline.toml", b"\xff\xfev\0e\0r\0");
    assert_failure(&check(&sandbox, &repo), &["toml:1: ", "UTF-8"]);
    fs::remove_file(repo.join("loadline.toml")).unwrap();
    fs::create_dir(repo.join("loadline.toml")).unwrap();
    assert_failure(
        &check(&sandbox, &repo),
        &["loadline.toml cannot be read: it is a folder. "],
    );
}

/// Creating symlinks on Windows needs a privilege that a user may not have.
#[cfg(unix)]
mod symlinks {
    use super::*;
    use std::os::unix::fs::symlink;

    #[test]
    fn a_config_may_be_a_link_inside_the_repository_only() {
        let sandbox = Sandbox::new();
        let repo = sandbox.repo("repo");
        write(&repo, "AGENTS.md", "x");
        write(&repo, "tools/limits.toml", "version = 1\nlimits.'*.md' = 9");
        let link = repo.join("loadline.toml");
        symlink("tools/limits.toml", &link).unwrap();
        limits(&sandbox.path("."), "\"AGENTS.md\" = 5");
        assert_ok(
            &check(&sandbox, &repo),
            "ok: AGENTS.md 1 token (limit 4,000, estimated)",
        );
        for (target, expected) in [
            ("../loadline.toml", "leads out of the repository"),
            ("gone.toml", "does not exist"),
            // Stands in for a file without permission, which root can read.
            ("loadline.toml", "Check the file and its permissions"),
        ] {
            fs::remove_file(&link).unwrap();
            symlink(target, &link).unwrap();
            assert_failure(
                &check(&sandbox, &repo),
                &["loadline.toml cannot be read: ", expected],
            );
        }
    }

    /// Git lists such a link as a file.
    #[test]
    fn a_link_to_a_folder_is_not_given_a_glob() {
        let sandbox = Sandbox::new();
        let repo = sandbox.repo("repo");
        write(&repo, "docs/a.md", "x");
        symlink("docs", repo.join("link")).unwrap();
        assert_folder_without_files(&sandbox, &repo, "link");
        sandbox.commit(&repo);
        assert_folder_without_files(&sandbox, &repo, "link");
    }

    #[test]
    fn a_limited_file_that_cannot_be_measured_is_a_problem() {
        let sandbox = Sandbox::new();
        let repo = sandbox.repo("repo");
        limits(&repo, "\"docs/**\" = 9");
        fs::create_dir(repo.join("docs")).unwrap();
        symlink("gone.md", repo.join("docs/a.md")).unwrap();
        // A link to a folder is ignored, like a real folder.
        symlink("..", repo.join("docs/top")).unwrap();
        let run = check(&sandbox, &repo);
        assert_problem(&run, &["docs/a.md cannot be measured: it is a symlink"]);
        assert_eq!(run.stdout.lines().last(), Some("failed: 1 problem"));
    }
}

/// Other platforms do not allow names that are not valid Unicode.
#[cfg(target_os = "linux")]
#[test]
fn globs_match_file_names_of_any_bytes() {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;

    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    write(&repo, OsStr::from_bytes(b"docs/caf\xe9.md"), "x");
    limits(&repo, "\"docs/*.md\" = 9");
    assert_ok(
        &check(&sandbox, &repo),
        "ok: docs/caf\u{fffd}.md 1 token (limit 9, estimated)",
    );
}
