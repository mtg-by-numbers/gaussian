//! A run word beside other target places (#4344, design B slice 8): a variable object word
//! beside specs of one fixed target each ("target player", "target
//! creature you control"), is one place and a run word after those places (CR 115.1, 601.2c,
//! 107.3a, 115.1d). Its effects may name the other places: a life loss of the target player
//! (CR 119.3), damage from the target creature to each pick (CR 120.3), a shuffle into the
//! library of the target player whose cards the word takes (CR 701.24a). Doubling the
//! counters of each pick is an act on the word too (CR 701.10e). A body that names the word's
//! own place one target at a time keeps the spread.
//!
//! The samples are written by hand in the parser's shape: no card text.

gx_alloc::install!();

use gx_front::ir::ability::Ability;
use gx_front::ir::effect::{Body, Destination, Effect, Recipient, TargetKind};
use gx_front::ir::filter::{ObjRef, ObjSet};
use gx_front::json::parse;
use gx_front::lower::ability;

/// "Target player".
const PLAYER: &str = r#"{"chooser":null,"constraints":[],"count":{"Exactly":{"args":1,
    "kind":"Constant"}},"distribute":null,"filter":{"kind":"Any"},"kind":"Player",
    "players":{"kind":"All"},"slot":0}"#;
/// "Target creature you control".
const MINE: &str = r#"{"chooser":null,"constraints":[],"count":{"Exactly":{"args":1,
    "kind":"Constant"}},"distribute":null,"filter":{"args":[{"args":"Creature","kind":"CardType"},
    {"args":{"args":{"kind":"AbilityController"},"kind":"One"},"kind":"ControlledBy"}],
    "kind":"AllOf"},"kind":{"Object":{"kind":"Permanent","zones":["Battlefield"]}},
    "players":null,"slot":0}"#;

/// The word `count` of cards from the graveyard of the player at slot 0, at slot `slot`.
fn their_cards(count: &str, slot: u8) -> String {
    format!(
        r#"{{"chooser":null,"constraints":[],"count":{count},"distribute":null,"filter":
        {{"args":{{"Players":{{"players":{{"args":{{"args":{{"index":0,"slot":0}},"kind":"Target"}},
        "kind":"One"}},"zone":"Graveyard"}}}},"kind":"InZone"}},"kind":{{"Object":{{"kind":"Card",
        "zones":["Graveyard"]}}}},"players":null,"slot":{slot}}}"#
    )
}

const ANY: &str = r#""AnyNumber""#;
const X: &str = r#"{"Exactly":{"kind":"AnnouncedX"}}"#;

/// "X target creatures" at slot 1.
const X_CREATURES: &str = r#"{"chooser":null,"constraints":[],"count":{"Exactly":
    {"kind":"AnnouncedX"}},"distribute":null,"filter":{"args":"Creature","kind":"CardType"},
    "kind":{"Object":{"kind":"Permanent","zones":["Battlefield"]}},"players":null,"slot":1}"#;

/// A move of the targets at `slot` to `position` of their library.
fn to_library(slot: u8, position: &str) -> String {
    format!(
        r#"{{"args":{{"operation":{{"args":{{"destination":{{"Library":{{"arrival":{{"counters":[],
        "states":[]}},"order":"DestinationDefault","position":"{position}"}}}},"objects":{{"args":{slot},
        "kind":"Targets"}},"qualifiers":[]}},"kind":"Move"}},"result":4294967295}},"kind":"Effect"}}"#
    )
}

/// "Exile them; that player loses 1 life for each card exiled this way."
const EXILE_AND_DRAIN: &str = r#"{"args":{"operation":{"args":{"destination":{"Exile":{"arrival":
    {"counters":[],"states":[]},"visibility":"FaceUp"}},"objects":{"args":1,"kind":"Targets"},
    "qualifiers":[]},"kind":"Move"},"result":0},"kind":"Effect"},{"args":{"operation":{"args":
    {"amount":{"args":{"args":{"phase":"Before","result":0},"kind":"Transition"},
    "kind":"CountObjects"},"players":{"args":{"args":{"index":0,"slot":0},"kind":"Target"},
    "kind":"One"}},"kind":"LoseLife"},"result":4294967295},"kind":"Effect"}"#;

/// "The first target deals 2 damage to each of the targets at slot 1."
const DAMAGE_FROM_FIRST: &str = r#"{"args":{"operation":{"args":{"additional":[],"amount":
    {"args":2,"kind":"Constant"},"preventable":true,"recipients":{"args":{"args":1,
    "kind":"Targets"},"kind":"Objects"},"rider":null,"source":{"args":{"index":0,"slot":0},
    "kind":"Target"}},"kind":"DealDamage"},"result":4294967295},"kind":"Effect"}"#;

