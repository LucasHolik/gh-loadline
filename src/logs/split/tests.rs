use super::*;
use crate::config::default_types;
use crate::new::LONGEST_TITLE;

fn split(text: &str) -> Split {
    Split::new(text, &default_types())
}

fn body(text: &str, entry: &Entry) -> String {
    let parts = entry.body.iter();
    parts
        .map(|part| format!("{}{}", part.before, &text[part.range.clone()]))
        .collect()
}

/// The titles and texts of all entries.
fn records(text: &str) -> Vec<(String, String)> {
    let split = split(text);
    let entries = split.entries.iter();
    entries
        .map(|own| (own.title.text.clone(), body(text, own)))
        .collect()
}

/// The title and text of the only entry.
#[track_caller]
fn record(text: &str) -> (String, String) {
    let mut found = records(text);
    assert_eq!(found.len(), 1, "{text:?}: {found:?}");
    found.remove(0)
}

/// The letters and digits of a text, which no mark of Markdown has.
fn letters(text: &str) -> String {
    text.chars().filter(|own| own.is_alphanumeric()).collect()
}

/// Checks everything that must be true of any log.
#[track_caller]
fn assert_whole(text: &str) {
    let split = split(text);
    let entries = split.entries.iter().map(|own| (&own.range, own.lines));
    let rest = split.rest.iter().map(|own| (&own.range, own.lines));
    let mut pieces: Vec<_> = entries.chain(rest).collect();
    pieces.sort_by_key(|(range, _)| range.start);
    let joined: String = pieces
        .iter()
        .map(|(own, _)| &text[(*own).clone()])
        .collect();
    assert_eq!(joined, text);
    let mut end = 0;
    for (range, lines) in &pieces {
        assert_eq!(range.start, end, "{text:?}");
        assert!(range.end > range.start, "{text:?}");
        end = range.end;
        let before = &text[..range.start];
        assert!(
            before.is_empty() || before.ends_with(['\n', '\r']),
            "{text:?}"
        );
        let before = |place: usize| text.as_bytes()[..place].iter();
        let line = |place| before(place).filter(|&&byte| byte == b'\n').count() + 1;
        assert_eq!(*lines, (line(range.start), line(range.end - 1)), "{text:?}");
    }

    for entry in &split.entries {
        let mut place = entry.range.start;
        for part in &entry.body {
            assert!(part.range.start >= place, "{text:?}");
            assert!(part.before.trim().is_empty());
            place = part.range.end;
        }
        assert!(place <= entry.range.end, "{text:?}");
        // What the body does not have is in the title.
        let whole = letters(&text[entry.range.clone()]);
        let body = letters(&body(text, entry));
        let head = whole.strip_suffix(&body);
        let head = head.unwrap_or_else(|| panic!("{text:?}: {body:?} is not at the end"));
        match entry.title.kind {
            TitleKind::Changed => {}
            kind => {
                let title = match kind {
                    TitleKind::Missing => "",
                    _ => &entry.title.text,
                };
                let expected = letters(&entry.id) + &letters(title);
                // There may be the numbers of a list before it.
                let before = head.strip_suffix(&expected);
                let is_right = |own: &str| own.bytes().all(|byte| byte.is_ascii_digit());
                assert!(
                    before.is_some_and(is_right),
                    "{text:?}: {head:?}, {expected:?}"
                );
            }
        }
    }
    for own in split.rest.iter().filter(|own| own.kind == RestKind::Blank) {
        assert_eq!(text[own.range.clone()].trim_ascii(), "", "{text:?}");
    }
}

/// A small generator of numbers, the same on every run.
struct Numbers(u64);

impl Numbers {
    fn below(&mut self, most: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % most as u64) as usize
    }
}

