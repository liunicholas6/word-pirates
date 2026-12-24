//! Party mode, one curse and blessing at a time.

use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;
use word_pirates::advice::{treasure, wanted, Poster};
use word_pirates::bot;
use word_pirates::dict::{counts, fits, Dictionary};
use word_pirates::game::*;
use word_pirates::hindsight::steals;
use word_pirates::party::*;

const A: PlayerId = 1;
const B: PlayerId = 2;
const C: PlayerId = 3;

fn dict() -> &'static Dictionary {
    static D: OnceLock<Dictionary> = OnceLock::new();
    D.get_or_init(Dictionary::embedded)
}

/// A party game with nothing hidden yet, so each test can place exactly what it needs.
fn party(players: &[PlayerId]) -> Game {
    let mut g = Game::new(Config { party: true, ..Config::default() }, players, 7, 0);
    g.party.as_mut().unwrap().tiles.clear();
    g
}

fn call(g: &mut Game, p: PlayerId, w: &str, now: u64) -> Result<Vec<Event>, Reject> {
    g.call(p, w, now, dict())
}

/// Give `player` a word, with `hex` on its first letter. Curses they already have don't get in the way.
fn own(g: &mut Game, player: PlayerId, word: &str, hex: Option<Hex>, now: u64) -> WordId {
    g.put_in_pot(word);
    let curses = std::mem::take(&mut g.party.as_mut().unwrap().tiles);
    let e = call(g, player, word, now).unwrap();
    g.party.as_mut().unwrap().tiles = curses;
    let Event::Claim(c) = &e[0] else { panic!("{e:?}") };
    let w = g.board.words.iter().find(|w| w.id == c.word_id).unwrap();
    let (id, tile) = (w.id, w.tiles[0].id);
    if let Some(h) = hex {
        g.party.as_mut().unwrap().tiles.insert(tile, h);
    }
    id
}

fn tiles(g: &Game, id: WordId) -> Vec<u16> {
    g.board.words.iter().find(|w| w.id == id).unwrap().tiles.iter().map(|t| t.id).collect()
}

/// Add loose letters, the first of them cursed.
fn loose(g: &mut Game, letters: &str, hex: Hex) {
    let before = g.board.pot.len();
    g.put_in_pot(letters);
    let tile = g.board.pot[before].id;
    g.party.as_mut().unwrap().tiles.insert(tile, hex);
}

/// Active and dormant tiles of one curse.
fn held(g: &Game, p: PlayerId, hex: Hex) -> (usize, usize) {
    (g.stacks(p, hex), g.dormant(p, hex))
}

/// Let enough tiles go by for everyone to wake up.
fn wait(g: &mut Game) {
    g.drawn += 8;
}

#[test]
fn tiles_are_cursed_evenly_and_only_in_party_mode() {
    let g = Game::new(Config::default(), &[A, B], 1, 0);
    assert!(g.party.is_none());
    for (amount, n) in [(Amount::Few, 6), (Amount::Some, 10), (Amount::Many, 16)] {
        let g = Game::new(Config { party: true, party_amount: amount, ..Config::default() }, &[A, B], 1, 0);
        let t = &g.party.unwrap().tiles;
        assert_eq!(t.len(), n);
        assert!(t.keys().all(|id| *id < 144));
        assert!(t.keys().filter(|id| **id < 72).count().abs_diff(n / 2) <= 1, "spread over the game");
        for h in Hex::CURSES {
            assert!([n / 3, n.div_ceil(3)].contains(&t.values().filter(|x| **x == h).count()), "{h:?}");
        }
    }
    let only = Config { party: true, hexes: vec![Hex::Rum], ..Config::default() };
    assert!(Game::new(only, &[A], 1, 0).party.unwrap().tiles.values().all(|h| *h == Hex::Rum));
    let game = |hexes, blessings| Game::new(Config { party: true, hexes, blessings, ..Config::default() }, &[A], 1, 0);
    assert!(game(Hex::BLESSINGS.to_vec(), Hex::CURSES.to_vec()).party.is_none(), "neither can stand in for the other");
    assert!(game(vec![], vec![Hex::Spyglass]).party.unwrap().tiles.is_empty(), "blessings are never on tiles");
}

