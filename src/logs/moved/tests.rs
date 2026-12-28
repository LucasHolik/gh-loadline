use std::path::Path;

use super::*;
use crate::config::default_types;
use crate::logs::split::Split;

fn path(path: &str) -> FilePath {
    FilePath::from_the_top(Path::new(path))
}

const LOG: &str = "docs/log.md";
const RECORD: &str = "docs/decisions/D-001-a.md";

/// The first entry of a log as a record, where D-002 is one too.
fn moved(log: &str) -> Moved {
    let split = Split::new(log, &default_types());
    let (own, other) = (path(RECORD), path("docs/decisions/D-002-b.md"));
    let log_path = path(LOG);
    let records = [("D-001", &own), ("D-002", &other)];
    let mover = Mover::new(&log_path, log, records.into_iter());
    mover.move_to(&split.entries[0], &own)
}

/// The new text of an entry with this text, in which nothing needs a note.
#[track_caller]
fn text(entry: &str) -> String {
    let moved = moved(&format!("### D-001. A\n\n{entry}"));
    assert_eq!(moved.notes, [], "{entry:?}");
    moved.text
}

#[test]
fn a_link_keeps_all_but_the_way_to_its_file() {
    for (old, new) in [
        ("[a](b.md)", "[a](../b.md)"),
        ("![a](b.png \"T *x*\")", "![a](../b.png \"T *x*\")"),
        ("[a](  <b c.md>  'T'  )", "[a](  <../b c.md>  'T'  )"),
        ("[a](b%20c.md#d%20e)", "[a](../b%20c.md#d%20e)"),
        ("[a](b.md?x=1&amp;y=2#z)", "[a](../b.md?x=1&amp;y=2#z)"),
        ("[a](b\\_c\\(.md)", "[a](../b\\_c\\(.md)"),
        ("[a](b(c).md)", "[a](../b(c).md)"),
        ("[a](\n  b.md)", "[a](\n  ../b.md)"),
        ("> [a](\n> b.md)", "> [a](\n> ../b.md)"),
        (
            "| a |\n| - |\n| [a\\|b](c.md) |",
            "| a |\n| - |\n| [a\\|b](../c.md) |",
        ),
        ("[a\\](b](c.md)", "[a\\](b](../c.md)"),
        ("[`](b.md)`](c.md)", "[`](b.md)`](../c.md)"),
        ("[![a](b.png)](c.md)", "[![a](../b.png)](../c.md)"),
        ("[](b.md)", "[](../b.md)"),
        ("[a](./b.md)", "[a](../b.md)"),
        ("[a](../src/a.rs)", "[a](../../src/a.rs)"),
        ("[a](decisions/D-009-x.md)", "[a](D-009-x.md)"),
        ("[a](../docs/decisions/D-009-x.md)", "[a](D-009-x.md)"),
        // Not a web address, which it would be without the folder.
        ("[a](decisions/x:y.md)", "[a](../decisions/x:y.md)"),
        ("[a](decisions/)", "[a](../decisions/)"),
        ("[a](decisions)", "[a](../decisions)"),
        ("[a](.)", "[a](..)"),
        ("[a](..)", "[a](../..)"),
        ("[a](../#x)", "[a](../../#x)"),
        // Out of the repository, as to the issues on GitHub. From above the top, no
        // name leads back.
        ("[a](../../docs/x.md)", "[a](../../../docs/x.md)"),
        ("[a](../../issues/1)", "[a](../../../issues/1)"),
        (
            "[a][b]\n\n[b]: <c d.md>\n  'T'",
            "[a][b]\n\n[b]: <../c d.md>\n  'T'",
        ),
        ("> [a\\]]: b.md\n\n[a\\]]", "> [a\\]]: ../b.md\n\n[a\\]]"),
        ("[a](#d-002-b)", "[a](D-002-b.md)"),
        ("[a](#D-002)", "[a](D-002-b.md)"),
        ("[a](log.md#d-002-b \"T\")", "[a](D-002-b.md \"T\")"),
        ("[a](#d-001-a)", "[a](D-001-a.md)"),
    ] {
        assert_eq!(text(old), new, "{old:?}");
        let crlf = old.replace('\n', "\r\n");
        assert_eq!(text(&crlf), new.replace('\n', "\r\n"), "{crlf:?}");
    }
}

