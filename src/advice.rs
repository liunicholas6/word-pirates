//! Pointing things out: the Treasure Map and the Bounty License.

use crate::board::WordId;
use crate::bot::{plays, Play};
use crate::crew::Crew;
use crate::dict::{Dictionary, Entry};
use crate::letters::{Counts, Letter};
use crate::party::Sight;
use crate::tools::Tool;
use std::cmp::Reverse;

/// Words at least this common are fair to expect of anyone (see `Entry::frequency`).
const KNOWN: u8 = 40;
/// A map keeps pointing at the same word until another is worth this many letters more.
const WORTH_MOVING: usize = 3;
/// How many bounties are up at once.
const BOUNTIES: usize = 3;

/// The first `given` letters of `word`, but never more than half of it, so that there's still something
/// to work out.
fn opening(word: &str, given: usize) -> &str {
    &word[..given.min(word.len() / 2)]
}

/// A word that a tool has pointed to, and the words it would have taken then.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hint {
    pub tool: Tool,
    pub word: String,
    pub takes: Vec<WordId>,
}

/// What a Treasure Map leads to, and how much of it the map gives away.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Map {
    pub treasure: Option<String>,
    /// How many letters it gives away, from the first on. They count for any treasure it moves to.
    given: usize,
}

impl Default for Map {
    fn default() -> Self {
        Self { treasure: None, given: 1 }
    }
}

impl Map {
    /// The same map, now leading to this. It shows as many letters as before.
    pub fn moved_to(self, treasure: Option<String>) -> Self {
        Self { treasure, ..self }
    }

    /// Give away one more letter, if there's a treasure.
    pub fn reveal(&mut self) {
        self.given += self.treasure.is_some() as usize;
    }

    /// How the treasure begins, as far as that has been given away.
    pub fn opening(&self) -> &str {
        self.treasure.as_deref().map_or("", |t| opening(t, self.given))
    }
}

/// Which of the words that would change the scores most to lead to. Later is better.
#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct Appraisal<'a> {
    risk: Reverse<u64>,
    frequency: u8,
    word: Reverse<&'a str>,
}

/// How easily somebody could take `play` once it's made: the chances of every well-known word that
/// takes it with 1 or 2 loose letters, added up.
fn risk(dict: &Dictionary, sight: &Sight, to_come: &Counts, play: &Play) -> u64 {
    let left = Supply { pot: sight.pot_counts() - play.loose_letters(), to_come: *to_come };
    takers(dict, sight, &left, &play.word).iter().map(|t| left.chance(&t.letters)).sum()
}

/// The well-known word that would change the scores most, or the one the map shows `now` if that's
/// still about as good. If several would change them as much, the one that's hardest to steal afterwards.
pub fn treasure(dict: &Dictionary, sight: &Sight, to_come: &Counts, crew: Crew, now: Option<&str>) -> Option<String> {
    let mut found = plays(dict, sight, crew, KNOWN, 9);
    if found.is_empty() {
        found = plays(dict, sight, crew, 30, 9);
    }
    let most = found.iter().map(|p| p.swing).max()?;
    if let Some(same) = found.iter().find(|p| Some(&*p.word) == now && p.swing + WORTH_MOVING > most) {
        return Some(same.word.clone());
    }
    let best = found.iter().filter(|p| p.swing == most).max_by_key(|p| Appraisal {
        risk: Reverse(risk(dict, sight, to_come, p)),
        frequency: dict.get(&p.word).map_or(0, |e| e.frequency),
        word: Reverse(&p.word),
    })?;
    Some(best.word.clone())
}

/// A word worth stealing, or extending if the player or a crewmate has it, and what it would become.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bounty {
    pub word: WordId,
    pub answer: String,
    /// How many letters of the answer have been given away, from the first on.
    given: usize,
}

impl Bounty {
    pub fn new(word: WordId, answer: &str) -> Self {
        Self { word, answer: answer.into(), given: 0 }
    }

    /// The loose letters that would do it, if the word is in sight.
    pub fn letters(&self, sight: &Sight) -> Option<Counts> {
        sight.letters_added(&self.answer, self.word)
    }

    pub fn ready(&self, sight: &Sight) -> bool {
        self.letters(sight).is_some_and(|l| l.fits_in(&sight.pot_counts()))
    }

    /// The letters are there, or may still turn up.
    pub fn possible(&self, sight: &Sight, to_come: &Counts) -> bool {
        self.letters(sight).is_some_and(|l| l.fits_in(&(sight.pot_counts() + *to_come)))
    }

