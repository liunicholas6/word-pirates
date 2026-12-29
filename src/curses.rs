//! Curses, one half of party mode.
//!
//! Some tiles secretly carry a curse. Whoever holds a word with that tile is cursed, and only they
//! know. The more tiles of one curse a player holds, the stronger it gets. The curse moves with the
//! tile when the word is taken, and that's the only way to be rid of it. A crewmate can take it too.

use crate::board::{PlayerId, Tile, TileId, WordId};
use crate::game::{Game, Phase, Reject};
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
/// Rum: how many tiles each stack makes a player sleep for after they take a word.
const RUM_TILES: u16 = 3;
/// How many tiles sooner they wake up for each word that somebody else takes.
const WORD_WAKES: u16 = 3;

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
    /// After taking a word, no more until others have taken some or some tiles have been fished. One that's
    /// called meanwhile waits (`queue.rs`).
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

/// How much sleep each player has had since they last took a word, in tiles, for Rum.
#[derive(Default)]
pub struct Naps(HashMap<PlayerId, u16>);

impl Naps {
    fn get(&self, player: PlayerId) -> Option<u16> {
        self.0.get(&player).copied()
    }

    /// `player` took a word. The noise wakes the others sooner.
    fn start(&mut self, player: PlayerId) {
        self.0.values_mut().for_each(|slept| *slept += WORD_WAKES);
        self.0.insert(player, 0);
    }

    /// Somebody fished a tile. That counts for every nap, their own included.
    fn fished(&mut self) {
        self.0.values_mut().for_each(|slept| *slept += 1);
    }
}

/// How long a player sleeps because of their Rum.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Sleep {
    /// Until this many tiles have been fished, by anybody. Sooner if others take words.
    pub tiles: u16,
}

/// Put curses of these kinds on some of the tiles in the bag, spread over the whole game.
pub(crate) fn curse_some(tiles: &mut [Tile], kinds: &[Curse], amount: Amount, rng: &mut StdRng) {
    if kinds.is_empty() {
        return;
    }
    let total = tiles.len();
    let n = ((total as f64 * amount.share()).round() as usize).max(1);
    // Dealt like a deck, so that each turns up about equally often.
    let mut deck: Vec<Curse> = vec![];
    for i in 0..n {
        if deck.is_empty() {
            deck = kinds.to_vec();
            deck.shuffle(rng);
        }
        tiles[rng.gen_range(i * total / n..(i + 1) * total / n)].curse = deck.pop();
    }
}

impl Game {
    /// Every cursed tile in `player`'s words.
    pub fn curses(&self, player: PlayerId) -> impl Iterator<Item = (TileId, Curse)> + '_ {
        self.board.words_of(player).flat_map(|w| &w.tiles).filter_map(|&t| Some((t, self.board.tiles[t].curse?)))
    }

    /// How many tiles of a curse `player` holds.
    pub fn stacks(&self, player: PlayerId, curse: Curse) -> usize {
        self.curses(player).filter(|(_, c)| *c == curse).count()
    }

    /// Curse a tile in this word.
    pub fn curse(&mut self, word: WordId, curse: Curse) {
        let tiles = &mut self.board.tiles;
        if let Some(&t) = self.board.words[word].tiles.iter().find(|&&t| tiles[t].curse.is_none()) {
            tiles[t].curse = Some(curse);
        }
    }

    /// Free every tile from its curse, in the bag too. For tests that place their own.
    #[doc(hidden)]
    pub fn lift_curses(&mut self) {
        self.board.tiles.iter_mut().chain(self.bag.tiles_mut()).for_each(|t| t.curse = None);
    }

    /// The shortest word Ballast lets `player` call, if they have any.
    pub fn ballast(&self, player: PlayerId) -> Option<u8> {
        ballast_min(self.stacks(player, Curse::Ballast)).map(|min| min.max(self.config.min_len))
    }

    /// Whether Ballast lets `player` call `word`.
    pub(crate) fn long_enough(&self, player: PlayerId, word: &str) -> Result<(), Reject> {
        match self.ballast(player) {
            Some(min) if word.len() < min as usize => Err(Reject::Ballast { min }),
            _ => Ok(()),
        }
    }

    /// Words hidden from `player` by Fog: the oldest of the opponents', whoever holds them.
    pub fn fogged(&self, player: PlayerId) -> Vec<WordId> {
        let crew = self.board.crew_of(player);
        let theirs = self.board.words_in_play().filter(|(_, w)| self.board.crew_of(w.owner) != crew);
        let mut others: Vec<WordId> = theirs.map(|(id, _)| id).collect();
        others.truncate(fog_hides(self.stacks(player, Curse::Fog), others.len()));
        others
    }

    /// How long all of `player`'s Rum puts them to sleep, each time they take a word.
    pub fn full_sleep(&self, player: PlayerId) -> Option<Sleep> {
        let stacks = self.stacks(player, Curse::Rum) as u16;
        (stacks > 0).then_some(Sleep { tiles: stacks * RUM_TILES })
    }

    /// Whether `player` is asleep from Rum, and for how much longer. Losing the Rum wakes them
    /// at once, and so does the end of the bag, or they'd never get up.
    pub fn asleep(&self, player: PlayerId) -> Option<Sleep> {
        let slept = self.party.as_ref()?.naps.get(player).filter(|_| self.phase == Phase::Fishing)?;
        let tiles = self.full_sleep(player)?.tiles.saturating_sub(slept);
        (tiles > 0).then_some(Sleep { tiles })
    }

    /// `player` took a word. That's when their Rum kicks in, and it helps the others wake up.
    pub(crate) fn took_word(&mut self, player: PlayerId) {
        if let Some(party) = &mut self.party {
            party.naps.start(player);
        }
    }

    /// Somebody fished a tile. That helps everyone wake up.
    pub(crate) fn fished_tile(&mut self) {
        if let Some(party) = &mut self.party {
            party.naps.fished();
        }
    }
}
