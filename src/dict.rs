//! The word list, and which words count as forms of which others.
//!
//! `data/words.tsv` is built ahead of time by `tools/build_word_forms.py`.

use crate::added_words::AddedWords;
use crate::letters::Counts;
use std::collections::HashMap;
use std::ops::RangeInclusive;
use std::sync::{Arc, OnceLock};

/// No game has shorter words than this.
pub const SHORTEST_WORD: usize = 3;
/// How common the words are that players add for a match (see `Entry::frequency`). High enough for every bot
/// and tool to know them.
const EVERYDAY: u8 = 50;

/// A word's letter counts and then its length, padded so that the compiler can compare them all at once.
struct Row([u8; 32]);

impl Row {
    fn new(counts: &Counts, len: usize) -> Self {
        let mut row = [0; 32];
        row[..26].copy_from_slice(counts.as_array());
        row[26] = len.min(255) as u8;
        Self(row)
    }

    /// None of the counts, nor the length, is above the one in `big`.
    fn fits_in(&self, big: &Self) -> bool {
        self.0.iter().zip(&big.0).fold(true, |ok, (s, b)| ok & (s <= b))
    }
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

#[derive(Clone)]
pub struct Entry {
    pub text: Box<str>,
    pub counts: Counts,
    /// Zipf frequency times ten: 0 is very rare, 70 is "the". Rude words count as rare.
    pub frequency: u8,
    forms: Forms,
}

/// What a word is a form of.
#[derive(Clone)]
enum Forms {
    Listed { inflections: Box<[Box<str>]>, relatives: Box<[Box<str>]> },
    /// The prepared data says nothing about this word, so it depends on how it ends.
    Guessed,
}

impl Entry {
    /// A word that the prepared data doesn't have.
    fn unlisted(word: &str, frequency: u8) -> Self {
        Self { text: word.into(), counts: Counts::of(word), frequency, forms: Forms::Guessed }
    }

    /// Every word that the prepared data gives as a root of this one.
    fn listed_roots(&self) -> impl Iterator<Item = &Box<str>> {
        let (inflections, relatives): (&[_], &[_]) = match &self.forms {
            Forms::Listed { inflections, relatives } => (inflections, relatives),
            Forms::Guessed => (&[], &[]),
        };
        inflections.iter().chain(relatives)
    }

    fn is_listed_relative_of(&self, old: &str) -> bool {
        matches!(&self.forms, Forms::Listed { relatives, .. } if relatives.iter().any(|w| **w == *old))
    }
}

/// Words, and what we know about them.
pub struct WordList {
    entries: Vec<Entry>,
    index: HashMap<Box<str>, u32>,
    /// Filled in when first needed.
    by_frequency: OnceLock<ByFrequency>,
}

/// Every word, most common first, then in the order of the list. Laid out so that a search can rule
/// out most words without touching their entries.
struct ByFrequency {
    rows: Vec<Row>,
    /// Positions in `WordList::entries`.
    entries: Vec<u32>,
}

/// What makes a word a form of another, if all we can go by is its spelling.
const ENDINGS: &[&str] = &["s", "es", "d", "ed", "r", "er", "ing", "ly", "y", "ness", "less", "ful"];

impl WordList {
    pub fn embedded() -> Self {
        let mut list = Self::parse(include_str!("../data/words.tsv"));
        // Anyone may call these, but bots, hints and the like only bring up words that people know.
        for word in include_str!("../data/impolite.txt").split_whitespace() {
            if let Some(&i) = list.index.get(word) {
                list.entries[i as usize].frequency = 1;
            }
        }
        list
    }

    pub fn parse(tsv: &str) -> Self {
        let list = |s: Option<&str>| -> Box<[Box<str>]> {
            s.unwrap_or("").split(',').filter(|w| !w.is_empty()).map(Into::into).collect()
        };
        let mut entries = Vec::with_capacity(180_000);
        for line in tsv.lines() {
            let mut f = line.split('\t');
            let Some(text) = f.next().filter(|w| !w.is_empty()) else { continue };
            let frequency = f.next().and_then(|n| n.parse().ok()).unwrap_or(0);
            let (inflections, relatives) = (list(f.next()), list(f.next()));
            let unknown = inflections.is_empty() && relatives.is_empty() && frequency == 0;
            let forms = if unknown { Forms::Guessed } else { Forms::Listed { inflections, relatives } };
            entries.push(Entry { text: text.into(), counts: Counts::of(text), frequency, forms });
        }
        Self::from_entries(entries)
    }

