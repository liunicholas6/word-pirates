//! When a word can be made in several ways, its caller gets to choose one. The game stands still
//! until they have.

use crate::board::{Board, PlayerId};
use crate::clock::PauseReason;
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
        let asks = worth_asking(&plans, &self.board, curses);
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

/// Whether the player who called the word should choose between these `plans`. They should whenever it
/// could matter which one is used, even if one looks worse: using your own word can keep it safe from
/// the others.
///
/// The one thing that never matters is which of two equal words a player loses. With curses about, not
/// even those are the same: either may hold one.
pub fn worth_asking(plans: &[Plan], board: &Board, curses: bool) -> bool {
    let [first, others @ ..] = plans else { return false };
    if curses {
        return !others.is_empty();
    }
    others.iter().any(|other| losses(other, board) != losses(first, board))
}

/// Who loses which words to `plan`, in a fixed order.
fn losses<'a>(plan: &'a Plan, board: &'a Board) -> Vec<(PlayerId, &'a str)> {
    let mut losses: Vec<_> = plan.taken(board).map(|w| (w.owner, w.text.as_str())).collect();
    losses.sort_unstable();
    losses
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
        assert!(!worth_asking(&[], &b, true));
        assert!(!worth_asking(&[taking(&[0])], &b, true));
    }

    #[test]
    fn who_to_rob_is_a_choice() {
        let b = board(&[(BESS, "tie"), (GUS, "tie")]);
        assert!(worth_asking(&[taking(&[0]), taking(&[1])], &b, false));
    }

    #[test]
    fn a_way_that_looks_worse_is_still_a_choice() {
        let b = board(&[(BESS, "tea"), (ME, "ring")]);
        assert!(worth_asking(&[taking(&[0]), taking(&[])], &b, false), "Bess may not be the one to beat");
        assert!(worth_asking(&[taking(&[]), taking(&[1])], &b, false), "using RING keeps it from being stolen");
        assert!(worth_asking(&[taking(&[0, 1]), taking(&[0])], &b, false));
    }

    #[test]
    fn which_crewmate_to_rob_is_a_choice() {
        let mut b = board(&[(BESS, "tie"), (GUS, "tie")]);
        b.places = [BESS, GUS].map(|p| Place::new(p, Crew::under(GUS))).into();
        assert!(worth_asking(&[taking(&[0]), taking(&[1])], &b, false));
    }

    #[test]
    fn which_word_a_player_loses_is_a_choice_unless_they_are_equal() {
        let b = board(&[(BESS, "tie"), (BESS, "hew"), (BESS, "tie"), (GUS, "ring")]);
        assert!(worth_asking(&[taking(&[0]), taking(&[1])], &b, false));
        assert!(!worth_asking(&[taking(&[0]), taking(&[2])], &b, false));
        assert!(!worth_asking(&[taking(&[0, 3]), taking(&[2, 3])], &b, false));
        assert!(worth_asking(&[taking(&[0]), taking(&[2]), taking(&[1])], &b, false));
        assert!(worth_asking(&[taking(&[0]), taking(&[2])], &b, true), "either may be cursed");
    }
}
