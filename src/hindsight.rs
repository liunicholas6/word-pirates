//! After the game: how could that word have been stolen?

use crate::dict::{counts, fits, letters, Counts, Dictionary};
use crate::game::{Game, WordId};
use crate::party::subtract;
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
    let Some((old, _)) = game.every_word.get(&id) else { return vec![] };
    let have = counts(old);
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
        let mut now = m.pot;
        for w in m.words.iter().filter(|w| **w != id) {
            now.iter_mut().zip(&game.every_word[w].1).for_each(|(n, c)| *n += c);
        }
        reach.iter_mut().zip(&have).zip(now).for_each(|((r, h), n)| *r = (*r).max(h + n));
    }

    let mut options: Vec<_> = dict
        .entries()
        .iter()
        .filter(|e| e.text.len() > old.len() && fits(&have, &e.counts) && fits(&e.counts, &reach))
        .collect();
    options.sort_by_key(|e| std::cmp::Reverse(e.frequency));

    let mut out: Vec<Steal> = vec![];
    for e in options {
        if dict.is_form_of(&e.text, old, rule) || out.iter().any(|o| related(dict, &o.word, &e.text, rule)) {
            continue;
        }
        let need = subtract(&e.counts, &have);
        let mut found: Option<Steal> = None;
        let mut total = 0;
        for (m, ms) in &moments {
            let how = if fits(&need, &m.pot) {
                Some((need, vec![]))
            } else {
                m.words.iter().filter(|w| **w != id).find_map(|w| {
                    let (text, c) = &game.every_word[w];
                    let ok = fits(c, &need) && fits(&subtract(&need, c), &m.pot) && !dict.is_form_of(&e.text, text, rule);
                    ok.then(|| (subtract(&need, c), vec![text.clone()]))
                })
            };
            if let Some((loose, with)) = how {
                total += ms;
                // Explain it the simplest way it was ever possible.
                if found.as_ref().map_or(true, |f| f.with.len() > with.len()) {
                    found = Some(Steal { word: e.text.to_string(), letters: letters(&loose).collect(), with, secs: 0 });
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

fn related(dict: &Dictionary, a: &str, b: &str, rule: crate::dict::FormRule) -> bool {
    dict.is_form_of(a, b, rule) || dict.is_form_of(b, a, rule)
}
