use std::sync::OnceLock;
use word_pirates::board::*;
use word_pirates::config::*;
use word_pirates::crew::Crew;
use word_pirates::dict::{Dictionary, FormRule};
use word_pirates::game::*;
use word_pirates::letters::Counts;
use word_pirates::protocol::{ClaimView, TakenWord};

const A: PlayerId = PlayerId(1);
const B: PlayerId = PlayerId(2);
const C: PlayerId = PlayerId(3);
const D: PlayerId = PlayerId(4);

fn dict() -> &'static Dictionary {
    static D: OnceLock<Dictionary> = OnceLock::new();
    D.get_or_init(Dictionary::embedded)
}

fn game(players: &[PlayerId]) -> Game {
    Game::new(Config::default(), players, 7, 0)
}

/// Put exactly these letters in the pot and call the word.
fn own(g: &mut Game, player: PlayerId, word: &str) {
    g.put_in_pot(word);
    claim(g, player, word, 0, dict()).unwrap();
}

fn claim(g: &mut Game, player: PlayerId, word: &str, now: u64, dict: &Dictionary) -> Result<ClaimView, Reject> {
    g.call(player, word, now, dict).map(|e| match e[0] {
        Event::Claim(word) => ClaimView::new(word, &g.board),
        ref other => panic!("not a claim: {other:?}"),
    })
}

fn words(g: &Game, player: PlayerId) -> Vec<&str> {
    g.board.words_of(player).map(|w| w.text.as_str()).collect()
}

fn pot(g: &Game) -> String {
    g.board.pot_counts().letters().collect()
}

#[test]
fn the_usual_bag_has_the_right_tiles() {
    assert_eq!(usual_bag().total(), 144);
}

#[test]
fn dictionary_is_the_full_list() {
    assert_eq!(dict().entries().count(), 263_974);
    assert!(dict().contains("granite") && !dict().contains("grantie"));
}

#[test]
fn a_word_from_the_pot() {
    let mut g = game(&[A, B]);
    g.put_in_pot("tzaex");
    let c = claim(&mut g, A, " TEA ", 0, dict()).unwrap();
    assert_eq!((c.word.as_str(), c.from_pot, c.took.len()), ("tea", 3, 0));
    assert_eq!(pot(&g), "xz");
    assert_eq!(g.board.score(A), 3);
}

#[test]
fn rejections_say_why() {
    let mut g = game(&[A, B]);
    g.put_in_pot("teaq");
    assert_eq!(claim(&mut g, A, "at", 0, dict()), Err(Reject::TooShort { min: 3 }));
    assert_eq!(claim(&mut g, A, "aet", 0, dict()), Err(Reject::NotAWord));
    assert_eq!(claim(&mut g, A, "ate!", 0, dict()), Err(Reject::NotAWord));
    assert_eq!(claim(&mut g, A, "teas", 0, dict()), Err(Reject::MissingLetters));
    assert_eq!(claim(&mut g, PlayerId(9), "tea", 0, dict()), Err(Reject::NotPlaying));
    assert_eq!(pot(&g), "aeqt", "a rejected call changes nothing");
}

#[test]
fn stealing_takes_the_whole_word_plus_a_tile() {
    let mut g = game(&[A, B]);
    own(&mut g, A, "care");
    g.put_in_pot("s");
    let c = claim(&mut g, B, "scare", 0, dict()).unwrap();
    let [TakenWord { word, owner: A, .. }] = &c.took[..] else { panic!("{c:?}") };
    assert_eq!(word, "care");
    assert_eq!((g.board.score(A), g.board.score(B)), (0, 5));
    assert!(g.board.pot.is_empty());
}

#[test]
fn part_of_a_word_cannot_be_taken() {
    let mut g = game(&[A, B]);
    own(&mut g, A, "care");
    g.put_in_pot("t");
    // C, A and T are visible, but CARE would have to be broken up.
    assert_eq!(claim(&mut g, B, "cat", 0, dict()), Err(Reject::MissingLetters));
}

