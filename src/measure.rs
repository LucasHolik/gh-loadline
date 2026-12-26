//! How large each file with a limit is, together with what agents load with it.

use std::cmp::Ordering;

use crate::config::{Config, DEFAULT_RECORD_LIMIT, Limit};
use crate::conflicts;
use crate::entry;
use crate::frontmatter;
use crate::imports::{Imports, Load};
use crate::json::Value;
use crate::layout;
use crate::records::Records;
use crate::repo::{FilePath, ReadError, Repo};
use crate::text::{count, thousands};
use crate::tokens;

/// The most tokens in the frontmatter of a record that do not count as growth. This is
/// room for `paths` and another status, but not for text that would grow unseen: there
/// is no other limit to what frontmatter may hold.
pub const MOST_NOT_COUNTED: usize = 250;

/// A file with its size, which includes imports if agents load them with it.
#[derive(Clone)]
pub struct Measured {
    pub path: FilePath,
    pub tokens: usize,
    pub imports: usize,
    pub limit: usize,
    /// The most tokens that the baseline allows it, if it is over its limit and that
    /// is more.
    pub baseline: Option<usize>,
    /// The tokens that are compared with that. See the function `counted`.
    counted: usize,
}

/// The limit of a file. Any in the config, or its defaults, comes before that of all
/// records.
pub fn limit_for(config: &Config, records: &Records, path: &FilePath) -> Option<Limit> {
    config.limit_for(path).or_else(|| records.limit_for(path))
}

/// The limit in tokens that a record will have at a path where there is no file yet,
/// once records are checked.
pub fn limit_for_new_record(config: &Config, path: &FilePath) -> usize {
    let own = config.limit_for_new(path).map(|own| own.tokens);
    own.or(config.record_limit())
        .unwrap_or(DEFAULT_RECORD_LIMIT)
}

/// Whether the baseline has an entry for the path of a new record that does not allow it
/// these contents. An entry no greater than the limit allows nothing.
pub fn outgrows_baseline(config: &Config, path: &FilePath, contents: &str) -> bool {
    let entry = config.baseline().and_then(|own| own.tokens_for(path));
    let body = frontmatter::split(contents).map_or(contents, |own| own.body());
    let tokens = tokens::estimate(contents.as_bytes());
    let counted = without_frontmatter(tokens, tokens - tokens::estimate(body.as_bytes()));
    let limit = limit_for_new_record(config, path);
    entry.is_some_and(|entry| tokens > limit && (entry <= limit || counted > entry))
}

/// Goes through every file that has a limit, in the order of their paths, with that
/// limit in tokens and what agents load along with the file, including itself.
///
/// There is nothing for a binary file that only a glob matched: a key such as
/// `docs/**` is about the documents, not the images among them.
pub fn all(
    repo: &Repo,
    config: &Config,
    records: &Records,
    imports: &mut Imports,
) -> impl Iterator<Item = (FilePath, usize, Result<Option<Load>, ReadError>)> {
    repo.files().iter().filter_map(move |path| {
        let limit = limit_for(config, records, path)?;
        let load = load(repo, records, imports, path, &limit);
        Some((path.clone(), limit.tokens, load))
    })
}

/// Every file that has a limit and whose size is known, in the order of their paths.
pub fn known(repo: &Repo, config: &Config, records: &Records) -> Vec<Measured> {
    let mut imports = Imports::new(repo);
    let files = all(repo, config, records, &mut imports);
    let known = files.filter_map(|(path, limit, load)| {
        let load = load.ok()??;
        let is_known = load.too_large.is_empty();
        is_known.then(|| Measured::new(config, records, path, limit, &load))
    });
    known.collect()
}

/// What agents load along with a file that has this limit, as `all` gives it.
pub fn load(
    repo: &Repo,
    records: &Records,
    imports: &mut Imports,
    path: &FilePath,
    limit: &Limit,
) -> Result<Option<Load>, ReadError> {
    if entry::loads_imports(path) {
        return imports.follow(path).map(Some);
    }
    let load = |tokens, conflict: Option<usize>| {
        Some(Load {
            files: vec![(path.clone(), tokens)],
            not_counted: Vec::new(),
            too_large: Vec::new(),
            conflicts: Vec::from_iter(conflict.map(|line| (path.clone(), line))),
        })
    };
    if let Some(tokens) = records.tokens(path) {
        return Ok(load(tokens, None));
    }
    let contents = match repo.read(path) {
        Ok(contents) if tokens::is_binary(&contents) && !limit.is_exact => return Ok(None),
        Err(ReadError::TooLarge { is_binary, .. }) if is_binary && !limit.is_exact => {
            return Ok(None);
        }
        contents => contents?,
    };
    let conflict = conflicts::first_in(path, &String::from_utf8_lossy(&contents));
    Ok(load(tokens::estimate(&contents), conflict))
}

