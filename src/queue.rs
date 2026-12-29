//! Words that are called before they can be taken. Each waits for what it needs, and is taken the moment
//! that's there. The pirate tools allow it (`tools.rs`), by showing what is to come. So does Rum
//! (`curses.rs`), for whoever is asleep.

use crate::board::{Board, PlayerId, WordId};
use crate::dict::Dictionary;
use crate::game::{Game, Reject};
use crate::tools::Tool;
use std::collections::BTreeMap;

/// A word called before it can be taken. It's taken as soon as it can be.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Queued {
    pub word: String,
    pub waits_for: WaitsFor,
}

/// What a word needs before it can be taken. Its player must be awake as well.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WaitsFor {
    /// Only for its player to wake up.
    Waking,
    /// The tile in a Spyglass.
    NextTile,
    /// The letters that would turn this word into it, for a Bounty License.
    LettersFor(WordId),
}

impl WaitsFor {
    /// The tool that lets a word wait for this, if it takes one.
    pub fn tool(self) -> Option<Tool> {
        match self {
            WaitsFor::Waking => None,
            WaitsFor::NextTile => Some(Tool::Spyglass),
            WaitsFor::LettersFor(_) => Some(Tool::BountyLicense),
        }
    }
}

/// A waiting word that `player` won't get after all.
pub struct Dropped {
    pub player: PlayerId,
    pub word: String,
    pub why: Reject,
}

/// The words that are waiting, one for each player at most.
#[derive(Default)]
pub struct Queue(BTreeMap<PlayerId, Queued>);

impl Game {
    /// The word `player` will take as soon as they can.
    pub fn queued(&self, player: PlayerId) -> Option<&Queued> {
        self.party.as_ref()?.queue.0.get(&player)
    }

    /// `player` calls a word in their sleep. If it can be made now, it waits until they wake, in place
    /// of any other they had waiting.
    pub fn queue_for_waking(&mut self, player: PlayerId, word: &str, now: u64, dict: &Dictionary) -> Result<(), Reject> {
        let word = self.may_queue(player, word, dict)?;
        self.plan_for(player, &word, now, dict)?;
        self.put_in_queue(player, Queued { word, waits_for: WaitsFor::Waking });
        Ok(())
    }

    /// `player` calls a word that needs the tile in their Spyglass. If that will do, the word waits
    /// for the tile, in place of any other they had waiting.
    pub fn queue_for_next_tile(&mut self, player: PlayerId, word: &str, dict: &Dictionary) -> Result<(), Reject> {
        let word = self.may_queue(player, word, dict)?;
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
        let word = self.may_queue(player, word, dict)?;
        if !self.has_tool(player, Tool::BountyLicense) {
            return Err(Reject::MissingLetters);
        }
        self.may_still_take(player, &word, target, dict)?;
        self.put_in_queue(player, Queued { word, waits_for: WaitsFor::LettersFor(target) });
        Ok(())
    }

    fn put_in_queue(&mut self, player: PlayerId, queued: Queued) {
        if let Some(party) = &mut self.party {
            party.queue.0.insert(player, queued);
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

    /// `player` changed their mind.
    pub fn unqueue(&mut self, player: PlayerId) {
        if let Some(party) = &mut self.party {
            party.queue.0.remove(&player);
        }
    }

    /// Nothing can be taken any more.
    pub(crate) fn clear_queue(&mut self) {
        if let Some(party) = &mut self.party {
            party.queue = Queue::default();
        }
    }

    /// The tile that these words were waiting for has been fished. Now it's only up to their players.
    pub(crate) fn next_tile_is_here(&mut self) {
        let waiting = self.party.iter_mut().flat_map(|p| p.queue.0.values_mut());
        waiting.filter(|q| q.waits_for == WaitsFor::NextTile).for_each(|q| q.waits_for = WaitsFor::Waking);
    }

    /// Tiles moved: these words are to be taken now, before anyone else
    /// can call.
    pub(crate) fn queue_due(&mut self, dict: &Dictionary) -> Vec<(PlayerId, String)> {
        let waiting = self.party.iter().flat_map(|p| &p.queue.0);
        let due: Vec<_> = waiting
            .filter(|(&player, _)| self.asleep(player).is_none())
            .filter(|(&player, q)| match q.waits_for {
                WaitsFor::Waking => true,
                WaitsFor::NextTile => false,
                WaitsFor::LettersFor(_) => self.board.plan(&q.word, player, dict, self.config.form_rule).is_ok(),
            })
            .map(|(&player, q)| (player, q.word.clone()))
            .collect();
        due.iter().for_each(|(player, _)| self.unqueue(*player));
        due
    }

    /// Drops every waiting word that has become impossible, and says why. `by` just took a word, if
    /// anybody did.
    pub(crate) fn recheck_queue(&mut self, by: Option<PlayerId>, dict: &Dictionary) -> Vec<Dropped> {
        let waiting = self.party.iter().flat_map(|p| &p.queue.0);
        let off: Vec<_> = waiting
            .filter_map(|(&player, q)| {
                let why = match q.waits_for {
                    WaitsFor::Waking => self.on_board(&self.board, player, &q.word, dict),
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
        let next = self.bag.next().ok_or(Reject::MissingLetters)?;
        let mut board = self.board.clone();
        board.add_to_pot(*next);
        self.on_board(&board, player, word, dict)
    }

    /// Whether `player` could take `word`, if they were awake and this were the board.
    fn on_board(&self, board: &Board, player: PlayerId, word: &str, dict: &Dictionary) -> Result<(), Reject> {
        self.long_enough(player, word)?;
        board.plan(word, player, dict, self.config.form_rule).map(|_| ())
    }
}
