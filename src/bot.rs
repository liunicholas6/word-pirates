//! Computer players.
//!
//! A bot sees the same board as everyone else. It works out every word it could make from the
//! vocabulary its level allows, then behaves as if it had to *find* them the way a person does:
//!
//! 1. Each word gets a weight for how easy it is to see. Common words that need few loose tiles are
//!    easiest. A steal is as easy as that when the old word shows inside the new one (CARE in
//!    SCARE), and harder the more its letters are scrambled (TAP in SPAT).
//! 2. The time until the bot spots something is random. The more there is to see, the shorter it
//!    tends to be, down to the level's own pace.
//! 3. What it spots is drawn at random by weight, so it's usually the obvious word.
//! 4. It then needs a moment to react and type.
//!
//! If the board changes before it has spotted anything, it looks again from scratch. The waiting
//! time has no memory (it is exponential), so looking again neither helps nor hurts, and bots of
//! the same level have equal chances however often the board changes.

use crate::board::{Board, PlayerId};
use crate::config::Config;
use crate::crew::Crew;
use crate::dict::{Dictionary, Entry, FormRule};
use crate::letters::{Counts, Letter};
use crate::party::Sight;
use crate::tools::HeldTool;
use rand::Rng;
use rand::distributions::{Distribution, WeightedIndex};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Level {
    Easy,
    Medium,
    Hard,
    /// Plays against beginners in a lesson. Quick to grab small words that are easy to steal, and
    /// hopeless at longer ones.
    Tutor,
}

struct Habits {
    /// Only words at least this common (see `Entry::frequency`).
    vocabulary: u8,
    /// How much more common a word has to be for each letter after the third.
    harder: u8,
    /// Prefers words that are easy to steal, and never builds on its own.
    generous: bool,
    longest: usize,
    /// Average time to spot a word when there are plenty.
    pace_ms: f64,
    /// Total weight of words on offer at which it takes twice that long. Lower means better at
    /// finding the only word on the table.
    sparse: f64,
    /// How much harder each extra loose tile makes a word to see. The first three are free, or the
    /// first one in a steal. The length of a stolen word doesn't matter.
    per_letter: f64,
    /// How much harder a steal is when the old word is completely scrambled in the new one.
    scrambled: f64,
    react_ms: (u64, u64),
    type_ms: u64,
    fish_ms: (u64, u64),
}

impl Level {
    fn habits(self) -> Habits {
        match self {
            Level::Easy => Habits {
                vocabulary: 43,
                harder: 0,
                generous: false,
                longest: 6,
                pace_ms: 9000.0,
                sparse: 0.7,
                per_letter: 0.55,
                scrambled: 0.01,
                react_ms: (900, 2000),
                type_ms: 320,
                fish_ms: (3000, 6000),
            },
            Level::Medium => Habits {
                vocabulary: 37,
                harder: 0,
                generous: false,
                longest: 8,
                pace_ms: 5500.0,
                sparse: 0.4,
                per_letter: 0.65,
                scrambled: 0.03,
                react_ms: (600, 1400),
                type_ms: 230,
                fish_ms: (2500, 5000),
            },
            Level::Hard => Habits {
                vocabulary: 30,
                harder: 0,
                generous: false,
                longest: 12,
                pace_ms: 4000.0,
                sparse: 0.35,
                per_letter: 0.75,
                scrambled: 0.12,
                react_ms: (400, 900),
                type_ms: 150,
                fish_ms: (2000, 4000),
            },
            Level::Tutor => Habits {
                vocabulary: 36,
                harder: 14,
                generous: true,
                longest: 5,
                pace_ms: 2000.0,
                sparse: 0.12,
                per_letter: 0.25,
                scrambled: 0.02,
                react_ms: (600, 1200),
                type_ms: 200,
                fish_ms: (4000, 7000),
            },
        }
    }

    /// Pirate tools lend a skill. A bot with one plays like the next level up.
    pub fn with_help(self, tools: &[HeldTool]) -> Self {
        match self {
            _ if tools.is_empty() => self,
            Level::Easy => Level::Medium,
            Level::Medium | Level::Hard => Level::Hard,
            Level::Tutor => Level::Tutor,
        }
    }

    pub fn fish_delay(self, rng: &mut impl Rng) -> u64 {
        let (lo, hi) = self.habits().fish_ms;
        rng.gen_range(lo..hi)
    }
}