#[test]
fn every_line_is_in_one_piece_whatever_the_log_looks_like() {
    const PARTS: [&str; 69] = [
        "\n",
        "\n",
        "\n",
        "\n\n",
        "\r\n",
        "\r\n\r\n",
        "\r",
        "  ",
        "    ",
        "\t",
        " ",
        "# ",
        "## ",
        "### ",
        "#### ",
        "- ",
        "* ",
        "1. ",
        "10) ",
        "> ",
        "---\n",
        "***",
        "===\n",
        "```\n",
        "~~~\n",
        "`",
        "``",
        "**",
        "*",
        "_",
        "~~",
        "[",
        "](x.md)",
        "]",
        "[x]: y\n",
        "[^1]: ",
        "\\",
        "|",
        "| - |\n",
        "<!--",
        "-->",
        "<!-- loadline start -->\n",
        "<!-- loadline end -->\n",
        "<b>",
        "&amp;",
        "\u{feff}",
        "\u{a0}",
        "é",
        "\u{1b}",
        "D-001",
        "D-002. Title",
        "B-003: Title.",
        "E-004 ",
        "D-12",
        "d-001",
        "ADR-001",
        "D-001, D-002",
        "Title. Text",
        "e.g. this",
        "Open",
        "Closed",
        "Fixed",
        "**E-005. Title.** Text",
        "Date: 2026-12-24",
        "[ ] ",
        "[x] ",
        "\"",
        "\u{201c}",
        "etc. ",
    ];
    let mut numbers = Numbers(0x9e37_79b9_7f4a_7c15);
    for _ in 0..4_000 {
        let length = numbers.below(30);
        let parts = (0..length).map(|_| PARTS[numbers.below(PARTS.len())]);
        assert_whole(&parts.collect::<String>());
    }
}

/// Few of the texts above have a whole block, so all of these do.
#[test]
fn the_block_of_loadline_is_a_piece_of_its_own() {
    const PARTS: [&str; 16] = [
        "\n",
        "\n\n",
        "\r\n",
        "# D-001. A\n",
        "### D-002. B\n",
        "## Open\n",
        "- D-003: C\n",
        "- a\n  - D-004: D\n",
        "  text\n",
        "text\n",
        "> quote\n",
        "D-005. E\n---\n",
        "---\n",
        "```\ncode\n```\n",
        "## D-12\n",
        "| a |\n",
    ];
    let mut numbers = Numbers(0x6a09_e667_f3bc_c908);
    let mut some = || -> String {
        let length = numbers.below(6);
        let parts = (0..length).map(|_| PARTS[numbers.below(PARTS.len())]);
        parts.collect()
    };
    for _ in 0..1_000 {
        let block = format!(
            "<!-- loadline start -->\n{}\n<!-- loadline end -->\n",
            some()
        );
        let text = format!("# Log\n\n{}\n{block}{}", some(), some());
        assert_whole(&text);
        let split = split(&text);
        let own = split.rest.iter().find(|own| own.kind == RestKind::OwnBlock);
        let own = own.map(|own| &text[own.range.clone()]);
        assert_eq!(own.map(str::trim_end), Some(block.trim_end()), "{text:?}");
    }
    // It is a part of what is around it.
    for text in [
        "---\n\n<!-- loadline start -->\n\n---\n\n<!-- loadline end -->\n",
        "- D-001: A\n  <!-- loadline start -->\n  <!-- loadline end -->\n",
    ] {
        assert_whole(text);
        let split = split(text);
        let mut rest = split.rest.iter();
        assert!(rest.all(|own| own.kind != RestKind::OwnBlock), "{text:?}");
    }
    // What was above the block says nothing about what comes after its heading.
    let log = "## Open\n\n### D-001. A\n\n<!-- loadline start -->\n<!-- loadline end -->\n\n\
               ### D-002. B\n";
    let split = split(log);
    let statuses = split.entries.iter().map(|own| own.status.as_deref());
    assert_eq!(statuses.collect::<Vec<_>>(), [Some("open"), None]);
}

