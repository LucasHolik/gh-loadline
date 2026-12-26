//! Reads the YAML at the start of a Markdown file. Only this module knows that
//! `saphyr-parser` does the work, and that it counts characters (D-026).

use std::ops::Range;

use saphyr_parser::{Event, Parser, ScalarStyle, ScanError};

use crate::text::excerpt;

/// The line before and after the frontmatter.
const FENCE: &str = "---";
/// The most frontmatter that is read, in bytes. This is far more than a record
/// may have, and bounds the work for hostile YAML.
const MAX_SIZE: usize = 64 << 10;

/// A file that starts with frontmatter.
pub struct Document<'a> {
    text: &'a str,
    /// The place of the YAML, without the lines around it.
    yaml: Range<usize>,
    /// Where the body starts, unless the frontmatter never ends.
    body: Option<usize>,
}

/// One field at the top level. A name can come twice, because YAML parsers differ
/// in what they make of that.
#[derive(Debug, PartialEq)]
pub struct Field {
    pub name: String,
    /// The line of the name. A value may start on a later one.
    pub line: usize,
    pub node: Node,
}

/// A value with its line in the file, counting from 1.
#[derive(Debug, PartialEq)]
pub struct Node {
    pub line: usize,
    pub value: Value,
}

#[derive(Debug, PartialEq)]
pub enum Value {
    /// Nothing, or only quotes. What follows a `#` may have been meant as text.
    Empty {
        comment: Option<String>,
    },
    Text(Text),
    /// Each item is anything but a list with its items, which is `Nested`.
    List(Vec<Node>),
    /// A group of fields, or a list in a list.
    Nested,
    /// It starts with this character, which gives it a meaning beyond its text: a
    /// tag, an anchor or an alias.
    Special(char),
}

/// Text as YAML reads it. Numbers, dates and words such as `true` are text too.
#[derive(Clone, Debug, PartialEq)]
pub struct Text {
    pub text: String,
    pub line: usize,
    /// Where it is in the file, in bytes, with any quotes. A block that starts
    /// with `|` or `>` includes its last new line.
    pub place: Range<usize>,
    /// The rest of its line, if the text has no quotes and YAML takes the rest as
    /// a comment, with the `#`.
    pub comment: Option<String>,
}

/// Why the frontmatter cannot be read, and what to do about it. Both are safe to
/// print, and the problem continues a sentence that starts with the place.
#[derive(Debug)]
pub struct Mistake {
    pub line: usize,
    pub problem: String,
    pub next_step: String,
}

/// Finds the frontmatter of a file, or nothing if the first line is not `---`.
pub fn split(text: &str) -> Option<Document<'_>> {
    let start = text.len() - text.strip_prefix('\u{feff}').unwrap_or(text).len();
    let mut lines = text[start..].split_inclusive('\n');
    let is_fence = |line: &str| line.trim_end() == FENCE;
    let first = lines.next().filter(|line| is_fence(line))?;
    let start = start + first.len();
    let mut end = start;
    for line in lines {
        if is_fence(line) {
            return Some(Document {
                text,
                yaml: start..end,
                body: Some(end + line.len()),
            });
        }
        end += line.len();
    }
    Some(Document {
        text,
        yaml: start..end,
        body: None,
    })
}

/// Whether Git wrote this line to mark a conflict that a merge left behind.
pub fn is_conflict(line: &str) -> bool {
    ["<<<<<<< ", ">>>>>>> "]
        .iter()
        .any(|mark| line.starts_with(mark))
}

impl Node {
    /// The text of a value, or of each item in a list, without any that is not text.
    pub fn texts(&self) -> impl Iterator<Item = &str> {
        let nodes = match &self.value {
            Value::List(items) => items.as_slice(),
            _ => std::slice::from_ref(self),
        };
        nodes.iter().filter_map(|node| match &node.value {
            Value::Text(own) => Some(own.text.as_str()),
            _ => None,
        })
    }
}

/// Writes text as a YAML value in quotes.
pub fn quote(text: &str) -> String {
    if text.contains(['"', '\\']) {
        format!("'{}'", text.replace('\'', "''"))
    } else {
        format!("\"{text}\"")
    }
}

