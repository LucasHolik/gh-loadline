//! Finds the new names of files that are gone. Nothing records a rename, so each is a
//! guess, and nobody is told of one unless a wrong one would be a rare coincidence.

use std::collections::{HashMap, HashSet};
use std::ffi::OsStr;
use std::path::Path;

use crate::config::{Config, RecordType};
use crate::entry;
use crate::next_id::digits_at_start;
use crate::repo::FilePath;

/// A file is about as large as an entry if it has no more than 5% more or less, which is
/// one token in this many. Links that lead to other folders change it by less.
const TOLERANCE: usize = 20;

/// A file that has an entry in the baseline, but is not there.
pub struct Gone<'a> {
    pub path: &'a FilePath,
    /// The size in its entry.
    pub tokens: usize,
}

/// A file that is over its limit and has no entry.
pub struct New {
    pub path: FilePath,
    pub tokens: usize,
    pub limit: usize,
}

/// What a file that is gone and a new one can have in common, the best sign first. Two
/// files are only compared if both have it.
#[derive(Clone, Copy)]
enum Sign {
    /// The last names of their paths, as many as this. A folder that got another name
    /// has many files that are gone, so more than the name of the file counts.
    Names(usize),
    /// What follows the ID in the name of a record, which was renumbered. That is done if
    /// two have one ID, so it comes before the ID, which the other one still has.
    AfterId,
    /// The ID of a record, which got another title.
    Id,
    /// Only what sort of file it is, so all depends on the size.
    Sort,
}

/// How the sizes of two files with the same sign have to compare.
#[derive(Clone, Copy)]
enum Size {
    /// Each is the only one that is about as large as the other.
    Alike,
    /// Each is the only one left, and the new one is no larger than the entry.
    NoLarger,
    /// Each is the only one left.
    Any,
}

/// The grounds to take two files for the same one, the strongest first (D-041). Files get
/// shorter while their entries stay, so one that is no larger than the entry needs less
/// than one that is.
const GROUNDS: [(Size, &[Sign]); 4] = [
    (
        Size::Alike,
        &[
            Sign::Names(3),
            Sign::Names(2),
            Sign::Names(1),
            Sign::AfterId,
            Sign::Id,
        ],
    ),
    (Size::NoLarger, &ENOUGH),
    (Size::Alike, &[Sign::Sort]),
    (Size::Any, &ENOUGH),
];

/// The signs that are enough even if the sizes differ.
const ENOUGH: [Sign; 4] = [Sign::Names(3), Sign::Names(2), Sign::Names(1), Sign::Id];