/// What is below an item is the same text without the spaces that put it there.
#[test]
fn the_text_of_an_item_loses_only_its_indent() {
    const LINES: [&str; 14] = [
        "\n",
        "\n",
        "text\n",
        "- x\n",
        "  y\n",
        "    code\n",
        "```\n",
        "      six\n",
        "> q\n",
        "1. n\n",
        "   o\n",
        "# h\n",
        "| a |\n",
        "a\tb\n",
    ];
    let mut numbers = Numbers(0x2545_f491_4f6c_dd1d);
    for _ in 0..1_000 {
        let marker = ["- ", "-   ", "1. ", "10) ", "- - "][numbers.below(5)];
        let length = numbers.below(8);
        let lines: Vec<_> = (0..length).map(|_| LINES[numbers.below(14)]).collect();
        let mut log = format!("{marker}**E-001. Title.**\n\n");
        for line in &lines {
            if *line != "\n" {
                log.push_str(&" ".repeat(marker.len()));
            }
            log.push_str(line);
        }
        let expected = lines.concat();
        let start = expected.trim_start_matches('\n');
        let text = start.trim_end_matches('\n');
        let end = if text.is_empty() { "" } else { "\n" };
        assert_eq!(record(&log).1, format!("{text}{end}"), "{log:?}");
    }
}

#[test]
fn tabs_before_the_text_of_an_item_keep_their_meaning() {
    for (log, expected) in [
        // A tab is the whole indent here, and all that follows stays.
        ("-\t**E-001. T.**\n\n\ta\n\n\t\tcode\n", "a\n\n\tcode\n"),
        // Here two of its four columns are, and the rest would make this code.
        ("- **E-001. T.**\n\n\ta\n\t- b\n", "  a\n  - b\n"),
        // It is code, and is still.
        ("- **E-001. T.**\n\n\t\tcode\n", "      code\n"),
        ("- **E-001. T.**\n\n  \tnot code\n", "  not code\n"),
        // Between fences, a tab is text.
        (
            "- **E-001. T.**\n\n  ```make\n  x:\n  \ty\n  ```\n",
            "```make\nx:\n\ty\n```\n",
        ),
        // So is one in the middle of a line.
        ("- **E-001. T.** a\tb\n  c\td\n", "a\tb\nc\td\n"),
    ] {
        assert_eq!(record(log).1, expected, "{log:?}");
    }
}

/// What it may not change is whether the text is a paragraph.
#[test]
fn a_paragraph_that_goes_on_after_the_title_has_no_indent() {
    for (log, expected) in [
        ("- **E-001. T.**\n        text\n  more\n", "text\nmore\n"),
        ("- **E-001. T.** text\nmore\n", "text\nmore\n"),
        ("- **E-001. T.**\\\n  text\n", "text\n"),
        (
            "-\n  **E-001. T.**\n\n  text\n\n      code\n",
            "text\n\n    code\n",
        ),
        ("- a\n\n  - **E-001. T.**\n\n    text\n", "text\n"),
    ] {
        assert_eq!(record(log).1, expected, "{log:?}");
    }
}

#[test]
fn the_title_is_what_comes_after_the_id() {
    for (start, title) in [
        ("### D-012. Title", "Title"),
        ("### D-012: Title", "Title"),
        ("### D-012 - Title", "Title"),
        ("### D-012 -- Title", "Title"),
        ("### D-012 \u{2013} Title", "Title"),
        ("### D-012 Title", "Title"),
        ("### D-012-keep-it", "keep-it"),
        ("### D-012. Title.", "Title"),
        ("### D-012. Title ###", "Title"),
        ("### D-012. Why...", "Why..."),
        ("### D-012. A, B etc.", "A, B etc."),
        ("### D-012. Why?", "Why?"),
        ("### D-012. C: Use `a` and *b*", "C: Use `a` and *b*"),
        ("### D-012. `code`", "`code`"),
        ("### D-012 --force does nothing", "--force does nothing"),
        ("### D-012 .gitignore: ignored", ".gitignore: ignored"),
        ("### **D-012. Title**", "Title"),
        ("### **D-012**. Title", "Title"),
        ("### **D-012.** Title", "Title"),
        ("### **D-012. Title** (old)", "Title (old)"),
        ("### `D-012` Title", "Title"),
        ("### **`D-012`** Title", "Title"),
        ("### [D-012] Title", "Title"),
        ("### \\[D-012\\] Title", "Title"),
        ("### D-012. **Title**", "Title"),
        ("### D-012. ***Title***", "Title"),
        ("### D-012. D-004 was wrong", "D-004 was wrong"),
        ("### D-012 - D-004 was wrong", "D-004 was wrong"),
        ("### D-012 D-004 was wrong", "D-004 was wrong"),
        ("### D-012. A.", "A"),
        ("### D-012. A, e.g.", "A, e.g."),
        ("### D-012. Read `a.md`.", "Read `a.md`"),
        ("D-012. Title\nin two lines\n===", "Title in two lines"),
    ] {
        let split = split(start);
        assert_eq!(split.entries.len(), 1, "{start:?}");
        let own = &split.entries[0];
        assert_eq!(own.id, "D-012", "{start:?}");
        assert_eq!(own.title.text, title, "{start:?}");
        assert_eq!(own.title.kind, TitleKind::Whole, "{start:?}");
        assert_eq!(own.body, [], "{start:?}");
    }
}

