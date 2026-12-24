//! What `loadline check` says about links in documents, in temporary repositories.

mod common;

use std::path::Path;

use common::{Run, Sandbox, check, write};

/// A config that asks for links to be checked.
const TABLE: &str = "version = 1\n[records]\n";

/// Checks a repository that has these files and the config.
fn check_files(files: &[(&str, &str)]) -> Run {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    write(&repo, "loadline.toml", TABLE);
    for (path, text) in files {
        write(&repo, path, text);
    }
    check(&sandbox, &repo)
}

/// The errors and warnings of a check.
fn problems(run: &Run) -> Vec<&str> {
    let lines = run.stdout.lines();
    lines
        .filter(|line| line.starts_with("error: ") || line.starts_with("warning: "))
        .collect()
}

/// Asserts that each of these is a whole error, and that there are no others.
#[track_caller]
fn assert_errors(run: &Run, expected: &[&str]) {
    let expected: Vec<_> = expected
        .iter()
        .map(|line| format!("error: {line}"))
        .collect();
    assert_eq!(problems(run), expected);
    assert_eq!(run.stderr, "");
    assert_eq!(run.code, Some(i32::from(!expected.is_empty())));
}

/// E-080.
#[test]
fn links_that_lead_to_files_are_fine() {
    let agents = "[a](docs/a.md) [b](docs/My%20Notes.md#top) [c](<docs/My Notes.md>) \
                  [d](docs/[id]/%5Bx%5D.md) ![e](docs/image.png?raw=true) [f][ref] [ref] [g](docs) \
                  [h](docs/) [i](./docs/../AGENTS.md) [j](docs/日本.md) [k](docs/100%.md) [l]() \
                  [m](docs/%E6%97%A5%E6%9C%AC.md) [n](docs/a\\(1\\).md)\n\n[ref]: <docs/a.md> \"t\"\n";
    let run = check_files(&[
        ("AGENTS.md", agents),
        ("docs/a.md", "x"),
        ("docs/My Notes.md", "x"),
        ("docs/[id]/[x].md", "x"),
        ("docs/image.png", "\0"),
        ("docs/日本.md", "x"),
        ("docs/100%.md", "x"),
        ("docs/a(1).md", "x"),
    ]);
    assert_errors(&run, &[]);
}

#[test]
fn a_broken_link_names_its_line_and_the_path() {
    let agents = "# Title\r\n\r\nSee [a](docs/gone.md#x).\r\n[b][ref] ![c](x%20y.png)\r\n[a](docs/gone.md#x)\r\n\
                  \r\n[ref]: docs/a.md/b\r\n";
    let run = check_files(&[("AGENTS.md", agents), ("docs/a.md", "[x](gone.md)")]);
    assert_errors(
        &run,
        &[
            "AGENTS.md:3: the link to docs/gone.md#x (and 1 more time below) is broken, because \
             docs/gone.md does not exist. Correct the path, or remove the link.",
            "AGENTS.md:4: the link to x%20y.png is broken, because x y.png does not exist. Correct \
             the path, or remove the link.",
            "AGENTS.md:7: the link to docs/a.md/b is broken, because docs/a.md/b does not exist. \
             Correct the path, or remove the link.",
        ],
    );
}

#[test]
fn links_are_checked_in_every_managed_document() {
    let record = "---\nid: D-001\ntitle: x\nstatus: withdrawn\n---\n\n[x](gone.md)\n";
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    let config = "version = 1\n[limits]\n\"docs/limited*\" = 100\n[records]\n";
    write(&repo, "loadline.toml", config);
    write(&repo, "docs/decisions/D-001-x.md", record);
    for path in [
        "sub/CLAUDE.md",
        ".github/copilot-instructions.md",
        "docs/limited.md",
        // Not Markdown.
        "docs/limited.txt",
        // Without a limit.
        "README.md",
    ] {
        write(&repo, path, "[x](gone.md)");
    }
    let run = check(&sandbox, &repo);
    let files = [
        ".github/copilot-instructions.md:1",
        "docs/decisions/D-001-x.md:7",
        "docs/limited.md:1",
        "sub/CLAUDE.md:1",
    ];
    let errors = problems(&run);
    assert_eq!(errors.len(), files.len(), "{run:?}");
    for (error, file) in errors.iter().zip(files) {
        assert!(error.starts_with(&format!("error: {file}: the link to gone.md is broken")));
    }
}

