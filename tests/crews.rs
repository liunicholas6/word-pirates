//! Pirate crews: what crewmates share, and what stays with each of them.

use std::sync::OnceLock;
use word_pirates::advice::treasure;
use word_pirates::board::*;
use word_pirates::config::*;
use word_pirates::crew::Crew;
use word_pirates::curses::Curse;
use word_pirates::dict::Dictionary;
use word_pirates::game::*;
use word_pirates::protocol::ClaimView;
use word_pirates::tools::Tool;

/// Bob is a lackey in Ann's crew. Cat is the captain of a crew of one.
const ANN: PlayerId = PlayerId(1);
const BOB: PlayerId = PlayerId(2);
const CAT: PlayerId = PlayerId(3);
const DAN: PlayerId = PlayerId(4);

fn dict() -> &'static Dictionary {
    static D: OnceLock<Dictionary> = OnceLock::new();
    D.get_or_init(Dictionary::embedded)
}

fn game(config: Config) -> Game {
    let places = [(ANN, ANN), (BOB, ANN), (CAT, CAT)].map(|(p, captain)| Place::new(p, Crew::under(captain)));
    let mut g = Game::with_crews(config, &places, 7, 0);
    g.lift_curses();
    g
}

fn party() -> Game {
    game(Config { party: true, ..Config::default() })
}

fn call(g: &mut Game, player: PlayerId, word: &str) -> ClaimView {
    match g.call(player, word, 0, dict()).unwrap().swap_remove(0) {
        Event::Claim(word) => ClaimView::new(word, &g.board),
        other => panic!("not a claim: {other:?}"),
    }
}

/// Put exactly these letters in the pot and call the word.
fn own(g: &mut Game, player: PlayerId, word: &str) -> WordId {
    g.put_in_pot(word);
    call(g, player, word).word_id
}

#[test]
fn a_crew_wins_with_its_combined_score() {
    let mut g = game(Config::default());
    own(&mut g, ANN, "tea");
    own(&mut g, BOB, "ring");
    own(&mut g, CAT, "zebra");
    let s = g.standings();
    assert_eq!((s.len(), s[0].crew), (2, Crew::under(ANN)));
    assert_eq!((s[0].score, s[0].words, &*s[0].longest, s[0].rank), (7, 2, "ring", 1));
    assert_eq!((s[1].crew, s[1].score, s[1].rank), (Crew::under(CAT), 5, 2));
    // Someone who leaves still counts, as their words stay on the table.
    g.remove_player(BOB, 0);
    assert_eq!(g.standings()[0].score, 7);
}

#[test]
fn crewmates_build_on_each_others_words() {
    let mut g = game(Config::default());
    own(&mut g, BOB, "care");
    g.put_in_pot("s");
    assert_eq!(g.call(ANN, "cares", 0, dict()), Err(Reject::BlockedForm { word: "care".into() }), "the form rule still counts");
    call(&mut g, ANN, "scare");
    assert_eq!((g.board.score(ANN), g.board.score(BOB), g.board.crew_score(Crew::under(ANN))), (5, 0, 5));
}

#[test]
fn an_opponents_word_is_taken_before_a_crewmates() {
    for (first, second) in [(BOB, CAT), (CAT, BOB)] {
        let mut g = game(Config::default());
        own(&mut g, first, "tie");
        own(&mut g, second, "tie");
        g.put_in_pot("wh");
        assert_eq!(call(&mut g, ANN, "white").took[0].owner, CAT);
    }
    // And no crewmate's word is used up if there's another way.
    let mut g = game(Config::default());
    own(&mut g, BOB, "tie");
    g.put_in_pot("white");
    assert!(call(&mut g, ANN, "white").took.is_empty());
}

#[test]
fn the_leader_is_whoever_has_the_best_crew() {
    // Cat has more than Ann or Bob, but not more than both.
    let mut g = game(Config::default());
    own(&mut g, CAT, "tie");
    own(&mut g, CAT, "dog");
    own(&mut g, ANN, "tie");
    own(&mut g, BOB, "zebra");
    g.add_player(DAN, Crew::under(DAN));
    g.put_in_pot("wh");
    assert_eq!(call(&mut g, DAN, "white").took[0].owner, ANN);
}