/// An invented spell with `targets` and `instructions`.
fn spell(targets: &[&str], instructions: &[&str]) -> Body {
    let a = parse(
        format!(
            r#"{{"kind":"Spell","args":{{"announcement":{{"modes":null,"targets":[{}]}},
            "body":{{"instructions":[{}]}}}}}}"#,
            targets.join(","),
            instructions.join(",")
        )
        .as_bytes(),
    )
    .expect("sample JSON parses");
    match ability::ability(&a) {
        Ok(Ability::Spell(b)) => b,
        other => panic!("not a spell ability: {other:?}"),
    }
}

/// The body has one fixed place, then the word's one `UpTo` place with the count flags `flags`.
fn beside_one(b: &Body, flags: (bool, bool)) {
    assert_eq!(b.targets.len(), 2, "{:?}", b.targets);
    assert!(!matches!(b.targets[0].kind, TargetKind::UpTo(..)), "{:?}", b.targets);
    assert!(matches!(b.targets[1].kind, TargetKind::UpTo(_, 0)), "{:?}", b.targets);
    let c = b.counts[0];
    assert_eq!((c.start, c.places, c.min_x, c.max_x), (1, 1, flags.0, flags.1));
}

/// CR 115.1, 601.2c: "put any number of target cards from target player's graveyard on top of
/// their library" is the player's place, then one place and a run word.
#[test]
fn an_open_word_after_a_player_place_is_a_run_word() {
    let b = spell(&[PLAYER, &their_cards(ANY, 1)], &[&to_library(1, "Top")]);
    beside_one(&b, (false, false));
    assert_eq!(b.effects, [Effect::Move(ObjSet::RunWord, Destination::LibraryTop)]);
}

/// CR 119.3, 608.2c: the life loss names the player's place, not the word's, so it stands
/// beside the run word.
#[test]
fn a_life_loss_of_the_player_place_stands_beside_the_run_word() {
    let b = spell(&[PLAYER, &their_cards(X, 1)], &[EXILE_AND_DRAIN]);
    beside_one(&b, (true, true));
    assert_eq!(b.effects[0], Effect::Move(ObjSet::RunWord, Destination::Exile));
    assert!(format!("{:?}", b.effects[1]).contains("Target(0)"), "{:?}", b.effects);
}

/// CR 701.24a: every pick is a card the target player owns, so the shuffle is of one library.
#[test]
fn a_shuffle_of_the_target_players_cards_is_a_run_word() {
    let b = spell(&[PLAYER, &their_cards(ANY, 1)], &[&to_library(1, "Shuffled")]);
    beside_one(&b, (false, false));
    assert_eq!(b.effects, [Effect::Move(ObjSet::RunWord, Destination::LibraryShuffled)]);
}

/// CR 120.3: damage from the creature's place to each pick of the word.
#[test]
fn damage_from_the_other_place_to_each_pick_is_a_run_word() {
    let b = spell(&[MINE, X_CREATURES], &[DAMAGE_FROM_FIRST]);
    beside_one(&b, (true, true));
    let [Effect::DamageFrom { source, to, .. }] = b.effects.as_slice() else {
        panic!("{:?}", b.effects);
    };
    assert_eq!((*source, to), (ObjRef::Target(0), &Recipient::Objects(ObjSet::RunWord)));
}

/// A body that names the word's first target on its own (damage from it) is refused.
#[test]
#[should_panic(expected = "word of any number past eight places")]
fn damage_from_the_words_own_place_is_refused_by_name() {
    let from_word = DAMAGE_FROM_FIRST
        .replace(r#""args":{"index":0,"slot":0}"#, r#""args":{"index":0,"slot":1}"#);
    spell(&[MINE, X_CREATURES], &[&from_word]);
}

/// CR 115.1, 601.2c: a word before another spec is kept behind it, and what names that place moves with it.
#[test]
fn a_word_before_a_player_place_is_a_run_word_behind_it() {
    let player = PLAYER.replace(r#""slot":0"#, r#""slot":1"#);
    let word = their_cards(ANY, 0).replace(r#""index":0,"slot":0"#, r#""index":0,"slot":1"#);
    let b = spell(&[&word, &player], &[&to_library(0, "Top")]);
    assert_eq!(b.targets.len(), 2);
    assert_eq!(b.targets[0].kind, TargetKind::Player);
    assert_eq!(b.effects, [Effect::Move(ObjSet::RunWord, Destination::LibraryTop)]);
}
