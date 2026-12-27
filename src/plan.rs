//! How a word can be made from what's on the board.

use crate::board::{Board, BoardWord, PlayerId};
use crate::crew::Side;
use crate::dict::{Dictionary, FormRule};
use crate::game::Reject;
use crate::letters::Counts;
use std::cmp::Reverse;

/// How a word would be made: which words it takes and which loose letters it uses.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    /// Positions in `Board::words`.
    pub steals: Vec<usize>,
    pub from_pot: Counts,
    pub letters_from_opponents: usize,
    /// From the player's own words and those of their crewmates.
    pub letters_from_own_side: usize,
}

impl Plan {
    /// The words it takes from this board.
    pub fn taken<'a>(&'a self, board: &'a Board) -> impl Iterator<Item = &'a BoardWord> {
        self.steals.iter().map(|&i| &board.words[i])
    }
}

impl Board {
    /// Work out how `player` would make `word`.
    ///
    /// A word uses whole words from the board plus loose tiles. Taking a single word needs at
    /// least one loose tile; joining two or more needs none. When there are several ways, pick
    /// the one that takes the most letters from opponents, then the one that uses fewest of the
    /// player's own and their crewmates', then the one that hurts the leader most.
    pub fn plan(&self, word: &str, player: PlayerId, dict: &Dictionary, rule: FormRule) -> Result<Plan, Reject> {
        self.planner(player, dict, rule).plan(word, &Counts::of(word))
    }

    /// For planning many words on the same board.
    pub fn planner<'a>(&'a self, player: PlayerId, dict: &'a Dictionary, rule: FormRule) -> Planner<'a> {
        let words = self.words.iter().map(|w| Counts::of(&w.text)).collect();
        Planner { board: self, pot: self.pot_counts(), words, side: self.side(player), dict, rule }
    }
}

/// Plans words on one board for one player. Counts the letters on the board only once.
pub struct Planner<'a> {
    board: &'a Board,
    pot: Counts,
    /// The letters of each of `Board::words`.
    words: Vec<Counts>,
    /// Who it's for.
    side: Side,
    dict: &'a Dictionary,
    rule: FormRule,
}

impl<'a> Planner<'a> {
    /// The best way to make `word`, or why there is none. `target` is the letters of `word`. See
    /// `Board::plan`.
    pub fn plan(&self, word: &str, target: &Counts) -> Result<Plan, Reject> {
        // Most words fail here, before anything slower is tried.
        if !self.in_reach(target) {
            return Err(Reject::MissingLetters);
        }
        let usable = self.usable(target);
        let (banned, allowed): (Vec<_>, Vec<_>) = usable.iter().partition(|(i, _)| self.bans(*i, word));
        if let Some(plan) = self.best(self.ways(&allowed, *target)) {
            return Ok(plan);
        }

        // What if there were no form rule?
        if let Some(plan) = self.best(self.ways(&usable, *target)) {
            if let Some(&i) = plan.steals.iter().find(|&&i| self.bans(i, word)) {
                return Err(Reject::BlockedForm { word: self.board.words[i].text.clone() });
            }
        }
        let same_letters = |words: &[(usize, Counts)]| words.iter().rfind(|(_, c)| c == target).map(|(i, _)| *i);
        match same_letters(&allowed).or(same_letters(&banned)) {
            Some(i) => Err(Reject::OnlyRearranged { word: self.board.words[i].text.clone() }),
            None => Err(Reject::MissingLetters),
        }
    }

    /// Every way to make `word`, in no particular order.
    pub fn plans(&self, word: &str, target: &Counts) -> Vec<Plan> {
        let mut allowed = self.usable(target);
        allowed.retain(|(i, _)| !self.bans(*i, word));
        self.ways(&allowed, *target).collect()
    }

    /// How good a plan is. Highest wins.
    pub fn rank(&self, plan: &Plan) -> Rank {
        let victims = plan.steals.iter().map(|&i| self.owned_by(i)).filter(|&side| side != self.side);
        Rank {
            from_opponents: plan.letters_from_opponents,
            from_own_side: Reverse(plan.letters_from_own_side),
            top_victim: victims.map(|side| self.board.side_score(side)).max().unwrap_or(0),
            words: Reverse(plan.steals.len()),
        }
    }

    /// The highest ranked of these. The first one, if several are level.
    fn best(&self, plans: impl Iterator<Item = Plan>) -> Option<Plan> {
        plans.min_by_key(|plan| Reverse(self.rank(plan)))
    }

    /// Whose word is at this position.
    fn owned_by(&self, i: usize) -> Side {
        self.board.side(self.board.words[i].owner)
    }

    /// The letters are all on the board, though perhaps not in words that can be taken whole.
    fn in_reach(&self, target: &Counts) -> bool {
        let words = self.words.iter().filter(|c| c.fits_in(target));
        target.fits_in(&words.fold(self.pot, |reach, c| reach + *c))
    }

    /// The words that fit inside these letters, with their positions.
    fn usable(&self, target: &Counts) -> Vec<(usize, Counts)> {
        self.words.iter().enumerate().filter(|(_, c)| c.fits_in(target)).map(|(i, c)| (i, *c)).collect()
    }

    /// The form rule keeps `word` from taking the word at this position.
    fn bans(&self, i: usize, word: &str) -> bool {
        self.dict.is_blocked(word, &self.board.words[i].text, self.rule)
    }

    /// Every way to make `target` out of some of these words and the pot.
    fn ways<'s>(&'s self, usable: &'s [(usize, Counts)], target: Counts) -> impl Iterator<Item = Plan> + 's {
        let start = Partial { steals: vec![], left: target, next: 0 };
        Ways { usable, pot: &self.pot, todo: vec![start] }.map(|way| {
            let (mut theirs, mut ours) = (0, 0);
            for &i in &way.steals {
                *(if self.owned_by(i) == self.side { &mut ours } else { &mut theirs }) += self.board.words[i].text.len();
            }
            Plan { steals: way.steals, from_pot: way.left, letters_from_opponents: theirs, letters_from_own_side: ours }
        })
    }
}

/// How good a plan is: compared field by field, from the top.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Rank {
    from_opponents: usize,
    from_own_side: Reverse<usize>,
    /// The score of the leading side it takes from.
    top_victim: usize,
    words: Reverse<usize>,
}

/// Some words taken, and the letters they leave to be found.
struct Partial {
    steals: Vec<usize>,
    left: Counts,
    /// Which of the usable words to try next.
    next: usize,
}

/// Goes through every set of words that can be taken whole, where the pot covers what is left.
struct Ways<'a> {
    usable: &'a [(usize, Counts)],
    pot: &'a Counts,
    todo: Vec<Partial>,
}

impl Iterator for Ways<'_> {
    type Item = Partial;

    fn next(&mut self) -> Option<Partial> {
        while let Some(way) = self.todo.pop() {
            for (n, (i, c)) in self.usable.iter().enumerate().skip(way.next).rev() {
                if c.fits_in(&way.left) {
                    let steals = way.steals.iter().copied().chain([*i]).collect();
                    self.todo.push(Partial { steals, left: way.left - *c, next: n + 1 });
                }
            }
            let only_rearranged = way.steals.len() == 1 && way.left.is_empty();
            if way.left.fits_in(self.pot) && !only_rearranged {
                return Some(way);
            }
        }
        None
    }
}
