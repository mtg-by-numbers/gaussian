//! "Up to N target" inside a mode of a modal spell (CR 700.2c, 601.2c, 115.1d):
//! the M1T-4 lane's spread, applied to each mode's own targets. The modes'
//! targets stay concatenated in mode order, so a later mode's targets move up
//! by the places the earlier mode's word takes. A spell's mode may also carry
//! an "X target" or "up to X target" word (CR 107.3a): a word its mode's body
//! acts on as one set takes one place and is a run word (#6639), and any
//! other takes the places the other modes leave of five; the body keeps its
//! count entry. Wider words keep `shape:target count`.
//!
//! The samples are written by hand in the parser's shape: no card text.

gx_alloc::install!();

use gx_front::ir::ability::Ability;
use gx_front::ir::effect::{Effect, TargetKind};
use gx_front::json::{Value, parse};
use gx_front::lower::ability;

/// A target spec at slot `SLOT` of a mode, its `count` left as `COUNT`.
const CARD: &str = r#"{"chooser":null,"constraints":[],"count":COUNT,"distribute":null,
    "filter":{"kind":"Any"},"kind":{"Object":{"kind":"Card","zones":["Graveyard"]}},
    "players":null,"slot":SLOT}"#;
const PLAIN: &str = r#"{"chooser":null,"constraints":[],"count":{"Exactly":{"args":1,"kind":"Constant"}},
    "distribute":null,"filter":{"kind":"Any"},"kind":"Player","players":null,"slot":SLOT}"#;
const RULES: &str = r#"{"acceptance":"Required","availability":"Any","repetition":"OnceEach",
    "surcharge":null,"targets":"MayShare"}"#;

fn up_to(n: i64) -> String {
    format!(r#"{{"UpTo":{{"args":{n},"kind":"Constant"}}}}"#)
}

fn spec(t: &str, count: &str, slot: usize) -> String {
    t.replace("COUNT", count).replace("SLOT", &slot.to_string())
}

/// A body that moves the whole word `Targets(0)` to its owner's hand.
const MOVE_ALL: &str = r#"{"args":{"operation":{"args":{"destination":{"OwnersHand":{"counters":[],"states":[]}},
    "objects":{"args":0,"kind":"Targets"},"qualifiers":[]},"kind":"Move"},"result":4294967294},"kind":"Effect"}"#;
/// A body naming the second target of the mode (`Target { slot: 1 }`).
const DRAW_SECOND: &str = r#"{"args":{"operation":{"args":{"amount":{"args":1,"kind":"Constant"},
    "players":{"args":{"args":{"index":0,"slot":1},"kind":"Target"},"kind":"One"}},
    "kind":"Draw"},"result":4294967293},"kind":"Effect"}"#;
const GAIN: &str = r#"{"args":{"operation":{"args":{"amount":{"args":3,"kind":"Constant"},
    "players":{"args":{"kind":"AbilityController"},"kind":"One"}},"kind":"GainLife"},
    "result":4294967292},"kind":"Effect"}"#;

fn mode(targets: &[String], instruction: &str) -> String {
    format!(
        r#"{{"announcement":{{"modes":null,"targets":[{}]}},"body":{{"instructions":[{instruction}]}},
        "requires":null,"weight":1}}"#,
        targets.join(",")
    )
}

fn spell(options: &[String]) -> Value {
    parse(
        format!(
            r#"{{"kind":"Spell","args":{{"announcement":{{"modes":{{"budget":null,
        "count":{{"maximum":{{"args":1,"kind":"Constant"}},"minimum":{{"args":1,"kind":"Constant"}}}},
        "mechanism":{{"Announced":{{"chooser":"Controller","method":"PlayerChoice"}}}},
        "options":[{}],"rules":{RULES}}},"targets":[]}},"body":{{"instructions":[]}}}}}}"#,
            options.join(",")
        )
        .as_bytes(),
    )
    .expect("sample JSON parses")
}

fn lowered(a: &Value) -> gx_front::ir::effect::Body {
    match ability::ability(a) {
        Ok(Ability::Spell(b)) => b,
        other => panic!("not a spell ability: {other:?}"),
    }
}

fn refusal(a: &Value) -> String {
    ability::ability(a).err().unwrap_or_default()
}

/// CR 601.2c, 700.2c: a mode's "up to two" word is two places; the next
/// mode's targets follow it.
#[test]
fn a_mode_word_takes_its_places_and_later_modes_move_up() {
    let a = spell(&[
        mode(&[spec(CARD, &up_to(2), 0)], MOVE_ALL),
        mode(&[spec(PLAIN, "null", 0)], GAIN),
    ]);
    let b = lowered(&a);
    let kinds: Vec<_> = b.targets.iter().map(|t| t.kind).collect();
    assert_eq!(kinds.len(), 3);
    assert!(matches!(kinds[0], TargetKind::UpTo(_, 0)), "{kinds:?}");
    assert!(matches!(kinds[1], TargetKind::UpTo(_, 1)), "{kinds:?}");
    assert_eq!(kinds[2], TargetKind::Player);
    let [Effect::Modal(m)] = b.effects.as_slice() else {
        panic!("not a modal: {:?}", b.effects)
    };
    assert_eq!(m.modes.iter().map(|(f, _)| *f).collect::<Vec<_>>(), [0, 2]);
    // The first mode's body names both places as one batch.
    let text = format!("{:?}", m.modes[0].1);
    assert!(
        text.contains("Target(0)") && text.contains("Target(1)"),
        "{text}"
    );
}

