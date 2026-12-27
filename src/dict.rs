//! The word list, and which words count as forms of which others.
//!
//! `data/words.tsv` is built ahead of time by `tools/build_word_forms.py`.

use std::collections::HashMap;
use std::ops::RangeInclusive;
use std::sync::OnceLock;

/// How many of each letter A to Z.
pub type Counts = [u8; 26];

pub fn counts(word: &str) -> Counts {
    let mut c = [0; 26];
    for b in word.bytes().filter(u8::is_ascii_lowercase) {
        c[(b - b'a') as usize] += 1;
    }
    c
}

/// The letters themselves, in order.
pub fn letters(c: &Counts) -> impl Iterator<Item = char> + '_ {
    c.iter().enumerate().flat_map(|(i, &n)| std::iter::repeat((b'a' + i as u8) as char).take(n as usize))
}

/// True when every letter of `small` is available in `big`.
pub fn fits(small: &Counts, big: &Counts) -> bool {
    small.iter().zip(big).all(|(s, b)| s <= b)
}

/// A word's letter counts and then its length, padded so that the compiler can compare them all at once.
type Row = [u8; 32];

fn row(c: &Counts, len: usize) -> Row {
    let mut row = [0; 32];
    row[..26].copy_from_slice(c);
    row[26] = len.min(255) as u8;
    row
}

/// `fits`, without stopping early.
fn row_fits(small: &Row, big: &Row) -> bool {
    small.iter().zip(big).fold(true, |ok, (s, b)| ok & (s <= b))
}

/// Which words are too close to a word to steal it. Roughly strictest first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FormRule {
    /// CARE blocks CARES, CARED, CAREFUL and UNCARING: anything with the same root.
    Root,
    /// CARE blocks CARES and CARED only.
    Inflections,
    /// CARE blocks CARES only, and PRINCES blocks PRINCESS: the same word with an S on the end,
    /// whatever it means.
    SHook,
    /// CARE blocks nothing.
    Unrestricted,
}

pub struct Entry {
    pub text: Box<str>,
    pub counts: Counts,
    /// Zipf frequency times ten: 0 is very rare, 70 is "the". Rude words count as rare.
    pub frequency: u8,
    inflections: Box<[Box<str>]>,
    relatives: Box<[Box<str>]>,
}

pub struct Dictionary {
    entries: Vec<Entry>,
    index: HashMap<Box<str>, u32>,
    /// Filled in when first needed.
    by_frequency: OnceLock<ByFrequency>,
}

/// Every word, most common first, then in the order of the list. Laid out so that a search can rule
/// out most words without touching their entries.
struct ByFrequency {
    rows: Vec<Row>,
    /// Positions in `Dictionary::entries`.
    entries: Vec<u32>,
}

/// Used only for words in a custom list that the prepared data doesn't know.
const ENDINGS: &[&str] = &["s", "es", "d", "ed", "r", "er", "ing", "ly", "y", "ness", "less", "ful"];

impl Dictionary {
    pub fn embedded() -> Self {
        let mut dict = Self::parse(include_str!("../data/words.tsv"));
        // Anyone may call these, but bots, hints and the like only bring up words that people know.
        for word in include_str!("../data/impolite.txt").split_whitespace() {
            if let Some(&i) = dict.index.get(word) {
                dict.entries[i as usize].frequency = 1;
            }
        }
        dict
    }

    pub fn parse(tsv: &str) -> Self {
        let list = |s: Option<&str>| -> Box<[Box<str>]> {
            s.unwrap_or("").split(',').filter(|w| !w.is_empty()).map(Into::into).collect()
        };
        let mut entries = Vec::with_capacity(180_000);
        for line in tsv.lines() {
            let mut f = line.split('\t');
            let Some(text) = f.next().filter(|w| !w.is_empty()) else { continue };
            entries.push(Entry {
                text: text.into(),
                counts: counts(text),
                frequency: f.next().and_then(|n| n.parse().ok()).unwrap_or(0),
                inflections: list(f.next()),
                relatives: list(f.next()),
            });
        }
        Self::from_entries(entries)
    }

    fn from_entries(entries: Vec<Entry>) -> Self {
        let index = entries.iter().enumerate().map(|(i, e)| (e.text.clone(), i as u32)).collect();
        Self { entries, index, by_frequency: OnceLock::new() }
    }

    /// Swap in another word list (one word per line), keeping what we know about shared words.
    pub fn with_word_list(self, list: &str) -> Self {
        let mut wanted: std::collections::BTreeSet<String> = list
            .lines()
            .map(|l| l.trim().to_ascii_lowercase())
            .filter(|w| w.len() >= 3 && w.bytes().all(|b| b.is_ascii_lowercase()))
            .collect();
        let mut entries: Vec<Entry> =
            self.entries.into_iter().filter(|e| wanted.remove(&*e.text)).collect();
        entries.extend(wanted.into_iter().map(|w| Entry {
            counts: counts(&w),
            text: w.into(),
            frequency: 0,
            inflections: Box::new([]),
            relatives: Box::new([]),
        }));
        Self::from_entries(entries)
    }

    pub fn get(&self, word: &str) -> Option<&Entry> {
        self.index.get(word).map(|&i| &self.entries[i as usize])
    }

