//! What's on the table: loose tiles, words, and the players around them.

use crate::crew::{Crew, Side};
use crate::curses::Curse;
use crate::letters::{Counts, Letter};
use serde::{Deserialize, Serialize};
use std::ops::{Index, IndexMut};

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
    pub letter: Letter,
    /// A secret, except from whoever holds the tile.
    pub curse: Option<Curse>,
}

impl Tile {
    pub fn new(letter: Letter) -> Self {
        Self { letter, curse: None }
    }
}

/// Every tile that has come out of the bag, wherever it is now.
#[derive(Clone, Debug, Default)]
pub struct Tiles(Vec<Tile>);

impl Tiles {
    fn add(&mut self, tile: Tile) -> TileId {
        let id = self.next_id();
        self.0.push(tile);
        id
    }

    /// What the next tile to come out of the bag will be called.
    pub fn next_id(&self) -> TileId {
        TileId(self.0.len() as u16)
    }

    pub(crate) fn iter_mut(&mut self) -> impl Iterator<Item = &mut Tile> {
        self.0.iter_mut()
    }

    /// The letters of these tiles, in this order.
    pub fn spell<'a>(&'a self, ids: &'a [TileId]) -> impl Iterator<Item = Letter> + 'a {
        ids.iter().map(|&id| self[id].letter)
    }
}

impl Index<TileId> for Tiles {
    type Output = Tile;

    fn index(&self, id: TileId) -> &Tile {
        &self.0[id.0 as usize]
    }
}

impl IndexMut<TileId> for Tiles {
    fn index_mut(&mut self, id: TileId) -> &mut Tile {
        &mut self.0[id.0 as usize]
    }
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
    /// Letter by letter.
    pub tiles: Vec<TileId>,
    /// Every word that was swallowed on the way to this one, oldest first.
    pub past: Vec<PastWord>,
}

impl BoardWord {
    pub(crate) fn to_past(&self) -> PastWord {
        PastWord { word: self.text.clone(), owner: self.owner, tiles: self.tiles.clone() }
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
    pub tiles: Tiles,
    /// The loose tiles, in the middle of the table.
    pub pot: Vec<TileId>,
    pub words: Vec<BoardWord>,
    pub places: Vec<Place>,
}

impl Board {
    pub(crate) fn add_to_pot(&mut self, tile: Tile) -> TileId {
        let id = self.tiles.add(tile);
        self.pot.push(id);
        id
    }

    pub fn pot_counts(&self) -> Counts {
        self.tiles.spell(&self.pot).collect()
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