/// E-081. What is outside is not examined either, so this one being there makes
/// no difference.
#[test]
fn links_that_are_not_to_files_here_are_left_alone() {
    let sandbox = Sandbox::new();
    write(&sandbox.path(""), "outside.md", "x");
    let repo = sandbox.repo("repo");
    write(&repo, "loadline.toml", TABLE);
    write(
        &repo,
        "docs/AGENTS.md",
        "[a](https://example.com/gone.md) [b](mailto:me@example.com) [c](/gone.md) \
         [d](//example.com/gone.md) [e](#gone) [f](../../outside.md) [g](../../gone.md) \
         [h](../../../issues) [i](C:/gone.md) [j](\\\\\\\\server.invalid\\\\x.md) \
         [k](%5C%5Cserver.invalid%5Cx.md) <https://example.com/gone.md> `[l](gone.md)` [m] [n][o]\n",
    );
    assert_errors(&check(&sandbox, &repo), &[]);
}

/// A repository on macOS or Windows has the file under this name too.
#[test]
fn a_link_in_the_wrong_case_is_broken_everywhere() {
    let run = check_files(&[
        ("AGENTS.md", "[x](docs/setup.md) [y](Docs)"),
        ("docs/Setup.md", "x"),
    ]);
    let end = "which matters on GitHub and Linux. Write the path with the same letters.";
    let file = format!(
        "AGENTS.md:1: the link to docs/setup.md is broken, because it differs in upper and lower \
         case from docs/Setup.md, {end}"
    );
    let folder = format!(
        "AGENTS.md:1: the link to Docs is broken, because it differs in upper and lower case from \
         docs, {end}"
    );
    assert_errors(&run, &[&file, &folder]);
}

/// The letters are what to correct, whether or not Git would ignore a new file.
#[test]
fn the_wrong_case_of_a_tracked_file_in_an_ignored_folder_is_named() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    write(&repo, "loadline.toml", TABLE);
    write(&repo, ".gitignore", "docs/\n");
    write(&repo, "AGENTS.md", "[x](docs/setup.md)");
    write(&repo, "docs/Setup.md", "x");
    sandbox.git(&repo, &["add", "--force", "docs/Setup.md"]);
    let run = check(&sandbox, &repo);
    assert_eq!(problems(&run).len(), 1, "{run:?}");
    assert!(
        run.stdout
            .contains("in upper and lower case from docs/Setup.md")
    );
}

#[test]
fn a_file_that_moved_is_suggested() {
    let run = check_files(&[
        ("AGENTS.md", "[x](plan.md) [y](x.md)"),
        ("docs/plan.md", "x"),
        ("a/x.md", "x"),
        ("b/x.md", "x"),
    ]);
    let errors = problems(&run);
    assert_eq!(errors.len(), 2, "{run:?}");
    assert!(errors[0].ends_with("plan.md does not exist. Did you mean docs/plan.md?"));
    assert!(errors[1].ends_with("x.md does not exist. Correct the path, or remove the link."));
}