/// Writes text as a YAML value, in quotes if any YAML parser could read it as
/// something else without them, such as a number, `yes`, or text and a comment.
fn value(text: &str) -> String {
    const WORDS: [&str; 9] = ["true", "false", "yes", "no", "on", "off", "null", "y", "n"];
    let is_plain = text.starts_with(char::is_alphabetic)
        && !text.ends_with([':', ' '])
        && ![": ", " #"].iter().any(|part| text.contains(part))
        && !WORDS.iter().any(|word| text.eq_ignore_ascii_case(word));
    if is_plain {
        text.to_owned()
    } else {
        quote(text)
    }
}

/// What to write in a field.
pub enum Content<'a> {
    /// In quotes if YAML could read it as anything else.
    Text(&'a str),
    /// As people write it, without quotes, although some parsers make more of it
    /// than text.
    Date(&'a str),
    /// Left out if it is empty.
    List(&'a [String]),
}

/// Writes a file with these fields and this body. If the body has Windows line
/// endings, so does all of it. See `write_exactly`.
pub fn write<'n>(fields: &[(&'n str, Content)], body: &str) -> Result<String, &'n str> {
    let body = body.trim_start_matches(['\r', '\n']);
    let end = line_end(body).unwrap_or("\n");
    let mut body = body.replace("\r\n", "\n");
    if end == "\r\n" {
        body = body.replace('\n', end);
    }
    write_exactly(fields, &body, end)
}

/// What the first line of a text ends with, if it has an end.
pub fn line_end(text: &str) -> Option<&'static str> {
    let first = text.split_inclusive('\n').next()?;
    let ends = ["\r\n", "\n"];
    ends.into_iter().find(|&end| first.ends_with(end))
}

/// Writes a file with these fields, whose lines end like this, and exactly this body,
/// which gets such an end only if its last line has none.
///
/// The result has been read back. If a field would not come back exactly as given,
/// such as text with a control character, the error is its name.
pub fn write_exactly<'n>(
    fields: &[(&'n str, Content)],
    body: &str,
    line_end: &str,
) -> Result<String, &'n str> {
    let mut text = format!("{FENCE}\n");
    for (name, content) in fields {
        match content {
            Content::Text(own) => text.push_str(&format!("{name}: {}\n", value(own))),
            Content::Date(own) => text.push_str(&format!("{name}: {own}\n")),
            Content::List([]) => {}
            Content::List(items) => {
                text.push_str(&format!("{name}:\n"));
                let items = items.iter().map(|item| format!("  - {}\n", value(item)));
                text.extend(items);
            }
        }
    }
    text.push_str(&format!("{FENCE}\n"));
    if line_end != "\n" {
        text = text.replace('\n', line_end);
    }
    if !body.is_empty() {
        text.push_str(line_end);
        text.push_str(body);
        if !text.ends_with('\n') {
            text.push_str(line_end);
        }
    }

    let Some(Ok(read)) = split(&text).map(|document| document.fields()) else {
        // One field can make the whole unreadable, so each is tried alone.
        let is_wrong = |own: &&(&str, Content)| write(std::slice::from_ref(*own), "").is_err();
        let mut fields = fields.iter();
        let wrong = if fields.len() > 1 {
            fields.find(is_wrong)
        } else {
            fields.next()
        };
        return Err(wrong.map_or("frontmatter", |(name, _)| name));
    };
    let mut read = read.into_iter();
    for (name, content) in fields {
        let expected = match content {
            Content::Text(own) | Content::Date(own) => vec![*own],
            Content::List([]) => continue,
            Content::List(items) => items.iter().map(String::as_str).collect(),
        };
        let field = read.next().filter(|field| field.name == *name);
        let nodes = match field.map(|field| field.node) {
            Some(Node {
                value: Value::List(nodes),
                ..
            }) if matches!(content, Content::List(_)) => nodes,
            Some(node) => vec![node],
            None => return Err(name),
        };
        let is_same = |(node, expected): (&Node, &&str)| match &node.value {
            Value::Text(Text { text, comment, .. }) => text == expected && comment.is_none(),
            _ => false,
        };
        if nodes.len() != expected.len() || !nodes.iter().zip(&expected).all(is_same) {
            return Err(name);
        }
    }
    Ok(text)
}