#[test]
fn rearranging_one_word_is_not_a_steal() {
    let mut g = game(&[A, B]);
    own(&mut g, A, "eat");
    assert_eq!(claim(&mut g, B, "tea", 60_000, dict()), Err(Reject::OnlyRearranged { word: "eat".into() }));
    // With its own letters loose in the pot, the same call is a fresh word instead.
    g.put_in_pot("eat");
    assert!(claim(&mut g, B, "tea", 0, dict()).unwrap().took.is_empty());
}

#[test]
fn joining_two_words_needs_no_tile() {
    let mut g = game(&[A, B, C]);
    own(&mut g, A, "tea");
    own(&mut g, B, "ring");
    let c = claim(&mut g, C, "granite", 0, dict()).unwrap();
    assert_eq!((c.took.len(), c.from_pot), (2, 0));
    assert_eq!((g.board.score(A), g.board.score(B), g.board.score(C)), (0, 0, 7));
}

#[test]
fn joining_can_mix_my_word_and_theirs() {
    let mut g = game(&[A, B]);
    own(&mut g, A, "tea");
    own(&mut g, B, "ring");
    claim(&mut g, A, "granite", 0, dict()).unwrap();
    assert_eq!((g.board.score(A), g.board.score(B)), (7, 0));
}

#[test]
fn other_forms_of_the_same_word_are_blocked() {
    for (old, tile, new) in [
        ("care", "s", "cares"),
        ("care", "d", "cared"),
        ("tile", "d", "tiled"),
        ("bake", "r", "baker"),
        ("prince", "ss", "princess"),
        ("happy", "un", "unhappy"),
        ("start", "ing", "starting"),
        ("run", "ner", "runner"),
        ("quick", "ly", "quickly"),
        ("flow", "over", "overflow"),
        ("child", "ren", "children"),
    ] {
        let mut g = game(&[A, B]);
        own(&mut g, A, old);
        g.put_in_pot(tile);
        let got = claim(&mut g, B, new, 0, dict());
        assert_eq!(got, Err(Reject::BlockedForm { word: old.into() }), "{old} -> {new}");
    }
}

#[test]
fn different_words_that_look_alike_are_allowed() {
    for (old, tile, new) in [
        ("care", "s", "scare"),
        ("cares", "s", "caress"),
        ("flow", "er", "flower"),
        ("off", "er", "offer"),
        ("numb", "er", "number"),
        ("tear", "s", "rates"),
        ("fire", "man", "fireman"),
        ("hero", "in", "heroin"),
    ] {
        let mut g = game(&[A, B]);
        own(&mut g, A, old);
        g.put_in_pot(tile);
        let got = claim(&mut g, B, new, 0, dict());
        assert!(got.is_ok(), "{old} -> {new}: {got:?}");
    }
}

#[test]
fn the_form_rule_covers_my_own_words_too() {
    let mut g = game(&[A, B]);
    own(&mut g, A, "care");
    g.put_in_pot("s");
    assert!(claim(&mut g, A, "cares", 0, dict()).is_err());
    assert!(claim(&mut g, A, "scare", 0, dict()).is_ok());
}

#[test]
fn the_form_rule_covers_every_word_in_a_merge() {
    let mut g = game(&[A, B]);
    own(&mut g, A, "over");
    own(&mut g, B, "flow");
    assert_eq!(claim(&mut g, B, "overflow", 60_000, dict()), Err(Reject::BlockedForm { word: "flow".into() }));
}

#[test]
fn a_blocked_steal_can_still_be_made_from_the_pot() {
    let mut g = game(&[A, B]);
    own(&mut g, A, "care");
    g.put_in_pot("caresx");
    let c = claim(&mut g, B, "cares", 0, dict()).unwrap();
    assert!(c.took.is_empty());
    assert_eq!(words(&g, A), ["care"]);
}

#[test]
fn looser_form_rule_allows_baker() {
    let config = Config { form_rule: FormRule::Inflections, ..Config::default() };
    let mut g = Game::new(config, &[A, B], 1, 0);
    own(&mut g, A, "bake");
    g.put_in_pot("rd");
    assert!(claim(&mut g, B, "baked", 0, dict()).is_err());
    assert!(claim(&mut g, B, "baker", 0, dict()).is_ok());
}

