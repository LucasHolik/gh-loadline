//! How long a check takes in a large repository.

mod common;

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use common::{Sandbox, check, run, write};

/// A check takes about a tenth of a second here on a computer that does
/// nothing else, so this fails only if something has become much slower, such as
/// work that grows with the square of the number of files.
const MOST: Duration = Duration::from_secs(2);

#[test]
#[ignore = "a benchmark, which writes 5,000 files and needs a computer that is not busy"]
fn five_thousand_files_are_checked_quickly() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    let line = "Agents read only what they need for the task at hand.\n";
    for number in 0..5_000 {
        let folder = format!("package{}/part{}", number % 50, number % 7);
        let (path, lines) = match number {
            // One entry file in each folder, which imports a document in it.
            0..350 => (format!("{folder}/AGENTS.md"), 20),
            350..1_050 => (
                format!("{folder}/docs/{}.md", number / 350),
                10 + number % 400,
            ),
            _ => (format!("{folder}/src/{number}.rs"), number % 200),
        };
        let import = if number < 350 { "@docs/1.md\n" } else { "" };
        write(&repo, path, format!("{import}{}", line.repeat(lines)));
    }
    sandbox.commit(&repo);
    // The first run has to wait for the disk.
    let mut times = [Duration::ZERO; 6].map(|_| {
        let started = Instant::now();
        let run = check(&sandbox, &repo);
        assert!(run.stdout.contains("AGENTS.md"), "{run:?}");
        started.elapsed()
    });
    times.sort_unstable();
    eprintln!(
        "a check of 5,000 files took {:?} to {:?}",
        times[0], times[5]
    );
    assert!(times[2] < MOST, "{times:?}");
}

#[test]
#[ignore = "a benchmark, which writes 5,000 files and needs a computer that is not busy"]
fn five_thousand_records_are_checked_quickly() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    write(&repo, "loadline.toml", "version = 1\n[records]\n");
    let line = "Agents read only what they need for the task at hand.\n";
    let last = 5_999;
    // One long chain, in which each supersedes the one before it.
    for number in 1_000..=last {
        let status = if number == last {
            "accepted"
        } else {
            "superseded"
        };
        let supersedes = if number > 1_000 {
            format!("D-{}", number - 1)
        } else {
            String::new()
        };
        let text = format!(
            "---\nid: D-{number}\ntitle: Decision {number}\nstatus: {status}\ndate: 2026-12-24\n\
             paths:\n  - src/{number}/**\nsupersedes: {supersedes}\n---\n\n{}",
            line.repeat(20)
        );
        write(&repo, format!("docs/decisions/D-{number}-x.md"), text);
    }
    // For the pattern of the only record that is not retired.
    write(&repo, format!("src/{last}/x.rs"), "x");
    sandbox.commit(&repo);
    let mut times = [Duration::ZERO; 6].map(|_| {
        let started = Instant::now();
        let run = check(&sandbox, &repo);
        assert!(run.stdout.starts_with("ok: docs/decisions/"), "{run:?}");
        started.elapsed()
    });
    times.sort_unstable();
    eprintln!(
        "a check of 5,000 records took {:?} to {:?}",
        times[0], times[5]
    );
    assert!(times[2] < MOST, "{times:?}");
}

/// A repository with 500 records and 4,500 files that each cite one of them.
fn with_citations(sandbox: &Sandbox) -> PathBuf {
    let repo = sandbox.repo("repo");
    write(&repo, "loadline.toml", "version = 1\n[records]\n");
    let line = "    let non_goal = well - known(1, 2, 3); // a comment\n";
    for number in 0..5_000 {
        let id = 1_000 + number % 500;
        let folder = format!("src/part{}", number % 40);
        let (path, text) = match number {
            0..500 => {
                let start = format!(
                    "---\nid: D-{id}\ntitle: Decision\nstatus: accepted\npaths:\n  - {folder}/**\n---\n"
                );
                let body = format!("[x](D-{id}-x.md) and D-{id}, but not `D-9999`.\n");
                (
                    format!("docs/decisions/D-{id}-x.md"),
                    start + &body.repeat(10),
                )
            }
            _ => {
                let extension = if number % 6 == 0 { "md" } else { "rs" };
                let text = format!("// See D-{id}.\n{}", line.repeat(20 + number % 300));
                (format!("{folder}/{number}.{extension}"), text)
            }
        };
        write(&repo, path, text);
    }
    sandbox.commit(&repo);
    repo
}