/// What it suggests is a link that works, wherever the document is and whatever
/// Markdown would make of the name.
#[test]
fn a_suggested_link_can_be_copied() {
    let mut names = vec![
        "plan.md",
        "my plan.md",
        "a(b.md",
        "50%25.md",
        "a#b.md",
        "a&amp;b.md",
        "[x].md",
        "_a_`b`.md",
        "日本\u{a0}.md",
    ];
    if cfg!(unix) {
        // Windows allows none of these characters.
        names.extend(["a:b.md", "a?b.md", "<x>.md", "a\\b.md", "x\u{202e}y.md"]);
    }
    let documents = [
        ("AGENTS.md", "docs/deep/"),
        ("docs/AGENTS.md", "deep/"),
        ("docs/deep/AGENTS.md", ""),
        ("docs/other/AGENTS.md", "../deep/"),
        ("sub/two/AGENTS.md", "../../docs/deep/"),
    ];
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    write(&repo, "loadline.toml", TABLE);
    let mut links = String::new();
    for name in &names {
        write(&repo, format!("docs/deep/{name}"), "x");
        let escaped: String = name.bytes().map(|byte| format!("%{byte:02x}")).collect();
        links.push_str(&format!("[x](gone/{escaped})\n"));
    }
    for (document, _) in documents {
        write(&repo, document, &links);
    }
    let run = common::run(&mut sandbox.loadline(&repo, &["check", "--json"]));
    let json: serde_json::Value = serde_json::from_str(&run.stdout).unwrap();
    let findings = json["findings"].as_array().unwrap();
    assert_eq!(findings.len(), documents.len() * names.len(), "{run:?}");
    for (document, start) in documents {
        let own = findings.iter().filter(|own| own["path"] == document);
        let suggested = own.map(|own| {
            let next_step = own["next_step"].as_str().unwrap();
            let link = next_step.strip_prefix("Did you mean ").unwrap();
            assert!(link.starts_with(start), "{document}: {link}");
            format!("[x]({})\n", link.strip_suffix('?').unwrap())
        });
        write(&repo, document, suggested.collect::<String>());
    }
    assert_errors(&check(&sandbox, &repo), &[]);
    // What is not read as a link would cause no error either.
    for name in &names {
        std::fs::remove_file(repo.join("docs/deep").join(name)).unwrap();
    }
    let run = common::run(&mut sandbox.loadline(&repo, &["check", "--json"]));
    let json: serde_json::Value = serde_json::from_str(&run.stdout).unwrap();
    let findings = json["findings"].as_array().unwrap().iter();
    let broken = findings.filter(|own| own["kind"] == "link-broken");
    assert_eq!(broken.count(), documents.len() * names.len(), "{run:?}");
}

#[test]
fn a_suggested_link_keeps_the_heading() {
    let agents = "[a](gone/guide.md#setup) [b](<gone/guide.md?x#a (b> \"t\") [c](gone/guide.md#) \
                  [d](gone/guide.md#%E6%97%A5%20x)\n";
    let run = check_files(&[("docs/AGENTS.md", agents), ("docs/x/guide.md", "x")]);
    let suggested: Vec<_> = problems(&run)
        .into_iter()
        .filter_map(|line| Some(line.split_once("Did you mean ")?.1))
        .collect();
    let expected = ["#setup", "#a%20%28b", "", "#日%20x"];
    assert_eq!(
        suggested,
        expected.map(|heading| format!("x/guide.md{heading}?"))
    );
}

#[test]
fn a_document_is_never_suggested_for_its_own_link() {
    let run = check_files(&[("AGENTS.md", "[x](docs/AGENTS.md)")]);
    assert_errors(
        &run,
        &[
            "AGENTS.md:1: the link to docs/AGENTS.md is broken, because docs/AGENTS.md does not \
             exist. Correct the path, or remove the link.",
        ],
    );
}

/// Agents often name a line like this.
#[test]
fn a_link_to_a_line_says_how_to_write_it() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    write(&repo, "loadline.toml", TABLE);
    write(&repo, "src/a b.rs", "x");
    write(
        &repo,
        "docs/AGENTS.md",
        "[a](<../src/a b.rs:12>) [b](../src/a%20b.rs:x) [c](../src:12) [d](../src/b.rs:12)",
    );
    let broken = |link: &str, path: &str, next_step: &str| {
        format!(
            "docs/AGENTS.md:1: the link to {link} is broken, because {path} does not exist. \
             {next_step}"
        )
    };
    let correct = "Correct the path, or remove the link.";
    let line = "../src/a%20b.rs#L12";
    let expected = [
        broken(
            "../src/a b.rs:12",
            "src/a b.rs:12",
            &format!("Write {line} to link to a line."),
        ),
        broken("../src/a%20b.rs:x", "src/a b.rs:x", correct),
        broken("../src:12", "src:12", correct),
        broken("../src/b.rs:12", "src/b.rs:12", correct),
    ];
    let expected = expected.each_ref().map(String::as_str);
    assert_errors(&check(&sandbox, &repo), &expected);
    write(&repo, "docs/AGENTS.md", format!("[a]({line})"));
    assert_errors(&check(&sandbox, &repo), &[]);
}

