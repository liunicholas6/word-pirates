//! Curses, one half of party mode.
//!
//! Some tiles secretly carry a curse. Whoever holds a word with that tile is cursed, and only they
//! know. The more tiles of one curse a player holds, the stronger it gets. The curse moves with the
//! tile when the word is taken, and that's the only way to be rid of it. A crewmate can take it too.

use crate::board::{BoardWord, PlayerId, Tile, TileId, WordId};
use crate::config::Config;
use crate::game::{Game, Phase};
use rand::{rngs::StdRng, seq::SliceRandom, Rng};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

// ---------------------------------------------------------------------------- the numbers
//
// How strong each curse is, by its number of stacks: the tiles of that curse a player holds.
// Tables start at one stack, and their last entry also covers everything above it.

/// Ballast: the shortest word that can be called.
const BALLAST_MIN: [u8; 3] = [4, 5, 6];
/// Fog: how many quarters of the opponents' words are hidden.
const FOG_QUARTERS: [usize; 4] = [1, 2, 3, 4];
/// Rum: each stack wears off when another player takes a word, or when others have fished this many
/// tiles. A player who took a word sleeps until all of theirs have.
const RUM_TILES: u16 = 3;

fn level<T: Copy>(table: &[T], stacks: usize) -> Option<T> {
    table.get(stacks.min(table.len()).checked_sub(1)?).copied()
}

pub fn ballast_min(stacks: usize) -> Option<u8> {
    level(&BALLAST_MIN, stacks)
}

/// How many of the `words` that all opponents hold together are hidden. Rounded up.
pub fn fog_hides(stacks: usize, words: usize) -> usize {
    (words * level(&FOG_QUARTERS, stacks).unwrap_or(0)).div_ceil(4)
}

// ---------------------------------------------------------------------------- the curses

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Curse {
    /// Words must have a minimum length.
    Ballast,
    /// The oldest words of the opponents are hidden.
    Fog,
    /// No calls after taking a word until others have taken some words or fished some tiles. New tiles stay face down.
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
    pub tiles: HashMap<TileId, Curse>,
    /// When each player last took a word, for Rum.
    naps: HashMap<PlayerId, Nap>,
}

/// What has happened since a player took a word.
struct Nap {
    /// The first tile fished since then.
    since: TileId,
    /// How many stacks of Rum have worn off.
    worn_off: u16,
    /// Tiles that others have fished since the last one did.
    tiles: u16,
}

impl Nap {
    fn wear_off(&mut self) {
        self.worn_off += 1;
        self.tiles = 0;
    }
}

/// What it takes for a player to wake from their Rum: either of these, or some of both.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Sleep {
    /// Words that others take.
    pub words: u16,
    /// Tiles that others fish.
    pub tiles: u16,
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
                tiles.insert(TileId(rng.gen_range(i * total / n..(i + 1) * total / n) as u16), deck.pop().unwrap());
            }
        }
        Self { tiles, naps: HashMap::new() }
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

    /// Words hidden from `player` by Fog: the oldest of the opponents', whoever holds them.
    pub fn fogged(&self, player: PlayerId) -> Vec<WordId> {
        let side = self.board.side(player);
        let theirs = self.board.words.iter().filter(|w| self.board.side(w.owner) != side);
        let mut others: Vec<WordId> = theirs.map(|w| w.id).collect();
        others.sort_unstable();
        others.truncate(fog_hides(self.stacks(player, Curse::Fog), others.len()));
        others
    }

    /// Whether `player` is asleep from Rum, and what it takes to wake them. Losing the Rum wakes them
    /// at once, and so does the end of the bag, or they'd never get up.
    pub fn asleep(&self, player: PlayerId) -> Option<Sleep> {
        let nap = self.party.as_ref()?.curses.naps.get(&player).filter(|_| self.phase == Phase::Fishing)?;
        let words = (self.stacks(player, Curse::Rum) as u16).saturating_sub(nap.worn_off);
        (words > 0).then(|| Sleep { words, tiles: words * RUM_TILES - nap.tiles })
    }

    /// Loose tiles that were fished while `player` was asleep. They can't see those until they wake.
    pub fn face_down(&self, player: PlayerId) -> Vec<TileId> {
        if self.asleep(player).is_none() {
            return vec![];
        }
        let from = self.party.as_ref().map_or(TileId(0), |p| p.curses.naps[&player].since);
        self.board.pot.iter().map(|t| t.id).filter(|id| *id >= from).collect()
    }

    /// `player` took a word. That's when their Rum kicks in, and it helps the others wake up.
    pub(crate) fn took_word(&mut self, player: PlayerId) {
        if let Some(party) = &mut self.party {
            let naps = &mut party.curses.naps;
            naps.iter_mut().filter(|(p, _)| **p != player).for_each(|(_, nap)| nap.wear_off());
            naps.insert(player, Nap { since: TileId(self.drawn), worn_off: 0, tiles: 0 });
        }
    }

    /// `player` fished a tile. That wakes the others, but not `player`, unless they're the only one left.
    pub(crate) fn fished_tile(&mut self, player: PlayerId) {
        let alone = self.present().all(|p| p == player);
        let naps = self.party.iter_mut().flat_map(|p| &mut p.curses.naps);
        for (_, nap) in naps.filter(|(p, _)| **p != player || alone) {
            nap.tiles += 1;
            if nap.tiles == RUM_TILES {
                nap.wear_off();
            }
        }
    }
}