#[test]
fn the_title_of_an_item_ends_where_its_bold_text_or_first_sentence_does() {
    for (item, title, text) in [
        ("**E-012. Title.** Text", "Title", "Text"),
        ("**E-012. Title** Text", "Title", "Text"),
        ("**E-012: Title:** Text", "Title", "Text"),
        ("**E-012. Title** - Text", "Title", "Text"),
        ("**E-012. Title**: Text", "Title", "Text"),
        ("**E-012. Title** -5 is less", "Title", "-5 is less"),
        ("__E-012. Title.__ Text", "Title", "Text"),
        ("**E-012**: **Title.** Text", "Title", "Text"),
        ("**E-012** **Title** \u{2014} Text", "Title", "Text"),
        ("**E-012**: Title. Text", "Title", "Text"),
        ("`E-012` Title. Text", "Title", "Text"),
        ("E-012: Title", "Title", ""),
        ("E-012: Title! Text. More", "Title!", "Text. More"),
        (
            "E-012: Files, e.g. images. Text",
            "Files, e.g. images",
            "Text",
        ),
        ("E-012: Files, e.g. PNG. Text", "Files, e.g. PNG", "Text"),
        (
            "E-012: Reads a.md `b. C` too. Text",
            "Reads a.md `b. C` too",
            "Text",
        ),
        (
            "E-012: **Note** that it fails. Text",
            "**Note** that it fails",
            "Text",
        ),
        ("E-012: Two\n  lines. Text", "Two lines", "Text"),
        ("**E-012. A.**", "A", ""),
        ("**E-012. A.** Text", "A", "Text"),
        ("E-012: Dr. Smith. Text", "Dr. Smith", "Text"),
        (
            "E-012: Bug no. 5 is back. Text",
            "Bug no. 5 is back",
            "Text",
        ),
        ("E-012: See (fig. 3). Text", "See (fig. 3)", "Text"),
        (
            "E-012: See [\u{201c}fig. 3. Text",
            "See [\u{201c}fig. 3",
            "Text",
        ),
        ("E-012: Reads a.md. Text", "Reads a.md", "Text"),
        (
            "E-012: Says \"a. B\" now. Text",
            "Says \"a. B\" now",
            "Text",
        ),
        (
            "E-012: Says \u{201c}a. B\u{201d} now. Text",
            "Says \u{201c}a. B\u{201d} now",
            "Text",
        ),
        ("E-012: Over 5\" wide. Text", "Over 5\" wide", "Text"),
    ] {
        let mut expected = text.to_owned();
        if !text.is_empty() {
            expected.push('\n');
        }
        let found = record(&format!("- {item}\n"));
        assert_eq!(found, (title.to_owned(), expected), "{item:?}");
    }
}

