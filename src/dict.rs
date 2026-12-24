//! The word list, and which words count as forms of which others.
//!
//! `data/words.tsv` is built ahead of time by `tools/build_word_forms.py`.

use std::collections::HashMap;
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

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FormRule {
    /// CARE blocks CARES, CARED, CAREFUL and UNCARING: anything with the same root.
    Root,
    /// CARE blocks CARES and CARED only.
    Inflections,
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
    /// Well-known words by their letters with any one taken out. Filled in when first needed.
    one_more: OnceLock<HashMap<Counts, Vec<u32>>>,
}

/// Words at least this common are well known (see `Entry::frequency`).
const WELL_KNOWN: u8 = 45;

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
        Self { entries, index, one_more: OnceLock::new() }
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

    /// Well-known words that are the letters of `word` and one more, in any order.
    pub fn one_letter_more(&self, word: &str) -> impl Iterator<Item = &Entry> {
        let by_letters = self.one_more.get_or_init(|| {
            let mut map: HashMap<Counts, Vec<u32>> = HashMap::new();
            for (i, e) in self.entries.iter().enumerate().filter(|(_, e)| e.frequency >= WELL_KNOWN) {
                for letter in (0..26).filter(|&l| e.counts[l] > 0) {
                    let mut rest = e.counts;
                    rest[letter] -= 1;
                    map.entry(rest).or_default().push(i as u32);
                }
            }
            map
        });
        by_letters.get(&counts(word)).into_iter().flatten().map(|&i| &self.entries[i as usize])
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Is `new` just another form of `old`? Then it can't be used to steal it.
    pub fn is_form_of(&self, new: &str, old: &str, rule: FormRule) -> bool {
        if new == old {
            return true;
        }
        let Some(e) = self.get(new) else { return false };
        let has = |list: &[Box<str>]| list.iter().any(|w| **w == *old);
        if has(&e.inflections) || (rule == FormRule::Root && has(&e.relatives)) {
            return true;
        }
        let unknown = e.inflections.is_empty() && e.relatives.is_empty() && e.frequency == 0;
        unknown && new.strip_prefix(old).is_some_and(|end| ENDINGS.contains(&end))
    }
}