/// A word a bot is going to spot, and when. Times are in milliseconds from now.
#[derive(Clone, Debug)]
pub struct Idea {
    pub word: String,
    /// Until then the bot hasn't seen it, and a change on the board makes it look again.
    pub spotted_in: u64,
    pub called_in: u64,
}

#[derive(Clone, Debug, Serialize)]
pub struct Play {
    pub word: String,
    /// Letters gained plus letters taken off opponents.
    pub swing: usize,
    pub took: Vec<String>,
}

impl Play {
    /// The loose letters it uses.
    pub fn loose_letters(&self) -> Counts {
        self.took.iter().fold(Counts::of(&self.word), |left, old| left - Counts::of(old))
    }
}

/// Every word `crew` could make right now, limited to words at least this common.
pub fn plays(dict: &Dictionary, sight: &Sight, crew: Crew, vocabulary: u8, longest: usize) -> Vec<Play> {
    let all = sight.words().fold(sight.pot_counts(), |all, (_, w)| all + Counts::of(&w.text));
    let min = sight.min_len as usize;
    let planner = sight.planner(crew, dict);
    dict.between(&Counts::NONE, &all, min..=longest, vocabulary)
        .filter_map(|e| {
            let plan = planner.plan(&e.text, &e.counts).ok()?;
            Some(Play {
                word: e.text.to_string(),
                swing: e.text.len() - plan.letters_from_own_crew + plan.letters_from_opponents,
                took: sight.taken(&plan).map(|w| w.text.clone()).collect(),
            })
        })
        .collect()
}

/// How much of `old` survives in one piece inside `new`, from 0 (no two letters still together)
/// to 1 (all of it, as CARE does in SCARE).
fn similarity(old: &str, new: &str) -> f64 {
    let (a, b) = (old.as_bytes(), new.as_bytes());
    let longest = (0..a.len())
        .flat_map(|i| (0..b.len()).map(move |j| (i, j)))
        .map(|(i, j)| a[i..].iter().zip(&b[j..]).take_while(|(x, y)| x == y).count())
        .max()
        .unwrap_or(0);
    // Every letter of a stolen word is in the new one, so a run of one means nothing.
    longest.saturating_sub(1) as f64 / (a.len().max(2) - 1) as f64
}

/// Words at least this common are ones a beginner might steal with (see `Entry::frequency`).
const WELL_KNOWN: u8 = 45;

/// Tells a generous bot which words are easy to steal. Knows only the words that all
/// games share. Generous bots play only in lessons, where nobody can add any, so one is enough for every game.
pub struct Bait {
    /// Well-known words by their letters with any one taken out.
    one_more: HashMap<Counts, Vec<Box<str>>>,
}

impl Bait {
    pub fn new<'a>(words: impl Iterator<Item = &'a Entry>) -> Self {
        let mut one_more: HashMap<Counts, Vec<Box<str>>> = HashMap::new();
        for e in words.filter(|e| e.frequency >= WELL_KNOWN) {
            for letter in Letter::all() {
                let mut rest = e.counts;
                if rest.take(letter) {
                    one_more.entry(rest).or_default().push(e.text.clone());
                }
            }
        }
        Self { one_more }
    }

    /// How many well-known words are `word` and one more letter, in any order.
    fn ways_to_steal(&self, dict: &Dictionary, word: &str, forms: FormRule) -> usize {
        let longer = self.one_more.get(&Counts::of(word)).into_iter().flatten();
        longer.filter(|new| !dict.is_blocked(new, word, forms)).count()
    }
}

/// A generous bot takes its time once it holds more words than this.
const PLENTY: usize = 2;