#[test]
fn what_leads_nowhere_in_particular_stays() {
    for own in [
        "[a](https://example.com/b.md)",
        "[a](mailto:me@example.com)",
        "[a](/b.md)",
        "[a](//example.com/b.md)",
        "[a](C:/b.md)",
        "[a]()",
        "[a](<>)",
        "<https://example.com/b.md>",
        "`[a](b.md)`",
        "```\n[a](b.md)\n[c]: d.md\n```",
        "    [a](b.md)",
        "\\[a](b.md)",
        "[a] [b][c]",
        "docs/b.md",
    ] {
        assert_eq!(text(own), own);
    }
}

#[test]
fn a_link_to_the_log_is_named() {
    for (old, new) in [
        ("#context", "../log.md#context"),
        ("#d-003-c", "../log.md#d-003-c"),
        ("#d-0021", "../log.md#d-0021"),
        ("#d-002x", "../log.md#d-002x"),
        ("log.md", "../log.md"),
        ("log.md#x", "../log.md#x"),
        ("?plain=1#L5", "../log.md?plain=1#L5"),
    ] {
        let moved = moved(&format!("### D-001. A\n\n[a]({old})\n"));
        assert_eq!(moved.text, format!("[a]({new})\n"));
        assert_eq!(moved.notes, [(Note::LeadsToLog, old.to_owned())]);
    }
}

/// Otherwise the link would become plain text.
#[test]
fn a_definition_from_elsewhere_is_added() {
    let log = "> [Ref One]: b.md\n>   \"T\"\n\n### D-001. A\n\n[a][ref  one], [ref ONE][], [ref one] and \
               [x].\n\n### D-002. B\n\n[x]: https://example.com\n[y]: z.md\n";
    let moved = moved(log);
    let expected = "[a][ref  one], [ref ONE][], [ref one] and [x].\n\n[Ref One]: ../b.md\n\"T\"\n\
                    [x]: https://example.com\n";
    assert_eq!(moved.text, expected);
    let added = ["[ref one]", "[x]"].map(|own| (Note::Added, own.to_owned()));
    assert_eq!(moved.notes, added);
}

/// Code that nothing closes goes on to the end, and would take the definition with it.
#[test]
fn a_definition_that_cannot_be_at_the_end_is_at_the_start() {
    let log = "[x]: b.md\n\n### D-001. A\n\n[x]\n\n```\ncode\n";
    let new = moved(log);
    assert_eq!(new.text, "[x]: ../b.md\n\n[x]\n\n```\ncode\n");
    assert_eq!(new.notes, [(Note::Added, "[x]".to_owned())]);
}

#[test]
fn definitions_in_the_entry_stay_where_they_are() {
    let new = moved("### D-001. A\n\n[x]\n\n[x]: b.md\n[y]: c.md\n[y]: d.md\n");
    assert_eq!(new.text, "[x]\n\n[x]: ../b.md\n[y]: ../c.md\n[y]: d.md\n");
    assert_eq!(new.notes, []);
}

