//! After the game: how could that word have been stolen?

use crate::board::WordId;
use crate::dict::Dictionary;
use crate::game::Game;
use crate::letters::Counts;
use serde::Serialize;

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
    let Some((old, have)) = game.every_word.get(&id) else { return vec![] };
    let have = *have;
    let rule = game.config.form_rule;
    let ends = game.history.iter().skip(1).map(|m| m.at).chain([game.over_at]);
    let moments: Vec<(&Moment, u64)> = game
        .history
        .iter()
        .zip(ends)
        .map(|(m, end)| (m, end.saturating_sub(m.at)))
        .filter(|(m, ms)| *ms > 0 && m.words.contains(&id))
        .collect();

    // Everything that was ever in reach, to rule most words out at once.
    let mut reach = have;
    for (m, _) in &moments {
        let now = m.words.iter().filter(|w| **w != id).fold(have + m.pot, |now, w| now + game.every_word[w].1);
        reach = reach.most(&now);
    }

    let mut out: Vec<Steal> = vec![];
    for e in dict.commonest_between(&have, &reach, old.len() + 1..=usize::MAX, 0) {
        if dict.is_blocked(&e.text, old, rule) || out.iter().any(|o| dict.same_root(&o.word, &e.text)) {
            continue;
        }
        let need = e.counts - have;
        let mut found: Option<Steal> = None;
        let mut total = 0;
        for (m, ms) in &moments {
            let how = if need.fits_in(&m.pot) {
                Some((need, vec![]))
            } else {
                m.words.iter().filter(|w| **w != id).find_map(|w| {
                    let (text, c) = &game.every_word[w];
                    let loose = c.fits_in(&need).then(|| need - *c)?;
                    let ok = loose.fits_in(&m.pot) && !dict.is_blocked(&e.text, text, rule);
                    ok.then(|| (loose, vec![text.clone()]))
                })
            };
            if let Some((loose, with)) = how {
                total += ms;
                // Explain it the simplest way it was ever possible.
                if found.as_ref().map_or(true, |f| f.with.len() > with.len()) {
                    found = Some(Steal { word: e.text.to_string(), letters: loose.letters().collect(), with, secs: 0 });
                }
            }
        }
        if let Some(mut s) = found {
            s.secs = total.div_ceil(1000);
            out.push(s);
            if out.len() == most {
                break;
            }
        }
    }
    out
}