#[test]
fn a_title_that_cannot_be_kept_whole_is_in_the_text_too() {
    let long = "word ".repeat(60);
    let long = long.trim();
    for (own, title) in [
        ("[D-012](x.md). Title", "Title"),
        ("[D-012. Title](x.md)", "Title"),
        ("D-012. [Title](x.md)", "Title"),
        ("D-012. Use [this](x.md) `now`", "Use this `now`"),
        ("~~D-012. Title~~", "Title"),
        ("D-012. a\u{1b}[31mb\u{202e}", "a[31mb"),
        ("D-012. \u{202e}", "D-012"),
    ] {
        for (log, end) in [
            (format!("### {own}\n\nText.\n"), "\n\nText.\n"),
            (format!("### {own}\nText.\n"), "\n\nText.\n"),
            (format!("### {own}"), ""),
        ] {
            assert_eq!(record(&log), (title.to_owned(), format!("{own}{end}")));
            assert_eq!(split(&log).entries[0].title.kind, TitleKind::Changed);
        }
    }
    for start in ["### ", "- "] {
        let (title, text) = record(&format!("{start}D-012: {long}\n"));
        assert!(title.chars().count() <= LONGEST_TITLE, "{title:?}");
        assert!(title.ends_with("word\u{2026}"), "{title:?}");
        assert_eq!(text.trim(), format!("D-012: {long}"));
    }
}

/// Nobody can tell whether a ticked entry is fixed, decided or handled.
#[test]
fn an_item_with_a_box_to_tick_is_an_entry_that_keeps_it() {
    for own in ["[ ]", "[x]", "[X]"] {
        for start in ["- ", "1. ", "- a\n  - "] {
            let log = format!("{start}{own} **B-001**: Crash\n");
            let expected = format!("{own} **B-001**: Crash\n");
            assert_eq!(record(&log), ("Crash".to_owned(), expected));
            let split = split(&log);
            assert_eq!(split.entries[0].title.kind, TitleKind::Changed);
            assert_eq!(split.entries[0].status, None);
            assert_whole(&log);
        }
    }
    for text in [
        "- [y] B-001: a",
        "- [x]B-001: a",
        "### [x] B-001. a",
        "- [ ]",
    ] {
        assert!(split(text).entries.is_empty(), "{text:?}");
    }
}

/// The lines and IDs that no entry has, with where they are.
fn strays(text: &str) -> Vec<(usize, String, String)> {
    let strays = split(text).strays.into_iter();
    strays.map(|own| (own.line, own.id, own.place)).collect()
}

#[test]
fn an_id_outside_entries_is_named_with_where_it_is() {
    const HEADING: &str = "after something else in a heading";
    const ITEM: &str = "after something else in an item";
    const TEXT: &str = "not at the start of a heading or an item";
    const MENTION: &str = "without a title right after it";
    for (text, line, place) in [
        ("### Decision D-004: Fourth", 1, HEADING),
        ("### <a id=\"d-004\"></a>D-004. Fourth", 1, HEADING),
        ("### [2024-01-02] D-004: Fourth", 1, HEADING),
        ("### \u{1f41b} D-004. Fourth", 1, HEADING),
        ("Four, or\nD-004. Fourth\n===", 2, HEADING),
        ("- Fixed D-004 by hand", 1, ITEM),
        ("- \u{1f41b} **D-004**: x", 1, ITEM),
        ("- a\n  - b\n    c D-004", 3, ITEM),
        ("## **D-004's** title", 1, MENTION),
        ("- D-004/5", 1, MENTION),
        ("- D-004\n  Title", 1, MENTION),
        ("**D-004. Fourth**\n\nText.", 1, TEXT),
        ("- a\n\n  D-004", 3, TEXT),
        ("See a, D-004 and b.", 1, TEXT),
        ("| ID |\n| - |\n| D-004 |", 3, "in a table"),
        ("a\n\n> - see\n> - D-004: a", 4, "in a quote"),
        ("> ```\n> D-004\n> ```", 2, "in a quote"),
        ("```\n### D-004. a\n```", 2, "in code"),
        ("- a\n\n      D-004", 3, "in code"),
        ("<details>\n<summary>D-004. Use X</summary>", 2, "in HTML"),
        (
            "## B-52 module\n\n- D-004: x",
            3,
            "below line 1, which is not split",
        ),
        (
            "- D-12: a\n  - D-004: x",
            2,
            "below line 1, which is not split",
        ),
    ] {
        let expected = (line, "D-004".to_owned(), place.to_owned());
        assert_eq!(strays(text), [expected], "{text:?}");
    }
    for text in [
        // A type that is not known, and what is no ID at all.
        "See X-004, d-004, D-04, XD-004 and B-737-800.",
        // The reason for the whole line names them.
        "- D-001, D-002: x",
        "## D-12 and D-013",
        "D-001 is below.\n\n### D-001. A",
    ] {
        assert_eq!(strays(text), [], "{text:?}");
    }
    assert_eq!(strays("D-001, D-002\n\nD-001").len(), 2);
}