    fn from_entries(entries: Vec<Entry>) -> Self {
        let index = entries.iter().enumerate().map(|(i, e)| (e.text.clone(), i as u32)).collect();
        Self { entries, index, by_frequency: OnceLock::new() }
    }

    /// Swap in other words (one per line), keeping what we know about the ones that were here.
    pub fn replaced_by(self, list: &str) -> Self {
        let mut wanted: std::collections::BTreeSet<String> = list
            .lines()
            .map(|l| l.trim().to_ascii_lowercase())
            .filter(|w| w.len() >= SHORTEST_WORD && w.bytes().all(|b| b.is_ascii_lowercase()))
            .collect();
        let mut entries: Vec<Entry> =
            self.entries.into_iter().filter(|e| wanted.remove(&*e.text)).collect();
        entries.extend(wanted.iter().map(|w| Entry::unlisted(w, 0)));
        Self::from_entries(entries)
    }

    fn get(&self, word: &str) -> Option<&Entry> {
        self.index.get(word).map(|&i| &self.entries[i as usize])
    }

    /// Words of these lengths and at least this common that contain all of `least` and nothing beyond
    /// `most`, in the order of the list.
    fn between(&self, least: &Counts, most: &Counts, len: RangeInclusive<usize>, frequency: u8) -> impl Iterator<Item = &Entry> {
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
    fn commonest_between(&self, least: &Counts, most: &Counts, len: RangeInclusive<usize>, frequency: u8) -> impl Iterator<Item = &Entry> {
        self.positions(least, most, len, frequency).filter(|x| x.1).map(|(i, _)| &self.entries[i as usize])
    }

    fn positions(&self, least: &Counts, most: &Counts, len: RangeInclusive<usize>, frequency: u8) -> impl Iterator<Item = (u32, bool)> + '_ {
        let all = self.by_frequency.get_or_init(|| {
            let mut entries: Vec<u32> = (0..self.entries.len() as u32).collect();
            entries.sort_by_key(|&i| std::cmp::Reverse(self.entries[i as usize].frequency));
            let sorted = || entries.iter().map(|&i| &self.entries[i as usize]);
            ByFrequency {
                rows: sorted().map(|e| Row::new(&e.counts, e.text.len())).collect(),
                entries,
            }
        });
        let common = all.entries.partition_point(|&i| self.entries[i as usize].frequency >= frequency);
        let (least, most) = (Row::new(least, *len.start()), Row::new(most, *len.end()));
        let rows = all.rows[..common].iter().zip(&all.entries);
        rows.map(move |(r, &i)| (i, least.fits_in(r) & r.fits_in(&most)))
    }

    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

/// The words that count in a game.
pub struct Dictionary {
    /// Every game shares these.
    shared: Arc<WordList>,
    /// The ones added for this game. If a word is in both lists, this is the entry that counts.
    added: WordList,
}

impl Dictionary {
    /// The added words all count as everyday words.
    pub fn new(shared: Arc<WordList>, added: &AddedWords) -> Self {
        let entry = |word| match shared.get(word) {
            Some(known) => Entry { frequency: known.frequency.max(EVERYDAY), ..known.clone() },
            None => Entry::unlisted(word, EVERYDAY),
        };
        let added = WordList::from_entries(added.iter().map(entry).collect());
        Self { shared, added }
    }

    /// With nothing added.
    pub fn embedded() -> Self {
        Self::new(Arc::new(WordList::embedded()), &AddedWords::default())
    }

    pub fn get(&self, word: &str) -> Option<&Entry> {
        self.added.get(word).or_else(|| self.shared.get(word))
    }

    pub fn contains(&self, word: &str) -> bool {
        self.get(word).is_some()
    }

    pub fn entries(&self) -> impl Iterator<Item = &Entry> {
        self.unless_replaced(self.shared.entries.iter()).chain(&self.added.entries)
    }

    /// Words of these lengths and at least this common that contain all of `least` and nothing beyond
    /// `most`, in the order of `entries`.
    pub fn between(&self, least: &Counts, most: &Counts, len: RangeInclusive<usize>, frequency: u8) -> impl Iterator<Item = &Entry> {
        let shared = self.shared.between(least, most, len.clone(), frequency);
        self.unless_replaced(shared).chain(self.added.between(least, most, len, frequency))
    }