/// A package file often names its author like this.
#[test]
fn an_address_in_the_text_of_a_link_is_not_a_file() {
    let agents = "[Name <me@example.com>](https://example.com/) [<me@example.com>](gone.md)";
    let run = check_files(&[("AGENTS.md", agents)]);
    let expected = "AGENTS.md:1: the link to gone.md is broken, because gone.md does not exist. \
                    Correct the path, or remove the link.";
    assert_errors(&run, &[expected]);
}

/// No system has such a path, and working out what is wrong with it would be slow.
#[test]
fn a_link_that_is_far_too_long_is_left_alone() {
    let run = check_files(&[("AGENTS.md", &format!("[x]({})", "a/".repeat(3_000)))]);
    assert_errors(&run, &[]);
}

#[test]
fn a_link_with_a_backslash_is_broken_everywhere() {
    let run = check_files(&[("AGENTS.md", r"[x](docs\a.md)"), ("docs/a.md", "x")]);
    assert_errors(
        &run,
        &[
            r"AGENTS.md:1: the link to docs\a.md is broken, because it has a backslash. Separate folders with forward slashes.",
        ],
    );
}

/// It may be on this machine, but not on others.
#[test]
fn a_link_to_an_ignored_file_is_broken() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    write(&repo, "loadline.toml", TABLE);
    write(&repo, ".gitignore", "*.log\nbuild/\n");
    write(&repo, "build/x.md", "x");
    write(
        &repo,
        "AGENTS.md",
        "[x](build/x.md) [y](build) [z](a%20b.log)",
    );
    let expected = |link: &str, path: &str| {
        format!(
            "AGENTS.md:1: the link to {link} is broken, because Git ignores {path}, so other people \
             do not have it. Link to a file that is in the repository, or put backticks around the \
             path instead."
        )
    };
    let expected = [
        expected("build/x.md", "build/x.md"),
        expected("build", "build"),
        expected("a%20b.log", "a b.log"),
    ];
    let run = check(&sandbox, &repo);
    assert_errors(&run, &expected.each_ref().map(String::as_str));
}

/// They have files of their own, and may not even be here.
#[test]
fn links_into_other_repositories_are_left_alone() {
    let sandbox = Sandbox::new();
    let other = sandbox.repo("other");
    write(&other, "x.md", "x");
    sandbox.commit(&other);
    let repo = sandbox.repo("repo");
    write(&repo, "loadline.toml", TABLE);
    let nested = repo.join("nested");
    std::fs::create_dir(&nested).unwrap();
    sandbox.git(&nested, &["init", "--quiet"]);
    write(&nested, "x.md", "x");
    let add = ["submodule", "--quiet", "add", "../other", "vendor/other"];
    let allow = ["-c", "protocol.file.allow=always"];
    sandbox.git(&repo, &[&allow[..], &add[..]].concat());
    write(
        &repo,
        "AGENTS.md",
        "[a](vendor/other/x.md) [b](vendor/other) [c](nested/x.md) [d](nested/) [e](vendor) \
         [f](vendor/x.md)",
    );
    let expected = "AGENTS.md:1: the link to vendor/x.md is broken, because vendor/x.md does not \
                    exist. Correct the path, or remove the link.";
    assert_errors(&check(&sandbox, &repo), &[expected]);
    // A clone without the submodule gives the same answer.
    sandbox.git(
        &repo,
        &["submodule", "--quiet", "deinit", "--force", "--all"],
    );
    assert_errors(&check(&sandbox, &repo), &[expected]);
}

#[test]
fn a_deleted_file_is_missing() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    write(&repo, "loadline.toml", TABLE);
    write(&repo, "AGENTS.md", "[x](docs/x.md)");
    write(&repo, "docs/x.md", "x");
    sandbox.commit(&repo);
    assert_errors(&check(&sandbox, &repo), &[]);
    std::fs::remove_file(repo.join("docs/x.md")).unwrap();
    let run = check(&sandbox, &repo);
    assert_eq!(problems(&run).len(), 1, "{run:?}");
}