#[test]
fn what_means_something_else_without_the_log_is_named() {
    for (log, text, notes) in [
        (
            "[x]: b.md\n\n### D-001. A\n\n[x]\n\n[x]: c.md\n",
            "[x]\n\n[x]: ../c.md\n",
            vec![(Note::OwnDefinition, "[x]")],
        ),
        (
            "### D-001. A\n\nA[^1] and [^2].\n\n[^2]: Two.\n\n### D-002. B\n\n[^1]: One.\n",
            "A[^1] and [^2].\n\n[^2]: Two.\n",
            vec![(Note::Footnote, "[^1]")],
        ),
        (
            "### D-001. A\n\n<img src=\"b.png\"> <a HREF = 'c.md'> <a href=\"https://a.b\">\n",
            "<img src=\"b.png\"> <a HREF = 'c.md'> <a href=\"https://a.b\">\n",
            vec![(Note::Html, "b.png"), (Note::Html, "c.md")],
        ),
        (
            "### D-001. A\n\n<img src=b.png> <a class=x HREF = c.md>\n\n<video poster=\"d.png\" \
             src=/e></video> <source srcset='f.png 2x'> <img src=https://a.b/g.png src=>\n",
            "<img src=b.png> <a class=x HREF = c.md>\n\n<video poster=\"d.png\" src=/e></video> \
             <source srcset='f.png 2x'> <img src=https://a.b/g.png src=>\n",
            ["b.png", "c.md", "d.png", "f.png 2x"]
                .map(|own| (Note::Html, own))
                .to_vec(),
        ),
    ] {
        let new = moved(log);
        assert_eq!(new.text, text);
        let notes: Vec<_> = notes
            .iter()
            .map(|&(own, text)| (own, text.to_owned()))
            .collect();
        assert_eq!(new.notes, notes, "{log:?}");
    }
}

/// The text of an item loses its indent, and so do the lines of a link in it.
#[test]
fn links_in_an_item_are_corrected_too() {
    let log = "[x]: b.md\r\n\r\n- **D-001. A.** See [a](\r\n  c.md) and [x].\r\n\r\n  \
               [y](#d-002)\n- **D-002. B.**\n";
    let expected = "See [a](\r\n../c.md) and [x].\r\n\r\n[y](D-002-b.md)\n\r\n[x]: ../b.md\r\n";
    assert_eq!(moved(log).text, expected);
}

/// One long definition that thousands of entries use must not fill the disk.
#[test]
fn only_so_much_is_added() {
    let log = "[x]: b.md\n\n### D-001. A\n\n[x] [y](c.md)\n";
    let split = Split::new(log, &default_types());
    let (log_path, record) = (path(LOG), path(RECORD));
    let mover = Mover::new(&log_path, log, std::iter::empty());
    mover.left.set("[x]: b.md".len());
    let expected = "[x] [y](../c.md)\n\n[x]: ../b.md\n";
    assert_eq!(mover.move_to(&split.entries[0], &record).text, expected);
    let new = mover.move_to(&split.entries[0], &record);
    assert_eq!(new.text, "[x] [y](c.md)\n");
    assert_eq!(new.corrected, []);
    let expected = ["[x]", "c.md"].map(|own| (Note::NotCorrected, own.to_owned()));
    assert_eq!(new.notes.len(), 2, "{:?}", new.notes);
    assert!(
        expected.iter().all(|own| new.notes.contains(own)),
        "{:?}",
        new.notes
    );
}