/// A list of all entries, or the text of another, may come before the heading that
/// has to be corrected.
#[test]
fn an_id_is_named_where_it_is_most_like_an_entry() {
    const HEADING: &str = "after something else in a heading";
    const ITEM: &str = "after something else in an item";
    for (text, line, place) in [
        (
            "| ID |\n| - |\n| D-004 |\n\n- See D-004\n\n### A D-004\n### B D-004",
            7,
            HEADING,
        ),
        ("See D-004.\n\n- See D-004\n- Or D-004\n\nD-004", 3, ITEM),
        (
            "See D-004.\n\n```\n# D-004\n```",
            1,
            "not at the start of a heading or an item",
        ),
        (
            "### D-001. A\n- D-004 replaces it\n### A D-004. B",
            3,
            HEADING,
        ),
        (
            "### D-001. A\n- D-004 replaces it\n## B\n- A D-004",
            4,
            ITEM,
        ),
        // Not one in an entry, where no heading is more than text.
        (
            "See D-004.\n### D-001. A\n#### A D-004",
            1,
            "not at the start of a heading or an item",
        ),
        ("### A D-004\n### D-001. A\n- D-004: x", 1, HEADING),
        (
            "D-004\n## B-52 module\n### A D-004",
            3,
            "below line 2, which is not split",
        ),
    ] {
        let expected = (line, "D-004".to_owned(), place.to_owned());
        assert_eq!(strays(text), [expected], "{text:?}");
    }
    // They are still in the order of their lines.
    let found = strays("D-004, D-005\n\n### A D-005\n\nD-006\n\n### A D-004\n");
    let lines: Vec<_> = found.iter().map(|own| (own.0, &*own.1)).collect();
    assert_eq!(lines, [(3, "D-005"), (5, "D-006"), (7, "D-004")]);
}

/// The text of an entry may cite others anywhere.
#[test]
fn an_id_in_an_entry_is_named_only_if_it_starts_a_line_with_a_mark() {
    for (line, is_named) in [
        ("- D-004: a", true),
        ("- [x] D-004: a", true),
        ("  12. **D-004** a", true),
        ("| D-004 | a |", true),
        ("> D-004. a", true),
        ("#### **D-004's** title", true),
        ("see\nD-004 for it", false),
        ("see\n  D-004 for it", false),
        ("- see D-004", false),
        ("- x D-004", false),
        ("| a | D-004 |", false),
    ] {
        for eol in ["\n", "\r\n"] {
            let log = format!("### D-001. A\n\n{line}\n").replace('\n', eol);
            let expected = (3, "D-004".to_owned(), "in the text of D-001".to_owned());
            let expected = is_named.then_some(expected);
            assert_eq!(strays(&log).into_iter().next(), expected, "{log:?}");
        }
    }
}

#[test]
fn a_heading_in_an_entry_that_repeats_its_id_is_a_part_of_it() {
    let log = "### D-001. A\n#### D-002. B\n##### D-002 in detail\n";
    let split = split(log);
    let found: Vec<_> = split
        .entries
        .iter()
        .map(|own| (&*own.id, own.lines))
        .collect();
    assert_eq!(found, [("D-001", (1, 1)), ("D-002", (2, 3))]);
}