#[test]
fn the_s_hook_rule_blocks_only_an_s_on_the_end() {
    let config = Config { form_rule: FormRule::SHook, ..Config::default() };
    for (old, tile, new, allowed) in [
        ("bake", "s", "bakes", false),
        ("princes", "s", "princess", false),
        ("bake", "d", "baked", true),
        ("bake", "r", "baker", true),
        ("care", "s", "scare", true),
        ("box", "es", "boxes", true),
    ] {
        let mut g = Game::new(config.clone(), &[A, B], 1, 0);
        own(&mut g, A, old);
        g.put_in_pot(tile);
        let got = claim(&mut g, B, new, 0, dict());
        match allowed {
            true => assert!(got.is_ok(), "{old} -> {new}: {got:?}"),
            false => assert_eq!(got, Err(Reject::BlockedForm { word: old.into() }), "{old} -> {new}"),
        }
    }
}

#[test]
fn without_a_form_rule_a_steal_only_has_to_add_something() {
    let config = Config { form_rule: FormRule::Unrestricted, ..Config::default() };
    let mut g = Game::new(config, &[A, B], 1, 0);
    own(&mut g, A, "bake");
    g.put_in_pot("s");
    assert_eq!(claim(&mut g, B, "bake", 60_000, dict()), Err(Reject::OnlyRearranged { word: "bake".into() }));
    assert!(claim(&mut g, B, "bakes", 60_000, dict()).is_ok());
}

#[test]
fn picks_the_way_that_takes_most_from_opponents() {
    let mut g = game(&[A, B, C]);
    own(&mut g, A, "tea");
    own(&mut g, B, "rate");
    g.put_in_pot("steamr");
    // STREAM could come from the pot, from TEA, or from RATE. RATE costs an opponent most.
    let c = claim(&mut g, C, "stream", 0, dict()).unwrap();
    let [TakenWord { word, owner: B, .. }] = &c.took[..] else { panic!("{c:?}") };
    assert_eq!(word, "rate");
}

#[test]
fn prefers_an_opponents_word_to_my_own() {
    let mut g = game(&[A, B]);
    own(&mut g, A, "tea");
    own(&mut g, B, "eat");
    g.put_in_pot("m");
    let c = claim(&mut g, A, "team", 0, dict()).unwrap();
    assert_eq!(c.took[0].owner, B);
}

#[test]
fn equal_steals_hit_the_leader() {
    let mut g = game(&[A, B, C]);
    own(&mut g, A, "tea");
    own(&mut g, B, "eat");
    own(&mut g, B, "zoning");
    g.put_in_pot("m");
    assert_eq!(claim(&mut g, C, "team", 0, dict()).unwrap().took[0].owner, B);
}

#[test]
fn losing_a_race_says_so() {
    let mut g = game(&[A, B]);
    g.put_in_pot("tea");
    claim(&mut g, A, "tea", 1000, dict()).unwrap();
    assert_eq!(claim(&mut g, B, "tea", 1200, dict()), Err(Reject::TooLate { by: A }));
    assert_eq!(claim(&mut g, B, "tea", 60_000, dict()), Err(Reject::OnlyRearranged { word: "tea".into() }));
}

#[test]
fn turns_go_round_and_time_out() {
    let mut g = game(&[A, B, C]);
    let first = g.current().unwrap();
    let order: Vec<_> = g.turn_order().collect();
    let at = |n: usize| order[(order.iter().position(|p| *p == first).unwrap() + n) % 3];
    assert!(g.fish(at(1), 5).is_none(), "only the current player may fish");
    let e = g.fish(first, 1000).unwrap();
    assert!(matches!(e[0], Event::Fish { timed_out: false, .. }));
    assert_eq!((g.current(), g.clock.deadline()), (Some(at(1)), 11_000));
    assert!(g.tick(10_999).is_empty());
    let e = g.tick(11_000);
    assert!(matches!(e[0], Event::Fish { player, timed_out: true, .. } if player == at(1)));
    assert_eq!((g.current(), g.clock.deadline(), g.board.pot.len()), (Some(at(2)), 21_000, 2));
}

