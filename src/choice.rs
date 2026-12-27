//! When a word can be made in several ways, its caller gets to choose one. The game stands still
//! until they have.

use crate::board::{Board, PlayerId};
use crate::clock::PauseReason;
use crate::crew::Crew;
use crate::dict::Dictionary;
use crate::game::{Event, Game};
use crate::letters::Counts;
use crate::plan::Plan;
use std::cmp::Reverse;
use std::time::Duration;

/// How long a player has to choose. After that they get the best plan.
pub const CHOICE_PAUSE: Duration = Duration::from_secs(10);

/// A word that `player` has called, but not made yet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choice {
    pub player: PlayerId,
    pub word: String,
    /// Best first. The board can't change during a pause, so they stay possible.
    pub plans: Vec<Plan>,
}

impl Game {
    /// `player` calls `word`. If they have a real choice of how to make it, stop the game to let
    /// them choose. Returns whether it did.
    pub(crate) fn ask(&mut self, player: PlayerId, word: &str, now: u64, dict: &Dictionary) -> bool {
        if self.clock.is_paused(now) {
            return false;
        }
        let Ok(word) = self.may_call(player, word, dict) else { return false };
        let planner = self.board.planner(self.board.crew_of(player), dict, self.config.form_rule);
        let mut plans = planner.plans(&word, &Counts::of(&word));
        plans.sort_by_key(|plan| Reverse(planner.rank(plan)));

        let curses = self.config.party && !self.config.curses.is_empty();
        let asks = worth_asking(&plans, &self.board, player, curses);
        if asks {
            self.clock.pause(PauseReason::Choice(Choice { player, word, plans }), CHOICE_PAUSE, now);
        }
        asks
    }

    /// Make the word in the chosen way. The pause for it must be over.
    pub(crate) fn settle(&mut self, choice: Choice, way: usize, now: u64) -> Vec<Event> {
        let Choice { player, word, mut plans } = choice;
        self.make(player, word, plans.swap_remove(way), now)
    }
}

/// Whether `player` has a real choice between `plans`, which are sorted from best to worst.
///
/// With curses about, any two ways can differ: a word may hold one. Without them only the scores
/// matter, so there is nothing to ask if the best plan is as good as every other one against each
/// crew.
pub fn worth_asking(plans: &[Plan], board: &Board, player: PlayerId, curses: bool) -> bool {
    let [best, others @ ..] = plans else { return false };
    if curses {
        return !others.is_empty();
    }
    !others.iter().all(|other| as_good(best, other, board, player))
}

/// Whether `plan` takes at least as much from every other crew as `other` does, and no more from
/// `player`'s.
fn as_good(plan: &Plan, other: &Plan, board: &Board, player: PlayerId) -> bool {
    board.words_in_play().map(|(_, w)| board.crew_of(w.owner)).all(|crew| {
        let (this, that) = (letters_from(plan, board, crew), letters_from(other, board, crew));
        if crew == board.crew_of(player) { this <= that } else { this >= that }
    })
}

/// How many letters `plan` takes from `crew`.
fn letters_from(plan: &Plan, board: &Board, crew: Crew) -> usize {
    plan.taken(board).filter(|w| board.crew_of(w.owner) == crew).map(|w| w.text.len()).sum()
}

#[cfg(test)]
mod tests {
    use crate::board::{Place, Word, WordId};
    use crate::crew::Crew;
    use super::*;

    const ME: PlayerId = PlayerId(1);
    const BESS: PlayerId = PlayerId(2);
    const GUS: PlayerId = PlayerId(3);

    fn board(words: &[(PlayerId, &str)]) -> Board {
        let mut board = Board::default();
        for &(owner, text) in words {
            board.add_word(Word { owner, text: text.into(), tiles: vec![], took: vec![] });
        }
        board
    }

    fn taking(steals: &[u32]) -> Plan {
        let steals = steals.iter().copied().map(WordId).collect();
        Plan { steals, from_pot: Counts::NONE, letters_from_opponents: 0, letters_from_own_crew: 0 }
    }

    #[test]
    fn one_way_is_no_choice() {
        let b = board(&[(BESS, "tie")]);
        assert!(!worth_asking(&[], &b, ME, true));
        assert!(!worth_asking(&[taking(&[0])], &b, ME, true));
    }

    #[test]
    fn who_to_rob_is_a_choice() {
        let b = board(&[(BESS, "tie"), (GUS, "tie")]);
        assert!(worth_asking(&[taking(&[0]), taking(&[1])], &b, ME, false));
    }

    #[test]
    fn a_plan_that_is_better_against_everyone_needs_no_asking() {
        let b = board(&[(BESS, "tea"), (GUS, "ring"), (ME, "tan")]);
        let plans = [taking(&[0, 1]), taking(&[1]), taking(&[0]), taking(&[2]), taking(&[])];
        assert!(!worth_asking(&plans, &b, ME, false));
        assert!(worth_asking(&plans, &b, ME, true), "unless one of the words may be cursed");
    }

    #[test]
    fn using_up_my_own_word_counts_against_a_plan() {
        let b = board(&[(BESS, "tea"), (ME, "ring")]);
        assert!(worth_asking(&[taking(&[0, 1]), taking(&[])], &b, ME, false));
    }

    #[test]
    fn crewmates_count_as_one() {
        let mut b = board(&[(BESS, "tie"), (GUS, "tie")]);
        b.places = [BESS, GUS].map(|p| Place::new(p, Crew::under(GUS))).into();
        assert!(!worth_asking(&[taking(&[0]), taking(&[1])], &b, ME, false), "either way the same crew loses");
        b.places = [ME, GUS].map(|p| Place::new(p, Crew::under(GUS))).into();
        assert!(!worth_asking(&[taking(&[0]), taking(&[1])], &b, ME, false), "nobody robs a crewmate if they can help it");
    }

    #[test]
    fn the_same_scores_either_way_need_no_asking() {
        let b = board(&[(BESS, "tie"), (BESS, "hew")]);
        assert!(!worth_asking(&[taking(&[0]), taking(&[1])], &b, ME, false));
    }
}