#[test]
fn what_is_not_quite_an_id_is_refused_with_the_reason() {
    for (start, reason) in [
        ("D-12. Title", "`D-12` is not an ID"),
        ("D-012a Title", "`D-012a` is not an ID"),
        ("D-012.5 Title", "`D-012.5` is not an ID"),
        ("D-012_5 Title", "`D-012_5` is not an ID"),
        ("B-737-800 lands", "`B-737-800` is not an ID"),
        ("d-012. Title", "the prefix is written `D`"),
    ] {
        for log in [
            format!("## {start}\n\nText.\n"),
            format!("- {start}\n\n  Text.\n"),
        ] {
            let split = split(&log);
            assert_eq!(split.entries.len(), 0, "{log:?}");
            let [rest] = &split.rest[..] else {
                panic!("{log:?} is in several pieces");
            };
            let RestKind::Refused(own) = &rest.kind else {
                panic!("{log:?} is not refused");
            };
            assert!(own.contains(reason), "{own:?}");
        }
    }
    for start in [
        "D-001, D-002: Title",
        "D-001 and B-002",
        "D-001 or B-002",
        "**D-001** and **D-002**: x",
        "**D-001** / **D-002** x",
        "D-001 to D-050",
        "D-001 \u{2013} D-050",
        "D-001 -- D-050",
        "D-001 & `D-002`: x",
        "D-001; D-002 x",
    ] {
        // It may be the title of a section, so what is below it is read.
        let split = split(&format!(
            "## {start}\n\nText.\n\n- D-003. Title\n- {start}\n"
        ));
        let ids: Vec<_> = split.entries.iter().map(|own| &*own.id).collect();
        assert_eq!(ids, ["D-003"], "{start:?}");
        let is_refused = |own: &&Rest| match &own.kind {
            RestKind::Refused(reason) => reason.contains("at least one other ID"),
            _ => false,
        };
        let refused = split.rest.iter().filter(is_refused);
        let lines: Vec<_> = refused.map(|own| own.lines).collect();
        assert_eq!(lines, [(1, 1), (6, 6)], "{start:?}");
    }
    let digits = format!("## D-{}", "1".repeat(300));
    assert!(matches!(split(&digits).rest[0].kind, RestKind::Refused(_)));
}

#[test]
fn a_mention_is_no_entry() {
    for text in [
        "## D-012's title",
        "## See D-012",
        "## XD-012 x",
        "## D-012... or not",
        "## D-012..D-050 x",
        "> ### D-012. Title",
        "```\n### D-012. Title\n```",
        "    ### D-012. Title",
        "<!--\n### D-012. Title\n-->",
        "| D-012 | Title |\n| - | - |",
        "D-012. Title",
        "- [x]: y\n  D-012. Title",
        "- - > D-012. Title",
        "[^1]: x\n    - D-012. Title",
    ] {
        assert!(split(text).entries.is_empty(), "{text:?}");
        assert_whole(text);
    }
}

#[test]
fn the_status_comes_from_the_nearest_heading_that_can_say_it() {
    for (above, own, expected) in [
        ("## Open", "D-001", Some("open")),
        ("## OPEN:", "D-001", Some("open")),
        ("## **Superseded**", "D-001", Some("superseded")),
        ("## Closed", "D-001", Some("accepted")),
        ("## Closed", "B-001", Some("fixed")),
        ("## Closed", "E-001", None),
        ("## Fixed", "B-001", Some("fixed")),
        ("## Fixed", "D-001", None),
        ("## Open questions", "D-001", None),
        // A section in one with a status.
        ("## Open\n### Storage", "D-001", Some("open")),
        ("## Open\n## Storage", "D-001", None),
        ("## Open\n### Fixed", "D-001", None),
        ("## Open\n### Closed", "E-001", None),
        // Nobody knows how these were closed.
        ("## Closed\n### Rejected", "D-001", None),
        ("## Closed\n### Withdrawn", "D-001", Some("withdrawn")),
        ("## Open\n#### B-002. x\n##### Fixed", "B-001", Some("open")),
        ("", "D-001", None),
    ] {
        for start in ["#### ", "- "] {
            let log = format!("{above}\n\n{start}{own}. Title\n");
            let split = split(&log);
            let Some(entry) = split.entries.iter().find(|entry| entry.id == own) else {
                // An item in the entry before it.
                continue;
            };
            assert_eq!(entry.status.as_deref(), expected, "{log:?}");
        }
    }
    // Next to the entries rather than above them.
    let split = split("## Open\n## D-001. x\n## D-002. y\n## Closed\n## D-003. z\n");
    let statuses: Vec<_> = split
        .entries
        .iter()
        .map(|own| own.status.as_deref())
        .collect();
    assert_eq!(statuses, [Some("open"), Some("open"), Some("accepted")]);
}