/// Changes the text of one field of a file. Every other byte stays, whether or not
/// it is valid UTF-8, and so do quotes around the old text. Text in a block that
/// starts with `|` or `>` loses that form.
///
/// The result has been read back, and only that field reads differently. Nothing if
/// this cannot be done, such as when the field is not there exactly once.
pub fn replace_text(contents: &[u8], name: &str, new: &str) -> Option<Vec<u8>> {
    let text = String::from_utf8_lossy(contents);
    let document = split(&text)?;
    // Places mean the same in both only as long as nothing was replaced.
    let start = ..document.body_start()?;
    if contents.get(start) != Some(&text.as_bytes()[start]) {
        return None;
    }
    let fields = document.fields().ok()?;
    let mut named = fields.iter().filter(|field| field.name == name);
    let (Some(field), None) = (named.next(), named.next()) else {
        return None;
    };
    let Value::Text(Text { place, .. }) = &field.node.value else {
        return None;
    };
    let old = text[place.clone()].trim_end_matches(['\r', '\n']);
    // A comment after the `|` or `>` would go with it.
    if old.starts_with(['|', '>']) && old.contains('#') {
        return None;
    }
    let is_simple = !new.contains(['"', '\'', '\\']);
    let written = match old.chars().next() {
        Some(quote @ ('"' | '\'')) if is_simple => format!("{quote}{new}{quote}"),
        _ => value(new),
    };
    let after = place.start + old.len();
    let changed = [
        &contents[..place.start],
        written.as_bytes(),
        &contents[after..],
    ]
    .concat();

    let text = String::from_utf8_lossy(&changed);
    let read = split(&text)?.fields().ok()?;
    let is_right = |(before, now): (&Field, &Field)| {
        let is_same = if std::ptr::eq(before, field) {
            matches!(&now.node.value, Value::Text(own) if own.text == new)
        } else {
            reads_the_same(&before.node.value, &now.node.value)
        };
        before.name == now.name && is_same
    };
    let is_right = read.len() == fields.len() && fields.iter().zip(&read).all(is_right);
    is_right.then_some(changed)
}

/// Whether two values are equal, wherever they are.
fn reads_the_same(one: &Value, other: &Value) -> bool {
    match (one, other) {
        (Value::Text(one), Value::Text(other)) => {
            (&one.text, &one.comment) == (&other.text, &other.comment)
        }
        (Value::List(one), Value::List(other)) => {
            let mut pairs = one.iter().zip(other);
            one.len() == other.len()
                && pairs.all(|(one, other)| reads_the_same(&one.value, &other.value))
        }
        _ => one == other,
    }
}

impl<'a> Document<'a> {
    /// The YAML as it was written, whether or not it is valid. It is cut after the
    /// most that `fields` reads, because one that never ends is as long as the file.
    pub fn yaml(&self) -> &'a str {
        let yaml = &self.text[self.yaml.clone()];
        let mut end = yaml.len().min(MAX_SIZE);
        while !yaml.is_char_boundary(end) {
            end -= 1;
        }
        &yaml[..end]
    }

    /// Everything after the frontmatter, up to the end of the file.
    pub fn body(&self) -> &'a str {
        &self.text[self.body.unwrap_or(self.text.len())..]
    }

    /// Where the body starts in the file, or nothing if the frontmatter never ends.
    pub fn body_start(&self) -> Option<usize> {
        self.body
    }

    /// Reads every field in the order of the file, or explains the first mistake.
    pub fn fields(&self) -> Result<Vec<Field>, Mistake> {
        for (index, line) in self.yaml().lines().enumerate() {
            if is_conflict(line) {
                return Err(Mistake {
                    line: index + 2,
                    problem: "the frontmatter has a merge conflict.".to_owned(),
                    next_step: "Keep the right lines, and remove those that start with \
                                `<<<<<<<`, `=======` and `>>>>>>>`."
                        .to_owned(),
                });
            }
        }
        if self.body.is_none() {
            return Err(Mistake {
                line: 1,
                problem: "the frontmatter that starts here never ends.".to_owned(),
                next_step: format!("Add a line `{FENCE}` after its last field."),
            });
        }
        if self.yaml.len() > MAX_SIZE {
            return Err(Mistake {
                line: 1,
                problem: format!(
                    "the frontmatter is over {} KiB, which is more than Loadline reads.",
                    MAX_SIZE >> 10
                ),
                next_step: format!("Move text to the body, below the second line `{FENCE}`."),
            });
        }
        Reader::new(self).fields()
    }
}

/// Turns what the parser reports into fields. It keeps a count of what is open
/// rather than call itself, so nothing nested too deeply can use up the stack.
struct Reader<'a> {
    yaml: &'a str,
    /// Where the YAML starts in the file.
    start: usize,
    /// Where each character of the YAML starts, in bytes.
    characters: Vec<usize>,
    /// Where each line of the YAML ends.
    line_ends: Vec<usize>,
    parser: Parser<'a, saphyr_parser::StrInput<'a>>,
    /// The list or group in brackets that is not closed yet.
    open_bracket: Option<usize>,
}

