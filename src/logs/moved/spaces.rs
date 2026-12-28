//! Finds the white space that a text needs once it is a record, so that Prettier leaves
//! the record as it is if it had nothing against the log (D-055).

use std::iter;
use std::ops::Range;

use super::{Changes, Edits};
use crate::markdown::{Blocks, Kind};

/// The fewest dashes that Prettier writes below the head of a column.
const NARROWEST: usize = 3;

/// Adds to the changes that move a text those that its white space needs then. Nothing if
/// it needs none. `is_item` says that the text was in an item of a list, whose indent it has
/// lost.
pub fn fit(text: &str, is_item: bool, changes: &Changes) -> Option<Changes> {
    // Most texts are not worth reading again.
    let may_join = !changes.added.is_empty() && text.contains("]:");
    let may_widen = !changes.edits.is_empty() && text.contains('|');
    if !(is_item || may_join || may_widen) {
        return None;
    }
    let blocks = Blocks::of(text)?;
    let mut new = changes.clone();
    if is_item {
        new.edits.extend(blank_lines(text, &blocks));
    }
    for table in &blocks.tables {
        let edits = align(text, table.clone(), &changes.edits);
        new.edits.extend(edits.unwrap_or_default());
    }
    let next = if changes.is_first {
        blocks.outermost.first()
    } else {
        blocks.outermost.last()
    };
    let is_next = next.is_some_and(|(kind, _)| *kind == Kind::Definitions);
    new.is_joined = is_next && !changes.added.is_empty();
    (new != *changes).then_some(new)
}

/// What puts a blank line between two blocks that have none. In an item, Prettier wants none
/// there, but elsewhere it does, except between those that it keeps together everywhere.
fn blank_lines(text: &str, blocks: &Blocks) -> impl Iterator<Item = (usize, (usize, String))> {
    blocks.outermost.windows(2).filter_map(|own| {
        let [(before, above), (kind, below)] = own else {
            return None;
        };
        let is_together = *kind == Kind::Html && matches!(before, Kind::Html | Kind::Paragraph)
            || *before == Kind::Html && is_ignore(&text[above.clone()]);
        let between = &text[above.end..below.start];
        let start = between.find(['\n', '\r'])?;
        let line_end = if between[start..].starts_with("\r\n") {
            "\r\n"
        } else {
            &between[start..=start]
        };
        let place = above.end + start + line_end.len();
        let has_blank = text[place..below.start].contains(['\n', '\r']);
        (!is_together && !has_blank).then(|| (place, (place, line_end.to_owned())))
    })
}

/// Whether this is the comment that keeps Prettier away from the next block.
fn is_ignore(html: &str) -> bool {
    let own = html.strip_prefix("<!--");
    let own = own.and_then(|own| own.strip_suffix("-->"));
    own.is_some_and(|own| own.trim() == "prettier-ignore")
}

/// A cell of a table that is aligned as Prettier does it.
struct Cell {
    /// All between the space after a bar and the space before the next.
    range: Range<usize>,
    /// The same without the spaces that align it.
    inner: Range<usize>,
    /// How many columns of the screen that takes, now and after the changes.
    width: usize,
    new_width: usize,
}

/// What the line below the head of a table says about a column.
struct Column {
    range: Range<usize>,
    /// Whether there is a colon at its start and at its end.
    colons: (bool, bool),
}

/// Aligns a table again if something in it is changed. Nothing if it was not aligned, or
/// if it is not certain how wide something is.
fn align(text: &str, table: Range<usize>, changed: &Edits) -> Option<Edits> {
    changed.range(table.clone()).next()?;
    let mut rows = rows(text, table)?.into_iter();
    let head = rows.next()?;
    let columns = rows.next()?.into_iter().map(|own| Column::new(text, own));
    let columns: Vec<_> = columns.collect::<Option<_>>()?;
    // The cells of each column, of which a row may lack the last ones.
    let mut cells: Vec<Vec<Cell>> = columns.iter().map(|_| Vec::new()).collect();
    for row in iter::once(head).chain(rows) {
        // Any more than the head has are not shown, and nothing in them is changed.
        for ((column, cells), own) in columns.iter().zip(&mut cells).zip(row) {
            cells.push(column.cell(text, own, changed)?);
        }
    }

    let mut edits = Edits::new();
    let mut replace = |range: Range<usize>, new: String| {
        if text[range.clone()] != new {
            edits.insert(range.start, (range.end, new));
        }
    };
    for (column, cells) in columns.into_iter().zip(cells) {
        let widest = |width: fn(&Cell) -> usize| {
            let all = cells.iter().map(width);
            all.fold(NARROWEST, usize::max)
        };
        if column.range.len() != widest(|own| own.width) {
            return None;
        }
        let width = widest(|own| own.new_width);
        for own in cells {
            let spaces = width - own.new_width;
            let before = match own.inner.is_empty() {
                true => 0,
                false => column.spaces_before(spaces),
            };
            replace(own.range.start..own.inner.start, " ".repeat(before));
            replace(own.inner.end..own.range.end, " ".repeat(spaces - before));
        }
        replace(column.range.clone(), column.dashes(width));
    }
    Some(edits)
}