/// Look at the board once.
pub fn look(dict: &Dictionary, bait: &Bait, sight: &Sight, player: PlayerId, level: Level, rng: &mut impl Rng) -> Option<Idea> {
    let h = level.habits();
    let newest = sight.newest();
    let weigh = |p: &Play| {
        let common = dict.get(&p.word).map_or(0, |e| e.frequency).saturating_sub(h.vocabulary) as f64;
        let common = 0.2 + 0.8 * (common / 15.0).min(1.0);
        let free = if p.took.is_empty() { 3 } else { 1 };
        let length = h.per_letter.powi(p.loose_letters().total().saturating_sub(free) as i32);
        let steals = h.scrambled.powf(p.took.iter().map(|old| 1.0 - similarity(old, &p.word)).sum());
        // Eyes go to the tile that was just fished.
        let fresh = if newest.is_some_and(|l| p.word.contains(char::from(l))) { 1.5 } else { 1.0 };
        // Jump at any small word that can be stolen, the easier the better.
        let tempting = match h.generous && p.took.is_empty() {
            true => match bait.ways_to_steal(dict, &p.word, sight.forms) {
                0 => 0.15,
                n => 0.6 + n.min(5) as f64 / 5.0,
            },
            false => 1.0,
        };
        common * length * steals * fresh * tempting
    };
    let mut options = plays(dict, sight, sight.crew_of(player), h.vocabulary, h.longest);
    let hard = |p: &Play| h.vocabulary as usize + h.harder as usize * p.word.len().saturating_sub(3);
    options.retain(|p| dict.get(&p.word).is_some_and(|e| e.frequency as usize >= hard(p)));
    if h.generous {
        // Its own words stay small, so they stay easy to steal.
        let mine = |w: &String| sight.words_of(player).any(|x| x.text == *w);
        options.retain(|p| !p.took.iter().any(mine));
    }
    let weights: Vec<f64> = options.iter().map(weigh).collect();
    let total: f64 = weights.iter().sum();
    let word = WeightedIndex::new(&weights).ok().map(|w| options[w.sample(rng)].word.clone())?;
    // With a few words out for the taking already, there's no hurry to add more.
    let plenty = match h.generous {
        true => sight.words_of(player).count().saturating_sub(PLENTY),
        false => 0,
    };
    let mean = h.pace_ms * (1 + plenty).pow(2) as f64 * (total + h.sparse) / total;
    let spotted_in = (-mean * (1.0 - rng.gen::<f64>()).ln()) as u64;
    let called_in = spotted_in + rng.gen_range(h.react_ms.0..h.react_ms.1) + h.type_ms * word.len() as u64;
    Some(Idea { word, spotted_in, called_in })
}

/// The best words nobody called, for the end of the game.
pub fn missed(dict: &Dictionary, board: &Board, config: &Config) -> Vec<Play> {
    const NOBODY: PlayerId = PlayerId(u32::MAX);
    let mut found = plays(dict, &Sight::plain(board, config), Crew::under(NOBODY), 28, 15);
    let common = |p: &Play| dict.get(&p.word).map_or(0, |e| e.frequency);
    found.sort_by_key(|p| std::cmp::Reverse((p.word.len(), common(p))));
    // Don't fill the list with REACTION, REACTIONS and so on.
    let mut out: Vec<Play> = vec![];
    for p in found {
        if !out.iter().any(|o| dict.same_root(&o.word, &p.word)) {
            out.push(p);
        }
        if out.len() == 3 {
            break;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use crate::dict::{Dictionary, FormRule};
    use super::{similarity, Bait, WELL_KNOWN};

    #[test]
    fn ways_to_steal_agrees_with_a_full_search() {
        let dict = Dictionary::embedded();
        let bait = Bait::new(dict.entries());
        for form_rule in [FormRule::Root, FormRule::Inflections, FormRule::SHook, FormRule::Unrestricted] {
            // Everyday words, which have the most ways, and a spread of the rest.
            let some = dict.entries().enumerate().filter(|(i, e)| e.text.len() <= 6 && (i % 40 == 0 || e.frequency >= 52));
            for (_, old) in some {
                let slow = dict
                    .entries()
                    .filter(|e| e.frequency >= WELL_KNOWN && e.text.len() == old.text.len() + 1 && old.counts.fits_in(&e.counts))
                    .filter(|e| !dict.is_blocked(&e.text, &old.text, form_rule))
                    .count();
                assert_eq!(bait.ways_to_steal(&dict, &old.text, form_rule), slow, "{}", old.text);
            }
        }
    }

    #[test]
    fn similarity_is_the_longest_unbroken_run() {
        assert_eq!(similarity("care", "scare"), 1.0);
        assert_eq!(similarity("tap", "spat"), 0.0);
        assert_eq!(similarity("ruin", "urine"), 1.0 / 3.0); // IN
        assert_eq!(similarity("host", "ghost"), 1.0);
    }
}