/// Puts pieces of Markdown together at random. Whatever comes out, each link leads to
/// the same place as before, and nothing but links has changed.
#[test]
fn any_link_leads_to_the_same_place() {
    const PIECES: [&str; 40] = [
        "[a](b.md)",
        "![i](../c%20d.png \"t\")",
        "[r]",
        "[r][s]",
        "[S][]",
        "[a](<x y.md>)",
        "[r]: e.md\n",
        "[s]: <f g.md> 't'\n",
        "[t]: ./../h.md#i\n",
        "`",
        "```",
        "```\n",
        "\n",
        "\n\n",
        "> ",
        "- ",
        "  ",
        "    ",
        "\\",
        "*",
        "[",
        "]",
        "(",
        ")",
        "<",
        ">",
        "](",
        "]: ",
        "<!--",
        "-->",
        "| a | b |\n| - | - |\n",
        "&amp;",
        "a",
        "[a](#d-002)",
        "[a](decisions/j.md)",
        "<b href=\"k.md\">",
        "<https://a.b>",
        "[^1]",
        "[^1]: ",
        "\r\n",
    ];
    let mut state = 7_u64;
    let mut next = |below: usize| {
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        usize::try_from(state >> 33).unwrap() % below
    };
    let (log_path, record) = (path(LOG), path(RECORD));
    let other = path("docs/decisions/D-002-b.md");
    let mut corrected = 0;
    for _ in 0..5_000 {
        let mut some = |most| -> String {
            (0..next(most))
                .map(|_| PIECES[next(PIECES.len())])
                .collect()
        };
        let log = format!(
            "{}\n\n## x\n### D-001. A\n\n{}\n## y\n{}",
            some(6),
            some(14),
            some(6)
        );
        let split = Split::new(&log, &default_types());
        let Some(entry) = split.entries.first() else {
            continue;
        };
        let mover = Mover::new(&log_path, &log, [("D-002", &other)].into_iter());
        let before = Body::new(&log, entry).text;
        let new = mover.move_to(entry, &record);
        corrected += new.corrected.len();
        let old = Links::of_part(&before, Some(&mover.definitions)).uses;
        let now = Links::of_part(&new.text, None).uses;
        if new
            .notes
            .iter()
            .any(|(note, _)| *note == Note::NotCorrected)
        {
            continue;
        }
        assert_eq!(old.len(), now.len(), "{log:?} became {:?}", new.text);
        for (old, now) in old.iter().zip(&now) {
            let expected = match Place::of_link(&log_path, &old.destination) {
                None if old.destination == "#d-002" => Place::of_link(&other, "D-002-b.md"),
                place => place,
            };
            let place = Place::of_link(&record, &now.destination);
            assert_eq!(place, expected, "{log:?} became {:?}", new.text);
        }
    }
    // Otherwise this shows nothing.
    assert!(corrected > 2_000, "{corrected}");
}

/// The text of an entry that is an item, given its lines below the first. Nothing in it
/// needs a note.
#[track_caller]
fn item(marker: &str, below: &str) -> String {
    let indent = " ".repeat(marker.len());
    let below = below.replace('\n', &format!("\n{indent}"));
    // No line has only spaces.
    let below = below.replace(&format!("\n{indent}\n"), "\n\n");
    let moved = moved(&format!("{marker}**D-001. A.** Text\n{indent}{below}\n"));
    assert_eq!(moved.notes, [], "{below:?}");
    let text = moved.text.strip_suffix('\n').unwrap();
    text.strip_prefix("Text\n").unwrap().to_owned()
}

/// Prettier wants no blank lines in an item, and one between two blocks elsewhere.
#[test]
fn blocks_of_an_item_get_a_blank_line_between_them() {
    for (old, new) in [
        ("- a\n- b", "\n- a\n- b"),
        ("1. a\n2. b", "\n1. a\n2. b"),
        ("```\ncode\n```", "\n```\ncode\n```"),
        ("> a\n> b", "\n> a\n> b"),
        ("# a\nb", "\n# a\n\nb"),
        ("***\nb", "\n***\n\nb"),
        ("| a   |\n| --- |\n> b", "\n| a   |\n| --- |\n\n> b"),
        ("- a\n1. b\n- c", "\n- a\n\n1. b\n\n- c"),
        ("```\na\n```\nb\n- c", "\n```\na\n```\n\nb\n\n- c"),
        ("<!-- a -->\nb", "<!-- a -->\n\nb"),
        // What is in a block stays as it is.
        ("- a\n  - b\n    > c\n- d", "\n- a\n  - b\n    > c\n- d"),
        ("> a\n> - b", "\n> a\n> - b"),
        ("```\n- a\n> b\n```", "\n```\n- a\n> b\n```"),
        // In an item with blank lines, only a list goes without.
        ("\n> a\n- b\n\nc", "\n> a\n\n- b\n\nc"),
        ("\n[a]: https://b.c\n- d", "\n[a]: https://b.c\n\n- d"),
        (
            "- # a\n[b]: https://c.d\n[b]: e",
            "\n- # a\n\n[b]: https://c.d\n[b]: e",
        ),
        ("\nb\n\n\n- c", "\nb\n\n\n- c"),
    ] {
        for marker in ["- ", "1. "] {
            assert_eq!(item(marker, old), new, "{old:?}");
        }
        let crlf = |text: &str| text.replace('\n', "\r\n");
        let log = format!("- D-001: A\n\n  Text\n  {}", old.replace('\n', "\n  "));
        assert_eq!(moved(&crlf(&log)).text, crlf(&format!("Text\n{new}")));
    }
}