impl<'a> Reader<'a> {
    fn new(document: &Document<'a>) -> Self {
        let yaml = document.yaml();
        Self {
            yaml,
            start: document.yaml.start,
            characters: yaml.char_indices().map(|(start, _)| start).collect(),
            line_ends: yaml.match_indices('\n').map(|(end, _)| end).collect(),
            parser: Parser::new_from_str(yaml),
            open_bracket: None,
        }
    }

    fn fields(mut self) -> Result<Vec<Field>, Mistake> {
        let mut fields = Vec::new();
        let mut has_document = false;
        loop {
            let (event, place) = self.next()?;
            match event {
                Event::StreamEnd => return Ok(fields),
                Event::DocumentStart(_) if has_document => {
                    return Err(Mistake {
                        line: self.line_of(place.start),
                        problem: "a second YAML document starts here.".to_owned(),
                        next_step: "Keep every field in one, without a line `...` or anything \
                                    else after `---`."
                            .to_owned(),
                    });
                }
                Event::DocumentStart(_) => has_document = true,
                Event::MappingStart(..) => self.group(&mut fields)?,
                Event::Scalar(..) | Event::SequenceStart(..) | Event::Alias(_) => {
                    return Err(self.not_a_field(place.start));
                }
                _ => {}
            }
        }
    }

    /// Reads the fields of the top level, after its start.
    fn group(&mut self, fields: &mut Vec<Field>) -> Result<(), Mistake> {
        loop {
            let (event, place) = self.next()?;
            let line = self.line_of(place.start);
            let name = match event {
                Event::MappingEnd => return Ok(()),
                Event::Scalar(name, ..) => Some(name.into_owned()),
                // A list can be a name too, but no field that we know has one.
                other => {
                    self.node(other, place)?;
                    None
                }
            };
            let (event, place) = self.next()?;
            let node = self.node(event, place)?;
            fields.extend(name.map(|name| Field { name, line, node }));
        }
    }

    /// Reads a value, given its first event. A list keeps its items.
    fn node(&mut self, event: Event, place: Range<usize>) -> Result<Node, Mistake> {
        let line = self.line_of(place.start);
        let is_list = matches!(event, Event::SequenceStart(0, None));
        let is_group = matches!(event, Event::MappingStart(0, None));
        if !(is_list || is_group) || self.special(&event, &place).is_some() {
            let value = self.simple(event, place)?;
            return Ok(Node { line, value });
        }
        // A list or group without brackets has no text of its own.
        self.open_bracket = (!place.is_empty()).then_some(place.start);
        let mut items = Vec::new();
        let value = loop {
            let (event, place) = self.next()?;
            match event {
                Event::SequenceEnd | Event::MappingEnd => break Value::List(items),
                event => {
                    let line = self.line_of(place.start);
                    let value = self.simple(event, place)?;
                    if is_list {
                        items.push(Node { line, value });
                    }
                }
            }
        };
        self.open_bracket = None;
        let value = if is_list { value } else { Value::Nested };
        Ok(Node { line, value })
    }

    /// Reads a value without keeping what is in it, if it is a list or group.
    fn simple(&mut self, event: Event, place: Range<usize>) -> Result<Value, Mistake> {
        let special = self.special(&event, &place);
        let value = match event {
            Event::Scalar(text, style, ..) => {
                let comment = (style == ScalarStyle::Plain).then(|| self.comment_after(place.end));
                let comment = comment.flatten();
                if text.is_empty() {
                    Value::Empty { comment }
                } else {
                    let raw = &self.yaml[place.clone()];
                    let end = place.start + end_of_quotes(raw).unwrap_or(raw.len());
                    Value::Text(Text {
                        text: text.into_owned(),
                        line: self.line_of(place.start),
                        place: self.start + place.start..self.start + end,
                        comment,
                    })
                }
            }
            Event::SequenceStart(..) | Event::MappingStart(..) => {
                let mut depth = 1;
                while depth > 0 {
                    match self.next()?.0 {
                        Event::SequenceStart(..) | Event::MappingStart(..) => depth += 1,
                        Event::SequenceEnd | Event::MappingEnd => depth -= 1,
                        _ => {}
                    }
                }
                Value::Nested
            }
            _ => Value::Nested,
        };
        Ok(special.map_or(value, Value::Special))
    }

