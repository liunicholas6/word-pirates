//! Picks the order of the tiles in the lessons, by playing many games with each candidate.
//! Slow, so it only runs when asked:
//!
//!     cargo test --release --test lesson_lab -- --ignored --nocapture

mod common;

use common::on_all_cores;
use rand::{rngs::StdRng, seq::SliceRandom, Rng, SeedableRng};
use word_pirates::board::PlayerId;
use word_pirates::bot::{self, Bait, Level};
use word_pirates::config::Config;
use word_pirates::crew::Crew;
use word_pirates::dict::Dictionary;
use word_pirates::game::{Event, Game, Phase};
use word_pirates::lesson::{Lesson, Step};
use word_pirates::protocol::ClaimView;

const YOU: PlayerId = PlayerId(0);
const BOT: PlayerId = PlayerId(1);

/// How a lesson went, from the first tile after the script.
#[derive(Clone, Copy, Debug, Default)]
struct Lap {
    /// Share of the time that there was a steal with one loose letter that makes a well-known word.
    easy_steal: f64,
    /// Share of the time that a beginner could do anything at all.
    any: f64,
    /// The most tiles in a row without anything to do.
    drought: f64,
    /// Words of 3 letters the bot called, and longer ones.
    bot_small: f64,
    bot_long: f64,
    you: f64,
    bot: f64,
    steals: f64,
    robbed: f64,
    minutes: f64,
    /// Seconds before the bot calls a word it can see, while it holds few.
    bot_secs: f64,
}

fn lap(dict: &Dictionary, bait: &Bait, tiles: &str, lesson: Lesson, learner: Level, seed: u64) -> Lap {
    let mut rng = StdRng::seed_from_u64(seed);
    let config = Config { party: false, ..lesson.config() };
    let mut g = Game::stacked(config, &[YOU, BOT], tiles, seed, 0);
    let mut now = 0;
    for step in lesson.script() {
        now += 1000;
        match step {
            Step::Fish(n) => {
                while g.drawn() < *n {
                    now += 1000;
                    g.fish(g.current().unwrap(), now).unwrap();
                }
            }
            Step::Rob(w) => drop(g.call(BOT, w, now, dict).unwrap()),
            Step::Call(_, w) => drop(g.call(YOU, w, now, dict).unwrap()),
            Step::Card(_) => {}
        }
    }
    let (begin, from) = (now, g.drawn());
    let mut l = Lap::default();
    let (mut dry, mut steps) = (0, 0);
    // What each has in mind, and when they'll fish.
    let mut ideas: [Option<(String, u64)>; 2] = [None, None];
    let mut changed = true;
    let mut waits = vec![];
    let mut fish_at = 0;
    while g.phase != Phase::Over {
        if changed {
            for (id, level) in [(YOU, learner), (BOT, Level::Tutor)] {
                // Someone new to the game is slower than the bots.
                let slow = if id == YOU { 1.6 } else { 1.0 };
                ideas[id.0 as usize] = bot::look(dict, bait, &g.sight(id), id, level, &mut rng)
                    .map(|i| (i.word, now + (i.called_in as f64 * slow) as u64));
            }
            let few = g.board.words_of(BOT).count() <= 2;
            waits.extend(ideas[1].as_ref().filter(|_| few).map(|i| (i.1 - now) as f64 / 1000.0));
            fish_at = now + if g.current() == Some(YOU) { rng.gen_range(3000..9000) } else { Level::Tutor.fish_delay(&mut rng) };
        }
        let fish = if g.phase == Phase::Fishing { fish_at } else { g.clock.deadline() };
        let next = ideas.iter().enumerate().filter_map(|(i, x)| Some((x.as_ref()?.1, i))).min();
        let events = match next {
            Some((at, i)) if at < fish => {
                now = at.max(now);
                let (word, _) = ideas[i].take().unwrap();
                g.call(PlayerId(i as u32), &word, now, dict).unwrap_or_default()
            }
            _ => {
                now = fish;
                // Look at what there is to do just before the next tile.
                let found = bot::plays(dict, &g.sight(YOU), Crew::under(YOU), 45, 7);
                let mine = |word: &String| g.board.words_of(YOU).any(|w| w.text == *word);
                let easy = found.iter().any(|p| p.took.len() == 1 && !mine(&p.took[0]) && p.word.len() == p.took[0].len() + 1);
                l.easy_steal += easy as u8 as f64;
                l.any += !found.is_empty() as u8 as f64;
                dry = if found.is_empty() { dry + 1 } else { 0 };
                l.drought = l.drought.max(dry as f64);
                steps += 1;
                match g.current() {
                    Some(p) => g.fish(p, now).unwrap_or_default(),
                    None => g.tick(now),
                }
            }
        };
        changed = !events.is_empty();
        if let Some(&Event::Claim(word)) = events.first() {
            let c = ClaimView::new(word, &g.board);
            if c.took.iter().any(|t| t.owner == YOU) && c.player == BOT {
                l.robbed += 1.0;
            }
            match (c.player, c.word.len()) {
                (BOT, 3) => l.bot_small += 1.0,
                (BOT, _) => l.bot_long += 1.0,
                _ => l.steals += c.took.iter().any(|t| t.owner == BOT) as u8 as f64,
            }
        }
    }
    assert!(steps >= tiles.len() - from as usize);
    l.easy_steal /= steps as f64;
    l.any /= steps as f64;
    (l.you, l.bot) = (g.board.score(YOU) as f64, g.board.score(BOT) as f64);
    l.bot_secs = waits.iter().sum::<f64>() / waits.len().max(1) as f64;
    l.minutes = (now - begin) as f64 / 60_000.0;
    l
}

