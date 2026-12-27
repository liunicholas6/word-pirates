//! After the game: how could that word have been stolen?

use crate::board::{Word, WordId};
use crate::dict::Dictionary;
use crate::game::Game;
use crate::letters::Counts;
use serde::Serialize;
use std::collections::HashMap;
use std::time::Duration;

/// How the board changed over the whole game.
#[derive(Default)]
pub struct History {
    moments: Vec<Moment>,
    over_at: Option<u64>,
}

impl History {
    pub(crate) fn record(&mut self, moment: Moment) {
        self.moments.push(moment);
    }

    pub(crate) fn end(&mut self, now: u64) {
        self.over_at = Some(now);
    }

    /// Every moment, and how long it lasted.
    fn spans(&self) -> impl Iterator<Item = (&Moment, Duration)> {
        let ends = self.moments.iter().skip(1).map(|m| m.at).chain(self.over_at);
        self.moments.iter().zip(ends).map(|(m, end)| (m, Duration::from_millis(end.saturating_sub(m.at))))
    }
}

/// The board between two changes.
pub struct Moment {
    pub at: u64,
    pub pot: Counts,
    pub words: Vec<WordId>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Steal {
    pub word: String,
    /// Loose letters it needed.
    pub letters: String,
    /// Other words it needed as well.
    pub with: Vec<String>,
    /// How long the chance lasted, in seconds, over the whole game.
    pub secs: u64,
}

/// The best known words that could have taken `id` at some point in the game, up to `most`.
/// Uses loose tiles, plus at most one other word.
pub fn steals(game: &Game, dict: &Dictionary, id: WordId, most: usize) -> Vec<Steal> {
    let words = &game.board.words;
    let Some(Word { text: old, .. }) = words.get(id) else { return vec![] };
    let letters: HashMap<WordId, Counts> = words.ids().map(|id| (id, Counts::of(&words[id].text))).collect();
    let have = letters[&id];
    let rule = game.config.form_rule;
    let moments: Vec<_> = game.history.spans().filter(|(m, length)| !length.is_zero() && m.words.contains(&id)).collect();

    // Everything that was ever in reach, to rule most words out at once.
    let mut reach = have;
    for (m, _) in &moments {
        let now = m.words.iter().filter(|w| **w != id).fold(have + m.pot, |now, w| now + letters[w]);
        reach = reach.most(&now);
    }

    let mut out: Vec<Steal> = vec![];
    for e in dict.commonest_between(&have, &reach, old.len() + 1..=usize::MAX, 0) {
        if dict.is_blocked(&e.text, old, rule) || out.iter().any(|o| dict.same_root(&o.word, &e.text)) {
            continue;
        }
        let need = e.counts - have;
        let mut found: Option<Steal> = None;
        let mut total = Duration::ZERO;
        for (m, length) in &moments {
            let how = if need.fits_in(&m.pot) {
                Some((need, vec![]))
            } else {
                m.words.iter().filter(|w| **w != id).find_map(|w| {
                    let (text, c) = (&words[*w].text, &letters[w]);
                    let loose = c.fits_in(&need).then(|| need - *c)?;
                    let ok = loose.fits_in(&m.pot) && !dict.is_blocked(&e.text, text, rule);
                    ok.then(|| (loose, vec![text.clone()]))
                })
            };
            if let Some((loose, with)) = how {
                total += *length;
                // Explain it the simplest way it was ever possible.
                if found.as_ref().map_or(true, |f| f.with.len() > with.len()) {
                    found = Some(Steal { word: e.text.to_string(), letters: loose.letters().collect(), with, secs: 0 });
                }
            }
        }
        if let Some(mut s) = found {
            s.secs = total.as_millis().div_ceil(1000) as u64;
            out.push(s);
            if out.len() == most {
                break;
            }
        }
    }
    out
}