    /// The character that gives a value a meaning beyond its text, if it has one.
    fn special(&self, event: &Event, place: &Range<usize>) -> Option<char> {
        let has_tag_or_anchor = match event {
            Event::Alias(_) => return Some('*'),
            Event::Scalar(_, _, anchor, tag)
            | Event::SequenceStart(anchor, tag)
            | Event::MappingStart(anchor, tag) => (*anchor > 0, tag.is_some()),
            _ => return None,
        };
        match (has_tag_or_anchor, self.yaml[place.start..].chars().next()) {
            ((false, false), _) => None,
            (_, Some(first @ ('&' | '!'))) => Some(first),
            ((true, _), _) => Some('&'),
            _ => Some('!'),
        }
    }

    /// The next event, with its place in the YAML in bytes.
    fn next(&mut self) -> Result<(Event<'a>, Range<usize>), Mistake> {
        match self.parser.next_event() {
            Some(Ok((event, span))) => {
                let start = self.byte(span.start.index());
                Ok((event, start..self.byte(span.end.index()).max(start)))
            }
            Some(Err(error)) => Err(self.explain(&error)),
            // It has given the end already, so this never happens.
            None => Ok((Event::StreamEnd, self.yaml.len()..self.yaml.len())),
        }
    }

    fn byte(&self, character: usize) -> usize {
        let start = self.characters.get(character);
        start.copied().unwrap_or(self.yaml.len())
    }

    /// The line of the file that holds this byte of the YAML. The first is `---`.
    fn line_of(&self, position: usize) -> usize {
        self.line_ends.partition_point(|&end| end < position) + 2
    }

    /// The comment after a value that ends here, on the same line.
    fn comment_after(&self, position: usize) -> Option<String> {
        // The place of an empty value is before the colon or hyphen.
        let rest = self.yaml[position..].trim_start_matches([':', '-']);
        let rest = rest.trim_start_matches(|next: char| next.is_whitespace() && next != '\n');
        // Looking for the end of the line comes last, because one long line may have
        // thousands of values.
        let comment = rest.starts_with('#').then(|| rest.lines().next())?;
        comment.map(|comment| comment.trim_end().to_owned())
    }

    fn not_a_field(&self, position: usize) -> Mistake {
        let line = self.line_of(position);
        let text = self.yaml.lines().nth(line - 2).unwrap_or_default();
        Mistake {
            line,
            problem: format!("`{}` is not a field.", excerpt(text.trim())),
            next_step: format!(
                "Write each field as a name, a colon, a space and a value, such as \
                 `status: open`. If the frontmatter should end before this line, put a line \
                 `{FENCE}` there."
            ),
        }
    }

