//! Measures how bots play. Slow, so it only runs when asked:
//! cargo test --release --test bot_lab -- --ignored --nocapture

mod common;

use common::on_all_cores;
use rand::{rngs::StdRng, SeedableRng};
use std::collections::BTreeMap;
use word_pirates::bot::{self, Bait, Level};
use word_pirates::dict::{fits, Counts, Dictionary};
use word_pirates::game::*;

struct Tally {
    wins: Vec<u32>,
    score: Vec<usize>,
    lengths: BTreeMap<usize, u32>,
    calls: Vec<u32>,
    steals: u32,
    /// Steals where the old word can be read inside the new one.
    intact: u32,
    pot: Vec<usize>,
    secs: u64,
    /// Average gap between first and last place.
    gap: usize,
    /// Boards where a common short word was sitting in the loose tiles.
    easy_left: u32,
}

impl Tally {
    fn add(&mut self, o: Tally) {
        self.wins.iter_mut().zip(o.wins).for_each(|(a, b)| *a += b);
        self.score.iter_mut().zip(o.score).for_each(|(a, b)| *a += b);
        self.calls.iter_mut().zip(o.calls).for_each(|(a, b)| *a += b);
        o.lengths.into_iter().for_each(|(len, n)| *self.lengths.entry(len).or_default() += n);
        self.pot.extend(o.pot);
        self.steals += o.steals;
        self.intact += o.intact;
        self.secs += o.secs;
        self.gap += o.gap;
        self.easy_left += o.easy_left;
    }
}

/// Play every setup this many times. Games of all setups share the cores.
fn run(dict: &Dictionary, setups: &[(&Config, &[Level], u64)]) -> Vec<Tally> {
    // Common short words. They need no planning, only loose tiles.
    let easy: Vec<Counts> =
        dict.entries().iter().filter(|e| e.frequency >= 48 && e.text.len() <= 4).map(|e| e.counts).collect();
    let bait = Bait::new(dict);
    let games: Vec<(usize, u64)> =
        setups.iter().enumerate().flat_map(|(i, s)| (0..s.2).map(move |seed| (i, seed))).collect();
    let played = on_all_cores(games.len(), |i| {
        let (setup, seed) = games[i];
        play(dict, &bait, &easy, setups[setup].0, setups[setup].1, seed)
    });
    let mut out: Vec<Option<Tally>> = setups.iter().map(|_| None).collect();
    for ((setup, _), t) in games.into_iter().zip(played) {
        match &mut out[setup] {
            Some(sum) => sum.add(t),
            none => *none = Some(t),
        }
    }
    out.into_iter().map(|t| t.expect("at least one game each")).collect()
}

fn play(dict: &Dictionary, bait: &Bait, easy: &[Counts], config: &Config, levels: &[Level], seed: u64) -> Tally {
    let n = levels.len();
    let mut t = Tally { wins: vec![0; n], score: vec![0; n], lengths: BTreeMap::new(), calls: vec![0; n], steals: 0, intact: 0, pot: vec![], secs: 0, gap: 0, easy_left: 0 };
    let mut rng = StdRng::seed_from_u64(seed);
    let ids: Vec<PlayerId> = (0..n as u32).collect();
    let mut g = Game::new(config.clone(), &ids, seed, 0);
    let mut now = 0u64;
    let mut ideas: Vec<Option<(String, u64, u64)>> = vec![None; n];
    let mut flip_at;
    while g.phase != Phase::Over {
        // Bots don't need to read about a blessing.
        g.resume(now);
        {
            t.pot.push(g.board.pot.len());
            let pot = g.board.pot_counts();
            t.easy_left += easy.iter().any(|w| fits(w, &pot)) as u32;
            for i in 0..n {
                let id = i as u32;
                if ideas[i].as_ref().map_or(true, |x| now < x.2) {
                    let level = levels[i].with_help(g.blessings(id));
                    ideas[i] = (g.asleep_for(id) == 0)
                        .then(|| bot::look(dict, bait, &g.sight(id), id, level, &mut rng))
                        .flatten()
                        .map(|x| (x.word, now + x.called_in, now + x.spotted_in));
                }
            }
            flip_at = g.current().map_or(u64::MAX, |c| now + levels[c as usize].flip_delay(&mut rng));
        }
        let next = ideas.iter().enumerate().filter_map(|(i, x)| x.as_ref().map(|x| (x.1, i))).min();
        let end = flip_at.min(g.deadline);
        match next {
            Some((at, i)) if at <= end => {
                now = at;
                let (w, ..) = ideas[i].take().unwrap();
                let events = g.call(i as u32, &w, now, dict).unwrap_or_default();
                if let Some(Event::Claim(c)) = events.first() {
                    g.found_treasure(i as u32);
                    *t.lengths.entry(w.len()).or_default() += 1;
                    t.calls[i] += 1;
                    t.steals += !c.took.is_empty() as u32;
                    t.intact += (!c.took.is_empty() && c.took.iter().all(|old| w.contains(&old.word))) as u32;
                }
            }
            _ => {
                now = end;
                if let Some(c) = g.current() { g.flip(c, now); } else { g.tick(now); }
            }
        }
    }
    let table = g.standings();
    t.gap += table[0].score - table[table.len() - 1].score;
    for s in table {
        t.score[s.player as usize] += s.score;
        t.wins[s.player as usize] += (s.rank == 1) as u32;
    }
    t.secs += now / 1000;
    t
}

