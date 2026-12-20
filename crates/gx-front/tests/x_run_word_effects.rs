//! More effects over a run word (#4344, design B slice 3): a lone variable object word
//! whose body moves its targets to another zone (CR 400.6) or makes a continuous effect
//! on them (CR 611.2c) is one place and a run word, so its picks pass the eight places
//! (CR 601.2c, 107.3a, 115.1d). A move that shuffles into libraries keeps the spread.
//!
//! The samples are written by hand in the parser's shape: no card text.

gx_alloc::install!();

use gx_front::ir::ability::Ability;
use gx_front::ir::effect::{Body, Destination, Effect, Recipient, TargetKind};
use gx_front::ir::filter::{ObjRef, ObjSet};
use gx_front::json::parse;
use gx_front::lower::ability;

const X_WORD: &str = r#"{"chooser":null,"constraints":[],"count":{"Exactly":{"kind":"AnnouncedX"}},
    "distribute":null,"filter":{"kind":"Any"},"kind":{"Object":{"kind":"Permanent","zones":["Battlefield"]}},
    "players":null,"slot":0}"#;

/// The word moved to `dest` (a parser destination).
fn move_word(dest: &str) -> String {
    format!(
        r#"{{"args":{{"operation":{{"args":{{"destination":{dest},
        "objects":{{"args":0,"kind":"Targets"}},"qualifiers":[]}},"kind":"Move"}},
        "result":4294967295}},"kind":"Effect"}}"#
    )
}

const TO_HAND: &str = r#"{"OwnersHand":{"counters":[],"states":[]}}"#;
const TO_EXILE: &str = r#"{"Exile":{"arrival":{"counters":[],"states":[]},"visibility":"FaceUp"}}"#;
const SHUFFLED: &str = r#"{"Library":{"arrival":{"counters":[],"states":[]},
    "order":"DestinationDefault","position":"Shuffled"}}"#;
const EXILE_SELF: &str = r#"{"args":{"operation":{"args":{"destination":{"Exile":{"arrival":
    {"counters":[],"states":[]},"visibility":"FaceUp"}},"objects":{"args":{"kind":"Source"},
    "kind":"One"},"qualifiers":[]},"kind":"Move"},"result":4294967294},"kind":"Effect"}"#;
const PUMP_WORD: &str = r#"{"args":{"operation":{"args":{"affected":{"Objects":{"args":0,
    "kind":"Targets"}},"changes":[{"args":{"power":{"args":1,"kind":"Constant"},
    "toughness":{"args":3,"kind":"Constant"}},"kind":"Pump"}],"duration":"EndOfTurn",
    "evaluation":"Snapshot","source":{"kind":"Source"}},"kind":"CreateContinuousEffect"},
    "result":4294967295},"kind":"Effect"}"#;
const UNTAP_WORD: &str = r#"{"args":{"operation":{"args":{"objects":{"args":0,"kind":"Targets"},
    "tapped":false},"kind":"SetTapped"},"result":4294967294},"kind":"Effect"}"#;

/// An invented spell with `word` and `instructions`.
fn spell(word: &str, instructions: &[&str]) -> Body {
    let a = parse(
        format!(
            r#"{{"kind":"Spell","args":{{"announcement":{{"modes":null,"targets":[{word}]}},
            "body":{{"instructions":[{}]}}}}}}"#,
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

/// The body has one `UpTo` place and the count flags `flags`.
fn one_place(b: &Body, flags: (bool, bool)) {
    assert_eq!(b.targets.len(), 1, "{:?}", b.targets);
    assert!(matches!(b.targets[0].kind, TargetKind::UpTo(_, 0)));
    let c = b.counts[0];
    assert_eq!((c.start, c.places, c.min_x, c.max_x), (0, 1, flags.0, flags.1));
}

/// CR 400.6, 601.2c: "return X target permanents to their owners' hands" and "exile any
/// number of target permanents" are one place and a move of the run word.
#[test]
fn a_move_of_the_word_is_one_place_and_a_run_word() {
    let b = spell(X_WORD, &[&move_word(TO_HAND)]);
    one_place(&b, (true, true));
    assert_eq!(b.effects, vec![Effect::Move(ObjSet::RunWord, Destination::Hand)]);
    let any = X_WORD.replace(r#"{"Exactly":{"kind":"AnnouncedX"}}"#, r#""AnyNumber""#);
    let b = spell(&any, &[&move_word(TO_EXILE)]);
    one_place(&b, (false, false));
    assert_eq!(b.effects, vec![Effect::Move(ObjSet::RunWord, Destination::Exile)]);
}

/// CR 608.2n: the spell exiling itself beside the word's move does not keep the spread.
#[test]
fn a_move_beside_the_spell_exiling_itself_is_a_run_word() {
    let b = spell(X_WORD, &[&move_word(TO_HAND), EXILE_SELF]);
    one_place(&b, (true, true));
    assert_eq!(
        b.effects,
        vec![
            Effect::Move(ObjSet::RunWord, Destination::Hand),
            Effect::Move(ObjSet::One(ObjRef::Source), Destination::Exile),
        ]
    );
}

/// CR 701.24a: a shuffle into libraries keeps the eight-place spread (the compile step
/// shuffles a word's set once only for the controller's own cards).
#[test]
fn a_shuffle_of_the_word_keeps_the_spread() {
    let b = spell(X_WORD, &[&move_word(SHUFFLED)]);
    assert_eq!(b.targets.len(), 8, "{:?}", b.targets);
    assert!(!format!("{:?}", b.effects).contains("RunWord"));
}

/// CR 611.2c, 601.2c: "any number of target creatures each get +1/+3 until end of turn;
/// untap them" is one place, a continuous effect on the run word and an untap of it.
#[test]
fn a_continuous_effect_on_the_word_is_a_run_word() {
    let any = X_WORD.replace(r#"{"Exactly":{"kind":"AnnouncedX"}}"#, r#""AnyNumber""#);
    let b = spell(&any, &[PUMP_WORD, UNTAP_WORD]);
    one_place(&b, (false, false));
    let [Effect::Continuous(c), Effect::Untap(ObjSet::RunWord)] = b.effects.as_slice() else {
        panic!("{:?}", b.effects);
    };
    assert_eq!(c.on, Recipient::Objects(ObjSet::RunWord));
}