#[test]
fn settings_from_other_versions_still_load() {
    let load = |json: &str| serde_json::from_str::<Config>(json).unwrap().clamped();
    assert_eq!(load(r#"{"party":true}"#).hexes, Hex::CURSES);
    assert_eq!(load(r#"{"hexes":["rum","spyglass"]}"#).blessings, Hex::BLESSINGS, "all of them, if never asked");
    assert_eq!(load(r#"{"hexes":["rum","scurvy","spyglass","kraken",7,"fog"]}"#).hexes, [Hex::Fog, Hex::Rum]);
    assert_eq!(load(r#"{"hexes":[]}"#).hexes, []);
}

#[test]
fn curses_start_weak_and_grow() {
    assert_eq!([0, 1, 2, 3, 9].map(ballast_min), [None, Some(4), Some(5), Some(6), Some(6)]);
    assert_eq!([0, 1, 2, 3, 9].map(|n| fog_hides(n, 8)), [0, 2, 4, 6, 8]);
    assert_eq!([0, 1, 5].map(|words| fog_hides(1, words)), [0, 1, 2], "rounded up");
    assert_eq!([0, 1, 2, 4, 9].map(rum_tiles), [0, 1, 2, 4, 9]);
}

#[test]
fn curses_work_whoever_is_ahead() {
    let mut g = party(&[A, B]);
    own(&mut g, A, "cat", Some(Hex::Ballast), 0);
    assert_eq!(g.ballast(A), Some(4), "in front");
    own(&mut g, B, "zebra", None, 0);
    assert_eq!(g.ballast(A), Some(4), "behind");
}

#[test]
fn curses_follow_the_tile_when_a_word_is_stolen() {
    let mut g = party(&[A, B]);
    own(&mut g, A, "care", Some(Hex::Fog), 0);
    g.put_in_pot("s");
    call(&mut g, B, "scare", 1).unwrap();
    assert_eq!((held(&g, A, Hex::Fog), held(&g, B, Hex::Fog)), ((0, 0), (1, 0)));
}

// ---------------------------------------------------------------------------- each curse

#[test]
fn ballast_sets_a_minimum_length_that_grows() {
    let mut g = party(&[A, B]);
    g.put_in_pot("dogyurtzebra");
    for (cursed, min, short) in [("cat", 4, "dog"), ("pig", 5, "yurt"), ("emu", 6, "zebra"), ("fox", 6, "zebra")] {
        own(&mut g, A, cursed, Some(Hex::Ballast), 0);
        assert_eq!(call(&mut g, A, short, 1), Err(Reject::Ballast { min }));
    }
    assert!(call(&mut g, B, "dog", 1).is_ok(), "only the holder is slowed");
    g.put_in_pot("solemn");
    assert!(call(&mut g, A, "solemn", 1).is_ok());
}

#[test]
fn ballast_goes_for_steals_and_extensions_too() {
    let mut g = party(&[A, B]);
    let id = own(&mut g, A, "tea", None, 0);
    own(&mut g, B, "cat", None, 0);
    for t in &tiles(&g, id)[..2] {
        g.party.as_mut().unwrap().tiles.insert(*t, Hex::Ballast);
    }
    assert_eq!(g.ballast(A), Some(5), "tiles in the same word stack too");
    g.put_in_pot("hmsr");
    assert_eq!(call(&mut g, A, "chat", 1), Err(Reject::Ballast { min: 5 }), "a steal");
    assert_eq!(call(&mut g, A, "team", 1), Err(Reject::Ballast { min: 5 }), "an extension");
    assert_eq!(call(&mut g, A, "qzxj", 1), Err(Reject::NotAWord));
    assert!(call(&mut g, A, "steam", 1).is_ok());
    assert_eq!(g.ballast(A), None, "long enough, so the curse is lifted");
}

#[test]
fn rum_puts_you_to_sleep_for_longer_each_time() {
    let mut g = party(&[A, B]);
    g.put_in_pot("yurt");
    for (word, tiles) in [("cat", 1), ("dog", 2), ("pig", 3), ("emu", 4), ("fox", 5)] {
        own(&mut g, A, word, Some(Hex::Rum), 0);
        assert_eq!(g.asleep_for(A), tiles, "the cursed word counts too");
        g.drawn += tiles - 1;
        assert_eq!(call(&mut g, A, "yurt", u64::MAX / 2), Err(Reject::Asleep { tiles: 1 }), "waiting doesn't help");
        g.drawn += 1;
    }
    assert!(call(&mut g, B, "yurt", 0).is_ok(), "B is sober");
    g.put_in_pot("zebra");
    assert!(call(&mut g, A, "zebra", 0).is_ok());
}

#[test]
fn tiles_flipped_while_asleep_stay_face_down() {
    let mut g = party(&[A, B]);
    let mut now = 0;
    let mut flip = |g: &mut Game| {
        now += 1000;
        g.flip(g.current().unwrap(), now).unwrap();
        g.drawn - 1
    };
    let old = [flip(&mut g), flip(&mut g)];
    let cat = own(&mut g, A, "cat", None, 0);
    for t in &tiles(&g, cat)[..2] {
        g.party.as_mut().unwrap().tiles.insert(*t, Hex::Rum);
    }
    g.board.pot.retain(|t| t.id < 1000);
    assert!(g.face_down(A).is_empty(), "what was there before can still be seen");
    let new = flip(&mut g);
    assert_eq!((g.face_down(A), g.face_down(B)), (vec![new], vec![]));
    assert_eq!(g.sight(A).board.pot.iter().map(|t| t.id).collect::<Vec<_>>(), g.board.pot.iter().map(|t| t.id).filter(|id| old.contains(id)).collect::<Vec<_>>());
    flip(&mut g);
    assert!(g.face_down(A).is_empty() && g.asleep_for(A) == 0, "all are turned over on waking");
}

#[test]
fn losing_the_rum_or_the_last_tile_wakes_you_up() {
    let mut g = party(&[A, B]);
    own(&mut g, A, "care", Some(Hex::Rum), 0);
    own(&mut g, A, "dog", Some(Hex::Rum), 0);
    g.put_in_pot("syurt");
    call(&mut g, B, "scare", 0).unwrap();
    assert_eq!((g.asleep_for(A), g.asleep_for(B)), (1, 1));
    g.drawn = g.config.tiles - 1;
    own(&mut g, A, "zebra", Some(Hex::Rum), 0);
    assert_eq!(g.asleep_for(A), 2);
    g.flip(A, 1000).unwrap();
    assert_eq!((g.phase, g.asleep_for(A)), (Phase::LastCall, 0));
    assert!(call(&mut g, A, "yurt", 1000).is_ok());
}

#[test]
fn fog_hides_a_share_of_everyone_elses_words() {
    // The same twelve words, split between one, two or four other players.
    const WORDS: [&str; 12] =
        ["cat", "dog", "pig", "emu", "fox", "jar", "wok", "hub", "vet", "lid", "sun", "yak"];
    for others in [vec![2], vec![2, 3], vec![2, 3, 4, 5]] {
        let mut g = party(&[&[A][..], &others].concat());
        let ids: Vec<WordId> =
            WORDS.iter().zip(others.iter().cycle()).map(|(w, p)| own(&mut g, *p, w, None, 0)).collect();
        for (stacks, cursed) in ["zebra", "quilt", "ninth", "bingo"].iter().enumerate() {
            assert_eq!(g.fogged(A), ids[..3 * stacks], "{} players", others.len() + 1);
            assert_eq!(g.sight(A).board.words.len(), g.board.words.len() - 3 * stacks);
            own(&mut g, A, cursed, Some(Hex::Fog), 0);
        }
        assert_eq!(g.fogged(A), ids, "in the thick of it");
        assert!(g.fogged(others[0]).is_empty());
        own(&mut g, others[0], "nymph", None, 0);
        assert_eq!(g.fogged(A).len(), 13);
        // A hidden word can still be stolen from memory.
        g.put_in_pot("r");
        assert!(call(&mut g, A, "cart", 1).is_ok());
    }
}

// ---------------------------------------------------------------------------- what curses rule out

#[test]
fn refusals_name_the_curse_only_if_it_is_to_blame() {
    let mut g = party(&[A, B]);
    own(&mut g, A, "zebra", Some(Hex::Ballast), 0);
    own(&mut g, B, "tea", None, 1);
    g.put_in_pot("m");
    assert_eq!(call(&mut g, A, "eat", 9000), Err(Reject::Ballast { min: 4 }));
    assert_eq!(call(&mut g, A, "teams", 9000), Err(Reject::MissingLetters), "nothing to do with curses");
    own(&mut g, A, "care", None, 9000);
    g.put_in_pot("s");
    assert_eq!(call(&mut g, A, "cares", 9000), Err(Reject::SameRoot { word: "care".into() }));
}

#[test]
fn bots_only_see_what_their_curses_allow() {
    let board = || {
        let mut g = party(&[A, B]);
        for (word, hex) in [("dog", Hex::Ballast), ("pig", Hex::Ballast)] {
            own(&mut g, A, word, Some(hex), 0);
        }
        own(&mut g, B, "rate", None, 0);
        g.put_in_pot("stmcenl");
        g
    };
    let mut g = board();
    let list = |s: &Sight| -> Vec<String> { bot::plays(dict(), s, A, 35, 8).into_iter().map(|p| p.word).collect() };
    let (all, allowed) = (list(&Sight::plain(&g.board, &g.config)), list(&g.sight(A)));
    assert!(allowed.len() > 10 && allowed.len() < all.len(), "{} of {}", allowed.len(), all.len());
    for w in &all {
        if allowed.contains(w) {
            assert!(call(&mut board(), A, w, 9000).is_ok(), "{w}");
        } else {
            let e = call(&mut g, A, w, 9000);
            assert!(matches!(e, Err(Reject::Ballast { .. })), "{w}: {e:?}");
        }
    }
    let tip = treasure(dict(), &g.sight(A), A, None).unwrap();
    assert!(call(&mut g, A, &tip, 9000).is_ok(), "{tip}");
}

// ---------------------------------------------------------------------------- lifting curses

#[test]
fn extending_your_own_word_makes_its_curses_dormant() {
    let mut g = party(&[A, B]);
    own(&mut g, A, "tea", Some(Hex::Rum), 0);
    own(&mut g, A, "dog", Some(Hex::Rum), 0);
    wait(&mut g);
    loose(&mut g, "m", Hex::Rum);
    call(&mut g, A, "team", 0).unwrap();
    assert_eq!(held(&g, A, Hex::Rum), (2, 1), "DOG and the new M still work");
    assert_eq!(g.asleep_for(A), 2);
    wait(&mut g);
    g.put_in_pot("s");
    call(&mut g, A, "steam", 0).unwrap();
    assert_eq!(held(&g, A, Hex::Rum), (1, 2), "building on it again keeps the T asleep and adds the M");
}

#[test]
fn merging_lifts_only_the_curses_that_were_yours() {
    let mut g = party(&[A, B]);
    own(&mut g, A, "tea", Some(Hex::Fog), 0);
    own(&mut g, B, "ring", Some(Hex::Fog), 0);
    call(&mut g, A, "granite", 1).unwrap();
    assert_eq!((held(&g, A, Hex::Fog), held(&g, B, Hex::Fog)), ((1, 1), (0, 0)));

    let mut g = party(&[A, B]);
    own(&mut g, A, "tea", Some(Hex::Rum), 0);
    wait(&mut g);
    own(&mut g, A, "ring", Some(Hex::Ballast), 0);
    wait(&mut g);
    call(&mut g, A, "granite", 1).unwrap();
    assert_eq!((held(&g, A, Hex::Rum), held(&g, A, Hex::Ballast)), ((0, 1), (0, 1)));
    assert_eq!((g.ballast(A), g.asleep_for(A)), (None, 0));
}

#[test]
fn a_dormant_curse_wakes_when_it_changes_hands() {
    let mut g = party(&[A, B]);
    own(&mut g, A, "tea", Some(Hex::Fog), 0);
    g.put_in_pot("msrs");
    call(&mut g, A, "team", 1).unwrap();
    assert_eq!(held(&g, A, Hex::Fog), (0, 1));
    call(&mut g, B, "steam", 2).unwrap();
    assert_eq!((held(&g, A, Hex::Fog), held(&g, B, Hex::Fog)), ((0, 0), (1, 0)), "stolen");
    call(&mut g, A, "master", 3).unwrap();
    assert_eq!(held(&g, A, Hex::Fog), (1, 0), "stolen back");
    call(&mut g, A, "streams", 4).unwrap();
    assert_eq!(held(&g, A, Hex::Fog), (0, 1), "built on once more");
}

// ---------------------------------------------------------------------------- blessings

/// Play on without anyone calling a word, and note when blessings are given out and to whom.
fn play_out(g: &mut Game) -> Vec<(u16, PlayerId, Hex)> {
    let mut given = vec![];
    while g.phase == Phase::Flipping {
        for e in g.tick(g.deadline) {
            if let Event::Blessed { player, hex } = e {
                assert!(g.log.contains(&e), "everybody is told");
                assert_eq!(g.blessings(player).iter().map(|b| b.hex).collect::<Vec<_>>(), [hex], "one at a time");
                given.push((g.drawn, player, hex));
            }
        }
    }
    given
}

#[test]
fn whoever_is_last_gets_a_blessing_every_quarter_but_the_first() {
    let mut first = HashSet::new();
    for seed in 0..20 {
        let mut g = Game::new(Config { party: true, hexes: vec![], ..Config::default() }, &[A, B, C], seed, 0);
        own(&mut g, A, "zebra", None, 0);
        own(&mut g, B, "cat", None, 0);
        let given = play_out(&mut g);
        assert_eq!(given.iter().map(|x| (x.0, x.1)).collect::<Vec<_>>(), [(36, C), (72, C), (108, C)]);
        assert_eq!(given.iter().map(|x| x.2).collect::<HashSet<_>>().len(), 3, "each kind once");
        assert_eq!(g.blessings(C).len(), 1, "the last one stays through last call");
        first.insert(given[0].2);
    }
    assert_eq!(first.len(), 3, "in any order");
    let mut g = Game::new(Config { party: true, tiles: 60, blessings: vec![Hex::Spyglass], ..Config::default() }, &[A, B], 1, 0);
    own(&mut g, B, "zebra", None, 0);
    assert_eq!(play_out(&mut g), [15, 30, 45].map(|n| (n, A, Hex::Spyglass)));
}

#[test]
fn a_blessing_waits_until_somebody_is_far_enough_behind() {
    for (late, when) in [(20, vec![36, 72, 108]), (50, vec![51, 72, 108]), (71, vec![72, 108]), (144, vec![])] {
        let mut g = Game::new(Config { party: true, hexes: vec![], ..Config::default() }, &[A, B], 1, 0);
        own(&mut g, A, "care", None, 0);
        while g.drawn < late {
            g.tick(g.deadline);
        }
        assert!(g.log.len() == 1, "4 letters is close enough");
        if late < 144 {
            let now = g.deadline - 1;
            own(&mut g, A, "dog", None, now);
        }
        assert_eq!(play_out(&mut g).iter().map(|x| x.0).collect::<Vec<_>>(), when);
    }
}

#[test]
fn a_spyglass_shows_the_tile_that_comes_next() {
    for replacement in [false, true] {
        let mut g = Game::new(Config { replacement, tiles: 60, ..Config::default() }, &[A, B], 5, 0);
        while let Some(next) = g.next_tile() {
            let e = g.tick(g.deadline);
            let Event::Flip { tile, .. } = e[0] else { panic!() };
            assert_eq!(tile.letter, next);
        }
        assert_eq!((g.drawn, g.phase), (60, Phase::LastCall));
    }
}

#[test]
fn a_treasure_map_leads_to_something_big_and_stays_put() {
    let mut g = party(&[A, B]);
    own(&mut g, B, "tea", None, 0);
    own(&mut g, B, "ring", None, 0);
    g.put_in_pot("dogs");
    let look = |g: &Game, now: Option<&str>| treasure(dict(), &g.sight(A), A, now).unwrap();
    let worth = |g: &Game, w: &str| bot::plays(dict(), &g.sight(A), A, 0, 15).iter().find(|p| p.word == w).unwrap().swing;
    let best = look(&g, None);
    let most = bot::plays(dict(), &g.sight(A), A, 40, 9).iter().map(|p| p.swing).max().unwrap();
    assert!(worth(&g, &best) == most && most > worth(&g, "dog") + 3, "{best}");
    assert_eq!(look(&g, Some("dog")), best, "worth moving for");
    let near = bot::plays(dict(), &g.sight(A), A, 40, 9).into_iter().find(|p| p.word != best && p.swing + 3 > worth(&g, &best)).unwrap();
    assert_eq!(look(&g, Some(&near.word)), near.word, "not worth moving for");
    assert!(how_known(dict().get(&best).unwrap().frequency) > 40);
}

/// What a Wanted Poster shows A, as words and letters.
fn posters(g: &Game, up: &[Poster]) -> Vec<Poster> {
    wanted(dict(), &g.sight(A), &g.to_come(A), A, up)
}

fn spelled(g: &Game, p: &Poster) -> (String, String) {
    let w = g.board.words.iter().find(|w| w.id == p.word).unwrap();
    (w.text.clone(), word_pirates::dict::letters(&p.letters).collect())
}

#[test]
fn a_wanted_poster_is_about_the_three_best_words() {
    let mut g = party(&[A, B, C]);
    own(&mut g, A, "zebra", None, 0);
    for (p, w) in [(B, "ring"), (C, "tea"), (B, "stain"), (B, "cat"), (B, "around")] {
        own(&mut g, p, w, None, 0);
    }
    let up = posters(&g, &[]);
    let words: Vec<String> = up.iter().map(|p| spelled(&g, p).0).collect();
    // No common word is AROUND and one more letter, so it only comes after words with an easy steal.
    assert_eq!(words, ["stain", "ring", "cat"], "longest first, whoever has them");
    for p in &up {
        let (word, letters) = spelled(&g, p);
        assert!(!p.ready(&g.board.pot_counts()) && letters.len() == 1, "{word} + {letters}");
        // The letter really is enough for a word people know.
        let mut g = party(&[A, B]);
        own(&mut g, B, &word, None, 0);
        g.put_in_pot(&letters);
        let found = bot::plays(dict(), &g.sight(A), A, 40, 6);
        assert!(found.iter().any(|x| x.took == [&*word] && x.word.len() == word.len() + 1), "{word} + {letters}");
    }
    let mut g = party(&[A, B]);
    own(&mut g, B, "stainer", None, 0);
    assert!(posters(&g, &[]).iter().all(|p| spelled(&g, p).1.len() <= 2), "two letters if one won't do");
}

#[test]
fn a_poster_stays_up_until_another_can_be_used() {
    let mut g = party(&[A, B]);
    own(&mut g, B, "ring", None, 0);
    own(&mut g, B, "tea", None, 0);
    let first = posters(&g, &[]);
    g.put_in_pot("q");
    assert_eq!(posters(&g, &first), first);
    g.put_in_pot("b");
    let now = posters(&g, &first);
    assert!(now.len() == 2 && now.iter().all(|p| p.ready(&g.board.pot_counts())), "BRING and BEAT");
}

#[test]
fn a_poster_never_asks_for_letters_that_are_gone() {
    let mut g = Game::new(Config { party: true, hexes: vec![], tiles: 40, ..Config::default() }, &[A, B], 4, 0);
    own(&mut g, B, "ring", None, 0);
    own(&mut g, B, "tea", None, 0);
    let mut seen = 0;
    let mut asked = vec![];
    while g.phase != Phase::Over {
        // Work out what is left the hard way: by playing on.
        let to_come = g.to_come(A);
        assert_eq!(to_come.iter().map(|n| *n as u16).sum::<u16>(), g.tiles_left());
        let up = posters(&g, &[]);
        for p in &up {
            assert!(p.possible(&g.board.pot_counts(), &to_come));
            seen += 1;
        }
        asked.push((up, g.board.pot.len()));
        if g.phase == Phase::LastCall {
            break;
        }
        g.tick(g.deadline);
    }
    assert!(seen > 40);
    // Nobody took a loose tile, so by the end every poster that was ever up could be used.
    let pot = g.board.pot_counts();
    assert!(asked.iter().flat_map(|(up, _)| up).all(|p| p.ready(&pot)));
    g.board.pot.clear();
    assert!(posters(&g, &[]).is_empty(), "nothing left to wait for");
}

#[test]
fn face_down_tiles_are_still_to_come() {
    let mut g = party(&[A, B]);
    let cat = own(&mut g, A, "cat", None, 0);
    for t in tiles(&g, cat) {
        g.party.as_mut().unwrap().tiles.insert(t, Hex::Rum);
    }
    let before = g.to_come(A);
    g.tick(g.deadline);
    assert_eq!((g.face_down(A).len(), g.to_come(A)), (1, before));
    assert_ne!(g.to_come(B), before);
}

#[test]
fn a_treasure_map_is_used_up_after_three_treasures() {
    let mut g = party(&[A, B]);
    g.bless(A, Hex::TreasureMap, 36);
    g.bless(A, Hex::Spyglass, 36);
    for left in [2, 1] {
        g.found_treasure(A);
        assert_eq!(g.blessings(A)[0].treasures, Some(left));
    }
    g.found_treasure(B);
    g.found_treasure(A);
    assert_eq!(g.blessings(A).iter().map(|b| b.hex).collect::<Vec<_>>(), [Hex::Spyglass], "only the map is gone");
    g.found_treasure(A);
}

#[test]
fn the_game_stops_to_announce_a_blessing() {
    let mut g = Game::new(Config { party: true, hexes: vec![], ..Config::default() }, &[A, B], 1, 0);
    own(&mut g, A, "zebra", None, 0);
    while !g.log.iter().any(|e| matches!(e, Event::Blessed { .. })) {
        assert_eq!(g.paused_for(g.deadline), 0);
        g.tick(g.deadline);
    }
    let now = g.deadline - 20_000;
    assert_eq!(g.paused_for(now), 10_000, "and then the usual 10 seconds to flip");
    g.put_in_pot("dog");
    let turn = g.current().unwrap();
    assert_eq!(call(&mut g, B, "dog", now + 9_999), Err(Reject::Paused));
    assert!(g.flip(turn, now + 9_999).is_none() && g.tick(now + 9_999).is_empty());
    assert!(call(&mut g, B, "dog", now + 10_000).is_ok());

    // Everyone is ready after 3 seconds.
    let mut g = Game::new(Config { party: true, hexes: vec![], ..Config::default() }, &[A, B], 1, 0);
    own(&mut g, A, "zebra", None, 0);
    while g.drawn < 36 {
        g.tick(g.deadline);
    }
    let now = g.deadline - 17_000;
    assert_eq!((g.resume(now), g.paused_for(now), g.deadline), (7_000, 0, now + 10_000));
    assert_eq!(g.resume(now), 0);
    let turn = g.current().unwrap();
    assert!(g.flip(turn, now).is_some());
}

#[test]
fn familiar_words_score_higher() {
    let k = |w: &str| how_known(dict().get(w).unwrap().frequency);
    assert_eq!((how_known(0), how_known(30), how_known(70)), (0, 0, 100));
    assert!(k("house") > k("sore") && k("sore") > k("orchids"));
}

#[test]
fn hindsight_finds_steals_from_any_moment_in_the_game() {
    let mut g = Game::new(Config::default(), &[A, B], 7, 0);
    let own = |g: &mut Game, p, w: &str, t| {
        g.put_in_pot(w);
        g.call(p, w, t, dict()).unwrap();
        g.board.words.last().unwrap().id
    };
    let tea = own(&mut g, A, "tea", 0);
    // An M lies loose from 1 s to 6 s, then goes into another word.
    g.put_in_pot("m");
    own(&mut g, B, "zoology", 1000);
    g.put_in_pot("uu");
    g.call(B, "muu", 6000, dict()).unwrap_err();
    own(&mut g, B, "ring", 6000);
    g.board.pot.clear();
    own(&mut g, B, "ivy", 6000);
    g.finish(20_000);
    let s = steals(&g, dict(), tea, 50);
    let find = |w: &str| s.iter().find(|x| x.word == w).unwrap_or_else(|| panic!("{w} missing from {s:?}"));
    assert_eq!((find("team").letters.as_str(), find("team").secs), ("m", 5));
    let granite = find("granite");
    assert_eq!((granite.with.as_slice(), granite.letters.as_str(), granite.secs), (&["ring".to_string()][..], "", 14));
    assert!(s.iter().all(|x| x.word != "teas"), "forms of the word don't count");
    let f = |w: &str| dict().get(w).unwrap().frequency;
    assert!(s.windows(2).all(|p| f(&p[0].word) >= f(&p[1].word)), "best known first");
}

/// Which word and player each tile is with.
fn places(g: &Game) -> HashMap<u16, (WordId, PlayerId)> {
    g.board.words.iter().flat_map(|w| w.tiles.iter().map(|t| (t.id, (w.id, w.owner)))).collect()
}

/// Random party games: no tile is lost, nothing panics, and every event is legal. Which curses are
/// dormant is worked out again from where the tiles went.
#[test]
fn party_games_hold_together() {
    use rand::{rngs::StdRng, seq::SliceRandom, SeedableRng};
    let common: Vec<&str> =
        dict().entries().iter().filter(|e| e.frequency >= 40 && e.text.len() <= 7).map(|e| &*e.text).collect();
    let mut seen = HashSet::new();
    let mut refused = HashSet::new();
    let (mut lifted, mut woken, mut bot_calls) = (0, 0, 0);
    let (mut slowest, mut advice) = (std::time::Duration::ZERO, std::time::Duration::ZERO);
    for seed in 0..14 {
        let mut rng = StdRng::seed_from_u64(seed);
        let players = [A, B, C];
        let config = Config { party: true, party_amount: Amount::Many, ..Config::default() };
        let mut g = Game::new(config, &players, seed, 0);
        let mut now = 0;
        let mut dormant: HashSet<u16> = HashSet::new();
        while g.phase != Phase::Over {
            now += g.paused_for(now);
            for i in 0..250 {
                let p = *players.choose(&mut rng).unwrap();
                // Now and then, something a bot would see: always legal once awake.
                let seen_by_bot = (i == 0 && g.asleep_for(p) == 0)
                    .then(|| bot::plays(dict(), &g.sight(p), p, 45, 6))
                    .and_then(|all| all.choose(&mut rng).map(|x| x.word.clone()));
                let w = seen_by_bot.clone().unwrap_or_else(|| common.choose(&mut rng).unwrap().to_string());
                let before = places(&g);
                match g.call(p, &w, now, dict()) {
                    Ok(e) => {
                        bot_calls += seen_by_bot.is_some() as u32;
                        seen.extend(e.iter().map(std::mem::discriminant));
                        // The new word is the only thing that moved.
                        let Event::Claim(c) = &e[0] else { panic!("{e:?}") };
                        let after = places(&g);
                        for (t, _) in after.iter().filter(|(_, (id, _))| *id == c.word_id) {
                            if before.get(t).is_some_and(|(_, owner)| *owner == p) {
                                lifted += dormant.insert(*t) as u32;
                            } else {
                                woken += dormant.remove(t) as u32;
                            }
                        }
                        dormant.retain(|t| after.contains_key(t));
                    }
                    Err(why) => {
                        assert!(seen_by_bot.is_none(), "{w}: {why:?}");
                        refused.insert(std::mem::discriminant(&why));
                    }
                }
            }
            for p in players {
                if g.drawn % 8 != 0 {
                    continue;
                }
                let t = std::time::Instant::now();
                for poster in wanted(dict(), &g.sight(p), &g.to_come(p), p, &[]) {
                    assert!(g.board.words.iter().any(|w| w.id == poster.word && w.owner != p));
                }
                if let Some(w) = treasure(dict(), &g.sight(p), p, None).filter(|_| g.asleep_for(p) == 0) {
                    assert!(g.board.plan(&w, p, dict(), g.config.form_rule).is_ok(), "{w}");
                }
                advice = advice.max(t.elapsed());
            }
            let party = g.party.as_ref().unwrap();
            for t in g.board.pot.iter().chain(g.board.words.iter().flat_map(|w| &w.tiles)) {
                assert_eq!(party.curse(t.id), party.tiles.get(&t.id).map(|h| (*h, !dormant.contains(&t.id))));
            }
            let mut ids: Vec<u16> = g.board.pot.iter().map(|t| t.id).collect();
            for w in &g.board.words {
                assert_eq!(w.tiles.iter().map(|t| t.letter).collect::<String>(), w.text);
                ids.extend(w.tiles.iter().map(|t| t.id));
            }
            ids.sort_unstable();
            assert_eq!(ids, (0..g.drawn).collect::<Vec<_>>());
            now = g.deadline;
            seen.extend(g.tick(now).iter().map(std::mem::discriminant));
        }
        for w in g.board.words.clone() {
            let t = std::time::Instant::now();
            for s in steals(&g, dict(), w.id, 3) {
                assert!(fits(&counts(&w.text), &counts(&s.word)) && s.secs > 0);
                let extra = s.letters.len() + s.with.iter().map(String::len).sum::<usize>();
                assert_eq!(w.text.len() + extra, s.word.len());
            }
            slowest = slowest.max(t.elapsed());
        }
    }
    assert_eq!(seen.len(), 5, "every kind of event happened");
    for why in [Reject::Asleep { tiles: 0 }, Reject::Ballast { min: 0 }] {
        assert!(refused.contains(&std::mem::discriminant(&why)), "{why:?} never happened");
    }
    assert!(lifted > 10 && woken > 2 && bot_calls > 50, "{lifted} lifted, {woken} woken, {bot_calls} bot calls");
    println!("slowest hindsight search: {slowest:?}, slowest advice: {advice:?}");
}
