//! The settings of a game.

use crate::curses::{Amount, Curse};
use crate::dict::FormRule;
use crate::letters::Counts;
use crate::party::known;
use crate::tools::Tool;
use serde::{Deserialize, Serialize};

/// The tiles in Bananagrams.
//                                           A  B  C  D   E  F  G  H   I  J  K  L  M  N   O  P  Q  R  S  T  U  V  W  X  Y  Z
pub const BANANAGRAMS: Counts = Counts::new([13, 3, 3, 6, 18, 3, 4, 3, 12, 2, 2, 5, 3, 8, 11, 3, 2, 9, 6, 9, 6, 3, 3, 2, 3, 2]);

/// How long a game can be, in tiles. A bag needs enough for the shortest.
const SHORTEST_GAME: usize = 10;
const LONGEST_GAME: usize = 300;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    /// The tiles in the bag before anything is fished.
    pub full_bag: Counts,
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
            full_bag: BANANAGRAMS,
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
    /// Bring every setting into its allowed range. A bag with too few tiles is swapped for Bananagrams.
    pub fn clamped(mut self) -> Self {
        if self.full_bag.total() < SHORTEST_GAME {
            self.full_bag = BANANAGRAMS;
        }
        let longest = if self.replacement { LONGEST_GAME } else { self.full_bag.total().min(LONGEST_GAME) };
        self.tiles = self.tiles.clamp(SHORTEST_GAME as u16, longest as u16);
        self.fish_secs = self.fish_secs.clamp(2, 60);
        self.last_call_secs = self.last_call_secs.clamp(3, 60);
        self.min_len = self.min_len.clamp(3, 6);
        self.curses = Curse::ALL.into_iter().filter(|c| self.curses.contains(c)).collect();
        self.tools = Tool::ALL.into_iter().filter(|t| self.tools.contains(t)).collect();
        self
    }
}
