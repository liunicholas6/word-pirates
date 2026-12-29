//! Party mode: curses for whoever holds them (`curses.rs`), and pirate tools for whoever is behind
//! (`tools.rs`). The two have nothing to do with each other, except that both change what a player
//! gets to see. Words that wait for something are in `queue.rs`.

use crate::board::{Board, PlayerId, TileId, Word, WordId};
use crate::config::Config;
use crate::crew::Crew;
use crate::curses::Naps;
use crate::dict::{Dictionary, FormRule};
use crate::game::Game;
use crate::letters::{Counts, Letter};
use crate::plan::{Plan, Planner};
use crate::queue::Queue;
use crate::tools::Tools;
use rand::rngs::StdRng;
use serde::{de::DeserializeOwned, Deserialize, Deserializer};

pub struct Party {
    pub naps: Naps,
    pub tools: Tools,
    pub queue: Queue,
}

impl Party {
    pub(crate) fn new(config: &Config, rng: &mut StdRng) -> Option<Self> {
        if !config.party || config.curses.is_empty() && config.tools.is_empty() {
            return None;
        }
        Some(Self { naps: Naps::default(), tools: Tools::new(config, rng), queue: Queue::default() })
    }

    /// Nothing is left to chance in a lesson: each tool comes in turn.
    pub(crate) fn for_lesson(student: PlayerId, tiles: u16) -> Self {
        Self { naps: Naps::default(), tools: Tools::for_lesson(student, tiles), queue: Queue::default() }
    }
}

/// Read a list of curses or tools, skipping any this version doesn't have, so that settings from
/// another version still load.
pub fn known<'de, D: Deserializer<'de>, T: DeserializeOwned>(from: D) -> Result<Vec<T>, D::Error> {
    let names = Vec::<serde_json::Value>::deserialize(from)?;
    Ok(names.into_iter().filter_map(|n| serde_json::from_value(n).ok()).collect())
}

/// The words and loose tiles that a player can see, and what they may do with them.
#[derive(Clone, Debug)]
pub struct Sight {
    /// With only what they can see in `pot` and `in_play`. It still knows every other tile and word, and
    /// which tiles are cursed, so don't hand it out.
    board: Board,
    pub forms: FormRule,
    pub min_len: u8,
}

impl Sight {
    pub fn plain(board: &Board, config: &Config) -> Self {
        Self { board: board.clone(), forms: config.form_rule, min_len: config.min_len }
    }

    pub fn words(&self) -> impl Iterator<Item = (WordId, &Word)> {
        self.board.words_in_play()
    }

    pub fn words_of(&self, player: PlayerId) -> impl Iterator<Item = &Word> {
        self.board.words_of(player)
    }

    /// The loose tiles.
    pub fn pot(&self) -> &[TileId] {
        &self.board.pot
    }

    pub fn pot_counts(&self) -> Counts {
        self.board.pot_counts()
    }

    /// The letter that was fished last, of those that are still loose.
    pub fn newest(&self) -> Option<Letter> {
        self.board.pot.iter().max().map(|&t| self.board.tiles[t].letter)
    }

    /// See `Board::letters_added`.
    pub fn letters_added(&self, word: &str, target: WordId) -> Option<Counts> {
        self.board.letters_added(word, target)
    }

    pub fn crew_of(&self, player: PlayerId) -> Crew {
        self.board.crew_of(player)
    }

    pub fn planner<'a>(&'a self, crew: Crew, dict: &'a Dictionary) -> Planner<'a> {
        self.board.planner(crew, dict, self.forms)
    }

    /// The words that a plan made here takes.
    pub fn taken<'a>(&'a self, plan: &'a Plan) -> impl Iterator<Item = &'a Word> {
        plan.taken(&self.board)
    }
}

impl Game {
    /// The board and rules as `player` knows them, for bots.
    pub fn sight(&self, player: PlayerId) -> Sight {
        self.sight_of(&[player])
    }

    /// What `crew` knows and may do between them, for tools that give advice. A curse that only one
    /// crewmate has doesn't get in the way.
    pub fn shared_sight(&self, crew: Crew) -> Sight {
        self.sight_of(&self.members(crew).collect::<Vec<_>>())
    }

    fn sight_of(&self, players: &[PlayerId]) -> Sight {
        let fog: Vec<_> = players.iter().map(|&p| self.fogged(p)).collect();
        let down = self.face_down_for(players);
        let in_play = self.board.in_play.iter().filter(|id| !fog.iter().all(|f| f.contains(id))).copied().collect();
        let pot = self.board.pot.iter().filter(|t| !down.contains(t)).copied().collect();
        let min_len = players.iter().map(|&p| self.ballast(p).unwrap_or(self.config.min_len)).min();
        Sight {
            board: Board { pot, in_play, ..self.board.clone() },
            forms: self.config.form_rule,
            min_len: min_len.unwrap_or(self.config.min_len),
        }
    }

    /// Loose tiles that none of these players can see yet.
    fn face_down_for(&self, players: &[PlayerId]) -> Vec<TileId> {
        let Some((&first, rest)) = players.split_first() else { return vec![] };
        let mut down = self.face_down(first);
        for &p in rest {
            let too = self.face_down(p);
            down.retain(|t| too.contains(t));
        }
        down
    }

    /// Letters that may still turn up for `crew`: tiles that are yet to be fished, and those that
    /// are face down until someone wakes.
    pub fn to_come(&self, crew: Crew) -> Counts {
        let down = self.face_down_for(&self.members(crew).collect::<Vec<_>>());
        let face_down: Counts = self.board.tiles.spell(&down).collect();
        self.undrawn() + face_down
    }
}

/// A word's frequency on a scale from 0 (rare) to 100 (everyday). Advice only points at words from
/// 30 up, and those past 52 are as familiar as words get.
pub fn how_known(frequency: u8) -> u8 {
    ((frequency.clamp(30, 52) - 30) as u16 * 100 / 22) as u8
}