#[test]
fn whoever_takes_a_word_fishes_next_and_play_goes_on_from_them() {
    let mut g = game(&[A, B, C, D]);
    while g.current() != Some(B) {
        let p = g.current().unwrap();
        let t = g.clock.deadline();
        g.fish(p, t).unwrap();
    }
    own(&mut g, C, "tea");
    assert_eq!(g.current(), Some(C));
    g.fish(C, 100_000).unwrap();
    assert_eq!(g.current(), Some(D), "on to D, not back to B");
    // A steal works the same way.
    g.put_in_pot("m");
    claim(&mut g, A, "team", 100_500, dict()).unwrap();
    assert_eq!((g.current(), g.clock.deadline()), (Some(A), 110_500));
}

#[test]
fn double_taps_fish_one_tile() {
    let mut g = game(&[A]);
    assert!(g.fish(A, 1000).is_some());
    assert!(g.fish(A, 1100).is_none());
    assert!(g.fish(A, 1000 + MIN_FISH_GAP_MS).is_some());
}

#[test]
fn the_next_player_can_fish_straight_away() {
    let mut g = game(&[A, B]);
    let first = g.current().unwrap();
    g.fish(first, 1000).unwrap();
    assert!(g.fish(g.current().unwrap(), 1001).is_some());
}

fn drain(g: &mut Game) -> u64 {
    let mut now = 0;
    while g.phase == Phase::Fishing {
        now = g.clock.deadline();
        g.tick(now);
    }
    now
}

#[test]
fn last_call_restarts_after_each_play() {
    let mut g = Game::new(Config { tiles: 10, ..Config::default() }, &[A, B], 3, 0);
    let now = drain(&mut g);
    assert_eq!((g.phase, g.clock.deadline(), g.tiles_left(), g.current()), (Phase::LastCall, now + 10_000, 0, None));
    assert!(g.fish(A, now + 1000).is_none());
    g.put_in_pot("tea");
    claim(&mut g, A, "tea", now + 9_000, dict()).unwrap();
    assert_eq!(g.clock.deadline(), now + 19_000);
    assert!(g.tick(now + 18_999).is_empty());
    assert_eq!(g.tick(now + 19_000), [Event::Over]);
    g.put_in_pot("eat");
    assert_eq!(claim(&mut g, B, "eat", now + 19_001, dict()), Err(Reject::NotPlaying));
}

#[test]
fn the_whole_bag_comes_out_without_replacement() {
    let mut g = game(&[A, B]);
    drain(&mut g);
    assert_eq!(g.board.pot_counts(), usual_bag());
}

#[test]
fn with_replacement_the_game_ends_at_the_tile_limit() {
    let config = Config { replacement: true, tiles: 250, ..Config::default() };
    let mut g = Game::new(config, &[A], 5, 0);
    drain(&mut g);
    assert_eq!(g.board.pot.len(), 250);
    let ids: std::collections::HashSet<_> = g.board.pot.iter().collect();
    assert_eq!(ids.len(), 250);
}

#[test]
fn settings_are_kept_in_range() {
    let c = Config { tiles: 9999, fish_secs: 0, last_call_secs: 900, min_len: 1, ..Config::default() }.clamped();
    assert_eq!((c.tiles, c.fish_secs, c.last_call_secs, c.min_len), (144, 2, 60, 3));
}

#[test]
fn a_bag_can_be_anything_with_enough_tiles_for_a_game() {
    let with = |full_bag, tiles| Config { full_bag, tiles, ..Config::default() }.clamped();
    let small = Counts::of("aeinorstlz");
    assert_eq!((with(small, 144).full_bag, with(small, 144).tiles), (small, 10));
    let mut g = Game::new(with(small, 144), &[A, B], 1, 0);
    drain(&mut g);
    assert_eq!(g.board.pot_counts(), small);

    assert_eq!(with(Counts::of("aeinorstl"), 144), Config::default(), "one tile short");
    assert_eq!(with(Counts::NONE, 144), Config::default());
    assert_eq!(with(Counts::new([99; 26]), 9999).tiles, 300);
}