#[test]
#[ignore = "a benchmark, which writes 5,000 files and needs a computer that is not busy"]
fn citations_and_links_in_five_thousand_files_are_checked_quickly() {
    let sandbox = Sandbox::new();
    let repo = with_citations(&sandbox);
    let mut times = [Duration::ZERO; 6].map(|_| {
        let started = Instant::now();
        let run = check(&sandbox, &repo);
        assert!(run.stdout.starts_with("ok: docs/decisions/"), "{run:?}");
        started.elapsed()
    });
    times.sort_unstable();
    eprintln!(
        "a check of 5,000 files with 500 records took {:?} to {:?}",
        times[0], times[5]
    );
    assert!(times[2] < MOST, "{times:?}");
}

#[test]
#[ignore = "a benchmark, which writes 5,000 files and needs a computer that is not busy"]
fn what_applies_in_five_thousand_files_is_found_quickly() {
    let sandbox = Sandbox::new();
    let repo = with_citations(&sandbox);
    let context = |folder: &Path, path: &str, records: &str, most: Duration| {
        let mut times = [Duration::ZERO; 6].map(|_| {
            let started = Instant::now();
            let run = run(&mut sandbox.loadline(folder, &["context", path]));
            assert!(run.stdout.starts_with(records), "{run:?}");
            started.elapsed()
        });
        times.sort_unstable();
        eprintln!(
            "the context of {path} took {:?} to {:?}",
            times[0], times[5]
        );
        assert!(times[2] < most, "{times:?}");
    };
    // This cites D-1100, and 12 or 13 records match each of 40 folders.
    context(&repo, "src/part0/600.md", "14 records apply", MOST / 4);
    context(&repo, ".", "500 records apply", MOST);
}

#[test]
#[ignore = "a benchmark, which writes 5,000 files and needs a computer that is not busy"]
fn records_in_five_thousand_files_are_shown_and_counted_quickly() {
    let sandbox = Sandbox::new();
    let repo = with_citations(&sandbox);
    // Without `paths`, so every file is searched for a citation of it.
    let text = "---\nid: D-900\ntitle: x\nstatus: accepted\n---\n";
    write(&repo, "docs/decisions/D-900.md", text);
    let all: Vec<_> = (1_000..1_500).map(|id| format!("D-{id}")).collect();
    let mut show = vec!["show", "D-1", "x"];
    show.extend(all.iter().map(String::as_str));
    for (args, start) in [
        (&["status"][..], "501 records: "),
        (&show, "error: No record has the ID D-1."),
    ] {
        let mut times = [Duration::ZERO; 6].map(|_| {
            let started = Instant::now();
            let run = run(&mut sandbox.loadline(&repo, args));
            assert!(run.stdout.starts_with(start), "{run:?}");
            started.elapsed()
        });
        times.sort_unstable();
        eprintln!("{} took {:?} to {:?}", args[0], times[0], times[5]);
        assert!(times[2] < MOST, "{times:?}");
    }
}