/// E-067. Everybody else has them.
#[test]
fn files_that_a_sparse_checkout_left_out_exist() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    let record = |id: &str, paths: &str| {
        format!("---\nid: {id}\ntitle: x\nstatus: accepted\npaths: [{paths}]\n---\n\nWhy.\n")
    };
    write(&repo, "loadline.toml", TABLE);
    let paths = "src/**, src/deep/a.rs, 'gone/**'";
    write(&repo, "docs/decisions/D-001.md", record("D-001", paths));
    write(&repo, "docs/decisions/old/D-002.md", record("D-002", ""));
    write(&repo, "src/deep/a.rs", "x");
    write(&repo, "src/x.md", "x");
    write(&repo, "README.md", "x");
    let agents = "[a](src/deep/a.rs) [b](src) [c](src/gone.rs) [d](moved/x.md) [e](src/deep/A.rs)\n\
                  [f](README.md) D-002 D-003\n";
    write(&repo, "AGENTS.md", agents);
    sandbox.commit(&repo);
    let full = check(&sandbox, &repo);
    let expected = [
        "D-001.md:5: \"gone/**\" in `paths` matches no file.",
        "the link to src/gone.rs is broken",
        "Did you mean src/x.md?",
        "differs in upper and lower case from src/deep/a.rs",
        "this cites D-003",
    ];
    let errors = problems(&full);
    assert_eq!(errors.len(), expected.len(), "{full:#?}");
    for (error, expected) in errors.iter().zip(expected) {
        assert!(error.contains(expected), "{expected:?} is not in {error:?}");
    }

    // Git may keep only the folder in its index, and list the files all the same.
    for mode in ["--no-sparse-index", "--sparse-index"] {
        let set = [
            "sparse-checkout",
            "set",
            "--no-cone",
            mode,
            "/*",
            "!/src",
            "!old",
        ];
        let cone = ["sparse-checkout", "set", "--cone", mode, "docs"];
        for set in [&set[..], &cone[..]] {
            sandbox.git(&repo, set);
            assert!(!repo.join("src").exists());
            let sparse = check(&sandbox, &repo);
            assert_eq!(problems(&sparse), errors, "{set:?}");
            // Git 2.56 gives a hint about its index, which would be a note here.
            assert!(!sparse.stdout.contains("note: "), "{sparse:?}");
            assert_eq!(sparse.stderr, "");
        }
    }

    // This one was deleted.
    std::fs::remove_file(repo.join("README.md")).unwrap();
    let run = check(&sandbox, &repo);
    assert_eq!(problems(&run).len(), errors.len() + 1, "{run:#?}");
    assert!(run.stdout.contains("the link to README.md is broken"));
}

#[test]
fn odd_links_neither_stop_the_check_nor_change_the_terminal() {
    let long = "a/".repeat(100_000);
    let agents = format!(
        "[a](gone%00.md) [b](%FF%FE.md) [d](x%1B%5B31m.md) [e]({long}) [f](CON) [g](a:b/x) \
         [h](./C:/x) [i](x\u{202e}y) [j](:(top)x) [k](*.md) [l](gone.log)\n"
    );
    let run = check_files(&[("AGENTS.md", &agents), (".gitignore", "*.log\n")]);
    assert!(
        !run.stdout.contains(['\u{1b}', '\u{202e}', '\0']),
        "{run:?}"
    );
    assert!(
        run.stdout
            .contains(r"because x\u{1b}[31m.md does not exist")
    );
    // Git still answered.
    assert!(
        run.stdout.contains("because Git ignores gone.log"),
        "{run:?}"
    );
    assert_eq!(run.code, Some(1));
    assert_eq!(run.stderr, "");
}

/// D-027.
#[test]
fn without_the_table_links_are_not_checked() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    write(&repo, "AGENTS.md", "[x](gone.md)");
    let run = check(&sandbox, &repo);
    assert_eq!(
        run.stdout,
        "ok: AGENTS.md 3 tokens (limit 4,000, estimated)\n"
    );
    write(&repo, "loadline.toml", "version = 1\n");
    assert_eq!(check(&sandbox, &repo).stdout, run.stdout);
}