    pub fn contains(&self, word: &str) -> bool {
        self.index.contains_key(word)
    }

    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    /// Words of these lengths and at least this common that contain all of `least` and nothing beyond
    /// `most`, in the order of the list.
    pub fn between(&self, least: &Counts, most: &Counts, len: RangeInclusive<usize>, frequency: u8) -> impl Iterator<Item = &Entry> {
        // Often there are thousands, and ticking them off is quicker than sorting.
        let mut found = vec![0u64; self.entries.len().div_ceil(64)];
        for (i, ok) in self.positions(least, most, len, frequency) {
            found[i as usize / 64] |= (ok as u64) << (i % 64);
        }
        found.into_iter().zip(self.entries.chunks(64)).flat_map(|(mut bits, entries)| {
            std::iter::from_fn(move || {
                let next = (bits != 0).then(|| &entries[bits.trailing_zeros() as usize]);
                bits &= bits.wrapping_sub(1);
                next
            })
        })
    }

    /// The same words, most common first. Equally common ones are in the order of the list.
    pub fn commonest_between(&self, least: &Counts, most: &Counts, len: RangeInclusive<usize>, frequency: u8) -> impl Iterator<Item = &Entry> {
        self.positions(least, most, len, frequency).filter(|x| x.1).map(|(i, _)| &self.entries[i as usize])
    }

    fn positions(&self, least: &Counts, most: &Counts, len: RangeInclusive<usize>, frequency: u8) -> impl Iterator<Item = (u32, bool)> + '_ {
        let all = self.by_frequency.get_or_init(|| {
            let mut entries: Vec<u32> = (0..self.entries.len() as u32).collect();
            entries.sort_by_key(|&i| std::cmp::Reverse(self.entries[i as usize].frequency));
            let sorted = || entries.iter().map(|&i| &self.entries[i as usize]);
            ByFrequency {
                rows: sorted().map(|e| row(&e.counts, e.text.len())).collect(),
                entries,
            }
        });
        let common = all.entries.partition_point(|&i| self.entries[i as usize].frequency >= frequency);
        let (least, most) = (row(least, *len.start()), row(most, *len.end()));
        let rows = all.rows[..common].iter().zip(&all.entries);
        rows.map(move |(r, &i)| (i, row_fits(&least, r) & row_fits(r, &most)))
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Does `rule` stop `new` from stealing `old`?
    pub fn is_blocked(&self, new: &str, old: &str, rule: FormRule) -> bool {
        match rule {
            FormRule::Root => self.is_derived(new, old),
            FormRule::Inflections => self.is_inflection(new, old),
            FormRule::SHook => new.strip_suffix('s') == Some(old),
            FormRule::Unrestricted => false,
        }
    }

    /// Do these have the same root? Either may come from the other, or both from a third word, like
    /// BAKED and BAKER. For keeping lists varied, so it doesn't depend on the rule for steals.
    pub fn same_root(&self, a: &str, b: &str) -> bool {
        let roots = |w| self.get(w).into_iter().flat_map(|e| e.inflections.iter().chain(&e.relatives));
        self.is_derived(a, b) || self.is_derived(b, a) || roots(a).any(|r| roots(b).any(|s| r == s))
    }

    /// Is `new` made from the same root as `old`, by inflection or otherwise?
    fn is_derived(&self, new: &str, old: &str) -> bool {
        self.is_inflection(new, old) || self.get(new).is_some_and(|e| e.relatives.iter().any(|w| **w == *old))
    }

    /// Is `new` a plural, tense or comparison of `old`, or `old` itself?
    fn is_inflection(&self, new: &str, old: &str) -> bool {
        if new == old {
            return true;
        }
        let Some(e) = self.get(new) else { return false };
        let unknown = e.inflections.is_empty() && e.relatives.is_empty() && e.frequency == 0;
        let looks_like_one = || new.strip_prefix(old).is_some_and(|end| ENDINGS.contains(&end));
        e.inflections.iter().any(|w| **w == *old) || (unknown && looks_like_one())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn searches_agree_with_going_through_the_whole_list() {
        let dict = Dictionary::embedded();
        for (least, most) in [
            ("", "aeinrstl"),
            ("", "aaabbbcccdddeeefffggghhhiiilllmmmnnnooopppqrrrssssttttuuuvwxyz"),
            ("care", "aaccdeeerrssstt"),
            ("sees", "aaeeeeeinnssssst"),
            ("banana", "aaaabbdnnnnsss"),
            ("zzz", "zzz"),
        ] {
            let (least, most) = (counts(least), counts(most));
            for frequency in [0, 1, 28, 45, 90] {
                let ok = |e: &&Entry| (4..=9).contains(&e.text.len()) && e.frequency >= frequency && fits(&least, &e.counts) && fits(&e.counts, &most);
                let mut slow: Vec<&str> = dict.entries().iter().filter(ok).map(|e| &*e.text).collect();
                let fast: Vec<&str> = dict.between(&least, &most, 4..=9, frequency).map(|e| &*e.text).collect();
                assert_eq!(fast, slow);
                slow.sort_by_key(|w| std::cmp::Reverse(dict.get(w).unwrap().frequency));
                let fast: Vec<&str> = dict.commonest_between(&least, &most, 4..=9, frequency).map(|e| &*e.text).collect();
                assert_eq!(fast, slow);
            }
        }
    }
}