#[test]
fn a_curse_stays_with_whoever_holds_the_word() {
    let mut g = party();
    let care = own(&mut g, ANN, "care");
    g.curse(care, Curse::Ballast);
    assert_eq!((g.ballast(ANN), g.ballast(BOB)), (Some(4), None));
    g.put_in_pot("s");
    call(&mut g, BOB, "scare");
    assert_eq!((g.ballast(ANN), g.ballast(BOB)), (None, Some(4)), "a crewmate can take it");
}

#[test]
fn fog_never_hides_a_crewmates_words() {
    let mut g = party();
    let cursed = own(&mut g, ANN, "dog");
    let bobs = own(&mut g, BOB, "tea");
    let cats = own(&mut g, CAT, "ring");
    g.curse(cursed, Curse::Fog);
    assert_eq!((g.fogged(ANN), g.fogged(BOB)), (vec![cats], vec![]));
    assert!(g.sight(ANN).words().any(|(id, _)| id == bobs));
    assert_eq!(g.shared_sight(Crew::under(ANN)).words().count(), 3, "between them they see everything");
}

#[test]
fn a_crewmates_word_wakes_you_from_rum() {
    let mut g = party();
    let dog = own(&mut g, ANN, "dog");
    g.curse(dog, Curse::Rum);
    assert!(g.asleep(ANN).is_some() && g.asleep(BOB).is_none());
    own(&mut g, BOB, "ring");
    assert!(g.asleep(ANN).is_none());
}

#[test]
fn a_tool_goes_to_the_last_crew_and_everyone_in_it() {
    // Ann has nothing, but her crew is ahead of Cat.
    for (bobs, winner) in [("zebras", Crew::under(CAT)), ("cat", Crew::under(ANN))] {
        let mut g = game(Config { party: true, curses: vec![], ..Config::default() });
        own(&mut g, BOB, bobs);
        if winner == Crew::under(ANN) {
            own(&mut g, CAT, "gazebos");
            own(&mut g, CAT, "pilfer");
        }
        let got = std::iter::from_fn(|| (g.phase == Phase::Fishing).then(|| g.tick(g.clock.deadline())));
        let got = got.flatten().find_map(|e| if let Event::Equipped { crew, tool } = e { Some((crew, tool)) } else { None });
        let (crew, tool) = got.unwrap();
        assert_eq!(crew, winner);
        let last = g.tools(if winner == Crew::under(ANN) { ANN } else { CAT });
        assert!(!last.is_empty(), "{tool:?} and those after it all go there");
        assert_eq!(g.tools(ANN), g.tools(BOB));
        assert_eq!(g.tools(ANN).is_empty(), winner != Crew::under(ANN));
    }
}

#[test]
fn a_crew_uses_up_its_map_together() {
    let mut g = party();
    g.give_tool(ANN, Tool::TreasureMap, 36);
    g.found_treasure(BOB);
    g.found_treasure(ANN);
    assert_eq!(g.tools(BOB)[0].treasures, Some(1));
    assert!(g.tools(CAT).is_empty());
}

#[test]
fn one_crewmates_curse_doesnt_spoil_the_crews_tools() {
    let mut g = party();
    let dog = own(&mut g, ANN, "dog");
    (0..3).for_each(|_| g.curse(dog, Curse::Ballast));
    g.put_in_pot("tea");
    assert_eq!((g.sight(ANN).min_len, g.shared_sight(Crew::under(ANN)).min_len), (6, 3));
    let to_come = g.undrawn();
    let tip = |sight| treasure(dict(), &sight, &to_come, Crew::under(ANN), None);
    assert_eq!(tip(g.sight(ANN)), None);
    assert!(tip(g.shared_sight(Crew::under(ANN))).is_some(), "Bob can still call it");
}
