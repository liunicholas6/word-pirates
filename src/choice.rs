//! When a word can be made in several ways, whether its caller should get to choose.

use crate::game::{Board, Plan, PlayerId};

/// Whether `player` has a real choice between `plans`, which are sorted from best to worst.
///
/// With curses about, any two ways can differ: a word may hold one. Without them only the scores
/// matter, so there is nothing to ask if the best plan is as good as every other one against each
/// player.
pub fn worth_asking(plans: &[Plan], board: &Board, player: PlayerId, curses: bool) -> bool {
    let [best, others @ ..] = plans else { return false };
    if curses {
        return !others.is_empty();
    }
    !others.iter().all(|other| as_good(best, other, board, player))
}

/// Whether `plan` takes at least as much from every opponent as `other` does, and no more from
/// `player`.
fn as_good(plan: &Plan, other: &Plan, board: &Board, player: PlayerId) -> bool {
    board.words.iter().map(|w| w.owner).all(|owner| {
        let (ours, theirs) = (letters_from(plan, board, owner), letters_from(other, board, owner));
        if owner == player { ours <= theirs } else { ours >= theirs }
    })
}

/// How many letters `plan` takes from `owner`.
fn letters_from(plan: &Plan, board: &Board, owner: PlayerId) -> usize {
    plan.steals.iter().map(|&i| &board.words[i]).filter(|w| w.owner == owner).map(|w| w.text.len()).sum()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::BoardWord;

    const ME: PlayerId = 1;
    const BESS: PlayerId = 2;
    const GUS: PlayerId = 3;

    fn board(words: &[(PlayerId, &str)]) -> Board {
        let words = words.iter().enumerate();
        let words = words.map(|(i, &(owner, text))| BoardWord {
            id: i as u32,
            owner,
            text: text.into(),
            tiles: vec![],
            past: vec![],
        });
        Board { pot: vec![], words: words.collect() }
    }

    fn taking(steals: &[usize]) -> Plan {
        Plan { steals: steals.to_vec(), from_pot: [0; 26], letters_from_opponents: 0, letters_from_self: 0 }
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
    fn the_same_scores_either_way_need_no_asking() {
        let b = board(&[(BESS, "tie"), (BESS, "hew")]);
        assert!(!worth_asking(&[taking(&[0]), taking(&[1])], &b, ME, false));
    }
}
