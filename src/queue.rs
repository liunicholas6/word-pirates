//! Words that are called before they can be made. Each waits for what it needs, and is taken the moment
//! that's there. The pirate tools allow it (`tools.rs`), by showing what is to come.

use crate::board::{PlayerId, WordId};
use crate::dict::Dictionary;
use crate::game::{Game, Reject};
use crate::tools::Tool;
use std::collections::BTreeMap;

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

impl WaitsFor {
    /// The tool that lets a word wait for this.
    pub fn tool(self) -> Tool {
        match self {
            WaitsFor::NextTile => Tool::Spyglass,
            WaitsFor::LettersFor(_) => Tool::BountyLicense,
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

    /// Tiles moved, maybe because one was `fished`: these words are to be taken now, before anyone else
    /// can call.
    pub(crate) fn queue_due(&mut self, fished: bool, dict: &Dictionary) -> Vec<(PlayerId, String)> {
        let waiting = self.party.iter().flat_map(|p| &p.queue.0);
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
        let waiting = self.party.iter().flat_map(|p| &p.queue.0);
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
}
