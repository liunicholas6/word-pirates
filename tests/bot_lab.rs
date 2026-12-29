//! Measures how bots play. Slow, so it only runs when asked:
//! cargo test --release --test bot_lab -- --ignored --nocapture

mod common;

use common::on_all_cores;
use rand::{rngs::StdRng, SeedableRng};
use std::collections::BTreeMap;
use word_pirates::board::*;
use word_pirates::bot::{self, Bait, Level};
use word_pirates::config::*;
use word_pirates::crew::Crew;
use word_pirates::dict::Dictionary;
use word_pirates::game::*;
use word_pirates::letters::Counts;
use word_pirates::protocol::ClaimView;

struct Tally {
    wins: Vec<u32>,
    score: Vec<usize>,
    lengths: BTreeMap<usize, u32>,
    calls: Vec<u32>,
    steals: u32,
    /// Cursed words that the stronger crewmate had the weaker one rebuild.
    handed_over: u32,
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
        self.handed_over += o.handed_over;
        self.secs += o.secs;
        self.gap += o.gap;
        self.easy_left += o.easy_left;
    }
}

/// A word that a bot is about to call.
struct Idea {
    word: String,
    /// Who will call it. A crew that talks can leave that to another player than the one who saw it.
    caller: PlayerId,
    /// Until this moment the bot is still looking, and may come up with something else.
    spotted_at: u64,
    call_at: u64,
}

/// What the first two players at the table are to each other. The first is the weaker one.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Pair {
    Strangers,
    /// A crew whose members each play their own game.
    QuietCrew,
    /// A crew that talks, in person or over voice chat. When the stronger one sees a way to rebuild a
    /// cursed word of theirs, the weaker one calls it and takes over the curse.
    TalkingCrew,
}

/// How long it takes to tell a crewmate what to call.
const TELL_MS: u64 = 2000;

struct Setup<'a> {
    config: &'a Config,
    levels: &'a [Level],
    pair: Pair,
    games: u64,
}