/// E-008. Git for Windows may check a link out as a file with its target.
#[test]
fn a_link_through_a_folder_link_checked_out_as_a_file_is_followed() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    write(&repo, "loadline.toml", TABLE);
    write(&repo, "docs/deep/x.md", "x");
    write(
        &repo,
        "AGENTS.md",
        "[a](link/deep/x.md) [b](link) [c](link/gone.md)",
    );
    write(&repo, "link", "docs");
    sandbox.git(&repo, &["add", "."]);
    let object = sandbox.git(&repo, &["hash-object", "link"]);
    let entry = format!("120000,{object},link");
    sandbox.git(&repo, &["update-index", "--cacheinfo", &entry]);
    assert_errors(
        &check(&sandbox, &repo),
        &[
            "AGENTS.md:1: the link to link/gone.md is broken, because docs/gone.md does not exist. \
             Correct the path, or remove the link.",
        ],
    );
}

// Creating symlinks on Windows needs a privilege that a user may not have.
#[cfg(unix)]
mod symlinks {
    use std::os::unix::fs::symlink;

    use super::*;

    fn repo(sandbox: &Sandbox, agents: &str) -> std::path::PathBuf {
        let repo = sandbox.repo("repo");
        write(&repo, "loadline.toml", TABLE);
        write(&repo, "docs/deep/x.md", "x");
        write(&repo, "AGENTS.md", agents);
        repo
    }

    #[test]
    fn a_link_through_a_linked_folder_is_followed() {
        let sandbox = Sandbox::new();
        std::fs::create_dir(sandbox.path("outside")).unwrap();
        let agents = "[a](link/deep/x.md) [b](link/again/x.md) [c](link/gone.md) [d](link/deep/X.md) \
                      [e](out/gone.md) [f](out) [g](loop/x.md) [h](broken/x.md) [i](top/docs/deep) \
                      [j](built/x.md)";
        let repo = repo(&sandbox, agents);
        write(&repo, ".gitignore", "/build\n");
        write(&repo, "build/x.md", "x");
        for (target, link) in [
            ("docs", "link"),
            ("deep", "docs/again"),
            ("../outside", "out"),
            ("loop", "loop"),
            ("gone", "broken"),
            (".", "top"),
            ("build", "built"),
        ] {
            symlink(target, repo.join(link)).unwrap();
        }
        let run = check(&sandbox, &repo);
        let errors = problems(&run);
        let reasons = [
            "link/gone.md is broken, because docs/gone.md does not exist.",
            "link/deep/X.md is broken, because it differs in upper and lower case from docs/deep/x.md",
            "loop/x.md is broken, because loop/x.md does not exist.",
            "broken/x.md is broken, because broken/x.md does not exist.",
            "built/x.md is broken, because Git ignores build/x.md",
        ];
        assert_eq!(errors.len(), reasons.len(), "{run:#?}");
        for (error, reason) in errors.iter().zip(reasons) {
            assert!(error.contains(reason), "{reason:?} is not in {error:?}");
        }
    }

    #[test]
    fn a_link_through_a_linked_folder_into_another_repository_is_left_alone() {
        let sandbox = Sandbox::new();
        let agents = "[a](whole/x.md) [b](part/x.md)";
        let repo = repo(&sandbox, agents);
        write(&repo, "nested/part/x.md", "x");
        sandbox.git(&repo.join("nested"), &["init", "--quiet"]);
        symlink("nested", repo.join("whole")).unwrap();
        symlink("nested/part", repo.join("part")).unwrap();
        assert_errors(&check(&sandbox, &repo), &[]);
    }

    /// People read it at one path, and agents at the other.
    #[test]
    fn links_in_a_linked_document_may_be_relative_to_either_path() {
        let sandbox = Sandbox::new();
        let repo = repo(&sandbox, "x");
        std::fs::remove_file(repo.join("AGENTS.md")).unwrap();
        let text = "[a](docs/deep/x.md) [b](deep/x.md) [c](x.md)";
        write(&repo, "docs/agents.md", text);
        symlink("docs/agents.md", repo.join("AGENTS.md")).unwrap();
        symlink("AGENTS.md", repo.join("CLAUDE.md")).unwrap();
        assert_errors(
            &check(&sandbox, &repo),
            &[
                "docs/agents.md:1: the link to x.md is broken, because docs/x.md does not exist. \
                 Did you mean deep/x.md?",
            ],
        );
    }

