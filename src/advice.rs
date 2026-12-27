//! Pointing things out: the Treasure Map and the Bounty License.

use crate::bot::{plays, Play};
use crate::dict::{counts, fits, Counts, Dictionary};
use crate::game::{PlayerId, WordId};
use crate::party::{subtract, Sight};
use std::cmp::Reverse;

/// Words at least this common are fair to expect of anyone (see `Entry::frequency`).
const KNOWN: u8 = 40;
/// A map keeps pointing at the same word until another is worth this many letters more.
const WORTH_MOVING: usize = 3;
/// How many bounties are up at once.
const BOUNTIES: usize = 3;

/// Tools give away no more than this many letters from the start of a word, so that there's still
/// something to work out.
pub fn most_given(word: &str) -> usize {
    word.len() / 2
}

/// The well-known word that would change the scores most, or the one the map shows `now` if that's
/// still about as good.
pub fn treasure(dict: &Dictionary, sight: &Sight, player: PlayerId, now: Option<&str>) -> Option<String> {
    let mut found = plays(dict, sight, player, KNOWN, 9);
    if found.is_empty() {
        found = plays(dict, sight, player, 30, 9);
    }
    let known = |p: &Play| dict.get(&p.word).map_or(0, |e| e.frequency);
    let best = found.iter().max_by_key(|p| (p.swing, known(p), Reverse(&p.word)))?;
    let same = found.iter().find(|p| Some(&*p.word) == now && p.swing + WORTH_MOVING > best.swing);
    Some(same.unwrap_or(best).word.clone())
}

/// A word worth stealing, or extending if it's the player's own or a crewmate's, and the loose letters that would do it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bounty {
    pub word: WordId,
    pub letters: Counts,
    /// The word they would make.
    pub answer: String,
    /// How many letters of that word have been given away, from the first on.
    pub given: usize,
}

impl Bounty {
    pub fn ready(&self, pot: &Counts) -> bool {
        fits(&self.letters, pot)
    }

    /// The letters are there, or may still turn up.
    pub fn possible(&self, pot: &Counts, to_come: &Counts) -> bool {
        (0..26).all(|i| self.letters[i] <= pot[i] + to_come[i])
    }

    /// The letters were all there, until somebody `used` some of them and left this `pot`.
    pub fn missed(&self, used: &Counts, pot: &Counts) -> bool {
        let before = std::array::from_fn(|i| used[i] + pot[i]);
        self.ready(&before) && !self.ready(pot)
    }

    /// Give away one more letter, but never more than half of the word.
    pub fn reveal(&mut self) {
        self.given = (self.given + 1).min(most_given(&self.answer));
    }

    /// How the word begins, as far as that has been given away.
    pub fn opening(&self) -> &str {
        &self.answer[..self.given]
    }

    fn is_same(&self, other: &Bounty) -> bool {
        self.word == other.word && self.answer == other.answer
    }

    fn size(&self) -> u8 {
        self.letters.iter().sum()
    }
}

/// The longest words, whoever has them, that a well-known word can take with 1 loose letter, or
/// failing that with 2. The player's own words count as much as the rest, because extending a word
/// also keeps it from being stolen. The letters are either there already or still to come. A bounty
/// that is already up stays for as long as it's true, unless another one could be used right away.
pub fn bounties(dict: &Dictionary, sight: &Sight, to_come: &Counts, up: &[Bounty]) -> Vec<Bounty> {
    let pot = sight.board.pot_counts();
    let mut found: Vec<_> = sight
        .board
        .words
        .iter()
        .filter_map(|w| {
            let have = counts(&w.text);
            let reach: Counts = std::array::from_fn(|i| have[i] + pot[i] + to_come[i]);
            let len = (w.text.len() + 1).max(sight.min_len as usize)..=w.text.len() + 2;
            let options: Vec<(Bounty, u8)> = dict
                .between(&have, &reach, len, KNOWN)
                .filter(|e| !dict.is_blocked(&e.text, &w.text, sight.forms))
                .map(|e| {
                    let letters = subtract(&e.counts, &have);
                    (Bounty { word: w.id, letters, answer: e.text.to_string(), given: 0 }, e.frequency)
                })
                .collect();
            let easy = options.iter().any(|(b, _)| b.size() == 1);
            let kind = |b: &Bounty| (b.ready(&pot), b.size() == 1);
            let best = options.iter().max_by_key(|(b, known)| (kind(b), chance(&b.letters, &pot, to_come), *known))?;
            let same = up.iter().find(|b| kind(b) == kind(&best.0) && options.iter().any(|(o, _)| o.is_same(b)));
            Some(((easy, w.text.len(), w.id), same.unwrap_or(&best.0).clone()))
        })
        .collect();
    found.sort_by_key(|(rank, _)| Reverse(*rank));
    found.into_iter().take(BOUNTIES).map(|(_, b)| b).collect()
}

/// How likely the missing letters are to turn up, on no particular scale.
fn chance(need: &Counts, pot: &Counts, to_come: &Counts) -> u64 {
    let total: u64 = to_come.iter().map(|&n| n as u64).sum();
    let missing = (0..26).flat_map(|i| (0..need[i].saturating_sub(pot[i])).map(move |n| (to_come[i] - n) as u64));
    missing.fold(total * total, |odds, n| odds * n / total)
}
