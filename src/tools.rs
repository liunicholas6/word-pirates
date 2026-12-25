//! Pirate tools, the other half of party mode.
//!
//! Tools belong to players, not tiles. Every quarter of the game but the first starts with one for
//! whoever is last, and everybody is told. It lends a skill that good players have, until the
//! quarter is over. What the Treasure Map and the Bounty License point out is in `advice.rs`.

use crate::game::{Config, Event, Game, Phase, PlayerId};
use rand::{rngs::StdRng, seq::SliceRandom};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::ops::Range;

/// The game is split into this many parts. Each but the first brings one tool, until it's over.
const PARTS: u16 = 4;
/// It goes to whoever is last, once they are at least this many letters behind the leader.
const AWARD_GAP: usize = 5;
/// The game stops for this long to announce a tool, unless everybody is ready sooner.
pub const AWARD_MS: u64 = 10_000;
/// How many treasures a map leads to.
const TREASURES: u8 = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Tool {
    /// Shows the next tile in the bag.
    Spyglass,
    /// Shows which letters would steal or extend the best words on the table.
    BountyLicense,
    /// Shows where the pieces of a good word are, a few times.
    TreasureMap,
}

impl Tool {
    pub const ALL: [Tool; 3] = [Tool::Spyglass, Tool::BountyLicense, Tool::TreasureMap];
}

/// A tool somebody has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HeldTool {
    pub tool: Tool,
    /// Gone when this many tiles have been drawn.
    pub until: u16,
    /// Or once it has led to this many more words, for a Treasure Map.
    pub treasures: Option<u8>,
}

/// Who has which tools, and which are still to come.
pub struct Tools {
    held: HashMap<PlayerId, Vec<HeldTool>>,
    /// Tools still to come, and when, in tiles drawn. In a close game one waits until somebody is
    /// far enough behind, or goes to nobody if its part of the game ends first.
    awards: Vec<(Tool, Range<u16>)>,
    /// In a lesson, all tools go to this player.
    student: Option<PlayerId>,
}

/// One tool for each part of the game but the first.
fn schedule(tools: impl Iterator<Item = Tool>, tiles: u16) -> Vec<(Tool, Range<u16>)> {
    let start = |i: u16| i * tiles / PARTS;
    tools.zip((1..PARTS).map(|i| start(i)..start(i + 1))).collect()
}

impl Tools {
    pub(crate) fn new(config: &Config, rng: &mut StdRng) -> Self {
        // Dealt like a deck, so that none comes twice before all have come once.
        let mut deck = config.tools.clone();
        deck.shuffle(rng);
        Self { held: HashMap::new(), awards: schedule(deck.into_iter().cycle(), config.tiles), student: None }
    }

    /// In a lesson, `student` gets each tool in turn, whoever is last.
    pub(crate) fn for_lesson(student: PlayerId, tiles: u16) -> Self {
        Self { held: HashMap::new(), awards: schedule(Tool::ALL.into_iter(), tiles), student: Some(student) }
    }
}

impl Game {
    pub fn tools(&self, player: PlayerId) -> &[HeldTool] {
        self.party.as_ref().and_then(|p| p.tools.held.get(&player)).map_or(&[], |t| t)
    }

    pub fn has_tool(&self, player: PlayerId, tool: Tool) -> bool {
        self.tools(player).iter().any(|t| t.tool == tool)
    }

    /// Give `player` a tool until this many tiles have been drawn.
    pub fn give_tool(&mut self, player: PlayerId, tool: Tool, until: u16) {
        let treasures = (tool == Tool::TreasureMap).then_some(TREASURES);
        if let Some(party) = &mut self.party {
            party.tools.held.entry(player).or_default().push(HeldTool { tool, until, treasures });
        }
    }

    /// `player` took the word their Treasure Map led to. After a few of those it's used up.
    pub fn found_treasure(&mut self, player: PlayerId) {
        if let Some(held) = self.party.as_mut().and_then(|p| p.tools.held.get_mut(&player)) {
            held.iter_mut().filter_map(|t| t.treasures.as_mut()).for_each(|n| *n -= 1);
            held.retain(|t| t.treasures != Some(0));
        }
    }

    /// A tile was drawn: a tool may be used up, and it may be time for a new one.
    pub(crate) fn tile_drawn(&mut self) -> Option<Event> {
        let drawn = self.drawn;
        // The last one stays through last call.
        let tools = &mut self.party.as_mut().filter(|_| self.phase == Phase::Flipping)?.tools;
        tools.held.values_mut().for_each(|held| held.retain(|t| drawn < t.until));
        let student = tools.student;
        let due = tools.awards.iter().position(|(_, when)| when.contains(&drawn))?;
        let scores: Vec<(PlayerId, usize)> = self.present().map(|p| (p, self.board.score(p))).collect();
        let least = scores.iter().map(|s| s.1).min()?;
        let most = scores.iter().map(|s| s.1).max()?;
        let last: Vec<PlayerId> = scores.iter().filter(|s| s.1 == least).map(|s| s.0).collect();
        let player = match student {
            Some(student) => student,
            None if most < least + AWARD_GAP => return None,
            None => *last.choose(&mut self.rng)?,
        };
        let (tool, when) = self.party.as_mut()?.tools.awards.remove(due);
        self.give_tool(player, tool, when.end);
        Some(Event::Equipped { player, tool })
    }
}