/// The cells of each row, without the bars and the one space next to each. Nothing if a row
/// is written in another way.
fn rows(text: &str, table: Range<usize>) -> Option<Vec<Vec<Range<usize>>>> {
    let mut rows = Vec::new();
    let mut end = table.start;
    for line in text[table].split(['\n', '\r']) {
        let start = end;
        end += line.len() + 1;
        if line.is_empty() {
            continue;
        }
        let first = line.find('|')?;
        // In a quote or a list, every line starts with something.
        if !line[..first].chars().all(|own| "> \t".contains(own)) {
            return None;
        }
        let mut bars = line.match_indices('|').map(|(bar, _)| bar);
        let mut cell = bars.next()? + 1;
        let mut row = Vec::new();
        for bar in bars {
            let before = &line[cell..bar];
            match before.len() - before.trim_end_matches('\\').len() {
                0 => {}
                1 => continue,
                // Not everything reads these in the same way.
                _ => return None,
            }
            let inner = before.strip_prefix(' ')?.strip_suffix(' ')?;
            let own = start + cell + 1;
            row.push(own..own + inner.len());
            cell = bar + 1;
        }
        if cell < line.len() {
            return None;
        }
        rows.push(row);
    }
    Some(rows)
}

impl Column {
    fn new(text: &str, range: Range<usize>) -> Option<Self> {
        let own = &text[range.clone()];
        let colons = (own.starts_with(':'), own.ends_with(':'));
        let column = Self { range, colons };
        (own.len() >= NARROWEST && own == column.dashes(own.len())).then_some(column)
    }

    fn dashes(&self, width: usize) -> String {
        let end = |has_colon| if has_colon { ":" } else { "-" };
        let (first, last) = self.colons;
        format!("{}{}{}", end(first), "-".repeat(width - 2), end(last))
    }

    /// How many of the spaces that align a cell come before its text.
    fn spaces_before(&self, spaces: usize) -> usize {
        match self.colons {
            (true, true) => spaces / 2,
            (false, true) => spaces,
            _ => 0,
        }
    }

    /// Reads a cell, or nothing if it is not aligned. As it is as wide as the dashes, the
    /// spaces in it show how wide the rest is, whatever the letters are.
    fn cell(&self, text: &str, range: Range<usize>, changed: &Edits) -> Option<Cell> {
        let own = &text[range.clone()];
        let inner = own.trim_matches(' ');
        let before = own.len() - own.trim_start_matches(' ').len();
        let spaces = own.len() - inner.len();
        let width = self.range.len().checked_sub(spaces)?;
        if inner.is_empty() {
            let inner = range.start..range.start;
            return (width == 0).then_some(Cell {
                range,
                inner,
                width,
                new_width: 0,
            });
        }
        let letters = inner.chars().count();
        let is_right = if inner.is_ascii() {
            width == letters && !inner.contains(|own: char| own.is_ascii_control())
        } else {
            (ascii_in(inner)..=2 * letters).contains(&width)
        };
        if !is_right || before != self.spaces_before(spaces) {
            return None;
        }
        let start = range.start + before;
        let inner = start..start + inner.len();
        let mut new_width = width;
        for (&place, (end, new)) in changed.range(inner.clone()) {
            let old = &text[place..*end];
            // How wide other letters are is not known here.
            if !others_in(old).eq(others_in(new)) {
                return None;
            }
            new_width = (new_width + ascii_in(new)).checked_sub(ascii_in(old))?;
        }
        Some(Cell {
            range,
            inner,
            width,
            new_width,
        })
    }
}

fn ascii_in(text: &str) -> usize {
    text.bytes().filter(u8::is_ascii).count()
}

/// The parts of a text between its ASCII letters.
fn others_in(text: &str) -> impl Iterator<Item = &str> {
    let all = text.split(|own: char| own.is_ascii());
    all.filter(|own| !own.is_empty())
}
