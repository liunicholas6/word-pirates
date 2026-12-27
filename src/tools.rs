//! Pirate tools, the other half of party mode.
//!
//! Tools belong to a crew, not to tiles. Every quarter of the game but the first starts with one for
//! whichever crew is last, and everybody is told. Everyone in the crew can use it. It lends a skill that
//! good players have, until the quarter is over. What the Treasure Map and the Bounty License point out is in `advice.rs`.

use crate::board::{PlayerId, WordId};
use crate::config::Config;
use crate::crew::Crew;
use crate::dict::Dictionary;
use crate::game::{Game, Phase, Reject};
use rand::{rngs::StdRng, seq::SliceRandom};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::ops::Range;
use std::time::Duration;

/// The game is split into this many parts. Each but the first brings one tool, until it's over.
const PARTS: u16 = 4;
/// It goes to whichever crew is last, once they are at least this many letters behind the leader.
const AWARD_GAP: usize = 5;
/// The game stops to announce a tool until everybody has read about it. This is only so that someone
/// who walked away doesn't hold it up forever.
pub const AWARD_PAUSE: Duration = Duration::from_secs(30);
/// How many treasures a map leads to.
const TREASURES: u8 = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Tool {
    /// Shows the next tile in the bag, and takes a word with it the moment it's fished.
    Spyglass,
    /// Shows which letters would steal or extend the best words on the table, and takes one of them
    /// the moment its letters are there.
    BountyLicense,
    /// Shows where the pieces of a good word are, a few times.
    TreasureMap,
}

impl Tool {
    pub const ALL: [Tool; 3] = [Tool::Spyglass, Tool::BountyLicense, Tool::TreasureMap];
}

/// A tool that a crew has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HeldTool {
    pub tool: Tool,
    /// Gone when this many tiles have been drawn.
    pub until: u16,
    /// Or once it has led to this many more words, for a Treasure Map.
    pub treasures: Option<u8>,
}

/// A word called before it can be made. It's taken as soon as it can be.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Queued {
    pub word: String,
    pub waits_for: WaitsFor,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WaitsFor {
    /// The tile in a Spyglass.
    NextTile,
    /// The letters that would turn this word into it, for a Bounty License.
    LettersFor(WordId),
}

/// A waiting word that `player` won't get after all.
pub struct Dropped {
    pub player: PlayerId,
    pub word: String,
    pub why: Reject,
}

/// Who has which tools, and which are still to come.
pub struct Tools {
    held: HashMap<Crew, Vec<HeldTool>>,
    /// Tools still to come, and when, in tiles drawn. In a close game one waits until somebody is
    /// far enough behind, or goes to nobody if its part of the game ends first.
    awards: Vec<(Tool, Range<u16>)>,
    /// One for each player at most.
    queued: BTreeMap<PlayerId, Queued>,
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
        Self {
            held: HashMap::new(),
            awards: schedule(deck.into_iter().cycle(), config.tiles),
            queued: BTreeMap::new(),
            student: None,
        }
    }

    /// In a lesson, `student` gets each tool in turn, whoever is last.
    pub(crate) fn for_lesson(student: PlayerId, tiles: u16) -> Self {
        Self {
            held: HashMap::new(),
            awards: schedule(Tool::ALL.into_iter(), tiles),
            queued: BTreeMap::new(),
            student: Some(student),
        }
    }

    /// In a lesson, whoever runs it announces new tools, instead of the game.
    pub(crate) fn in_a_lesson(&self) -> bool {
        self.student.is_some()
    }

    fn give(&mut self, crew: Crew, tool: Tool, until: u16) {
        let treasures = (tool == Tool::TreasureMap).then_some(TREASURES);
        self.held.entry(crew).or_default().push(HeldTool { tool, until, treasures });
    }
}

impl Game {
    /// The tools `player` can use: their own, or their crew's.
    pub fn tools(&self, player: PlayerId) -> &[HeldTool] {
        self.tools_of(self.board.crew_of(player))
    }

