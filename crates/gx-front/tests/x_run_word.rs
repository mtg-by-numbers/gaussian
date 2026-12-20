//! An "X target" object word alone in a spell is one place and a run word (CR 601.2c,
//! 107.3a; design 05 "X-bounded target word past eight places"): the engine reads the
//! X picks after the place, so X is not held to eight places. Any other body keeps the
//! spread of the eight places.
//!
//! The samples are written by hand in the parser's shape: no card text.

gx_alloc::install!();

use gx_front::ir::ability::Ability;
use gx_front::ir::effect::{Body, Effect, TargetKind};
use gx_front::ir::filter::ObjSet;
use gx_front::json::parse;
use gx_front::lower::ability;

const WORD: &str = r#"{"chooser":null,"constraints":[],"count":{"Exactly":{"kind":"AnnouncedX"}},
    "distribute":null,"filter":{"kind":"Any"},"kind":{"Object":{"kind":"Permanent","zones":["Battlefield"]}},
    "players":null,"slot":0}"#;
const TAP_WORD: &str = r#"{"args":{"operation":{"args":{"objects":{"args":0,"kind":"Targets"},
    "tapped":true},"kind":"SetTapped"},"result":4294967295},"kind":"Effect"}"#;
/// "Deals 4 damage to each of them": an act on the word the compile step does not gather
/// over a run word.
const DAMAGE_WORD: &str = r#"{"args":{"operation":{"args":{"additional":[],"amount":{"args":4,
    "kind":"Constant"},"preventable":true,"recipients":{"args":0,"kind":"Targets"},"rider":null,
    "source":{"kind":"Source"}},"kind":"DealDamage"},"result":4294967294},"kind":"Effect"}"#;

fn lowered(instructions: &[&str]) -> Body {
    lowered_word(WORD, instructions)
}

fn lowered_word(word: &str, instructions: &[&str]) -> Body {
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

/// CR 601.2c, 107.3a: one place, a count entry, and the picks as `ObjSet::RunWord`.
#[test]
fn an_x_target_word_alone_is_one_place_and_a_run_word() {
    let b = lowered(&[TAP_WORD]);
    assert_eq!(b.targets.len(), 1, "{:?}", b.targets);
    assert!(matches!(b.targets[0].kind, TargetKind::UpTo(_, 0)));
    assert_eq!(b.effects, vec![Effect::Tap(ObjSet::RunWord)]);
    let c = b.counts[0];
    assert_eq!((c.start, c.places, c.min_x, c.max_x), (0, 1, true, true));
}

/// CR 601.2c, 115.1d: "up to X" and "any number of" object words alone are one place
/// and a run word too; the count says X bounds the picks from above only, or not at all.
#[test]
fn up_to_x_and_any_number_words_alone_are_open_run_words() {
    let up_to = WORD.replace(r#"{"Exactly":{"kind":"AnnouncedX"}}"#, r#"{"UpTo":{"kind":"AnnouncedX"}}"#);
    let any = WORD.replace(r#"{"Exactly":{"kind":"AnnouncedX"}}"#, r#""AnyNumber""#);
    for (word, want) in [(up_to, (false, true)), (any, (false, false))] {
        let b = lowered_word(&word, &[TAP_WORD]);
        assert_eq!(b.targets.len(), 1, "{word}: {:?}", b.targets);
        assert!(matches!(b.targets[0].kind, TargetKind::UpTo(_, 0)));
        assert_eq!(b.effects, vec![Effect::Tap(ObjSet::RunWord)]);
        let c = b.counts[0];
        assert_eq!((c.start, c.places, c.min_x, c.max_x), (0, 1, want.0, want.1), "{word}");
    }
}

/// An "any number" word beside an effect the run word does not gather keeps the spread.
#[test]
fn an_any_number_word_with_another_effect_keeps_the_spread() {
    let any = WORD.replace(r#"{"Exactly":{"kind":"AnnouncedX"}}"#, r#""AnyNumber""#);
    let b = lowered_word(&any, &[TAP_WORD, DAMAGE_WORD]);
    assert_eq!(b.targets.len(), 8, "{:?}", b.targets);
    assert!(b.counts.is_empty());
}

/// Another effect beside the word is one the compile step does not gather over a run
/// word yet: the word keeps its places up to the room the spread leaves (eight).
#[test]
fn a_body_with_another_effect_keeps_the_spread() {
    let b = lowered(&[TAP_WORD, DAMAGE_WORD]);
    assert_eq!(b.targets.len(), 8, "{:?}", b.targets);
    assert!(!format!("{:?}", b.effects).contains("RunWord"));
}

const UNTAP_WORD: &str = r#"{"args":{"operation":{"args":{"objects":{"args":0,"kind":"Targets"},
    "tapped":false},"kind":"SetTapped"},"result":4294967295},"kind":"Effect"}"#;

/// An invented activated ability paying {X} with the word and `instructions`.
fn activated(instructions: &[&str]) -> Body {
    let a = parse(
        format!(
            r#"{{"kind":"Activated","args":{{"announcement":{{"modes":null,"targets":[{WORD}]}},
            "cost":{{"parts":[{{"Mana":["X"]}},"TapSymbol"]}},
            "limits":{{"activators":null,"condition":null,"keyword":null,"modifiers":[],
                "once":false,"once_each_turn":false,"sorcery":false}},"origin":"Ordinary",
            "body":{{"instructions":[{}]}}}}}}"#,
            instructions.join(",")
        )
        .as_bytes(),
    )
    .expect("sample JSON parses");
    match ability::ability(&a) {
        Ok(Ability::Activated { body, .. }) => body,
        other => panic!("not an activated ability: {other:?}"),
    }
}

/// CR 602.2b, 601.2c, 107.3a: an activated ability's "X target" word alone is one place
/// and a run word, as a spell's is, so its X is not held to eight places.
#[test]
fn an_activated_x_target_word_alone_is_one_place_and_a_run_word() {
    let b = activated(&[UNTAP_WORD]);
    assert_eq!(b.targets.len(), 1, "{:?}", b.targets);
    assert!(matches!(b.targets[0].kind, TargetKind::UpTo(_, 0)));
    assert_eq!(b.effects, vec![Effect::Untap(ObjSet::RunWord)]);
    let c = b.counts[0];
    assert_eq!((c.start, c.places, c.min_x, c.max_x), (0, 1, true, true));
}

/// An activated ability with another effect beside the word keeps the spread.
#[test]
fn an_activated_body_with_another_effect_keeps_the_spread() {
    let b = activated(&[UNTAP_WORD, DAMAGE_WORD]);
    assert_eq!(b.targets.len(), 8, "{:?}", b.targets);
    assert!(!format!("{:?}", b.effects).contains("RunWord"));
}
