//! A lone object word whose number is read from the game ("up to N target", N a count
//! of counters, times kicked, ...) or an activated ability's "any number of target" word
//! is one place and a run word (#4344; CR 601.2c, 602.2b, 603.3d): the engine reads the
//! number once as the targets are chosen and asks the picks after the place. A triggered
//! ability's words are too. Any other body keeps the spread of the eight places.
//!
//! The samples are written by hand in the parser's shape: no card text.

gx_alloc::install!();

use gx_front::ir::ability::Ability;
use gx_front::ir::effect::{Body, Effect, TargetKind};
use gx_front::ir::filter::ObjSet;
use gx_front::json::parse;
use gx_front::lower::ability;

/// An object word whose count is `count`.
fn word(count: &str) -> String {
    format!(
        r#"{{"chooser":null,"constraints":[],"count":{count},
        "distribute":null,"filter":{{"kind":"Any"}},"kind":{{"Object":{{"kind":"Permanent","zones":["Battlefield"]}}}},
        "players":null,"slot":0}}"#
    )
}

/// "Up to N", N the counters of one kind on the source.
const COUNTERS: &str = r#"{"UpTo":{"args":{"information":"CurrentOrLastKnown","kind":{"Named":"VerseCounter"},
    "recipients":{"args":{"args":{"kind":"Source"},"kind":"One"},"kind":"Objects"}},"kind":"CountCounters"}}"#;
/// "Up to N", N the times the source was kicked.
const KICKS: &str = r#"{"UpTo":{"args":{"kind":"Source"},"kind":"TimesKicked"}}"#;
const ANY: &str = r#""AnyNumber""#;
const TAP_WORD: &str = r#"{"args":{"operation":{"args":{"objects":{"args":0,"kind":"Targets"},
    "tapped":true},"kind":"SetTapped"},"result":4294967295},"kind":"Effect"}"#;
/// "Shuffle them into their owners' libraries": an act on the word the compile step does not gather
/// over a run word, whose cards have more than one owner (CR 701.24a).
const SHUFFLE_WORD: &str = r#"{"args":{"operation":{"args":{"destination":{"Library":{"arrival":
    {"counters":[],"states":[]},"order":"DestinationDefault","position":"Shuffled"}},
    "objects":{"args":0,"kind":"Targets"},"qualifiers":[]},"kind":"Move"},"result":4294967294},
    "kind":"Effect"}"#;

/// The body of the invented ability of `kind` with `word` and `instructions`.
fn lowered(kind: &str, word: &str, instructions: &[&str]) -> Body {
    let body = format!(r#""body":{{"instructions":[{}]}}"#, instructions.join(","));
    let ann = format!(r#""announcement":{{"modes":null,"targets":[{word}]}}"#);
    let args = match kind {
        "Spell" => format!("{ann},{body}"),
        "Activated" => format!(
            r#"{ann},"cost":{{"parts":["TapSymbol"]}},
            "limits":{{"activators":null,"condition":null,"keyword":null,"modifiers":[],
                "once":false,"once_each_turn":false,"sorcery":false}},"origin":"Ordinary",{body}"#
        ),
        _ => format!(
            r#"{ann},"intervening_if":null,"limits":{{"per_turn":null,"total":null}},
            "event":{{"ZoneChange":{{"from":null,"objects":{{"kind":"SameObject","args":{{"kind":"Source"}}}},"to":"Battlefield"}}}},{body}"#
        ),
    };
    let a = parse(format!(r#"{{"kind":"{kind}","args":{{{args}}}}}"#).as_bytes())
        .expect("sample JSON parses");
    match ability::ability(&a) {
        Ok(Ability::Spell(b) | Ability::Activated { body: b, .. } | Ability::Triggered { body: b, .. }) => b,
        other => panic!("not a {kind} ability: {other:?}"),
    }
}

/// Whether `b` is one place and the run word's picks, with an open count (no X bound).
fn is_open_run(b: &Body) -> bool {
    b.targets.len() == 1
        && matches!(b.targets[0].kind, TargetKind::UpTo(_, 0))
        && b.effects == vec![Effect::Tap(ObjSet::RunWord)]
        && b.counts.iter().map(|c| (c.start, c.places, c.min_x, c.max_x)).eq([(0, 1, false, false)])
}

/// CR 601.2c, 602.2b: an activated ability's read word alone is one place and a run word,
/// and keeps the number it reads over the one place.
#[test]
fn an_activated_read_word_alone_is_one_place_and_a_run_word() {
    let b = lowered("Activated", &word(COUNTERS), &[TAP_WORD]);
    assert!(is_open_run(&b), "{b:?}");
    let r = b.read.as_ref().expect("the number is read");
    assert_eq!((r.start, r.places), (0, 1));
}

/// CR 601.2c: a spell's read word alone is a run word as well.
#[test]
fn a_spell_read_word_alone_is_one_place_and_a_run_word() {
    let b = lowered("Spell", &word(KICKS), &[TAP_WORD]);
    assert!(is_open_run(&b), "{b:?}");
    assert!(b.read.is_some());
}

/// CR 602.2b, 115.1d: an activated ability's "any number of target" word alone is an
/// open run word, as a spell's is, with no number read.
#[test]
fn an_activated_any_number_word_alone_is_an_open_run_word() {
    let b = lowered("Activated", &word(ANY), &[TAP_WORD]);
    assert!(is_open_run(&b), "{b:?}");
    assert!(b.read.is_none());
}

/// CR 603.3d, 601.2c: a triggered ability's "any number" word and its read word alone are
/// one place and an open run word, as an activated ability's are; only the read word
/// keeps a number read.
#[test]
fn a_triggered_word_alone_is_one_place_and_a_run_word() {
    for (count, read) in [(ANY, false), (KICKS, true)] {
        let b = lowered("Triggered", &word(count), &[TAP_WORD]);
        assert!(is_open_run(&b), "{count}: {b:?}");
        assert_eq!(b.read.is_some(), read, "{count}");
    }
}

/// A read word beside an effect the run word does not gather keeps the spread, and its
/// number is read over the eight places.
#[test]
fn a_read_word_with_another_effect_keeps_the_spread() {
    let b = lowered("Activated", &word(COUNTERS), &[TAP_WORD, SHUFFLE_WORD]);
    assert_eq!(b.targets.len(), 8, "{:?}", b.targets);
    assert!(b.counts.is_empty());
    assert_eq!(b.read.as_ref().map(|r| (r.start, r.places)), Some((0, 8)));
}