fn report(name: &str, t: &Tally, games: u64) {
    let calls: u32 = t.calls.iter().sum();
    let avg = |x: usize| x as f64 / games as f64;
    println!("{name}: wins {:?}, avg letters {:?}, calls {:?}", t.wins, t.score.iter().map(|&s| avg(s).round()).collect::<Vec<_>>(), t.calls);
    println!("   {:.0} calls a game, one every {:.1}s, {:.0}% steals, avg loose tiles {:.1}, games {:.0}s", avg(calls as usize),
        t.secs as f64 / calls as f64, 100.0 * t.steals as f64 / calls as f64, t.pot.iter().sum::<usize>() as f64 / t.pot.len() as f64, avg(t.secs as usize));
    println!("   the old word shows inside the new one in {:.0}% of steals", 100.0 * t.intact as f64 / t.steals.max(1) as f64);
    println!("   average gap {:.0} letters; a common short word was lying loose on {:.0}% of boards", avg(t.gap), 100.0 * t.easy_left as f64 / t.pot.len() as f64);
    println!("   word lengths {:?}", t.lengths.iter().map(|(l, c)| format!("{l}: {:.0}%", 100.0 * *c as f64 / calls as f64)).collect::<Vec<_>>());
}

#[test]
#[ignore]
fn lab() {
    use Level::*;
    let dict = Dictionary::embedded();
    let lineups = [
        ("medium x2", vec![Medium, Medium], 40),
        ("easy x2", vec![Easy, Easy], 20),
        ("medium, hard", vec![Medium, Hard], 20),
        ("easy, medium", vec![Easy, Medium], 20),
        ("easy, medium, hard", vec![Easy, Medium, Hard], 20),
    ];
    let config = Config::default();
    let setups: Vec<_> = lineups.iter().map(|(_, levels, games)| (&config, &levels[..], *games)).collect();
    for ((name, _, games), t) in lineups.iter().zip(run(&dict, &setups)) {
        report(name, &t, *games);
    }
}

/// What party mode does to the gap between players.
#[test]
#[ignore]
fn party_lab() {
    const GAMES: u64 = 60;
    use word_pirates::party::Amount;
    use Level::*;
    let dict = Dictionary::embedded();
    let lineups = [vec![Medium, Hard], vec![Medium, Medium, Hard], vec![Easy, Medium]];
    let mut setups = vec![("normal", Config::default())];
    let lots = Config { party: true, party_amount: Amount::Many, ..Config::default() };
    setups.push(("lots, no blessings", Config { blessings: vec![], ..lots.clone() }));
    setups.push(("blessings only", Config { hexes: vec![], ..lots.clone() }));
    setups.push(("lots", lots));
    let all: Vec<_> = lineups.iter().flat_map(|l| setups.iter().map(move |(name, config)| (l, name, config))).collect();
    let tallies = run(&dict, &all.iter().map(|(l, _, config)| (*config, &l[..], GAMES)).collect::<Vec<_>>());
    for ((levels, name, _), t) in all.iter().zip(tallies) {
        let avg: Vec<_> = t.score.iter().map(|s| s / GAMES as usize).collect();
        println!("{levels:?} {name}: wins {:?} of {GAMES}, average letters {avg:?}, {} s a game", t.wins, t.secs / GAMES);
    }
}