/// Each only once, to see that none is far slower than the others.
#[test]
#[ignore = "a benchmark, which writes 5,000 files and needs a computer that is not busy"]
fn every_command_is_quick_in_five_thousand_files() {
    let sandbox = Sandbox::new();
    let repo = with_citations(&sandbox);
    // The commit is on the default branch, so `--changed` compares with it.
    sandbox.git(&repo, &["branch", "--force", "--move", "main"]);
    sandbox.git(&repo, &["checkout", "--quiet", "-b", "feature"]);
    for number in 600..620 {
        let path = format!("src/part{}/new{number}.rs", number % 40);
        write(&repo, path, format!("// See D-{}.\n", 1_000 + number % 500));
    }
    let twin = "docs/decisions/D-1499-twin.md";
    write(
        &repo,
        twin,
        "---\nid: D-1499\ntitle: x\nstatus: open\n---\n",
    );
    let part = "src/part0/600.md";
    for (args, code, expected) in [
        // Two records have one ID until `renumber` has run.
        (&["check"][..], 1, "D-1499-twin.md"),
        (&["context", part], 0, "records apply"),
        (&["context", "--changed"], 0, "records apply"),
        (&["show", "D-1100"], 0, "D-1100"),
        (&["status"], 0, "records: "),
        (&["new", "decision", "x"], 0, "docs/decisions/D-1500-x.md"),
        (&["renumber", twin], 0, "docs/decisions/D-1501-twin.md"),
    ] {
        let started = Instant::now();
        let run = run(&mut sandbox.loadline(&repo, args));
        let time = started.elapsed();
        assert_eq!(run.code, Some(code), "{args:?}: {run:?}");
        assert!(run.stdout.contains(expected), "{args:?}: {run:?}");
        eprintln!("`loadline {}` took {time:?}", args.join(" "));
        assert!(time < MOST, "{args:?}: {time:?}");
    }
}

/// Every file cites every record in one long chain, all of which the last replaced.
#[test]
#[ignore = "a benchmark, which writes 5,000 files and needs a computer that is not busy"]
fn citations_of_five_thousand_superseded_records_are_checked_quickly() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    write(&repo, "loadline.toml", "version = 1\n[records]\n");
    let last = 5_999;
    let mut all = String::new();
    for number in 1_000..=last {
        let status = if number == last {
            "accepted"
        } else {
            "superseded"
        };
        let supersedes = if number > 1_000 {
            format!("D-{}", number - 1)
        } else {
            String::new()
        };
        let text = format!(
            "---\nid: D-{number}\ntitle: x\nstatus: {status}\nsupersedes: {supersedes}\n---\n"
        );
        write(&repo, format!("docs/decisions/D-{number}.md"), text);
        all.push_str(&format!("// D-{number}\n"));
    }
    for number in 0..50 {
        write(&repo, format!("src/{number}.rs"), &all);
    }
    let started = Instant::now();
    let run = check(&sandbox, &repo);
    let time = started.elapsed();
    assert!(run.stdout.contains("cites D-1000, which D-5999 replaced."));
    eprintln!("a check of 250,000 citations of superseded records took {time:?}");
    // Finding the end of the chain for each citation takes ten times as long.
    assert!(time < 5 * MOST, "{time:?}");
}

/// Every entry has links to correct and a definition to copy. Each file must reach the
/// disk, which takes most of the time and depends on the computer.
#[test]
#[ignore = "a benchmark, which writes 5,000 files and needs a computer that is not busy"]
fn a_log_of_five_thousand_entries_becomes_records_quickly() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    let mut log = "[spec]: spec.md\n\n## Closed\n\n".to_owned();
    for number in 1_000..6_000 {
        let other = 1_000 + (number * 7) % 5_000;
        log.push_str(&format!(
            "### D-{number}. Title of {number}\n\nSee [a](spec.md#x), [b][spec] and \
             [c](#d-{other}-title), which D-{other} says.\n\n"
        ));
    }
    write(&repo, "docs/log.md", log);
    write(&repo, "docs/spec.md", "x");
    write(&repo, "loadline.toml", "version = 1\n[records]\n");
    for (args, most, expected) in [
        (&[][..], MOST, "would become records"),
        (&["--write"], 10 * MOST, "5,000 records from"),
        (&["--write"], MOST, "are records already"),
    ] {
        let args = [&["import", "docs/log.md"], args].concat();
        let started = Instant::now();
        let run = run(&mut sandbox.loadline(&repo, &args));
        let time = started.elapsed();
        assert!(run.stdout.contains(expected), "{run:?}");
        eprintln!("`loadline {}` took {time:?}", args.join(" "));
        assert!(time < most, "{args:?}: {time:?}");
    }
    assert_eq!(check(&sandbox, &repo).code, Some(0));
}