/// Completes "because", for a repository in which no file has a limit.
pub fn why_nothing(config: &Config) -> String {
    let names = entry::NAMES.join(", ");
    let mut reason = format!("this repository has no {names} or {}", entry::COPILOT_FILE);
    if config.has_file() {
        reason.push_str(", and no text file matches a limit in loadline.toml");
    }
    reason
}

/// The part of a file's size that must not grow, given all of it. The frontmatter of a
/// record does not count, up to `MOST_NOT_COUNTED`, because adding `paths` to it or
/// changing its status must not be a mistake. Agents load the whole of an entry file,
/// whatever it starts with.
pub fn counted(records: &Records, path: &FilePath, tokens: usize) -> usize {
    if entry::is_entry(path) {
        return tokens;
    }
    without_frontmatter(tokens, records.frontmatter_tokens(path))
}

fn without_frontmatter(tokens: usize, frontmatter: usize) -> usize {
    tokens - frontmatter.min(MOST_NOT_COUNTED)
}

impl Measured {
    pub fn new(
        config: &Config,
        records: &Records,
        path: FilePath,
        limit: usize,
        load: &Load,
    ) -> Self {
        let tokens = load.tokens();
        let entry = config.baseline().and_then(|own| own.tokens_for(&path));
        Self {
            counted: counted(records, &path, tokens),
            path,
            tokens,
            imports: load.files.len() - 1,
            limit,
            baseline: entry.filter(|&entry| tokens > limit && entry > limit),
        }
    }

    pub fn is_over(&self) -> bool {
        self.tokens > self.limit
    }

    /// Whether it is larger than the baseline allows. This may be false although
    /// `tokens` is greater, because not all of them count for a record.
    pub fn has_grown(&self) -> bool {
        self.baseline.is_some_and(|most| self.counted > most)
    }

    /// Whether it is over its limit, and the baseline allows that.
    pub fn is_excused(&self) -> bool {
        self.baseline.is_some() && !self.has_grown()
    }

    /// The size that is compared with the baseline, if that is not `tokens`.
    pub fn counted(&self) -> Option<usize> {
        (self.baseline.is_some() && self.counted != self.tokens).then_some(self.counted)
    }

    /// Puts the one that uses more of its limit first. Where the limits are the same,
    /// that is the larger file.
    pub fn compare_share(&self, other: &Self) -> Ordering {
        // This compares the shares without dividing.
        let share = |file: &Self, other: &Self| file.tokens as u128 * other.limit as u128;
        share(other, self).cmp(&share(self, other))
    }

    /// Such as `2,000 tokens with 1 import`.
    pub fn size(&self) -> String {
        self.with_imports(count(self.tokens, "token"))
    }

    /// Such as `2,000 of 4,000 tokens with 1 import`.
    pub fn size_and_limit(&self) -> String {
        let (tokens, limit) = (thousands(self.tokens), count(self.limit, "token"));
        self.with_imports(format!("{tokens} of {limit}"))
    }

    fn with_imports(&self, mut size: String) -> String {
        if self.imports > 0 {
            size.push_str(&format!(" with {}", count(self.imports, "import")));
        }
        size
    }

    pub fn to_json(&self) -> Value {
        let mut fields = vec![
            ("path", layout::path(&self.path)),
            ("tokens", Value::Number(self.tokens)),
            ("limit", Value::Number(self.limit)),
            ("import_count", Value::Number(self.imports)),
        ];
        let baseline = self.baseline.map(Value::Number);
        fields.extend(baseline.map(|tokens| ("baseline", tokens)));
        let counted = self.counted().map(Value::Number);
        fields.extend(counted.map(|tokens| ("counted_tokens", tokens)));
        Value::Object(fields)
    }
}