/// The value of a sign for one file. Entry files are measured with their imports, so
/// they have nothing in common with others.
#[derive(PartialEq, Eq, Hash)]
enum Value<'a> {
    Names { last: &'a Path, is_entry: bool },
    Id(&'a str, &'a str),
    AfterId(&'a str, &'a str),
    Sort { ending: &'a OsStr, is_entry: bool },
}

/// The files with one value, as their sizes and positions.
#[derive(Default)]
struct Group {
    gone: Vec<(usize, usize)>,
    new: Vec<(usize, usize)>,
}

/// For each file that is gone, the position of the one in `new` that it probably is
/// now, if any. No two get the same.
///
/// If several could be meant, only the sizes can tell. What counts more is in `GROUNDS`.
pub fn find(config: &Config, gone: &[Gone], new: &[New]) -> Vec<Option<usize>> {
    let types = config.record_types();
    let mut found = vec![None; gone.len()];
    let mut is_taken = vec![false; new.len()];
    let grounds = GROUNDS.iter();
    let grounds = grounds.flat_map(|&(size, signs)| signs.iter().map(move |&own| (size, own)));
    for (size, sign) in grounds {
        let mut groups: HashMap<Value, Group> = HashMap::new();
        for (position, own) in new.iter().enumerate() {
            if !is_taken[position]
                && let Some(value) = sign.of(&own.path, types)
            {
                let group = groups.entry(value).or_default();
                group.new.push((own.tokens, position));
            }
        }
        for (position, own) in gone.iter().enumerate() {
            if found[position].is_none() {
                let value = sign.of(own.path, types);
                if let Some(group) = value.and_then(|value| groups.get_mut(&value)) {
                    group.gone.push((own.tokens, position));
                }
            }
        }
        for group in groups.into_values() {
            for (old, now) in group.pairs(size) {
                found[old] = Some(now);
                is_taken[now] = true;
            }
        }
    }
    // An entry no greater than the limit would allow it nothing.
    let is_useful = |old: usize, now: &usize| gone[old].tokens > new[*now].limit;
    let found = found.into_iter().enumerate();
    found
        .map(|(old, now)| now.filter(|now| is_useful(old, now)))
        .collect()
}

impl Sign {
    fn of<'a>(self, path: &'a FilePath, types: &'a [RecordType]) -> Option<Value<'a>> {
        let is_entry = entry::is_entry(path);
        let path = path.as_ref();
        let name = path.file_name()?;
        // The prefix, the digits and the rest.
        let id = || {
            let name = name.to_str()?;
            types.iter().find_map(|own| {
                let digits = digits_at_start(name, &own.prefix)?;
                let rest = &name[own.prefix.len() + 1 + digits.len()..];
                Some((own.prefix.as_str(), digits, rest))
            })
        };
        match self {
            Self::Names(number) => {
                let above = path.ancestors().nth(number);
                let last = above.and_then(|above| path.strip_prefix(above).ok());
                Some(Value::Names {
                    last: last.unwrap_or(path),
                    is_entry,
                })
            }
            Self::Id => id().map(|(prefix, digits, _)| Value::Id(prefix, digits)),
            Self::AfterId => id()
                .filter(|(_, _, rest)| rest.starts_with('-'))
                .map(|(prefix, _, rest)| Value::AfterId(prefix, rest)),
            // Two records with different IDs are two records, and one is no other file.
            Self::Sort if id().is_some() || is_in_a_folder_of(types, path) => None,
            Self::Sort => Some(Value::Sort {
                ending: path.extension().unwrap_or_default(),
                is_entry,
            }),
        }
    }
}

fn is_in_a_folder_of(types: &[RecordType], path: &Path) -> bool {
    types.iter().any(|own| path.starts_with(&own.folder))
}

impl Group {
    /// Pairs of a file that is gone and a new one.
    fn pairs(mut self, size: Size) -> Vec<(usize, usize)> {
        if let Size::Alike = size {
            self.gone.sort_unstable();
            self.new.sort_unstable();
            // Two that have the same size to the token come before all others.
            let mut pairs = self.take_pairs(|_| 0);
            pairs.extend(self.take_pairs(|tokens| tokens / TOLERANCE));
            return pairs;
        }
        match (&*self.gone, &*self.new) {
            (&[(entry, old)], &[(tokens, now)]) if matches!(size, Size::Any) || tokens <= entry => {
                vec![(old, now)]
            }
            _ => Vec::new(),
        }
    }

    /// Takes out those in which each is the only one that is about as large as the other.
    fn take_pairs(&mut self, tolerance: impl Fn(usize) -> usize) -> Vec<(usize, usize)> {
        let least = |tokens: usize| tokens - tolerance(tokens);
        let most = |tokens: usize| tokens.saturating_add(tolerance(tokens));
        let pairs = self.gone.iter().filter_map(|&(tokens, old)| {
            let start = self.new.partition_point(|&(own, _)| own < least(tokens));
            let end = self.new.partition_point(|&(own, _)| own <= most(tokens));
            let &[(size, now)] = self.new.get(start..end)? else {
                return None;
            };
            let start = self.gone.partition_point(|&(own, _)| most(own) < size);
            let end = self.gone.partition_point(|&(own, _)| least(own) <= size);
            (end - start == 1).then_some((old, now))
        });
        let pairs: Vec<_> = pairs.collect();
        let (old, now): (HashSet<_>, HashSet<_>) = pairs.iter().copied().unzip();
        self.gone.retain(|(_, own)| !old.contains(own));
        self.new.retain(|(_, own)| !now.contains(own));
        pairs
    }
}