/// Of these, Prettier wants none between them anywhere.
#[test]
fn some_blocks_of_an_item_stay_together() {
    for own in [
        "more text",
        "<!-- a -->",
        "<!-- a -->\n<!-- b -->\n<div>\nc\n</div>",
        "\n[a]: https://b.c\n[d]: https://e.f\n[a]: https://g.h",
        "<!-- prettier-ignore -->\n- a",
        "<!--prettier-ignore-->\n| a |\n|-|",
    ] {
        assert_eq!(item("- ", own), own);
    }
}

/// There, Prettier wants the same as in the record.
#[test]
fn blocks_below_a_heading_get_no_blank_lines() {
    for own in ["a\n- b\n> c", "- a\n  > b", "```\na\n```\nb"] {
        assert_eq!(text(own), own);
        // Nor if something else in the text changes.
        let own = format!("{own}\n\n[c](d.md) | e");
        assert_eq!(text(&own), own.replace("d.md", "../d.md"));
    }
}

#[test]
fn new_blank_lines_end_like_the_line_before_them() {
    let log = "- **D-001. A.** b\r\n  - c\r\n  ```\n  d\n  ```\n  > e\r\n  # f\r  g";
    let expected = "b\r\n\r\n- c\r\n\r\n```\nd\n```\n\n> e\r\n\r\n# f\r\r  g";
    assert_eq!(moved(log).text, expected);
}

#[test]
fn a_table_that_was_aligned_is_aligned_again() {
    for (old, new) in [
        (
            "| a         | b   |\n| --------- | --- |\n| [c](d.md) | e   |\n| f         |     |",
            "| a            | b   |\n| ------------ | --- |\n| [c](../d.md) | e   |\n| f            |     |",
        ),
        (
            "|         a |     b     | c         |\n| --------: | :-------: | :-------- |\n\
             | [d](e.md) | [d](e.md) | [d](e.md) |\n|        fg |    fg     | fg        |\n\
             |           |           |           |",
            "|            a |      b       | c            |\n| -----------: | :----------: | :----------- |\n\
             | [d](../e.md) | [d](../e.md) | [d](../e.md) |\n|           fg |      fg      | fg           |\n\
             |              |              |              |",
        ),
        // Narrower than before.
        (
            "| a                         |\n| ------------------------- |\n| [b](decisions/D-009-c.md) |",
            "| a               |\n| --------------- |\n| [b](D-009-c.md) |",
        ),
        // A row may have fewer cells, and a bar in one has a mark before it.
        (
            "| a            | b   |\n| ------------ | --- |\n| [c\\|d](e.md) |\n| `f\\|g`       | h   |",
            "| a               | b   |\n| --------------- | --- |\n| [c\\|d](../e.md) |\n| `f\\|g`          | h   |",
        ),
        // What a row has more than the head is not read, so it stays as it is.
        (
            "| a         |\n| --------- |\n| [b](c.md) | [d](e.md) |",
            "| a            |\n| ------------ |\n| [b](../c.md) | [d](e.md) |",
        ),
        // The column shows how wide something is, whatever the letters are.
        (
            "| 日本             |\n| ---------------- |\n| é 👍 [日](本.md) |",
            "| 日本                |\n| ------------------- |\n| é 👍 [日](../本.md) |",
        ),
        // Another cell is still the widest.
        (
            "| [a](b.md)     |\n| ------------- |\n| 0123456789012 |",
            "| [a](../b.md)  |\n| ------------- |\n| 0123456789012 |",
        ),
        (
            "> | a         |\n> | --------- |\n> | [b](c.md) |",
            "> | a            |\n> | ------------ |\n> | [b](../c.md) |",
        ),
        (
            "- - | a         |\n    | --------- |\n    | [b](c.md) |\n",
            "- - | a            |\n    | ------------ |\n    | [b](../c.md) |\n",
        ),
    ] {
        assert_eq!(text(old), new);
        let crlf = |text: &str| text.replace('\n', "\r\n");
        assert_eq!(text(&crlf(old)), crlf(new));
        if !old.ends_with('\n') {
            assert_eq!(item("- ", old), format!("\n{new}"));
        }
    }
}

