//! The settings of a game.

use crate::curses::{Amount, Curse};
use crate::dict::{FormRule, SHORTEST_WORD};
use crate::letters::Counts;
use crate::party::known;
use crate::tools::Tool;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TileSet {
    Bananagrams,
    Scrabble,
}

impl TileSet {
    /// Tiles per letter, A to Z.
    pub fn letters(self) -> Counts {
        Counts::new(match self {
            //                         A   B  C  D  E   F  G  H  I   J  K  L  M  N  O   P  Q  R  S  T  U  V  W  X  Y  Z
            TileSet::Bananagrams => [13, 3, 3, 6, 18, 3, 4, 3, 12, 2, 2, 5, 3, 8, 11, 3, 2, 9, 6, 9, 6, 3, 3, 2, 3, 2],
            TileSet::Scrabble => [9, 2, 2, 4, 12, 2, 3, 2, 9, 1, 1, 4, 2, 6, 8, 2, 1, 6, 4, 6, 4, 2, 2, 1, 2, 1],
        })
    }

    pub fn size(self) -> u16 {
        self.letters().total() as u16
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub tile_set: TileSet,
    /// Put each tile back after drawing it, so letters never run out.
    pub replacement: bool,
    /// How many tiles are drawn over the whole game.
    pub tiles: u16,
    pub fish_secs: u16,
    pub last_call_secs: u16,
    pub min_len: u8,
    pub form_rule: FormRule,
    /// Curses on some tiles, and pirate tools for whoever is behind.
    pub party: bool,
    pub party_amount: Amount,
    /// Which curses can turn up.
    #[serde(deserialize_with = "known")]
    pub curses: Vec<Curse>,
    /// Which pirate tools can turn up.
    #[serde(deserialize_with = "known")]
    pub tools: Vec<Tool>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            tile_set: TileSet::Bananagrams,
            replacement: false,
            tiles: 144,
            fish_secs: 10,
            last_call_secs: 10,
            min_len: 3,
            form_rule: FormRule::Root,
            party: false,
            party_amount: Amount::Some,
            curses: Curse::ALL.to_vec(),
            tools: Tool::ALL.to_vec(),
        }
    }
}

impl Config {
    /// Bring every setting into its allowed range.
    pub fn clamped(mut self) -> Self {
        let most = if self.replacement { 300 } else { self.tile_set.size() };
        self.tiles = self.tiles.clamp(10, most);
        self.fish_secs = self.fish_secs.clamp(2, 60);
        self.last_call_secs = self.last_call_secs.clamp(3, 60);
        self.min_len = self.min_len.clamp(SHORTEST_WORD as u8, 6);
        self.curses = Curse::ALL.into_iter().filter(|c| self.curses.contains(c)).collect();
        self.tools = Tool::ALL.into_iter().filter(|t| self.tools.contains(t)).collect();
        self
    }
}