    pub fn tools_of(&self, crew: Crew) -> &[HeldTool] {
        self.party.as_ref().and_then(|p| p.tools.held.get(&crew)).map_or(&[], |t| t)
    }

    pub fn has_tool(&self, player: PlayerId, tool: Tool) -> bool {
        self.tools(player).iter().any(|t| t.tool == tool)
    }

    /// Give `player` a tool, along with their crew, until this many tiles have been drawn.
    pub fn give_tool(&mut self, player: PlayerId, tool: Tool, until: u16) {
        let crew = self.board.crew_of(player);
        if let Some(party) = &mut self.party {
            party.tools.give(crew, tool, until);
        }
    }

    /// `player` took the word that their Treasure Map, or their crew's, led to. After a few of those it's used up.
    pub fn found_treasure(&mut self, player: PlayerId) {
        let crew = self.board.crew_of(player);
        if let Some(held) = self.party.as_mut().and_then(|p| p.tools.held.get_mut(&crew)) {
            held.iter_mut().filter_map(|t| t.treasures.as_mut()).for_each(|n| *n -= 1);
            held.retain(|t| t.treasures != Some(0));
        }
    }

    /// The word `player` will take as soon as they can.
    pub fn queued(&self, player: PlayerId) -> Option<&Queued> {
        self.party.as_ref()?.tools.queued.get(&player)
    }

    /// `player` calls a word that needs the tile in their Spyglass. If that will do, the word waits
    /// for the tile, in place of any other they had waiting.
    pub fn queue(&mut self, player: PlayerId, word: &str, dict: &Dictionary) -> Result<(), Reject> {
        let word = self.may_call(player, word, dict)?;
        if !self.has_tool(player, Tool::Spyglass) {
            return Err(Reject::MissingLetters);
        }
        self.with_next_tile(player, &word, dict)?;
        self.put_in_queue(player, Queued { word, waits_for: WaitsFor::NextTile });
        Ok(())
    }

    /// `player` calls a word that would take `target`, once all its letters are there. If they can
    /// still turn up, the word waits for them, in place of any other they had waiting.
    pub fn queue_steal(&mut self, player: PlayerId, word: &str, target: WordId, dict: &Dictionary) -> Result<(), Reject> {
        let word = self.may_call(player, word, dict)?;
        if !self.has_tool(player, Tool::BountyLicense) {
            return Err(Reject::MissingLetters);
        }
        self.may_still_take(player, &word, target, dict)?;
        self.put_in_queue(player, Queued { word, waits_for: WaitsFor::LettersFor(target) });
        Ok(())
    }

    fn put_in_queue(&mut self, player: PlayerId, queued: Queued) {
        if let Some(party) = &mut self.party {
            party.tools.queued.insert(player, queued);
        }
    }

    /// Whether `player` can take `target` with `word` now, or might be able to later.
    fn may_still_take(&self, player: PlayerId, word: &str, target: WordId, dict: &Dictionary) -> Result<(), Reject> {
        self.long_enough(player, word)?;
        let letters = self.board.letters_added(word, target).ok_or(Reject::MissingLetters)?;
        let old = &self.board.words[target].text;
        if dict.is_blocked(word, old, self.config.form_rule) {
            return Err(Reject::BlockedForm { word: old.clone() });
        }
        let reach = self.board.pot_counts() + self.undrawn();
        let possible = word.len() > old.len() && letters.fits_in(&reach);
        possible.then_some(()).ok_or(Reject::MissingLetters)
    }

    /// Whether Ballast lets `player` call `word`.
    pub(crate) fn long_enough(&self, player: PlayerId, word: &str) -> Result<(), Reject> {
        match self.ballast(player) {
            Some(min) if word.len() < min as usize => Err(Reject::Ballast { min }),
            _ => Ok(()),
        }
    }

    /// `player` changed their mind.
    pub fn unqueue(&mut self, player: PlayerId) {
        if let Some(party) = &mut self.party {
            party.tools.queued.remove(&player);
        }
    }