/// Only its link changes, and so does nothing in a table without one.
#[test]
fn a_table_that_was_not_aligned_stays_as_it_is() {
    for own in [
        "| a |\n| - |\n| [b](c.md) |",
        "| a         |\n| --- |\n| [b](c.md) |",
        "|a        |\n|---------|\n|[b](c.md)|",
        "a         |\n--------- |\n[b](c.md) |",
        "| a          |\n| ---------- |\n| [b](c.md)  |",
        "|  a        |\n| --------- |\n| [b](c.md) |",
        "| a         |\n| --------- |\n| [b](c.md) |\nd",
        "| a |\n| --------: |\n| [b](c.md) |",
        "| 日 |\n| --------- |\n| [b](c.md) |",
        "| a         | d   |\n| --------- | --- |\ne | [b](c.md) |",
        "| a         |  \n| --------- |\n| [b](c.md) |",
    ] {
        assert_eq!(text(own), own.replace("c.md", "../c.md"));
    }
    let own = "| a   |\n| --- |\n| [b](https://c.d) |\n\n[e](f.md)";
    assert_eq!(text(own), own.replace("f.md", "../f.md"));
}

/// Nobody can tell from the log how wide the new name is.
#[test]
fn a_table_whose_new_width_is_unknown_stays_as_it_is() {
    let own = "| a              |\n| -------------- |\n| [b](#d-002-é) |";
    let own = own.replace("é", "日");
    let expected = own.replace("#d-002-日", "D-002-b.md");
    assert_eq!(text(&own), expected);
}

#[test]
fn an_added_definition_joins_those_at_the_end() {
    let start = "[x]: b.md\n\n### D-001. A\n\n[x] [y]\n\n";
    for (end, expected) in [
        ("[y]: c.md\n", "[y]: ../c.md\n[x]: ../b.md\n"),
        ("[y]: c.md", "[y]: ../c.md\n[x]: ../b.md\n"),
        ("[y]: c.md\n\nd\n", "[y]: ../c.md\n\nd\n\n[x]: ../b.md\n"),
        (
            "- d\n\n  [y]: c.md\n",
            "- d\n\n  [y]: ../c.md\n\n[x]: ../b.md\n",
        ),
    ] {
        let expected = format!("[x] [y]\n\n{expected}");
        assert_eq!(moved(&format!("{start}{end}")).text, expected);
        let crlf = format!("{start}{end}").replace('\n', "\r\n");
        assert_eq!(moved(&crlf).text, expected.replace('\n', "\r\n"));
    }
    // Or at the start, if the end is in a comment that nothing closes.
    let open = "[x]: b.md\n\n### D-001. A\n\n[y]: c.md\n\n[x] [y]\n\n<!--\n";
    let expected = "[x]: ../b.md\n[y]: ../c.md\n\n[x] [y]\n\n<!--\n";
    assert_eq!(moved(open).text, expected);
    let item = "[x]: b.md\n\n- **D-001. A.** [x] [y]\n\n  [y]: c.md\n";
    assert_eq!(moved(item).text, "[x] [y]\n\n[y]: ../c.md\n[x]: ../b.md\n");
}

