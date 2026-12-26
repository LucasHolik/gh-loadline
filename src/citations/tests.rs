use super::*;
use crate::config::Config;

const DECISION: &str = "---\nid: D-012\ntitle: x\nstatus: open\npaths: [B-012]\n---\n";

/// Calls this with the records of a repository that has one decision, one bug
/// and these files.
fn with_files<T>(files: &[(&str, &str)], work: impl FnOnce(&Repo, &Citations) -> T) -> T {
    let folder = tempfile::tempdir().unwrap();
    let bug = DECISION.replace("D-012", "B-0001").replace("B-012", "x");
    let own = [
        ("docs/decisions/D-012-x.md", DECISION),
        ("docs/bugs/B-0001.md", &bug),
    ];
    let files = [&own[..], files].concat();
    for (path, text) in &files {
        let path = folder.path().join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
    let paths: Vec<_> = files.iter().map(|&(path, _)| path).collect();
    let repo = Repo::with_files(folder.path(), &paths);
    let config = Config::load(&repo).unwrap_or_else(|error| panic!("{error}"));
    let records = Records::load(&repo, &config);
    work(&repo, &Citations::new(&records))
}

/// What a file cites, as the ID, the line and how many times.
fn cited(path: &str, text: &str) -> Vec<(String, usize, usize)> {
    with_files(&[(path, text)], |repo, citations| {
        let path = repo.files().iter().find(|own| own.exact() == path);
        let found = citations.in_file(repo, path.unwrap()).unwrap();
        let found = found.into_iter();
        found.map(|own| (own.id, own.line, own.times)).collect()
    })
}

fn ids(path: &str, text: &str) -> Vec<String> {
    let cited = cited(path, text).into_iter();
    cited.map(|(id, ..)| id).collect()
}

/// E-077.
#[test]
fn an_id_is_a_whole_word() {
    for text in [
        "D-012",
        "(D-012)",
        "\"D-012\"",
        "D-012.",
        "D-012,B",
        "see:D-012;",
        "D-012-",
        "D-012-keep-sessions.md",
        "D-012--x",
        "docs/decisions/D-012.md",
        "\u{2014}D-012\u{2014}",
        "D-012\r\n",
        "//D-012",
        "x D-012's",
        "日本。D-012。",
        "#D-012",
        "@D-012",
        "D-012/D-012",
    ] {
        assert_eq!(ids("a.rs", text), ["D-012"], "{text}");
    }
    for text in [
        "COVID-019",
        "RFD-0123",
        "éD-012",
        "1D-012",
        "_D-012",
        "-D-012",
        "x-D-012",
        "D-012x",
        "D-012é",
        "D-012_x",
        "D-012-800",
        "D-012-٣",
        "D-01",
        "D-٠١٢",
        "d-012",
        "D-",
        "-012",
        "D--012",
        "D 012",
        // No record has this prefix.
        "E-012",
    ] {
        assert_eq!(ids("a.rs", text), [""; 0], "{text}");
    }
    assert_eq!(ids("a.rs", "D-0012 B-737"), ["D-0012", "B-737"]);
}

#[test]
fn each_id_is_given_once_with_its_first_line() {
    let found = cited("a.rs", "x\r\nD-001\nB-002 D-001\n\nD-001 D-003");
    let expected = [("D-001", 2, 3), ("B-002", 3, 1), ("D-003", 5, 1)];
    assert_eq!(
        found,
        expected.map(|(id, line, times)| (id.to_owned(), line, times))
    );
}

/// E-078.
#[test]
fn code_in_markdown_cites_nothing() {
    let text = "`D-001` D-002\n\n```\nD-003\n```\n\n    D-004\n\n~~~md\nD-005\n~~~\n\
                <!-- D-006 -->\n\n| a |\n|-|\n| D-007 `D-008` |\n\n# D-009\n\nD-010[^1]\n\n\
                [^1]: D-011\n";
    let shown = ["D-002", "D-006", "D-007", "D-009", "D-010", "D-011"];
    assert_eq!(ids("a.md", text), shown);
    assert_eq!(ids("a.txt", text).len(), 11);
    // This is not Markdown, although it may look like it.
    assert_eq!(ids("a.md", "---\nabout:\n    D-001\n---\n"), ["D-001"]);
}

#[test]
fn where_a_link_leads_is_a_citation_only_of_a_record_that_exists() {
    let text = "[a](docs/D-012.md) [b](docs/D-001.md) [D-002](x) ![D-003](D-004.png) \
                [c][r] <https://example.com/D-005> https://example.com/D-006\n\n[r]: D-007.md\n\n\
                [unused]: D-008.md\n";
    let expected = ["D-012", "D-002", "D-003"];
    assert_eq!(ids("a.md", text), expected);
}

/// The link is what is broken, or it leads to the record of something else.
#[test]
fn a_missing_id_in_the_text_of_a_link_to_it_is_not_a_citation() {
    for text in [
        "[D-099](docs/D-099-x.md)",
        "[see **D-099**, x][r]\n\n[r]: https://example.com/D-099",
        "[D-099]\n\n[D-099]: x/D-099.md",
        "[D-099][b] [D-099][a]\n\n[a]: x/D-099.md\n[b]: D-099.md",
        "[![D-099](x.png)](D-099.md)",
        "[![D-099](D-099.png) D-099](D-099.md) ![D-099](D-099.md)",
    ] {
        assert_eq!(ids("a.md", text), [""; 0], "{text}");
    }
    for text in [
        "[D-099](D-098.md)",
        "[x](D-099.md) D-099",
        "[x](D-099.md) [D-099](x.md)",
        "[![x](D-099.png) D-099](x.md)",
        "[D-099](D-0990.md)",
    ] {
        assert_eq!(ids("a.md", text), ["D-099"], "{text}");
    }
    assert_eq!(ids("a.md", "[D-012](x/D-012.md)"), ["D-012"]);
}

#[test]
fn a_missing_id_in_a_bare_url_is_not_a_citation() {
    for text in [
        "https://example.com/browse/D-099",
        "x (see https://example.com/D-099) x",
        "https://example.com/a_(b)/D-099",
        "\"ssh://example.com/D-099\"",
        "http://a http://b/D-099?x=D-098#D-097",
        "http://a/http://b/D-099",
    ] {
        assert_eq!(ids("a.rs", text), [""; 0], "{text}");
        assert_eq!(ids("a.md", text), [""; 0], "{text}");
    }
    for text in [
        "https://example.com D-099",
        "https://example.com\nD-099",
        "(https://example.com)D-099",
        "[https://example.com]D-099",
        "'https://example.com'D-099",
        "`https://example.com`D-099",
        "<https://example.com>D-099",
        "|https://example.com|D-099",
        "https://example.com\\D-099",
        "D-099 https://example.com",
        "D-099://example.com",
        "://D-099",
        " ://D-099",
        " ://a://b D-099",
        "//example.com/D-099",
    ] {
        assert_eq!(ids("a.rs", text), ["D-099"], "{text}");
    }
    // One that has a record still counts.
    for path in ["a.rs", "a.md"] {
        assert_eq!(ids(path, "https://example.com/D-012"), ["D-012"]);
    }
}

/// Some of these are no code spans, but the advice is to write one.
#[test]
fn an_id_in_backticks_counts_nowhere_in_markdown() {
    let text = "---\nx: '`D-001`'\n---\n<!-- `D-002` -->\n\n<div>\n`D-003` D-004\n</div>\n";
    assert_eq!(ids("a.md", text), ["D-004"]);
    assert_eq!(
        ids("a.md", "<!-- `D-012` `D-005 D-006` -->"),
        ["D-005", "D-006"]
    );
    assert_eq!(ids("a.rs", "// `D-001`"), ["D-001"]);
}

/// The name of a file is as good an example as an ID.
#[test]
fn a_word_in_backticks_with_an_id_counts_nowhere_in_markdown() {
    for word in [
        "docs/D-099.md",
        "D-097-x.md",
        "(D-099)",
        "D-099/D-098",
        "。D-099。",
    ] {
        for text in [
            format!("<!-- see `{word}` -->"),
            format!("x <!-- `{word}` --> x"),
            format!("<details>\n`{word}`\n</details>"),
            format!("---\nx: 'see `{word}`'\n---\n"),
        ] {
            assert_eq!(ids("a.md", &text), [""; 0], "{text}");
            assert_ne!(ids("a.md", &text.replace('`', "")), [""; 0], "{text}");
        }
    }
    for text in [
        "<!-- `x docs/D-099.md` -->",
        "<!-- `docs/D-099.md x` -->",
        "<!-- `docs/D-099.md -->",
        "<!-- docs/D-099.md` -->",
        // Between code spans, and not in one.
        "`x`/D-099/`x`",
        "`x`D-099`x`",
        "|[`x`](x)D-099|[`x`](x)|",
    ] {
        assert_eq!(ids("a.md", text), ["D-099"], "{text}");
    }
    let links = "[`x`](D-012.md)/[`x`](D-012.md)";
    assert_eq!(cited("a.md", links), [("D-012".to_owned(), 1, 2)]);
}

#[test]
fn a_record_does_not_cite_itself_or_with_its_frontmatter() {
    let path = "docs/decisions/D-013-x.md";
    let text = "---\nid: D-013\ntitle: D-001\nstatus: open\n---\nD-013 D-012\n";
    assert_eq!(cited(path, text), [("D-012".to_owned(), 6, 1)]);
    // Its name and its ID differ, and either may be the wrong one.
    let other = text.replace("id: D-013", "id: D-014") + "D-014";
    assert_eq!(ids(path, &other), ["D-012"]);
    // This has an error already.
    assert_eq!(ids(path, "---\nid: D-013\nsupersedes: D-001"), [""; 0]);
    // Not a record.
    assert_eq!(ids("docs/x.md", text), ["D-013", "D-001", "D-012"]);
}

#[test]
fn a_binary_file_cites_nothing() {
    assert_eq!(ids("a.bin", "D-012\0"), [""; 0]);
}
