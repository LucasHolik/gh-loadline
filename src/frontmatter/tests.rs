use super::*;

fn fields(text: &str) -> Vec<Field> {
    split(text).unwrap().fields().unwrap()
}

fn mistake(yaml: &str) -> Mistake {
    let text = format!("---\n{yaml}\n---\n");
    split(&text).unwrap().fields().unwrap_err()
}

/// The name, line and text of each field that has text.
fn texts(fields: &[Field]) -> Vec<(&str, usize, &str)> {
    let texts = fields.iter().filter_map(|field| match &field.node.value {
        Value::Text(text) => Some((field.name.as_str(), text.line, text.text.as_str())),
        _ => None,
    });
    texts.collect()
}

/// E-074.
#[test]
fn only_a_first_line_of_hyphens_starts_frontmatter() {
    for text in [
        "",
        "a",
        "\n---\na: b\n---\n",
        "----\na: b\n---\n",
        " ---\n---\n",
    ] {
        assert!(split(text).is_none(), "{text:?}");
    }
    let document = split("---\na: b\n---\nBody\n\n---\n\nMore").unwrap();
    assert_eq!(document.yaml(), "a: b\n");
    assert_eq!(document.body(), "Body\n\n---\n\nMore");
    // Neither of these ends it.
    let text = "---\na: |\n  ---\nb: ---x\n--- \nBody";
    assert_eq!(split(text).unwrap().body(), "Body");
    let unended = split("---\na: b\n").unwrap();
    assert_eq!((unended.yaml(), unended.body()), ("a: b\n", ""));
    assert_eq!(unended.fields().unwrap_err().line, 1);
    assert!(fields("---\n---").is_empty());
}

