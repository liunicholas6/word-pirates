//! Pointing things out: the Treasure Map, the Wanted Poster, and hints in a lesson.

use crate::bot::{plays, Play};
use crate::dict::{counts, fits, Counts, Dictionary, Entry};
use crate::game::{PlayerId, WordId};
use crate::party::{subtract, Sight};
use std::cmp::Reverse;

/// Words at least this common are fair to expect of anyone (see `Entry::frequency`).
const KNOWN: u8 = 40;
/// A map keeps pointing at the same word until another is worth this many letters more.
const WORTH_MOVING: usize = 3;
/// How many posters are up at once.
const POSTERS: usize = 3;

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

/// The easiest good thing to do, for a beginner: steal a word with one loose letter if that makes a
/// word everyone knows, or else call something short.
pub fn hint(dict: &Dictionary, sight: &Sight, player: PlayerId) -> Option<String> {
    let found = [45, KNOWN, 30].into_iter().map(|v| plays(dict, sight, player, v, 7)).find(|p| !p.is_empty())?;
    let kind = |p: &Play| {
        let added = p.word.len() - p.took.iter().map(String::len).sum::<usize>();
        // Letters taken off an opponent count double.
        let steal = p.swing > p.word.len();
        match (p.took.len(), added) {
            (1, 1) if steal => 4,
            (1, 2) if steal => 3,
            (0, _) if p.word.len() <= 4 => 2,
            (1, 1) => 1,
            _ => 0,
        }
    };
    let known = |p: &Play| dict.get(&p.word).map_or(0, |e| e.frequency);
    found.iter().max_by_key(|p| (kind(p), known(p), Reverse(&p.word))).map(|p| p.word.clone())
}

/// A word worth stealing, and the loose letters that would do it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Poster {
    pub word: WordId,
    pub letters: Counts,
}

impl Poster {
    pub fn ready(&self, pot: &Counts) -> bool {
        fits(&self.letters, pot)
    }

    /// The letters are there, or may still turn up.
    pub fn possible(&self, pot: &Counts, to_come: &Counts) -> bool {
        (0..26).all(|i| self.letters[i] <= pot[i] + to_come[i])
    }

    fn size(&self) -> u8 {
        self.letters.iter().sum()
    }
}

/// The longest of the opponents' words that a well-known word can take with 1 loose letter, or
/// failing that with 2. The letters are either there already or still to come. A poster that is
/// already up stays for as long as it's true, unless another one could be used right away.
pub fn wanted(dict: &Dictionary, sight: &Sight, to_come: &Counts, player: PlayerId, up: &[Poster]) -> Vec<Poster> {
    let pot = sight.board.pot_counts();
    let common: Vec<&Entry> =
        dict.entries().iter().filter(|e| e.frequency >= KNOWN && e.text.len() >= sight.min_len as usize).collect();
    let mut found: Vec<_> = sight
        .board
        .words
        .iter()
        .filter(|w| w.owner != player)
        .filter_map(|w| {
            let have = counts(&w.text);
            let options: Vec<(Poster, u8)> = common
                .iter()
                .filter(|e| (1..=2).contains(&e.text.len().wrapping_sub(w.text.len())) && fits(&have, &e.counts))
                .map(|e| (e, Poster { word: w.id, letters: subtract(&e.counts, &have) }))
                .filter(|(e, p)| p.possible(&pot, to_come) && !dict.is_form_of(&e.text, &w.text, sight.forms))
                .map(|(e, p)| (p, e.frequency))
                .collect();
            let easy = options.iter().any(|(p, _)| p.size() == 1);
            let kind = |p: &Poster| (p.ready(&pot), p.size() == 1);
            let best = options.iter().max_by_key(|(p, known)| (kind(p), chance(&p.letters, &pot, to_come), *known))?;
            let same = options.iter().find(|(p, _)| up.contains(p) && kind(p) == kind(&best.0));
            Some(((easy, w.text.len(), w.id), same.unwrap_or(best).0.clone()))
        })
        .collect();
    found.sort_by_key(|(rank, _)| Reverse(*rank));
    found.into_iter().take(POSTERS).map(|(_, p)| p).collect()
}

/// How likely the missing letters are to turn up, on no particular scale.
fn chance(need: &Counts, pot: &Counts, to_come: &Counts) -> u64 {
    let total: u64 = to_come.iter().map(|&n| n as u64).sum();
    let missing = (0..26).flat_map(|i| (0..need[i].saturating_sub(pot[i])).map(move |n| (to_come[i] - n) as u64));
    missing.fold(total * total, |odds, n| odds * n / total)
}