/// A later mode's own references are renumbered past the first mode's places.
#[test]
fn a_later_modes_references_follow_the_spread() {
    let a = spell(&[
        mode(&[spec(CARD, &up_to(3), 0)], MOVE_ALL),
        mode(
            &[spec(PLAIN, "null", 0), spec(PLAIN, "null", 1)],
            DRAW_SECOND,
        ),
    ]);
    let b = lowered(&a);
    assert_eq!(b.targets.len(), 5);
    let [Effect::Modal(m)] = b.effects.as_slice() else {
        panic!("not a modal")
    };
    assert_eq!(m.modes[1].0, 3);
    assert!(
        format!("{:?}", m.modes[1].1).contains("Target(4)"),
        "{:?}",
        m.modes[1].1
    );
}

const EXACT_X: &str = r#"{"Exactly":{"kind":"AnnouncedX"}}"#;
const UP_TO_X: &str = r#"{"UpTo":{"kind":"AnnouncedX"}}"#;

/// CR 601.2c, 107.3a: an "X target" word its mode's body moves as one set
/// takes one place, with a floor at X (#6639: X is not held to the places);
/// "up to X" in a later mode has no floor, and its entry starts past the
/// earlier modes' targets.
#[test]
fn a_mode_x_word_is_one_place_and_keeps_its_count_entry() {
    let a = spell(&[
        mode(&[spec(CARD, EXACT_X, 0)], MOVE_ALL),
        mode(&[spec(PLAIN, "null", 0)], GAIN),
    ]);
    let b = lowered(&a);
    assert_eq!(b.targets.len(), 2);
    assert_eq!(b.counts.len(), 1);
    let c = b.counts[0];
    assert_eq!((c.start, c.places, c.min_x, c.max_x), (0, 1, true, true));
    let a = spell(&[
        mode(&[spec(PLAIN, "null", 0)], GAIN),
        mode(&[spec(CARD, UP_TO_X, 0)], MOVE_ALL),
    ]);
    let b = lowered(&a);
    assert_eq!(b.targets.len(), 2);
    let c = b.counts[0];
    assert_eq!((c.start, c.places, c.min_x, c.max_x), (1, 1, false, true));
    let [Effect::Modal(m)] = b.effects.as_slice() else {
        panic!("not a modal")
    };
    assert_eq!(m.modes[1].0, 1);
    assert!(format!("{:?}", m.modes[1].1).contains("RunWord"), "{m:?}");
}

/// Known deviation, #4344: this states what the lowering does today, not the rule. A mode's
/// "X target" word its body does not act on as one set is still spread over the places the
/// other modes leave of five, so X is held to four here, against CR 107.3a and 601.2c (X is
/// bounded by the legal targets and by what can be paid). No compiled face of the pinned
/// release takes this path: `gx-compile`'s `census_spread_words` lists every spread word
/// with its measured places and fails on one that is not listed. When #4344 ends the spread
/// this expectation goes with it.
#[test]
fn known_deviation_4344_a_mode_x_word_no_set_op_acts_on_is_held_to_four_places() {
    let a = spell(&[
        mode(&[spec(CARD, EXACT_X, 0)], GAIN),
        mode(&[spec(PLAIN, "null", 0)], GAIN),
    ]);
    let b = lowered(&a);
    assert_eq!(b.targets.len(), 5);
    let c = b.counts[0];
    assert_eq!((c.start, c.places, c.min_x, c.max_x), (0, 4, true, true));
}

/// Wider words, other counts and more than eight targets keep refusing.
#[test]
fn what_is_not_lowered_keeps_its_refusal() {
    for count in [
        up_to(9),
        r#"{"UpTo":{"args":{"kind":"Source"},"kind":"TimesKicked"}}"#.to_owned(),
    ] {
        let a = spell(&[
            mode(&[spec(CARD, &count, 0)], MOVE_ALL),
            mode(&[spec(PLAIN, "null", 0)], GAIN),
        ]);
        assert!(refusal(&a).contains("count"), "{count}: {}", refusal(&a));
    }
    // 4 + 4 targets fit; a third mode's one more does not.
    let a = spell(&[
        mode(&[spec(CARD, &up_to(4), 0)], MOVE_ALL),
        mode(&[spec(CARD, &up_to(4), 0)], MOVE_ALL),
        mode(&[spec(PLAIN, "null", 0)], GAIN),
    ]);
    assert_eq!(refusal(&a), "engine:mode targets");
}

/// A mode with no word is lowered as it was.
#[test]
fn a_mode_without_a_word_is_unchanged() {
    let a = spell(&[
        mode(&[spec(PLAIN, "null", 0)], GAIN),
        mode(&[spec(PLAIN, "null", 0)], GAIN),
    ]);
    let kinds: Vec<_> = lowered(&a).targets.iter().map(|t| t.kind).collect();
    assert_eq!(kinds, [TargetKind::Player, TargetKind::Player]);
}
