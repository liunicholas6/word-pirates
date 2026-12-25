//! Curses, one half of party mode.
//!
//! Some tiles secretly carry a curse. Whoever holds a word with that tile is cursed, and only they
//! know. The more tiles of one curse a player holds, the stronger it gets. The curse moves with the
//! tile when the word is stolen, and that's the only way to be rid of it.

use crate::game::{BoardWord, Config, Game, Phase, PlayerId, Tile, WordId};
use rand::{rngs::StdRng, seq::SliceRandom, Rng};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

// ---------------------------------------------------------------------------- the numbers
//
// How strong each curse is, by its number of stacks: the tiles of that curse a player holds.
// Tables start at one stack, and their last entry also covers everything above it.

/// Ballast: the shortest word that can be called.
const BALLAST_MIN: [u8; 3] = [4, 5, 6];
/// Fog: how many quarters of the other players' words are hidden.
const FOG_QUARTERS: [usize; 4] = [1, 2, 3, 4];
/// Rum: how many tiles each stack adds to the ones that must be flipped before a player wakes up
/// after taking a word.
const RUM_TILES: u16 = 1;

fn level<T: Copy>(table: &[T], stacks: usize) -> Option<T> {
    table.get(stacks.min(table.len()).checked_sub(1)?).copied()
}

pub fn ballast_min(stacks: usize) -> Option<u8> {
    level(&BALLAST_MIN, stacks)
}

/// How many of the `words` that all other players hold together are hidden. Rounded up.
pub fn fog_hides(stacks: usize, words: usize) -> usize {
    (words * level(&FOG_QUARTERS, stacks).unwrap_or(0)).div_ceil(4)
}

pub fn rum_tiles(stacks: usize) -> u16 {
    RUM_TILES * stacks as u16
}

// ---------------------------------------------------------------------------- the curses

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Curse {
    /// Words must have a minimum length.
    Ballast,
    /// The oldest words of the other players are hidden.
    Fog,
    /// No calls after taking a word until some more tiles are flipped, and those stay face down.
    Rum,
}

impl Curse {
    pub const ALL: [Curse; 3] = [Curse::Ballast, Curse::Fog, Curse::Rum];
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Amount {
    Few,
    Some,
    Many,
}

impl Amount {
    /// How many of the tiles are cursed.
    fn share(self) -> f64 {
        match self {
            Amount::Few => 0.04,
            Amount::Some => 0.07,
            Amount::Many => 0.11,
        }
    }
}

/// Where the curses are.
#[derive(Default)]
pub struct Curses {
    /// The curse on each cursed tile, by tile id.
    pub tiles: HashMap<u16, Curse>,
    /// How many tiles had been drawn when each player last took a word, for Rum.
    took_at: HashMap<PlayerId, u16>,
}

impl Curses {
    pub(crate) fn new(config: &Config, rng: &mut StdRng) -> Self {
        // Tile ids are the order they are drawn in. Spread the cursed ones over the whole game, and
        // deal the curses like a deck so that each turns up about equally often.
        let total = config.tiles as usize;
        let mut tiles = HashMap::new();
        if !config.curses.is_empty() {
            let n = ((total as f64 * config.party_amount.share()).round() as usize).max(1);
            let mut deck: Vec<Curse> = vec![];
            for i in 0..n {
                if deck.is_empty() {
                    deck = config.curses.clone();
                    deck.shuffle(rng);
                }
                tiles.insert(rng.gen_range(i * total / n..(i + 1) * total / n) as u16, deck.pop().unwrap());
            }
        }
        Self { tiles, took_at: HashMap::new() }
    }
}

impl Game {
    fn words_of(&self, player: PlayerId) -> impl Iterator<Item = &BoardWord> {
        self.board.words.iter().filter(move |w| w.owner == player)
    }

    /// Every cursed tile in `player`'s words.
    pub fn curses(&self, player: PlayerId) -> impl Iterator<Item = (Tile, Curse)> + '_ {
        self.words_of(player).flat_map(|w| &w.tiles).filter_map(|t| {
            Some((*t, *self.party.as_ref()?.curses.tiles.get(&t.id)?))
        })
    }

    /// How many tiles of a curse `player` holds.
    pub fn stacks(&self, player: PlayerId, curse: Curse) -> usize {
        self.curses(player).filter(|(_, c)| *c == curse).count()
    }

    /// Curse a tile in this word.
    pub fn curse(&mut self, word: WordId, curse: Curse) {
        let Some(party) = &mut self.party else { return };
        let tiles = &mut party.curses.tiles;
        let word = self.board.words.iter().find(|w| w.id == word);
        if let Some(t) = word.and_then(|w| w.tiles.iter().find(|t| !tiles.contains_key(&t.id))) {
            tiles.insert(t.id, curse);
        }
    }

    /// The shortest word Ballast lets `player` call, if they have any.
    pub fn ballast(&self, player: PlayerId) -> Option<u8> {
        ballast_min(self.stacks(player, Curse::Ballast)).map(|min| min.max(self.config.min_len))
    }

    /// Words hidden from `player` by Fog: the oldest of everyone else's, whoever holds them.
    pub fn fogged(&self, player: PlayerId) -> Vec<WordId> {
        let mut others: Vec<WordId> = self.board.words.iter().filter(|w| w.owner != player).map(|w| w.id).collect();
        others.sort_unstable();
        others.truncate(fog_hides(self.stacks(player, Curse::Fog), others.len()));
        others
    }

    /// How many more tiles must be flipped before `player` wakes from their Rum. Losing the Rum
    /// wakes them at once, and so does the end of the bag, or they'd never get up.
    pub fn asleep_for(&self, player: PlayerId) -> u16 {
        let took_at = self.party.as_ref().and_then(|p| p.curses.took_at.get(&player));
        match took_at {
            Some(at) if self.phase == Phase::Flipping => {
                (at + rum_tiles(self.stacks(player, Curse::Rum))).saturating_sub(self.drawn)
            }
            _ => 0,
        }
    }

    /// Loose tiles that were flipped while `player` was asleep. They can't see those until they wake.
    pub fn face_down(&self, player: PlayerId) -> Vec<u16> {
        if self.asleep_for(player) == 0 {
            return vec![];
        }
        let from = self.party.as_ref().map_or(0, |p| p.curses.took_at[&player]);
        self.board.pot.iter().map(|t| t.id).filter(|id| *id >= from).collect()
    }

    /// `player` took a word. That's when Rum kicks in.
    pub(crate) fn took_word(&mut self, player: PlayerId) {
        if let Some(party) = &mut self.party {
            party.curses.took_at.insert(player, self.drawn);
        }
    }
}
