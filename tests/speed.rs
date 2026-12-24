//! How long a check takes in a large repository.

mod common;

use std::time::{Duration, Instant};

use common::{Sandbox, check, write};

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