    /// The letters were all there, until somebody `used` some of them, which left what is in sight.
    pub fn missed(&self, used: &Counts, sight: &Sight) -> bool {
        let pot = sight.pot_counts();
        self.letters(sight).is_some_and(|l| l.fits_in(&(*used + pot)) && !l.fits_in(&pot))
    }

    /// Give away one more letter.
    pub fn reveal(&mut self) {
        self.given += 1;
    }

    /// How the answer begins, as far as that has been given away.
    pub fn opening(&self) -> &str {
        opening(&self.answer, self.given)
    }
}

/// The loose letters that there are, and the ones still to be fished.
struct Supply {
    pot: Counts,
    to_come: Counts,
}

impl Supply {
    /// How likely the letters that aren't there yet are to turn up, on no particular scale. `need` has to be
    /// covered by what's there and what's still to come.
    fn chance(&self, need: &Counts) -> u64 {
        // With nothing left to fish, everything that's needed is there, and that's still worth something.
        let total = self.to_come.total().max(1) as u64;
        let missing = need.missing_from(&self.pot);
        // The first E to turn up leaves one fewer for the second.
        let left = Letter::all().flat_map(|l| (0..missing.at(l)).map(move |n| (self.to_come.at(l) - n) as u64));
        left.fold(total * total, |odds, n| odds * n / total)
    }
}

/// A well-known word that would take another, and the loose letters it needs.
struct Taker<'a> {
    entry: &'a Entry,
    letters: Counts,
    needs: Needs,
}

/// How soon a word can be taken, and how easily. Later is better.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Needs {
    ready: bool,
    one_letter: bool,
}

/// Which of the words that could take the same one to go for. Later is better.
#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct Appeal {
    needs: Needs,
    chance: u64,
    frequency: u8,
}

/// Which words on the board to put a bounty on. Later is better.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Worth {
    /// There's a word that takes it with 1 letter.
    easy: bool,
    length: usize,
    word: WordId,
}

/// Every well-known word that can take `target` with 1 or 2 loose letters, now or later.
fn takers<'a>(dict: &'a Dictionary, sight: &Sight, supply: &Supply, target: &str) -> Vec<Taker<'a>> {
    let have = Counts::of(target);
    let reach = have + supply.pot + supply.to_come;
    let len = (target.len() + 1).max(sight.min_len as usize)..=target.len() + 2;
    dict.between(&have, &reach, len, KNOWN)
        .filter(|e| !dict.is_blocked(&e.text, target, sight.forms))
        .map(|entry| {
            let letters = entry.counts - have;
            let needs = Needs { ready: letters.fits_in(&supply.pot), one_letter: entry.text.len() == target.len() + 1 };
            Taker { entry, letters, needs }
        })
        .collect()
}

/// The longest words, whoever has them, that a well-known word can take with 1 loose letter, or
/// failing that with 2. The player's own words count as much as the rest, because extending a word
/// also keeps it from being stolen. The letters are either there already or still to come. A bounty
/// that is already up stays for as long as it's true, unless another one could be used right away.
pub fn bounties(dict: &Dictionary, sight: &Sight, to_come: &Counts, up: &[Bounty]) -> Vec<Bounty> {
    let supply = Supply { pot: sight.pot_counts(), to_come: *to_come };
    let appeal = |t: &Taker| Appeal {
        needs: t.needs,
        chance: supply.chance(&t.letters),
        frequency: t.entry.frequency,
    };
    let mut found: Vec<(Worth, Bounty)> = sight
        .words()
        .filter_map(|(id, w)| {
            let takers = takers(dict, sight, &supply, &w.text);
            let best = takers.iter().max_by_key(|t| appeal(t))?;
            let as_good = |b: &&Bounty| takers.iter().any(|t| *t.entry.text == *b.answer && t.needs == best.needs);
            let same = up.iter().filter(|b| b.word == id).find(as_good).cloned();
            let easy = takers.iter().any(|t| t.needs.one_letter);
            let worth = Worth { easy, length: w.text.len(), word: id };
            Some((worth, same.unwrap_or_else(|| Bounty::new(id, &best.entry.text))))
        })
        .collect();
    found.sort_by_key(|(worth, _)| Reverse(*worth));
    found.into_iter().take(BOUNTIES).map(|(_, b)| b).collect()
}
