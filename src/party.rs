//! Party mode: curses for whoever holds them (`curses.rs`), and pirate tools for whoever is behind
//! (`tools.rs`). The two have nothing to do with each other, except that both change what a player
//! gets to see.

use crate::crew::Side;
use crate::curses::Curses;
use crate::dict::{Counts, FormRule};
use crate::game::{Board, Config, Game, PlayerId};
use crate::tools::Tools;
use rand::rngs::StdRng;
use serde::{de::DeserializeOwned, Deserialize, Deserializer};

pub struct Party {
    pub curses: Curses,
    pub tools: Tools,
}

impl Party {
    pub fn new(config: &Config, rng: &mut StdRng) -> Option<Self> {
        if !config.party || config.curses.is_empty() && config.tools.is_empty() {
            return None;
        }
        Some(Self { curses: Curses::new(config, rng), tools: Tools::new(config, rng) })
    }

    /// Nothing is left to chance in a lesson: no curses until the player gets one (see `Game::curse`),
    /// and each tool in turn.
    pub(crate) fn for_lesson(student: PlayerId, tiles: u16) -> Self {
        Self { curses: Curses::default(), tools: Tools::for_lesson(student, tiles) }
    }
}

/// Read a list of curses or tools, skipping any this version doesn't have, so that settings from
/// another version still load.
pub fn known<'de, D: Deserializer<'de>, T: DeserializeOwned>(from: D) -> Result<Vec<T>, D::Error> {
    let names = Vec::<serde_json::Value>::deserialize(from)?;
    Ok(names.into_iter().filter_map(|n| serde_json::from_value(n).ok()).collect())
}

/// The board as one player sees it, and what they may do with it.
#[derive(Clone, Debug)]
pub struct Sight {
    pub board: Board,
    pub forms: FormRule,
    pub min_len: u8,
}

impl Sight {
    pub fn plain(board: &Board, config: &Config) -> Self {
        Self { board: board.clone(), forms: config.form_rule, min_len: config.min_len }
    }
}

impl Game {
    /// The board and rules as `player` knows them, for bots.
    pub fn sight(&self, player: PlayerId) -> Sight {
        self.sight_of(&[player])
    }

    /// What `side` knows and may do between them, for tools that give advice. A curse that only one
    /// crewmate has doesn't get in the way.
    pub fn shared_sight(&self, side: Side) -> Sight {
        self.sight_of(&self.members(side).collect::<Vec<_>>())
    }

    fn sight_of(&self, players: &[PlayerId]) -> Sight {
        let fog: Vec<_> = players.iter().map(|&p| self.fogged(p)).collect();
        let down = self.face_down_for(players);
        let words = self.board.words.iter().filter(|w| !fog.iter().all(|f| f.contains(&w.id))).cloned().collect();
        let pot = self.board.pot.iter().filter(|t| !down.contains(&t.id)).copied().collect();
        let min_len = players.iter().map(|&p| self.ballast(p).unwrap_or(self.config.min_len)).min();
        Sight {
            board: Board { pot, words, places: self.board.places.clone() },
            forms: self.config.form_rule,
            min_len: min_len.unwrap_or(self.config.min_len),
        }
    }

    /// Loose tiles that none of these players can see yet.
    fn face_down_for(&self, players: &[PlayerId]) -> Vec<u16> {
        let Some((&first, rest)) = players.split_first() else { return vec![] };
        let mut down = self.face_down(first);
        for &p in rest {
            let too = self.face_down(p);
            down.retain(|t| too.contains(t));
        }
        down
    }

    /// Letters that may still turn up for `side`: tiles that are yet to be fished, and those that
    /// are face down until someone wakes.
    pub fn to_come(&self, side: Side) -> Counts {
        let mut to_come = self.undrawn();
        let down = self.face_down_for(&self.members(side).collect::<Vec<_>>());
        for t in self.board.pot.iter().filter(|t| down.contains(&t.id)) {
            to_come[(t.letter as u8 - b'a') as usize] += 1;
        }
        to_come
    }
}

/// A word's frequency on a scale from 0 (rare) to 100 (everyday). Advice only points at words from
/// 30 up, and those past 52 are as familiar as words get.
pub fn how_known(frequency: u8) -> u8 {
    ((frequency.clamp(30, 52) - 30) as u16 * 100 / 22) as u8
}

pub fn add(a: &Counts, b: &Counts) -> Counts {
    std::array::from_fn(|i| a[i] + b[i])
}

pub fn subtract(a: &Counts, b: &Counts) -> Counts {
    std::array::from_fn(|i| a[i] - b[i])
}