    /// Explains why the YAML is not valid. The parser's own words are about YAML's
    /// grammar, and its place may be after the mistake, so this looks for the usual
    /// mistakes first.
    fn explain(&self, error: &ScanError) -> Mistake {
        let lines: Vec<_> = self.yaml.lines().collect();
        let position = self.byte(error.marker().index());
        let mut index = (self.line_of(position) - 2).min(lines.len().saturating_sub(1));
        // At the end of the text, there may be only empty lines before it.
        while index > 0 && lines[index].trim().is_empty() {
            index -= 1;
        }
        let mistake = |index: usize, problem: String, next_step: String| Mistake {
            line: index + 2,
            problem,
            next_step,
        };

        let has_tab = |line: &&str| {
            let indent = line.len() - line.trim_start().len();
            line[..indent].contains('\t')
        };
        if error.info().contains("tab")
            && let Some(offset) = lines[index..].iter().position(has_tab)
        {
            return mistake(
                index + offset,
                "this line starts with a tab, which YAML does not allow here.".to_owned(),
                "Use spaces.".to_owned(),
            );
        }
        // The lines after an open bracket need not be fields.
        let open_index = self.open_bracket.map(|start| self.line_of(start) - 2);
        let before = &lines[..=open_index.unwrap_or(index)];
        if let Some(index) = before.iter().position(|line| !may_be_valid(line)) {
            let start = index
                .checked_sub(1)
                .map_or(0, |last| self.line_ends[last] + 1);
            return self.not_a_field(start);
        }
        if error.info().contains("unprintable") {
            return mistake(
                index,
                "this line has a control character, which YAML does not allow.".to_owned(),
                "Remove it.".to_owned(),
            );
        }
        // The parser stops at the next line that does not fit in the brackets.
        index = open_index.unwrap_or(index);

        let value = value_of(lines[index]);
        if let Some(what) = starts_list(value, open_index.is_some()) {
            return mistake(
                index,
                format!("the {what} that starts here is not valid YAML."),
                "Put quotes around each item, a comma between items and a closing bracket after \
                 the last one."
                    .to_owned(),
            );
        }
        let shown = excerpt(value);
        let quoted = if shown == value {
            format!("Put quotes around it: `{}`.", quote(value))
        } else {
            "Put quotes around it.".to_owned()
        };
        match value.chars().next() {
            Some(quote @ ('"' | '\'')) => mistake(
                index,
                format!("the text that starts with {quote} is not valid YAML."),
                "End it with the same quote, with nothing after it. Inside single quotes, write \
                 '' for each single quote. Inside double quotes, write \\\" for each double \
                 quote and \\\\ for each backslash."
                    .to_owned(),
            ),
            Some('[' | '{') if value.ends_with([']', '}']) => mistake(
                index,
                format!("the list or group `{shown}` is not valid YAML."),
                "Put quotes around each item and a comma between items, as in `[\"src/**\", \
                 \"docs/*.md\"]`. If it is not a list, put quotes around the whole value."
                    .to_owned(),
            ),
            Some(bracket @ ('[' | '{')) => mistake(
                index,
                format!("`{shown}` starts with `{bracket}`, so YAML reads it as a list or group."),
                format!("{quoted} If it is a list, close the bracket after its last item."),
            ),
            Some(first) if "*&!%@`|>?-,]}".contains(first) => mistake(
                index,
                format!("`{shown}` starts with `{first}`, which has a special meaning in YAML."),
                quoted,
            ),
            _ if value.contains(": ") || value.ends_with(':') => mistake(
                index,
                format!("`{shown}` has a colon in it, so YAML takes part of it for a name."),
                quoted,
            ),
            _ => mistake(
                index,
                format!("this is not valid YAML: {}.", excerpt(error.info())),
                "Check the spaces at the start of this line and the one before it, and put quotes \
                 around text with characters other than letters and digits."
                    .to_owned(),
            ),
        }
    }
}

/// Where text in quotes ends, or nothing if it has none. The parser includes any
/// spaces and comment after it.
fn end_of_quotes(raw: &str) -> Option<usize> {
    let quote = raw
        .chars()
        .next()
        .filter(|first| ['"', '\''].contains(first))?;
    let mut characters = raw.char_indices().skip(1).peekable();
    while let Some((position, character)) = characters.next() {
        if character == '\\' && quote == '"' {
            characters.next();
        } else if character == quote {
            // Two single quotes stand for one.
            let is_pair =
                quote == '\'' && characters.peek().is_some_and(|&(_, next)| next == quote);
            if !is_pair {
                return Some(position + 1);
            }
            characters.next();
        }
    }
    None
}

/// Whether a line can be part of valid frontmatter, going only by its start. One
/// that is not indented must have a name and a colon.
fn may_be_valid(line: &str) -> bool {
    let line = line.trim_end();
    line.starts_with(|first: char| first.is_whitespace() || "#-?%.\"'[]{}&!*".contains(first))
        || line.is_empty()
        || line.ends_with(':')
        || [": ", ":\t"].iter().any(|colon| line.contains(colon))
}

/// What a value seems to be the first line of, if that is a list or group over
/// several lines rather than text that happens to start with a bracket.
fn starts_list(value: &str, is_open: bool) -> Option<&'static str> {
    let what = match value.chars().next()? {
        '[' => "list",
        '{' => "group",
        _ => return None,
    };
    let rest = value[1..].trim_start();
    let is_alone = rest.is_empty() || rest.starts_with('#');
    let has_item =
        rest.ends_with(',') || rest.starts_with(['"', '\'']) && !rest.ends_with([']', '}']);
    (is_alone || is_open && has_item).then_some(what)
}

/// The value in a line such as `title: Text` or `- Text`, or the whole of any
/// other line.
fn value_of(line: &str) -> &str {
    let mut value = line.trim();
    while let Some(item) = value.strip_prefix("- ") {
        value = item.trim_start();
    }
    // A colon after any of these is not the end of a name.
    if value.starts_with(['"', '\'', '[', '{']) {
        return value;
    }
    value
        .split_once(": ")
        .map_or(value, |(_, value)| value.trim())
}

#[cfg(test)]
mod tests;
