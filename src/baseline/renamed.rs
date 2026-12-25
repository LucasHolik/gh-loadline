//! Finds the new names of files that are gone. Nothing records a rename, so each is a
//! guess, and nobody is told of one unless a wrong one would be a rare coincidence.

use std::collections::{HashMap, HashSet};
use std::ffi::OsStr;
use std::path::Path;

use crate::config::{Config, RecordType};
use crate::entry;
use crate::next_id::digits_at_start;
use crate::records::Records;
use crate::repo::FilePath;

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
    /// The ID of a record, which got another title.
    Id,
    /// What follows the ID in the name of a record, which was renumbered.
    AfterId,
    /// Nothing but the size, for two files of the same sort.
    Size,
}

const SIGNS: [Sign; 6] = [
    Sign::Names(3),
    Sign::Names(2),
    Sign::Names(1),
    Sign::Id,
    Sign::AfterId,
    Sign::Size,
];

/// The value of a sign for one file. Entry files are measured with their imports, so
/// they have nothing in common with others.
#[derive(PartialEq, Eq, Hash)]
enum Value<'a> {
    Names { last: &'a Path, is_entry: bool },
    Id(&'a str, &'a str),
    AfterId(&'a str, &'a str),
    Size { ending: &'a OsStr, is_entry: bool },
}

/// The files with one value, as their sizes and positions, the smallest first.
#[derive(Default)]
struct Group {
    gone: Vec<(usize, usize)>,
    new: Vec<(usize, usize)>,
}

/// For each file that is gone, the position of the one in `new` that it probably is
/// now, if any. No two get the same.
///
/// If several could be meant, only the sizes can tell, and then each has to be the only
/// one that is about as large as the other. A file that has the same name or ID, and is
/// the only one left, may have any size: files get shorter while their entries stay.
pub fn find(config: &Config, records: &Records, gone: &[Gone], new: &[New]) -> Vec<Option<usize>> {
    let types = config.record_types();
    let mut found = vec![None; gone.len()];
    let mut is_taken = vec![false; new.len()];
    for sign in SIGNS {
        let mut groups: HashMap<Value, Group> = HashMap::new();
        for (position, own) in new.iter().enumerate() {
            // This one is a record, whatever its name is.
            let is_other = matches!(sign, Sign::Size) && records.is_measured(&own.path);
            if !is_taken[position]
                && !is_other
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
            for (old, now) in group.pairs(sign) {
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
            // Two records with different IDs are two records.
            Self::Size if id().is_some() || is_in_a_folder_of(types, path) => None,
            Self::Size => Some(Value::Size {
                ending: path.extension().unwrap_or_default(),
                is_entry,
            }),
        }
    }

    /// Whether it is enough without the size.
    fn is_enough(self) -> bool {
        matches!(self, Self::Names(_) | Self::Id)
    }

    /// How much larger or smaller a file may be to count as about as large.
    fn tolerance(self, tokens: usize) -> usize {
        match self {
            Self::Size => tokens / 20,
            _ => tokens / 10,
        }
    }
}

fn is_in_a_folder_of(types: &[RecordType], path: &Path) -> bool {
    types.iter().any(|own| path.starts_with(&own.folder))
}

impl Group {
    /// Pairs of a file that is gone and a new one.
    fn pairs(mut self, sign: Sign) -> Vec<(usize, usize)> {
        self.gone.sort_unstable();
        self.new.sort_unstable();
        // Two that have the same size to the token come before all others.
        let mut pairs = self.take_pairs(|_| 0);
        pairs.extend(self.take_pairs(|tokens| sign.tolerance(tokens)));
        if let (true, &[(_, old)], &[(_, now)]) = (sign.is_enough(), &*self.gone, &*self.new) {
            pairs.push((old, now));
        }
        pairs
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
