//! What's on the table: loose tiles, words, and the players around them.

use crate::crew::{Crew, Side};
use crate::letters::{Counts, Letter};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct PlayerId(pub u32);

/// Later words have higher ids.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct WordId(pub u32);

/// Tiles are numbered in the order they come into the game.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize)]
pub struct TileId(pub u16);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tile {
    pub id: TileId,
    pub letter: Letter,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct PastWord {
    pub word: String,
    pub owner: PlayerId,
    /// The ids of its tiles, letter by letter.
    pub tiles: Vec<TileId>,
}

#[derive(Clone, Debug)]
pub struct BoardWord {
    pub id: WordId,
    pub owner: PlayerId,
    pub text: String,
    pub tiles: Vec<Tile>,
    /// Every word that was swallowed on the way to this one, oldest first.
    pub past: Vec<PastWord>,
}

impl BoardWord {
    pub(crate) fn to_past(&self) -> PastWord {
        PastWord { word: self.text.clone(), owner: self.owner, tiles: self.tiles.iter().map(|t| t.id).collect() }
    }
}

/// A player's place at the table, in turn order.
#[derive(Clone, Copy, Debug)]
pub struct Place {
    pub player: PlayerId,
    pub side: Side,
    /// Players who left are skipped, but their words stay up for grabs.
    pub present: bool,
}

impl Place {
    pub fn new(player: PlayerId, crew: Option<Crew>) -> Self {
        Self { player, side: Side::of(player, crew), present: true }
    }
}

/// Everything in play: loose tiles, the words people own, and the people themselves.
#[derive(Clone, Debug, Default)]
pub struct Board {
    pub pot: Vec<Tile>,
    pub words: Vec<BoardWord>,
    pub places: Vec<Place>,
}

impl Board {
    pub fn pot_counts(&self) -> Counts {
        self.pot.iter().map(|t| t.letter).collect()
    }

    /// The letters that `word` adds to `target`, or nothing if `target` is gone or doesn't fit in it.
    pub fn letters_added(&self, word: &str, target: WordId) -> Option<Counts> {
        let old = Counts::of(&self.words.iter().find(|w| w.id == target)?.text);
        let new = Counts::of(word);
        old.fits_in(&new).then(|| new - old)
    }

    pub fn score(&self, player: PlayerId) -> usize {
        self.words.iter().filter(|w| w.owner == player).map(|w| w.text.len()).sum()
    }

    pub fn side(&self, player: PlayerId) -> Side {
        let place = self.places.iter().find(|p| p.player == player);
        place.map_or(Side::Alone(player), |p| p.side)
    }

    /// The sides these players are on, each once.
    pub(crate) fn sides(&self, players: impl IntoIterator<Item = PlayerId>) -> Vec<Side> {
        let mut sides = vec![];
        for side in players.into_iter().map(|p| self.side(p)) {
            if !sides.contains(&side) {
                sides.push(side);
            }
        }
        sides
    }

    /// What `side` has between them. This is what wins.
    pub fn side_score(&self, side: Side) -> usize {
        self.words_of_side(side).map(|w| w.text.len()).sum()
    }

    pub(crate) fn words_of_side(&self, side: Side) -> impl Iterator<Item = &BoardWord> {
        self.words.iter().filter(move |w| self.side(w.owner) == side)
    }
}