#[test]
fn ties_go_to_the_longest_word_then_the_earliest() {
    let mut g = game(&[A, B, C]);
    own(&mut g, A, "dog");
    own(&mut g, A, "cat");
    own(&mut g, C, "stream");
    own(&mut g, B, "zoning");
    let s = g.standings();
    assert_eq!(s.iter().map(|r| (r.crew, r.score, r.rank)).collect::<Vec<_>>(), [(C, 1), (B, 2), (A, 3)].map(|(p, rank)| (Crew::under(p), 6, rank)));
}

#[test]
fn players_who_leave_are_skipped_but_can_be_robbed() {
    let mut g = game(&[A, B, C]);
    own(&mut g, B, "tea");
    assert_eq!(g.current(), Some(B));
    g.remove_player(B, 5000);
    assert_eq!((g.current(), g.clock.deadline()), (Some(C), 15_000));
    g.fish(C, 6000).unwrap();
    g.fish(A, 7000).unwrap();
    assert_eq!(g.current(), Some(C));
    g.board.pot.clear();
    g.put_in_pot("m");
    claim(&mut g, A, "team", 7100, dict()).unwrap();
    assert_eq!(g.standings().len(), 3);
}

/// Play thousands of random legal moves and check that no tile is ever lost or copied.
#[test]
fn tiles_are_conserved_through_random_games() {
    use rand::{rngs::StdRng, seq::SliceRandom, SeedableRng};
    let common: Vec<&str> =
        dict().entries().filter(|e| e.frequency >= 40 && e.text.len() <= 7).map(|e| &*e.text).collect();
    let (mut claims, mut steals, mut merges) = (0, 0, 0);
    for seed in 0..12 {
        let mut rng = StdRng::seed_from_u64(seed);
        let players = [A, B, C, D];
        let mut g = Game::new(Config::default(), &players, seed, 0);
        let mut now = 0;
        while g.phase != Phase::Over {
            for _ in 0..400 {
                let (p, w) = (*players.choose(&mut rng).unwrap(), common.choose(&mut rng).unwrap());
                if let Ok(c) = claim(&mut g, p, w, now, dict()) {
                    // The browser shows which tile went where.
                    let spelled = |ids: &[TileId]| g.board.tiles.spell(ids).collect::<String>();
                    assert_eq!(spelled(&c.tiles), c.word);
                    assert!(c.took.iter().all(|t| spelled(&t.tiles) == t.word && t.tiles.iter().all(|id| c.tiles.contains(id))));
                    claims += 1;
                    steals += (c.took.len() == 1) as u32;
                    merges += (c.took.len() > 1) as u32;
                    assert!(c.from_pot > 0 || c.took.len() > 1);
                    assert_eq!(c.from_pot + c.took.iter().map(|w| w.word.len()).sum::<usize>(), c.word.len());
                    assert!(c.took.iter().all(|t| !dict().is_blocked(&c.word, &t.word, FormRule::Root)));
                }
            }
            let mut ids: Vec<TileId> = g.board.pot.clone();
            for (_, w) in g.board.words_in_play() {
                assert_eq!(g.board.tiles.spell(&w.tiles).collect::<String>(), w.text);
                ids.extend(&w.tiles);
            }
            ids.sort_unstable();
            assert_eq!(ids, (0..g.drawn()).map(TileId).collect::<Vec<_>>());
            now = g.clock.deadline();
            g.tick(now);
        }
    }
    assert!(claims > 200 && steals > 50 && merges > 0, "{claims} claims, {steals} steals, {merges} merges");
}

#[test]
fn rude_words_can_be_called_but_never_suggested() {
    let d = dict();
    assert!(d.contains("crap") && d.get("crap").unwrap().frequency < 28);
    let mut g = game(&[A]);
    g.put_in_pot("crap");
    let found = word_pirates::bot::plays(d, &g.sight(A), Crew::under(A), 28, 15);
    assert!(found.iter().any(|p| p.word == "carp") && found.iter().all(|p| p.word != "crap"));
    assert!(g.call(A, "crap", 0, d).is_ok());
}