/// Puts blocks together at random, with or without blank lines between them, in an entry
/// that is an item or a heading. Nothing but white space and the marks below the head of a
/// table differs from what older versions wrote, it reads the same, and the text of the
/// record needs nothing more.
#[test]
fn only_white_space_changes_and_only_once() {
    const BLOCKS: [&str; 26] = [
        "text",
        "[a](b.md) and [r]",
        "- a\n- b",
        "- a\n\n  b\n- c\n  > d",
        "1. a\n   - b\n2. [c](d.md)",
        "* a",
        "> a\n> - b",
        "> | a         |\n> | --------- |\n> | [b](c.md) |",
        "```\n- a\n\n> b\n```",
        "    code\n\n    [a](b.md)",
        "# a",
        "a\n---",
        "***",
        "<!-- a -->",
        "<!-- prettier-ignore -->",
        "<!--",
        "-->",
        "<div>\na\n</div>",
        "[r]: e.md",
        "[a]: f.md\n[a]: g.md 't'",
        "[^1]: a",
        "| a                    |  b  |\n| -------------------- | :-: |\n| [c](decisions/a.md) d | e |",
        "| a                   |  b  |\n| ------------------- | :-: |\n| [c](decisions/a.md) |  e  |",
        "| [a](b.md) |   c |\n| --------- | --: |\n| [r] \u{65e5}    |  de |\n| ``\\|``    |",
        "- | a         |\n  | --------- |\n  | [b](#d-2) |",
        "{% a %}",
    ];
    let mut state = 11_u64;
    let mut next = |below: usize| {
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        usize::try_from(state >> 33).unwrap() % below
    };
    let (log_path, record) = (path(LOG), path(RECORD));
    let without_space = |text: &str| -> String {
        let own = text.chars().filter(|own| !own.is_ascii_whitespace());
        // Those below the head of a table are as many as its column is wide.
        own.collect::<String>().replace("--", "").replace('-', "")
    };
    let (mut changed, mut tables) = (0, 0);
    for _ in 0..5_000 {
        let mut body = "Text".to_owned();
        for _ in 0..1 + next(5) {
            body.push_str(["\n", "\n", "\n", "\n\n"][next(4)]);
            body.push_str(BLOCKS[next(BLOCKS.len())]);
        }
        let log = match next(3) {
            0 => format!(
                "[r]: x.md\n\n- **D-001. A.** {}",
                body.replace('\n', "\n  ")
            ),
            1 => format!("1. D-001: A\n\n   {}\n", body.replace('\n', "\n   ")),
            _ => format!("[r]: x.md\n\n## D-001. A\n\n{body}\n"),
        };
        let log = match next(3) {
            0 => log.replace('\n', "\r\n"),
            _ => log,
        };
        let split = Split::new(&log, &default_types());
        let Some(entry) = split.entries.first() else {
            continue;
        };
        let mover = Mover::new(&log_path, &log, std::iter::empty());
        let new = mover.move_to(entry, &record);
        let Some(older) = &new.older else {
            continue;
        };
        changed += 1;
        assert_ne!(*older, new.text);
        assert_eq!(without_space(older), without_space(&new.text), "{log:?}");
        assert!(
            reads_alike(older, &new.text),
            "{log:?} became {:?}",
            new.text
        );
        let lines = |text: &str| -> Vec<String> {
            let own = text.lines().filter(|own| !own.trim().is_empty());
            own.map(str::to_owned).collect()
        };
        // Only lines of a table differ, but for blank ones.
        for (old, new) in lines(older).iter().zip(lines(&new.text)) {
            if *old != new {
                assert!(old.contains('|'), "{old:?} became {new:?}");
                tables += 1;
            }
        }
        let is_windows = log.contains("\r\n");
        assert_eq!(new.text.contains("\r\n"), is_windows);
        assert!(!is_windows || !new.text.replace("\r\n", "").contains('\n'));
        let again = spaces::fit(&new.text, entry.is_item, &Changes::default());
        assert!(
            again.is_none(),
            "{log:?} became {:?}, which changes again",
            new.text
        );
    }
    // Otherwise this shows nothing.
    assert!(changed > 1_500 && tables > 200, "{changed}, {tables}");
}