    /// Tiles moved, maybe because one was `fished`: these words are to be taken now, before anyone else
    /// can call.
    pub(crate) fn queue_due(&mut self, fished: bool, dict: &Dictionary) -> Vec<(PlayerId, String)> {
        let waiting = self.party.iter().flat_map(|p| &p.tools.queued);
        let due: Vec<_> = waiting
            .filter(|(&player, q)| match q.waits_for {
                WaitsFor::NextTile => fished,
                WaitsFor::LettersFor(_) => {
                    let ready = self.board.plan(&q.word, player, dict, self.config.form_rule).is_ok();
                    ready && self.asleep(player).is_none()
                }
            })
            .map(|(&player, q)| (player, q.word.clone()))
            .collect();
        due.iter().for_each(|(player, _)| self.unqueue(*player));
        due
    }

    /// Drops every waiting word that has become impossible, and says why. `by` just took a word, if
    /// anybody did.
    pub(crate) fn recheck_queue(&mut self, by: Option<PlayerId>, dict: &Dictionary) -> Vec<Dropped> {
        let waiting = self.party.iter().flat_map(|p| &p.tools.queued);
        let off: Vec<_> = waiting
            .filter_map(|(&player, q)| {
                let why = match q.waits_for {
                    WaitsFor::NextTile => self.with_next_tile(player, &q.word, dict),
                    WaitsFor::LettersFor(_) if !self.has_tool(player, Tool::BountyLicense) => Err(Reject::LicenseExpired),
                    WaitsFor::LettersFor(target) => self.may_still_take(player, &q.word, target, dict),
                }
                .err()?;
                let why = match (why, by) {
                    (Reject::MissingLetters | Reject::OnlyRearranged { .. } | Reject::BlockedForm { .. }, Some(by)) if by != player => {
                        Reject::TooLate { by }
                    }
                    (why, _) => why,
                };
                Some(Dropped { player, word: q.word.clone(), why })
            })
            .collect();
        off.iter().for_each(|d| self.unqueue(d.player));
        off
    }

    /// Whether `player` will be able to take `word` as soon as the next tile is fished.
    fn with_next_tile(&self, player: PlayerId, word: &str, dict: &Dictionary) -> Result<(), Reject> {
        // Whoever just fell asleep fishes the next tile themselves, and that doesn't wake them.
        if let Some(sleep) = self.asleep(player) {
            return Err(Reject::Asleep(sleep));
        }
        self.long_enough(player, word)?;
        let next = self.bag.next().ok_or(Reject::MissingLetters)?;
        let mut board = self.board.clone();
        board.add_to_pot(*next);
        board.plan(word, player, dict, self.config.form_rule).map(|_| ())
    }

    /// A tile was drawn: a tool may be used up, and it may be time for a new one. Returns who got it.
    pub(crate) fn tile_drawn(&mut self) -> Option<(Crew, Tool)> {
        let drawn = self.drawn();
        // The last one stays through last call.
        let tools = &mut self.party.as_mut().filter(|_| self.phase == Phase::Fishing)?.tools;
        tools.held.values_mut().for_each(|held| held.retain(|t| drawn < t.until));
        let student = tools.student;
        let due = tools.awards.iter().position(|(_, when)| when.contains(&drawn))?;
        let crew = match student {
            Some(student) => self.board.crew_of(student),
            None => self.trailing_crew()?,
        };
        let tools = &mut self.party.as_mut()?.tools;
        let (tool, when) = tools.awards.remove(due);
        tools.give(crew, tool, when.end);
        Some((crew, tool))
    }

    /// The crew with the lowest score, if it's far enough behind the leader to get some help. One of them,
    /// if several are level.
    fn trailing_crew(&mut self) -> Option<Crew> {
        let score = |crew: &Crew| self.board.crew_score(*crew);
        let crews = self.board.crews(self.present());
        let least = crews.iter().map(score).min()?;
        let most = crews.iter().map(score).max()?;
        let last: Vec<Crew> = crews.into_iter().filter(|crew| score(crew) == least).collect();
        if most < least + AWARD_GAP {
            return None;
        }
        last.choose(&mut self.rng).copied()
    }
}