fn mean(laps: &[Lap]) -> Lap {
    let avg = |f: fn(&Lap) -> f64| laps.iter().map(f).sum::<f64>() / laps.len() as f64;
    Lap {
        easy_steal: avg(|l| l.easy_steal),
        any: avg(|l| l.any),
        drought: avg(|l| l.drought),
        bot_small: avg(|l| l.bot_small),
        bot_long: avg(|l| l.bot_long),
        you: avg(|l| l.you),
        bot: avg(|l| l.bot),
        steals: avg(|l| l.steals),
        robbed: avg(|l| l.robbed),
        minutes: avg(|l| l.minutes),
        bot_secs: avg(|l| l.bot_secs),
    }
}

/// `learner` is who the player is like, only slower. `Easy` hardly ever finds a steal; `Medium` has the
/// hang of it.
fn play(dict: &Dictionary, tiles: &str, lesson: Lesson, learner: Level, laps: u64) -> Lap {
    play_all(dict, &[tiles], lesson, learner, laps)[0]
}

/// The same for each order of the tiles.
fn play_all(dict: &Dictionary, orders: &[&str], lesson: Lesson, learner: Level, laps: u64) -> Vec<Lap> {
    let bait = Bait::new(dict.entries());
    let n = laps as usize;
    let all = on_all_cores(orders.len() * n, |i| lap(dict, &bait, orders[i / n], lesson, learner, (i % n) as u64));
    all.chunks(n).map(mean).collect()
}

fn vowel(c: char) -> bool {
    "aeiou".contains(c)
}

/// No more than 2 vowels or 2 consonants in a row, and no letter twice in a row.
fn even(tiles: &str, from: usize) -> bool {
    let c: Vec<char> = tiles.chars().collect();
    (from.saturating_sub(2)..c.len() - 2).all(|i| !(vowel(c[i]) == vowel(c[i + 1]) && vowel(c[i]) == vowel(c[i + 2])))
        && (from.saturating_sub(1)..c.len() - 1).all(|i| c[i] != c[i + 1])
}