    /// The same words, most common first. Equally common ones are in the order of `entries`.
    pub fn commonest_between(&self, least: &Counts, most: &Counts, len: RangeInclusive<usize>, frequency: u8) -> impl Iterator<Item = &Entry> {
        let shared = self.shared.commonest_between(least, most, len.clone(), frequency);
        let mut shared = self.unless_replaced(shared).peekable();
        let mut added = self.added.commonest_between(least, most, len, frequency).peekable();
        std::iter::from_fn(move || {
            let commonest_added = added.peek().map(|e| e.frequency);
            shared.next_if(|e| Some(e.frequency) >= commonest_added).or_else(|| added.next())
        })
    }

    /// Without the shared entries that one added for this game counts instead of.
    fn unless_replaced<'a>(&'a self, shared: impl Iterator<Item = &'a Entry>) -> impl Iterator<Item = &'a Entry> {
        shared.filter(|e| self.added.get(&e.text).is_none())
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
        let roots = |w| self.get(w).into_iter().flat_map(Entry::listed_roots);
        self.is_derived(a, b) || self.is_derived(b, a) || roots(a).any(|r| roots(b).any(|s| r == s))
    }

    /// Is `new` made from the same root as `old`, by inflection or otherwise?
    fn is_derived(&self, new: &str, old: &str) -> bool {
        self.is_inflection(new, old) || self.get(new).is_some_and(|e| e.is_listed_relative_of(old))
    }

    /// Is `new` a plural, tense or comparison of `old`, or `old` itself?
    fn is_inflection(&self, new: &str, old: &str) -> bool {
        if new == old {
            return true;
        }
        self.get(new).is_some_and(|e| match &e.forms {
            Forms::Listed { inflections, .. } => inflections.iter().any(|w| **w == *old),
            Forms::Guessed => new.strip_prefix(old).is_some_and(|end| ENDINGS.contains(&end)),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn searches_agree_with_going_through_the_whole_list() {
        let dict = Dictionary::new(Arc::new(WordList::embedded()), &AddedWords::parse("tern, stearin, crwthed, lintear").unwrap());
        for (least, most) in [
            ("", "aeinrstl"),
            ("", "aaabbbcccdddeeefffggghhhiiilllmmmnnnooopppqrrrssssttttuuuvwxyz"),
            ("care", "aaccdeeerrssstt"),
            ("sees", "aaeeeeeinnssssst"),
            ("banana", "aaaabbdnnnnsss"),
            ("zzz", "zzz"),
        ] {
            let (least, most) = (Counts::of(least), Counts::of(most));
            for frequency in [0, 1, 28, 45, 90] {
                let ok = |e: &&Entry| (4..=9).contains(&e.text.len()) && e.frequency >= frequency && least.fits_in(&e.counts) && e.counts.fits_in(&most);
                let mut slow: Vec<&str> = dict.entries().filter(ok).map(|e| &*e.text).collect();
                let fast: Vec<&str> = dict.between(&least, &most, 4..=9, frequency).map(|e| &*e.text).collect();
                assert_eq!(fast, slow);
                slow.sort_by_key(|w| std::cmp::Reverse(dict.get(w).unwrap().frequency));
                let fast: Vec<&str> = dict.commonest_between(&least, &most, 4..=9, frequency).map(|e| &*e.text).collect();
                assert_eq!(fast, slow);
            }
        }
    }

    #[test]
    fn added_words_come_on_top_of_the_shared_ones() {
        let shared = Arc::new(WordList::embedded());
        let dict = Dictionary::new(shared.clone(), &AddedWords::parse("yeet yeeted aa bakes aalii").unwrap());
        assert!(dict.contains("yeet") && dict.contains("bake") && !dict.contains("aa"));
        assert_eq!(dict.entries().count(), shared.len() + 2);
        assert!(["yeet", "bakes", "aalii"].iter().all(|w| dict.get(w).unwrap().frequency >= EVERYDAY));

        assert!(dict.is_blocked("yeeted", "yeet", FormRule::Root), "judged by its ending");
        assert!(dict.is_blocked("bakes", "bake", FormRule::Root), "still judged by what we know");
    }
}
