use super::*;

/// The records of a repository with these files, as the other commands will
/// see them.
fn load(files: &[(&str, &str)]) -> Records {
    load_in(tempfile::tempdir().unwrap().path(), files).1
}

/// The same, in a folder that stays.
fn load_in(folder: &Path, files: &[(&str, &str)]) -> (Repo, Records) {
    for (path, text) in files {
        let path = folder.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
    let paths: Vec<_> = files.iter().map(|&(path, _)| path).collect();
    let repo = Repo::with_files(folder, &paths);
    let config = Config::load(&repo).unwrap_or_else(|error| panic!("{error}"));
    let records = Records::load(&repo, &config);
    (repo, records)
}

/// E-087. Keeping every body could fill the memory.
#[test]
fn a_body_is_read_when_it_is_needed() {
    let folder = tempfile::tempdir().unwrap();
    let path = "docs/decisions/D-012-x.md";
    let text = "---\nid: D-012\ntitle: x\nstatus: open\n---\r\n\r\nOld.";
    let (repo, records) = load_in(folder.path(), &[(path, text)]);
    let body = || records.all()[0].body(&repo);
    assert_eq!(body().unwrap(), "\r\nOld.");
    let changed = [text.replace("Old.", "New ").as_bytes(), b"\xe9\n"].concat();
    std::fs::write(folder.path().join(path), changed).unwrap();
    assert_eq!(body().unwrap(), "\r\nNew \u{fffd}\n");
    std::fs::write(folder.path().join(path), "All of it.").unwrap();
    assert_eq!(body().unwrap(), "All of it.");
    std::fs::remove_file(folder.path().join(path)).unwrap();
    assert!(matches!(body(), Err(ReadError::Missing)));
}

#[test]
fn a_record_has_everything_from_its_file() {
    let text = "\u{feff}---\r\nid: D-012\r\ntitle: ' Keep sessions: é '\r\nstatus: accepted\r\n\
                date: 2026-12-24\r\npaths:\r\n  - src/auth/**\r\n  - \"*.md\"\r\n\
                supersedes: [D-004, D-003, D-004]\r\nowner: {name: x}\r\n---\r\n\r\nWhy.\r\n";
    let records = load(&[("docs/decisions/old/D-012.md", text)]);
    let [record] = records.all() else {
        panic!("{}", records.all().len());
    };
    assert_eq!(record.id, "D-012");
    assert_eq!(record.title, "Keep sessions: é");
    assert_eq!(
        (record.status.as_str(), record.group),
        ("accepted", Group::Active)
    );
    assert_eq!(record.date.as_deref(), Some("2026-12-24"));
    let paths: Vec<_> = record
        .paths
        .iter()
        .map(|own| (own.line, &*own.text))
        .collect();
    assert_eq!(paths, [(7, "src/auth/**"), (8, "*.md")]);
    assert_eq!(&text[record.paths[1].place.clone()], "\"*.md\"");
    assert_eq!(record.supersedes, ["D-004", "D-003"]);
    assert_eq!(record.file.to_string(), "docs/decisions/old/D-012.md");
    assert!(records.unreadable().is_empty());
    assert_eq!(records.with_id("D-012").count(), 1);
    assert_eq!(records.with_id("D-004").count(), 0);
}

/// Later commands name every one of these, so none may be missing.
#[test]
fn records_that_cannot_be_read_are_listed_with_their_ids() {
    let good = "---\nid: D-009\ntitle: x\nstatus: open\n---\n";
    let files = [
        // The ID comes from the field, although the name differs.
        (
            "docs/decisions/D-001-x.md",
            "---\nid: D-101\ntitle: x\nstatus: y\n---\n",
        ),
        // From the name.
        ("docs/decisions/D-002-x.md", "---\nid: [\n---\n"),
        (
            "docs/decisions/D-003-x.md",
            "---\ntitle: x\nstatus: open\n---\n",
        ),
        // From the text.
        ("docs/decisions/a.md", "---\nid: D-004\ntitle: a: b\n---\n"),
        // Not known.
        (
            "docs/decisions/b.md",
            "---\nid: D-5\ntitle: x\nstatus: open\n---\n",
        ),
        (
            "docs/decisions/c.md",
            "---\nid: D-006\ntitle: x\nstatus: open\npaths: [*x]\n---\n",
        ),
        // An ordinary file, unless records are checked.
        ("docs/decisions/D-007-x.md", "# x"),
        ("docs/decisions/D-009-x.md", good),
        ("docs/decisions/D-009-y.md", good),
    ];
    let listed = |records: &Records| -> Vec<_> {
        let unreadable = records.unreadable().iter();
        unreadable
            .map(|own| (file_name(&own.file), own.id.clone()))
            .collect()
    };
    let mut expected: Vec<_> = [
        ("D-001-x.md", Some("D-101")),
        ("D-002-x.md", Some("D-002")),
        ("D-003-x.md", Some("D-003")),
        ("a.md", Some("D-004")),
        ("b.md", None),
        ("c.md", Some("D-006")),
    ]
    .map(|(name, id)| (name.to_owned(), id.map(str::to_owned)))
    .into();
    let records = load(&files);
    assert_eq!(listed(&records), expected);
    assert_eq!(records.with_id("D-009").count(), 2);

    let checked = [&files[..], &[("loadline.toml", "version = 1\n[records]")]].concat();
    expected.insert(3, ("D-007-x.md".to_owned(), Some("D-007".to_owned())));
    assert_eq!(listed(&load(&checked)), expected);
}

#[test]
fn an_id_is_a_whole_word() {
    let types = crate::config::default_types();
    let types = Types::new(&types);
    for (name, id) in [
        ("D-012-x.md", Some("D-012")),
        ("D-0123.md", Some("D-0123")),
        ("D-012_x.md", Some("D-012")),
        ("D-012", Some("D-012")),
        ("D-012x.md", None),
        ("D-012é.md", None),
        ("D-12-x.md", None),
        ("d-012-x.md", None),
        ("X-012-x.md", None),
        ("D--012.md", None),
        ("D-٣٣٣.md", None),
    ] {
        assert_eq!(types.id_at_start(name), id, "{name}");
    }
    let text = "[D-001, \"B-002\"] D-003x XD-004 D-005-x D-06 (E-007)";
    let ids: Vec<_> = types.ids_in(text).collect();
    assert_eq!(ids, ["D-001", "B-002", "E-007"]);
}

#[test]
fn dates_must_exist() {
    for date in ["2026-12-24", "2024-02-29", "2000-02-29", "2026-04-30"] {
        assert!(is_date(date), "{date}");
    }
    for date in [
        "2026-02-29",
        "1900-02-29",
        "2026-04-31",
        "2026-13-01",
        "2026-00-10",
        "2026-01-00",
        "2026-1-1",
        "26-01-01",
        "2026/01/01",
        "2026-01-01T00:00:00Z",
        "24.12.2026",
        "é026-1-01",
    ] {
        assert!(!is_date(date), "{date}");
    }
}

#[test]
fn loops_are_found_however_they_are_joined() {
    // 0 and 1 are a loop, which leads to another of 2, 3 and 4. 5 leads to
    // itself, and 6 only to others.
    let edges = [
        vec![1],
        vec![0, 2],
        vec![3],
        vec![4],
        vec![2],
        vec![5],
        vec![0, 5],
        vec![],
    ];
    let expected = [vec![0, 1], vec![2, 3, 4], vec![5]];
    assert_eq!(loops(&edges), expected);
}

/// Thousands of records may each lead to all the others, so a list in every one of
/// these would fill the memory.
#[test]
fn where_a_trail_is_lost_takes_no_more_than_two_references() {
    assert_eq!(size_of::<Lost>(), 2 * size_of::<usize>());
}

#[test]
fn a_very_long_chain_does_not_use_up_the_stack() {
    let length = 200_000;
    let mut edges: Vec<_> = (1..length).map(|next| vec![next]).collect();
    edges.push(Vec::new());
    assert!(loops(&edges).is_empty());
    edges[length - 1].push(0);
    assert_eq!(loops(&edges)[0].len(), length);
}