/// Play every setup as often as it asks. Games of all setups share the cores.
fn run(dict: &Dictionary, setups: &[Setup]) -> Vec<Tally> {
    // Common short words. They need no planning, only loose tiles.
    let easy: Vec<Counts> =
        dict.entries().filter(|e| e.frequency >= 48 && e.text.len() <= 4).map(|e| e.counts).collect();
    let bait = Bait::new(dict.entries());
    let games: Vec<(usize, u64)> =
        setups.iter().enumerate().flat_map(|(i, s)| (0..s.games).map(move |seed| (i, seed))).collect();
    let played = on_all_cores(games.len(), |i| {
        let (setup, seed) = games[i];
        play(dict, &bait, &easy, &setups[setup], seed)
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

fn play(dict: &Dictionary, bait: &Bait, easy: &[Counts], setup: &Setup, seed: u64) -> Tally {
    let Setup { config, levels, pair, .. } = setup;
    let n = levels.len();
    let mut t = Tally { wins: vec![0; n], score: vec![0; n], lengths: BTreeMap::new(), calls: vec![0; n], steals: 0, handed_over: 0, intact: 0, pot: vec![], secs: 0, gap: 0, easy_left: 0 };
    let mut rng = StdRng::seed_from_u64(seed);
    let captain = |i: usize| Crew::under(PlayerId(if i < 2 && *pair != Pair::Strangers { 0 } else { i as u32 }));
    let places: Vec<Place> = (0..n).map(|i| Place::new(PlayerId(i as u32), captain(i))).collect();
    let mut g = Game::with_crews((*config).clone(), &places, seed, 0);
    let mut now = 0u64;
    let mut ideas: Vec<Option<Idea>> = (0..n).map(|_| None).collect();
    let mut fish_at;
    while g.phase != Phase::Over {
        // Bots don't need to read about a tool.
        g.clock.resume(now);
        {
            t.pot.push(g.board.pot.len());
            let pot = g.board.pot_counts();
            t.easy_left += easy.iter().any(|w| w.fits_in(&pot)) as u32;
            for i in 0..n {
                let id = PlayerId(i as u32);
                if ideas[i].as_ref().map_or(true, |x| now < x.spotted_at) {
                    let level = levels[i].with_help(g.tools(id));
                    ideas[i] = (g.asleep(id).is_none())
                        .then(|| bot::look(dict, bait, &g.sight(id), id, level, &mut rng))
                        .flatten()
                        .map(|x| {
                            let hand_over = *pair == Pair::TalkingCrew && id == PlayerId(1) && rebuilds_cursed(&g, id, &x.word, dict);
                            let (caller, telling) = if hand_over { (PlayerId(0), TELL_MS) } else { (id, 0) };
                            Idea { word: x.word, caller, spotted_at: now + x.spotted_in, call_at: now + x.called_in + telling }
                        });
                }
            }
            fish_at = g.current().map_or(u64::MAX, |c| now + levels[c.0 as usize].fish_delay(&mut rng));
        }
        let next = ideas.iter().enumerate().filter_map(|(i, x)| x.as_ref().map(|x| (x.call_at, i))).min();
        let end = fish_at.min(g.clock.deadline());
        match next {
            Some((at, i)) if at <= end => {
                now = at;
                let Idea { word: w, caller, .. } = ideas[i].take().unwrap();
                // A crewmate may be asleep, or not allowed to call a word this short.
                let events = g.call(caller, &w, now, dict).or_else(|_| g.call(PlayerId(i as u32), &w, now, dict)).unwrap_or_default();
                if let Some(&Event::Claim(word)) = events.first() {
                    let c = ClaimView::new(word, &g.board);
                    g.found_treasure(c.player);
                    t.handed_over += (c.player != PlayerId(i as u32)) as u32;
                    *t.lengths.entry(w.len()).or_default() += 1;
                    t.calls[c.player.0 as usize] += 1;
                    t.steals += !c.took.is_empty() as u32;
                    t.intact += (!c.took.is_empty() && c.took.iter().all(|old| w.contains(&old.word))) as u32;
                }
            }
            _ => {
                now = end;
                if let Some(c) = g.current() { g.fish(c, now); } else { g.tick(now); }
            }
        }
    }
    let table = g.standings();
    t.gap += table[0].score - table[table.len() - 1].score;
    for p in 0..n {
        t.score[p] += g.board.score(PlayerId(p as u32));
        t.wins[p] += table.iter().any(|s| s.rank == 1 && s.crew == g.board.crew_of(PlayerId(p as u32))) as u32;
    }
    t.secs += now / 1000;
    t
}

/// Whether `player` would make this word from a cursed word that their own crew holds.
fn rebuilds_cursed(g: &Game, player: PlayerId, word: &str, dict: &Dictionary) -> bool {
    let Ok(plan) = g.board.plan(word, player, dict, g.config.form_rule) else { return false };
    let mut took = plan.taken(&g.board);
    took.any(|w| g.board.crew_of(w.owner) == g.board.crew_of(player) && g.curses(w.owner).any(|(t, _)| w.tiles.contains(&t)))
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
    let setups: Vec<_> = lineups.iter().map(|(_, levels, games)| Setup { config: &config, levels, pair: Pair::Strangers, games: *games }).collect();
    for ((name, _, games), t) in lineups.iter().zip(run(&dict, &setups)) {
        report(name, &t, *games);
    }
}

/// What party mode does to the gap between players.
#[test]
#[ignore]
fn party_lab() {
    const GAMES: u64 = 60;
    use Level::*;
    use word_pirates::curses::Amount;
    let dict = Dictionary::embedded();
    let lineups = [vec![Medium, Hard], vec![Medium, Medium, Hard], vec![Easy, Medium]];
    let mut setups = vec![("normal", Config::default())];
    let lots = Config { party: true, party_amount: Amount::Many, ..Config::default() };
    setups.push(("lots, no tools", Config { tools: vec![], ..lots.clone() }));
    setups.push(("tools only", Config { curses: vec![], ..lots.clone() }));
    setups.push(("lots", lots));
    let all: Vec<_> = lineups.iter().flat_map(|l| setups.iter().map(move |(name, config)| (l, name, config))).collect();
    let tallies = run(&dict, &all.iter().map(|(levels, _, config)| Setup { config, levels, pair: Pair::Strangers, games: GAMES }).collect::<Vec<_>>());
    for ((levels, name, _), t) in all.iter().zip(tallies) {
        let avg: Vec<_> = t.score.iter().map(|s| s / GAMES as usize).collect();
        println!("{levels:?} {name}: wins {:?} of {GAMES}, average letters {avg:?}, {} s a game", t.wins, t.secs / GAMES);
    }
}

/// Whether an easy bot is of any use to a better one. Each lineup is played with and without the crew.
#[test]
#[ignore]
fn crew_lab() {
    use Level::*;
    use Pair::*;
    let dict = Dictionary::embedded();
    let normal = Config::default();
    let party = Config { party: true, ..Config::default() };
    let lineups = [vec![Easy, Medium, Medium], vec![Easy, Medium, Hard], vec![Easy, Medium, Easy, Hard]];
    // Only party mode has curses, so talking changes nothing in a normal game.
    let modes: [(&str, &Config, &[Pair], u64); 2] =
        [("normal", &normal, &[Strangers, QuietCrew], 60), ("party", &party, &[Strangers, QuietCrew, TalkingCrew], 240)];
    let mut names = vec![];
    let mut setups = vec![];
    for levels in &lineups {
        for (mode, config, pairs, games) in modes {
            for &pair in pairs {
                names.push(format!("{levels:?} {mode}, {pair:?}"));
                setups.push(Setup { config, levels, pair, games });
            }
        }
    }
    for ((name, setup), t) in names.iter().zip(&setups).zip(run(&dict, &setups)) {
        let games = setup.games;
        let avg: Vec<_> = t.score.iter().map(|s| s / games as usize).collect();
        let handed_over = t.handed_over as f64 / games as f64;
        println!("{name}: wins {:?} of {games}, average letters {avg:?}, {handed_over:.1} cursed words handed over a game", t.wins);
    }
}