/// D-026. The parser counts characters, so what comes before must not matter.
#[test]
fn places_are_in_bytes_of_the_whole_file() {
    let yaml = "tïtle: 🚢 é\nstatus: \"ö\\\"\" # é\nlist: [ü, 'x''\\' ]\nlast: open";
    for (start, end) in [("---\n", "\n---\n"), ("\u{feff}---\r\n", "\r\n---\r\n")] {
        let line_end = if start.ends_with("\r\n") {
            "\r\n"
        } else {
            "\n"
        };
        let text = format!("{start}{}{end}Body", yaml.replace('\n', line_end));
        let fields = fields(&text);
        let mut found = Vec::new();
        for Field { node, .. } in &fields {
            let nodes = match &node.value {
                Value::List(items) => items.as_slice(),
                _ => std::slice::from_ref(node),
            };
            found.extend(nodes.iter().map(|node| match &node.value {
                Value::Text(own) => (own.line, own.text.as_str(), &text[own.place.clone()]),
                other => panic!("{other:?}"),
            }));
        }
        let expected = [
            (2, "🚢 é", "🚢 é"),
            (3, "ö\"", r#""ö\"""#),
            (4, "ü", "ü"),
            (4, r"x'\", r"'x''\'"),
            (5, "open", "open"),
        ];
        assert_eq!(found, expected);
        assert_eq!(split(&text).unwrap().body(), "Body");
    }
}

#[test]
fn unknown_fields_may_have_any_shape() {
    let text = "---\nid: 1\ngroup:\n  id: 2\n  list: [{a: [b]}, !t y]\n? [a, b]\n: c\n\
                base: &x\n  k: v\nmore: *x\n- x\nstatus: true\n---\n";
    // A list item cannot be next to fields.
    let error = split(text).unwrap().fields().unwrap_err();
    assert_eq!(error.line, 11, "{error:?}");
    let text = text.replace("- x\n", "");
    let fields = fields(&text);
    assert_eq!(texts(&fields), [("id", 2, "1"), ("status", 11, "true")]);
    let others: Vec<_> = fields.iter().map(|field| &field.node.value).collect();
    assert_eq!(
        others[1..4],
        [&Value::Nested, &Value::Special('&'), &Value::Special('*')]
    );
}

/// E-071.
#[test]
fn what_yaml_takes_for_a_comment_is_kept() {
    let text = "---\na: Fix #12\nb: Fix#12\nc: 'Fix' #12\nd: #12\ne: [x, y] # z\nf: |\n  x #1\n\
                ---\n";
    let comments: Vec<_> = fields(text)
        .into_iter()
        .map(|field| match field.node.value {
            Value::Text(Text { comment, .. }) | Value::Empty { comment } => comment,
            _ => None,
        })
        .collect();
    let lost = Some("#12".to_owned());
    assert_eq!(comments, [lost.clone(), None, None, lost, None, None]);
}

/// Going only by what the parser says would name another line in most of these.
#[test]
fn a_mistake_is_on_the_line_that_has_it() {
    for (yaml, line, problem, next_step) in [
        (
            "a: b\ntitle: Use a: b\nc: d",
            3,
            "`Use a: b` has a colon",
            "`\"Use a: b\"`",
        ),
        ("a: b\ntitle: \"x\": \\y", 3, "starts with \"", "same quote"),
        ("a: x \"y\": z", 2, "has a colon", "`'x \"y\": z'`"),
        ("p:\n  - **/x.md", 3, "starts with `*`", "`\"**/x.md\"`"),
        ("p: [**/x.md]", 2, "the list or group", "each item"),
        ("a: [WIP] x", 2, "starts with `[`", "`\"[WIP] x\"`"),
        // A list over several lines, for which no quotes around the first help.
        (
            "a: b\np: [\n  \"src/**\",\n  *.md,\n]",
            3,
            "the list that starts here",
            "around each item, a comma between items and a closing bracket",
        ),
        (
            "p: [ # x\n  \"a\"\n  \"b\"\n]",
            2,
            "the list that",
            "a comma",
        ),
        ("p: [\n  src/[id]/x.md\n]", 2, "the list that", "quotes"),
        ("p: [\"a\",\n  *.md]", 2, "the list that", "quotes"),
        ("p: ['a'\n  'b']", 2, "the list that", "a comma"),
        (
            "p:\n  [\n  src/a b,\n  *.md\n  ]",
            3,
            "the list that",
            "quotes",
        ),
        ("p: [\nsrc/a.md,\n  *.md\n]", 2, "the list that", "quotes"),
        ("p: [\n  a,\n  b", 2, "the list that", "a closing bracket"),
        ("p: {\n  *.md\n}", 2, "the group that", "quotes"),
        ("p: [\"a\" \"b\"]", 2, "the list or group `[", "a comma"),
        (
            "p: [a\nb: c\nd: e",
            2,
            "starts with `[`",
            "close the bracket",
        ),
        ("a:b\nc: d", 2, "`a:b` is not a field", "a space"),
        (
            "a: b\nstatus open\n\n",
            3,
            "`status open` is not a field",
            "a colon",
        ),
        (
            "a: b\n\n# Heading\n\nBody text.",
            6,
            "is not a field",
            "line `---`",
        ),
        ("just text", 2, "is not a field", "a colon"),
        ("- a", 2, "is not a field", "a colon"),
        ("a: b\n\tc: d", 3, "starts with a tab", "spaces"),
        ("a: \"x\nb: c", 2, "starts with \"", "same quote"),
        ("a: 'it's'", 2, "starts with '", "''"),
        ("a: b\nc: x\0y", 3, "control character", "Remove"),
        (
            "a: b\n<<<<<<< HEAD\nc: d\n=======\n>>>>>>> x",
            3,
            "merge conflict",
            "Keep",
        ),
        ("a: b\n...\nc: d", 4, "second YAML document", "`...`"),
        ("a: b\n  c: d", 3, "not valid YAML", "spaces at the start"),
    ] {
        let found = mistake(yaml);
        assert_eq!(found.line, line, "{yaml:?}: {found:?}");
        assert!(found.problem.contains(problem), "{yaml:?}: {found:?}");
        assert!(found.next_step.contains(next_step), "{yaml:?}: {found:?}");
    }
}

/// E-087. What it holds may be kept or searched for each of many files.
#[test]
fn only_as_much_yaml_is_given_as_is_read() {
    // One character is where it is cut.
    let long = "é".repeat(MAX_SIZE);
    for (start, length) in [("---\n", MAX_SIZE), ("---\na", MAX_SIZE - 1)] {
        for end in ["", "\n---\nBody"] {
            let text = format!("{start}{long}{end}");
            let document = split(&text).unwrap();
            assert_eq!(document.yaml().len(), length);
            assert_eq!(document.fields().unwrap_err().line, 1);
        }
    }
}

/// E-076.
#[test]
fn hostile_yaml_is_read_quickly() {
    let started = std::time::Instant::now();
    let near_most = MAX_SIZE / 8;
    for yaml in [
        "a: ".to_owned() + &"[".repeat(200_000),
        "a: ".to_owned() + &"[".repeat(near_most),
        "a: ".to_owned() + &"{a: ".repeat(near_most),
        "a:\n  ".to_owned() + &"- ".repeat(near_most) + "x",
        "a: &a x\n".to_owned() + &"b: *a\n".repeat(near_most),
        "? ".repeat(near_most),
        "a: \"".to_owned() + &"\n".repeat(near_most),
        "a: b\n".repeat(near_most),
    ] {
        let text = format!("---\n{yaml}\n---\n");
        let _ = split(&text).unwrap().fields();
    }
    let bomb: String = (1..30)
        .map(|n| format!("a{n}: &a{n} [*a{0}, *a{0}]\n", n - 1))
        .collect();
    let bomb = format!("---\na0: &a0 x\n{bomb}---\n");
    assert_eq!(fields(&bomb).len(), 30);
    assert!(started.elapsed().as_secs() < 20);
}

#[test]
fn quoted_text_reads_back_the_same() {
    for value in [
        "Use a: b",
        "Fix #12",
        "it's",
        "say \"hi\"",
        r"C:\new 'x'",
        "**/x",
    ] {
        let text = format!("---\na: {}\n---\n", quote(value));
        assert_eq!(texts(&fields(&text)), [("a", 2, value)]);
    }
}

/// The title that comes back from a file with this one.
fn title_of(text: &str) -> String {
    let fields = fields(text);
    texts(&fields)[0].2.to_owned()
}

/// E-070, E-071. Whatever a character does in YAML, it either comes back or is
/// refused.
#[test]
fn any_text_that_is_written_reads_back_the_same() {
    let letters = (0..=0x2100).chain(0xd7f0..0xe010).chain(0xfef0..0x1_0010);
    let mut refused = Vec::new();
    for letter in letters.filter_map(char::from_u32) {
        for title in [
            format!("{letter} a"),
            format!("a {letter}b"),
            format!("a{letter}"),
        ] {
            match write(&[("title", Content::Text(&title))], "") {
                Ok(text) => assert_eq!(title_of(&text), title),
                Err(name) => {
                    assert_eq!(name, "title");
                    refused.push(letter);
                }
            }
        }
    }
    // Nothing that people type, and most of it nobody can see.
    for letter in refused {
        let is_odd =
            letter.is_control() || "\u{2028}\u{2029}\u{feff}\u{fffe}\u{ffff}".contains(letter);
        assert!(is_odd, "{letter:?}");
    }
}

/// Not only this parser must read it as text. These are what YAML 1.1, which
/// many tools use, reads as something else.
#[test]
fn text_that_yaml_reads_as_something_else_gets_quotes() {
    for text in [
        "yes",
        "No",
        "ON",
        "off",
        "y",
        "TRUE",
        "null",
        "~",
        "12",
        "1_000",
        "0x1f",
        "1e3",
        ".nan",
        "+1",
        "12:30",
        "2026-12-24",
        "=",
        "<<",
        "",
        " a",
        "a ",
        "a: b",
        "a #b",
        "a:",
        "- a",
        "[a",
        "{a",
        "\"a",
        "'a",
        "@a",
        "`a",
        "%a",
        "&a",
        "*a",
        "!a",
        "|",
        ">",
        "?",
    ] {
        assert!(value(text).starts_with(['"', '\'']), "{text}");
    }
    for text in [
        "Keep it",
        "it's",
        "a#b",
        "a:b",
        "é",
        "C++",
        "src/auth/**",
        "D-012",
    ] {
        assert_eq!(value(text), text);
    }
}

#[test]
fn a_field_that_yaml_cannot_hold_is_named() {
    let bad = ["a\0".to_owned()];
    let fields = [
        ("id", Content::Text("D-001")),
        ("paths", Content::List(&bad)),
    ];
    assert_eq!(write(&fields, "x"), Err("paths"));
}

#[test]
fn a_change_that_would_not_read_back_is_refused() {
    for text in [
        "no frontmatter",
        "---\nstatus: open\n",
        "---\nstate: open\n---\n",
        "---\nstatus: [open]\n---\n",
        "---\nstatus:\n---\n",
        "---\nstatus: open\nstatus: open\n---\n",
        "---\nstatus: &a open\ntitle: *a\n---\n",
        "---\nstatus: open\nx: [\n---\n",
    ] {
        assert_eq!(
            replace_text(text.as_bytes(), "status", "done"),
            None,
            "{text}"
        );
    }
    // Bytes that are not UTF-8 before the end of the frontmatter move all places.
    assert_eq!(
        replace_text(b"---\n# \xff\nstatus: open\n---\n", "status", "x"),
        None
    );
    // An invalid status of another custom type may need quotes itself.
    let changed = replace_text(b"---\nstatus: 'open'\n---\n\xff", "status", "it's: x");
    assert_eq!(changed.unwrap(), b"---\nstatus: \"it's: x\"\n---\n\xff");
}