    /// Neither by its own name nor by that of a symlink to it.
    #[test]
    fn a_linked_document_is_never_suggested_for_its_own_link() {
        let sandbox = Sandbox::new();
        let repo = repo(&sandbox, "x");
        std::fs::remove_file(repo.join("AGENTS.md")).unwrap();
        write(
            &repo,
            "docs/guide.md",
            "[x](gone/guide.md) [y](gone/CLAUDE.md)",
        );
        symlink("docs/guide.md", repo.join("CLAUDE.md")).unwrap();
        let run = check(&sandbox, &repo);
        assert_eq!(problems(&run).len(), 2, "{run:?}");
        assert!(!run.stdout.contains("Did you mean"), "{run:?}");
    }

    /// Where it leads cannot be known without the symlink, or without what is there.
    #[test]
    fn a_symlink_that_a_sparse_checkout_broke_is_not_followed() {
        let sandbox = Sandbox::new();
        let repo = repo(
            &sandbox,
            "[a](link/deep/x.md) [b](left/link/x.md) [c](gone.md)",
        );
        symlink("docs", repo.join("link")).unwrap();
        std::fs::create_dir(repo.join("left")).unwrap();
        symlink("../docs/deep", repo.join("left/link")).unwrap();
        sandbox.commit(&repo);
        let set = [
            "sparse-checkout",
            "set",
            "--no-cone",
            "/*",
            "!/docs",
            "!/left",
        ];
        sandbox.git(&repo, &set);
        assert!(!repo.join("docs").exists() && !repo.join("left").exists());
        let run = check(&sandbox, &repo);
        assert_eq!(problems(&run).len(), 1, "{run:?}");
        assert!(run.stdout.contains("the link to gone.md is broken"));
    }

    #[test]
    fn a_document_that_only_a_symlink_shows_is_named_by_it() {
        let sandbox = Sandbox::new();
        let repo = repo(&sandbox, "x");
        write(&repo, ".gitignore", "/hidden.md\n");
        write(&repo, "hidden.md", "[a](gone.md)");
        // With a record, every file is searched.
        let record = "---\nid: D-001\ntitle: x\nstatus: open\n---\n";
        write(&repo, "docs/decisions/D-001.md", record);
        for name in ["CLAUDE.md", "GEMINI.md"] {
            symlink("hidden.md", repo.join(name)).unwrap();
        }
        let run = check(&sandbox, &repo);
        assert_eq!(problems(&run).len(), 1, "{run:?}");
        assert!(
            run.stdout
                .starts_with("error: CLAUDE.md:1: the link to gone.md")
        );
    }

    #[test]
    fn a_name_that_is_not_unicode_can_be_a_target() {
        use std::os::unix::ffi::OsStrExt;
        let sandbox = Sandbox::new();
        let repo = repo(&sandbox, "[a](caf%E9.md) [b](caf%E8.md)");
        let name = std::ffi::OsStr::from_bytes(b"caf\xe9.md");
        if std::fs::write(repo.join(name), "x").is_err() {
            // macOS allows no such name.
            return;
        }
        let run = check(&sandbox, &repo);
        assert_eq!(problems(&run).len(), 1, "{run:?}");
        assert!(run.stdout.contains("the link to caf%E8.md is broken"));
    }
}

/// JSON has the exact file and line.
#[test]
fn json_has_the_place_of_a_broken_link() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    write(&repo, "loadline.toml", TABLE);
    write(&repo, Path::new("AGENTS.md"), "\n[x](gone.md)");
    let run = common::run(&mut sandbox.loadline(&repo, &["check", "--json"]));
    let json: serde_json::Value = serde_json::from_str(&run.stdout).unwrap();
    let finding = &json["findings"][0];
    assert_eq!(finding["kind"], "link-broken");
    assert_eq!(finding["severity"], "error");
    assert_eq!(finding["path"], "AGENTS.md");
    assert_eq!(finding["line"], 2);
}