fn candidate(start: &str, rng: &mut StdRng) -> String {
    // 60 letters in about the usual proportions, without the awkward ones.
    let mut rest: Vec<char> = "aaaaaabbccdddeeeeeeeefgghhiiiiklllmmnnnnoooooppprrrrsssttttuuwwy".chars().collect();
    for c in start.chars() {
        rest.swap_remove(rest.iter().position(|x| *x == c).unwrap());
    }
    loop {
        rest.shuffle(rng);
        // Alternate loosely: draw from whichever kind is allowed.
        let (mut v, mut k): (Vec<char>, Vec<char>) = rest.iter().partition(|c| vowel(**c));
        let mut out: Vec<char> = start.chars().collect();
        while out.len() < 60 {
            let n = out.len();
            let run = n >= 2 && vowel(out[n - 1]) == vowel(out[n - 2]);
            let want = if run { !vowel(out[n - 1]) } else { rng.gen_bool(v.len() as f64 / (v.len() + k.len()).max(1) as f64) };
            let Some(c) = (if want { v.pop() } else { k.pop() }) else { break };
            out.push(c);
        }
        let s: String = out.into_iter().collect();
        if s.len() == 60 && even(&s, start.len()) {
            return s;
        }
    }
}

fn worth(l: &Lap) -> f64 {
    l.easy_steal + 0.5 * l.any - 0.05 * l.drought + 0.01 * l.steals.min(12.0)
}

/// Whatever changes about the bot or the rules, a beginner should still have a good time.
#[test]
fn there_is_nearly_always_something_to_do() {
    let dict = Dictionary::embedded();
    for (lesson, scripted) in [(Lesson::Basics, 15), (Lesson::Party, 4)] {
        assert!(even(lesson.tiles(), scripted), "too many vowels or consonants in a row");
        let l = play(&dict, lesson.tiles(), lesson, Level::Easy, 8);
        assert!(l.any > 0.65 && l.easy_steal > 0.35 && l.drought < 8.0, "{lesson:?}: {l:.2?}");
        assert!(l.bot_small > 5.0 && l.bot_long < 2.0 && l.bot_secs < 5.0 && l.you > 0.8 * l.bot, "{lesson:?}: {l:.2?}");
        assert!((5.0..9.0).contains(&l.minutes), "{lesson:?}: {l:.2?}");
        let l = play(&dict, lesson.tiles(), lesson, Level::Medium, 8);
        assert!(l.steals > 2.0 && l.you > 1.5 * l.bot, "{lesson:?}: {l:.2?}");
    }
}

#[test]
#[ignore = "slow"]
fn pick_the_tiles() {
    let dict = Dictionary::embedded();
    if std::env::var("NOW").is_ok() {
        for lesson in [Lesson::Basics, Lesson::Party] {
            println!("{lesson:?} now: {:.2?}", play(&dict, lesson.tiles(), lesson, Level::Easy, 60));
        }
        return;
    }
    for (lesson, start) in [(Lesson::Basics, "ctantewhpraiste"), (Lesson::Party, "dgol")] {
        println!("{lesson:?} now: {:.2?}", play(&dict, lesson.tiles(), lesson, Level::Easy, 40));
        let mut rng = StdRng::seed_from_u64(7);
        let all: Vec<String> = (0..120).map(|_| candidate(start, &mut rng)).collect();
        let orders: Vec<&str> = all.iter().map(String::as_str).collect();
        let mut scores: Vec<(f64, &str)> =
            play_all(&dict, &orders, lesson, Level::Easy, 4).iter().map(worth).zip(orders.iter().copied()).collect();
        scores.sort_by(|a, b| b.0.total_cmp(&a.0));
        let finalists: Vec<&str> = scores[..12].iter().map(|s| s.1).collect();
        let laps = play_all(&dict, &finalists, lesson, Level::Easy, 24);
        let mut best: Vec<(f64, Lap, &str)> = laps.into_iter().zip(finalists).map(|(l, t)| (worth(&l), l, t)).collect();
        best.sort_by(|a, b| b.0.total_cmp(&a.0));
        for (w, l, t) in &best[..4] {
            println!("{w:.3} {t}\n      {l:.2?}");
        }
    }
}