#[test]
fn a_date_is_taken_only_from_the_one_line_that_clearly_has_it() {
    const DAY: Option<&str> = Some("2026-12-24");
    for (text, expected) in [
        ("2026-12-24", DAY),
        ("Date: 2026-12-24", DAY),
        ("**Date**: 2026-12-24", DAY),
        ("- **Date:** `2026-12-24`", DAY),
        ("- **Decided by**: overseer, 2026-12-24.", DAY),
        ("Decided on: 2026-12-24 ", DAY),
        ("Decided on: 2026-12-24", DAY),
        ("Found by: Ann, Bob (2026-12-24)", DAY),
        ("Date: 2026-12-24\n\nSince 2025-01-01.", DAY),
        ("Date: 2026-12-24\nReview: 2027-01-01", DAY),
        ("Date: 2026-12-24\nDecided: 2026-12-25", None),
        ("2026-12-24\n\nText.\n\n2027-01-01", DAY),
        ("Date: 2026-12-24\n\n#### Review\n\nDate: 2027-01-01", DAY),
        ("Decided by: not before 2026-01-01, 2026-12-24", None),
        // When something ends or is due.
        ("Date fixed: 2026-12-24", None),
        ("Date due: 2026-12-24", None),
        ("Date of next review: 2026-12-24", None),
        ("Date superseded: 2026-12-24", None),
        ("Decided: revisit on 2026-12-24", None),
        ("Accepted risk: expires 2026-12-24", None),
        ("Added to the backlog: review by 2026-12-24", None),
        ("Found a workaround: works until 2026-12-24", None),
        ("Accepted: for now, 2026-12-24", None),
        ("Accepted: until the review (2026-12-24)", None),
        ("Added by: 2026-12-24", None),
        ("Added by: , 2026-12-24", None),
        ("Accepted by: Ann, until 2026-12-24", None),
        ("Accepted by: Ann (until 2026-12-24)", None),
        // The day of the release, or its name.
        ("Found in: 1.2 (2026-12-24)", None),
        ("Found in: 2026-12-24", None),
        ("Found by: users of 1.2, 2026-12-24", None),
        // A line that goes on, or that is about something else.
        ("It works until\n2026-12-24", None),
        ("Next review:\n\n2026-12-24", None),
        ("#### Review\n\nDate: 2026-12-24", None),
        ("Date: 2026-13-24", None),
        ("Date: 24.12.2026", None),
        ("Findings, 2026-12-24: none", None),
        ("Review: 2026-12-24", None),
        ("It broke on 2026-12-24.", None),
        ("```\nDate: 2026-12-24\n```", None),
        ("Text.\n\n    Date: 2026-12-24", None),
        ("<!--\nDate: 2026-12-24\n-->", None),
        ("Text <!--\nDate: 2026-12-24\n--> goes on.", None),
        ("> Next review\nDate: 2026-12-24", None),
        ("- Next review:\n  - Date: 2026-12-24", None),
        ("- Next review:\n\n  Date: 2026-12-24", None),
        ("Date: 2026-12-24\n- Review:\n  - Date: 2027-01-01", DAY),
    ] {
        for eol in ["\n", "\r\n"] {
            let log = format!("### D-001. Title\n\n{text}\n").replace('\n', eol);
            assert_eq!(split(&log).entries[0].date.as_deref(), expected, "{log:?}");
        }
    }
    // The text of an item starts further in.
    for (item, expected) in [
        ("- **E-001. T.** Date: 2026-12-24", DAY),
        ("- **E-001. T.**\n  Date: 2026-12-24", DAY),
        ("- **E-001. T.** Text.\n\n  - Date: 2026-12-24", DAY),
        ("10. **E-001. T.** Text.\n\n    Date: 2026-12-24", DAY),
        ("-\t**E-001. T.** Text.\n\n\tDate: 2026-12-24", DAY),
        ("- **E-001. T.**\n  - Review:\n    - Date: 2026-12-24", None),
        ("- **E-001. T.**\n\n      Date: 2026-12-24", None),
    ] {
        assert_eq!(split(item).entries[0].date.as_deref(), expected, "{item:?}");
    }
}
