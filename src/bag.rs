//! The bag of tiles that are still to be fished.

use crate::board::Tile;
use crate::config::Config;
use crate::letters::{Counts, Letter};
use rand::{rngs::StdRng, seq::SliceRandom};
use std::collections::VecDeque;

/// Every tile that will still be fished, in that order. All of them are picked before the game starts,
/// even if letters go back into the bag.
pub struct Bag(VecDeque<Tile>);

impl Bag {
    pub(crate) fn new(config: &Config, rng: &mut StdRng) -> Self {
        let mut letters: Vec<Letter> = config.tile_set.letters().letters().collect();
        let picked: Vec<Letter> = if config.replacement {
            (0..config.tiles).filter_map(|_| letters.choose(rng).copied()).collect()
        } else {
            letters.shuffle(rng);
            letters.into_iter().rev().take(config.tiles as usize).collect()
        };
        Self(picked.into_iter().map(Tile::new).collect())
    }

    /// Have these letters come up instead, in this order. Curses stay in the same places.
    pub(crate) fn stack(&mut self, letters: &str) {
        assert_eq!(self.len(), letters.len(), "one letter for each tile");
        for (tile, letter) in self.0.iter_mut().zip(Letter::each_in(letters)) {
            tile.letter = letter;
        }
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn next(&self) -> Option<&Tile> {
        self.0.front()
    }

    pub(crate) fn take(&mut self) -> Option<Tile> {
        self.0.pop_front()
    }

    /// In the order they will be fished.
    pub fn tiles(&self) -> impl Iterator<Item = &Tile> {
        self.0.iter()
    }

    pub(crate) fn tiles_mut(&mut self) -> &mut [Tile] {
        self.0.make_contiguous()
    }

    pub fn counts(&self) -> Counts {
        self.tiles().map(|t| t.letter).collect()
    }
}
