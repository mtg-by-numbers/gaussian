//! The modal family (`gx_front::lower::modal`): a spell that says "choose
//! one" lowers to one `Effect::Modal` whose modes' targets are
//! concatenated in mode order and renumbered by their offset (CR 700.2,
//! 700.2a, 700.2c, 601.2b, 601.2c). Every other count and shape refuses by
//! name; a triggered or activated modal ability lowers alike. The
//! modal family edits this file alone.
//!
//! The samples are written by hand in the parser's shape: no card text.

gx_alloc::install!();

use gx_front::ir::ability::Ability;
use gx_front::ir::effect::{Effect, Recipient, TargetKind};
use gx_front::ir::filter::{ObjRef, ObjSet, PlayerRef, PlayerSet};
use gx_front::json::{Value, parse};
use gx_front::lower::{ability, modal};

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

fn refusal<T>(r: Result<T, String>) -> String {
    r.err().unwrap_or_default()
}

/// Mode targets: "any target", a player, an artifact.
const ANY: &str = r#"{"chooser":null,"constraints":[],"count":{"Exactly":{"args":1,"kind":"Constant"}},
    "distribute":null,"filter":{"kind":"Any"},"kind":"DamageRecipient","players":null,"slot":SLOT}"#;
const PLAYER: &str = r#"{"chooser":null,"constraints":[],"count":{"Exactly":{"args":1,"kind":"Constant"}},
    "distribute":null,"filter":{"kind":"Any"},"kind":"Player","players":null,"slot":SLOT}"#;
const ARTIFACT: &str = r#"{"chooser":null,"constraints":[],"count":{"Exactly":{"args":1,"kind":"Constant"}},
    "distribute":null,"filter":{"args":"Artifact","kind":"CardType"},
    "kind":{"Object":{"kind":"Permanent","zones":["Battlefield"]}},"players":null,"slot":SLOT}"#;

/// Bodies naming target slot 0 of their own mode.
const DAMAGE: &str = r#"{"args":{"operation":{"args":{"amount":{"args":2,"kind":"Constant"},
    "preventable":true,"recipients":{"args":0,"kind":"Targets"},"source":{"kind":"Source"}},
    "kind":"DealDamage"},"result":4294967295},"kind":"Effect"}"#;
const DRAW: &str = r#"{"args":{"operation":{"args":{"amount":{"args":1,"kind":"Constant"},
    "players":{"args":{"args":{"index":0,"slot":0},"kind":"Target"},"kind":"One"}},
    "kind":"Draw"},"result":4294967294},"kind":"Effect"}"#;
const DESTROY: &str = r#"{"args":{"operation":{"args":{"objects":{"args":{"args":{"index":0,"slot":0},
    "kind":"Target"},"kind":"One"},"regeneration":false},"kind":"Destroy"},
    "result":4294967293},"kind":"Effect"}"#;
const GAIN: &str = r#"{"args":{"operation":{"args":{"amount":{"args":3,"kind":"Constant"},
    "players":{"args":{"kind":"AbilityController"},"kind":"One"}},"kind":"GainLife"},
    "result":4294967292},"kind":"Effect"}"#;

/// One mode: its target specs (at slot 0 on) and its one instruction.
fn mode(targets: &[&str], instruction: &str) -> String {
    let specs: Vec<String> = targets
        .iter()
        .enumerate()
        .map(|(i, t)| t.replace("SLOT", &i.to_string()))
        .collect();
    format!(
        r#"{{"announcement":{{"modes":null,"targets":[{}]}},"body":{{"instructions":[{instruction}]}},
        "requires":null,"weight":1}}"#,
        specs.join(",")
    )
}

fn count(n: u8) -> String {
    format!(r#"{{"args":{n},"kind":"Constant"}}"#)
}

/// A spell ability whose modes are `options`, with `min` to `max` chosen.
fn spell_with(options: &[String], min: u8, max: u8, rules: &str, outer: &str) -> Value {
    json(&format!(
        r#"{{"kind":"Spell","args":{{"announcement":{{"modes":{{"budget":null,
        "count":{{"maximum":{},"minimum":{}}},
        "mechanism":{{"Announced":{{"chooser":"Controller","method":"PlayerChoice"}}}},
        "options":[{}],"rules":{rules}}},"targets":[]}},"body":{{"instructions":[{outer}]}}}}}}"#,
        count(max),
        count(min),
        options.join(",")
    ))
}

const RULES: &str = r#"{"acceptance":"Required","availability":"Any","repetition":"OnceEach",
    "surcharge":null,"targets":"MayShare"}"#;

fn charm(options: &[String]) -> Value {
    spell_with(options, 1, 1, RULES, "")
}

/// "Stub Fork Charm": damage to any target, a player draws, destroy an artifact.
fn fork_charm() -> Vec<String> {
    vec![
        mode(&[ANY], DAMAGE),
        mode(&[PLAYER], DRAW),
        mode(&[ARTIFACT], DESTROY),
    ]
}

fn lowered(a: &Value) -> gx_front::ir::effect::Body {
    match ability::ability(a) {
        Ok(Ability::Spell(b)) => b,
        other => panic!("not a spell ability: {other:?}"),
    }
}

#[test]
fn modal_registers_its_kinds() {
    for k in [
        "ModeChooser::Controller",
        "ModeMechanism::Announced",
        "ModeAvailability::Any",
        "ModePicking::PlayerChoice",
        "ModeRepetition::OnceEach",
        "ModeAcceptance::Required",
        "ModeTargetPolicy::MayShare",
    ] {
        assert!(modal::KINDS.contains(&k), "{k}");
    }
    assert!(modal::KINDS.contains(&"ModeRepetition::MayRepeat"));
}

#[test]
fn a_spell_without_modes_is_not_ours() {
    let a = json(r#"{"announcement":{"modes":null,"targets":[]}}"#);
    assert!(modal::spell(&a).is_none());
    assert!(modal::spell(&json(r#"{"announcement":null}"#)).is_none());
}

/// CR 700.2c, 601.2c: the modes' targets in mode order, each mode's
/// `Target(i)` renumbered by the targets before it.
#[test]
fn targets_are_concatenated_and_renumbered() {
    let b = lowered(&charm(&fork_charm()));
    let kinds: Vec<_> = b.targets.iter().map(|t| t.kind).collect();
    assert_eq!(
        kinds,
        [
            TargetKind::Any,
            TargetKind::Player,
            TargetKind::Object(gx_front::ir::filter::Zone::Battlefield)
        ]
    );
    let [Effect::Modal(m)] = b.effects.as_slice() else {
        panic!("one modal effect: {:?}", b.effects)
    };
    let firsts: Vec<u8> = m.modes.iter().map(|(f, _)| *f).collect();
    assert_eq!(firsts, [0, 1, 2]);
    assert!(matches!(
        m.modes[0].1.as_slice(),
        [Effect::Damage {
            to: Recipient::Target(0),
            ..
        }]
    ));
    assert!(matches!(
        m.modes[1].1.as_slice(),
        [Effect::Draw(PlayerSet::One(PlayerRef::Target(1)), _)]
    ));
    assert!(matches!(
        m.modes[2].1.as_slice(),
        [Effect::DestroyNoRegen(ObjSet::One(ObjRef::Target(2)))]
    ));
}

/// A mode with no target takes no slot: the next mode's first target is
/// the same index.
#[test]
fn a_mode_without_targets_shares_its_offset() {
    let options = vec![
        mode(&[ARTIFACT], DESTROY),
        mode(&[], GAIN),
        mode(&[PLAYER], DRAW),
    ];
    let b = lowered(&charm(&options));
    assert_eq!(b.targets.len(), 2);
    let [Effect::Modal(m)] = b.effects.as_slice() else {
        panic!("one modal effect")
    };
    let firsts: Vec<u8> = m.modes.iter().map(|(f, _)| *f).collect();
    assert_eq!(firsts, [0, 1, 1]);
    assert!(matches!(
        m.modes[2].1.as_slice(),
        [Effect::Draw(PlayerSet::One(PlayerRef::Target(1)), _)]
    ));
}

/// CR 700.2: no mode at all, inverted bounds, a maximum past the mode count,
/// and a non-constant count refuse.
#[test]
fn another_count_refuses() {
    for (min, max) in [(0, 0), (2, 1), (1, 4)] {
        let a = spell_with(&fork_charm(), min, max, RULES, "");
        assert_eq!(
            refusal(ability::ability(&a)),
            "shape:modes count",
            "{min} {max}"
        );
    }
    let conditional = json(
        r#"{"kind":"Spell","args":{"announcement":{"modes":{"budget":null,
        "count":{"maximum":{"kind":"Maximum","args":[{"args":1,"kind":"Constant"},{"args":2,"kind":"Constant"}]},"minimum":{"args":1,"kind":"Constant"}},
        "mechanism":{"Announced":{"chooser":"Controller","method":"PlayerChoice"}},
        "options":[],"rules":{"acceptance":"Required","availability":"Any",
        "repetition":"OnceEach","surcharge":null,"targets":"MayShare"}},"targets":[]},
        "body":{"instructions":[]}}}"#,
    );
    assert_eq!(refusal(ability::ability(&conditional)), "shape:modes count");
    let one = [mode(&[ARTIFACT], DESTROY)];
    assert_eq!(
        refusal(ability::ability(&charm(&one))),
        "shape:modes count",
        "one mode is no choice"
    );
}

#[test]
fn another_shape_refuses_by_name() {
    let may_repeat = RULES.replace("OnceEach", "MayRepeat");
    let a = spell_with(&fork_charm(), 1, 1, &may_repeat, "");
    assert_eq!(refusal(ability::ability(&a)), "shape:modes rules");
    let optional = RULES.replace("Required", "MayDecline");
    let a = spell_with(&fork_charm(), 1, 1, &optional, "");
    assert_eq!(refusal(ability::ability(&a)), "shape:modes rules");
    let a = spell_with(&fork_charm(), 1, 1, RULES, GAIN);
    assert_eq!(refusal(ability::ability(&a)), "shape:modes outer");
    let mut options = fork_charm();
    options[1] = options[1].replace(r#""requires":null"#, r#""requires":{"kind":"Always"}"#);
    assert_eq!(
        refusal(ability::ability(&charm(&options))),
        "shape:mode requires"
    );
}

/// More than eight modes, or more than eight targets in all, refuse as the
/// engine's limits (`Spell::modes`, eight targets a spell).
#[test]
fn the_engine_limits_refuse() {
    let nine: Vec<String> = (0..9).map(|_| mode(&[], GAIN)).collect();
    assert_eq!(refusal(ability::ability(&charm(&nine))), "engine:modes");
    let many = vec![
        mode(&[ARTIFACT, ARTIFACT, ARTIFACT], DESTROY),
        mode(&[ARTIFACT, ARTIFACT, ARTIFACT], DESTROY),
        mode(&[ARTIFACT, ARTIFACT, ARTIFACT], DESTROY),
    ];
    assert_eq!(
        refusal(ability::ability(&charm(&many))),
        "engine:mode targets"
    );
}

/// A triggered ability with an invalid mode count refuses.
#[test]
fn a_modal_triggered_ability_is_not_lowered() {
    let a = json(
        r#"{"kind":"Triggered","args":{"announcement":{"modes":{"count":1},"targets":[]},
        "body":{"instructions":[]},"event":{"kind":"Nothing"},"limits":{}}}"#,
    );
    assert!(!refusal(ability::ability(&a)).is_empty());
}

/// CR 602.2b, 700.2a: an activated ability whose cost is a {1} and whose
/// body is "choose one" lowers to its cost and one modal effect, the modes'
/// targets in mode order, as a triggered one does.
#[test]
fn an_activated_modal_ability_lowers_to_one_modal_effect() {
    let a = json(&format!(
        r#"{{"kind":"Activated","args":{{"announcement":{{"modes":{{"budget":null,
        "count":{{"maximum":{},"minimum":{}}},
        "mechanism":{{"Announced":{{"chooser":"Controller","method":"PlayerChoice"}}}},
        "options":[{}],"rules":{RULES}}},"targets":[]}},"body":{{"instructions":[]}},
        "cost":{{"parts":[{{"Mana":[{{"Generic":1}}]}}]}},"origin":"Ordinary",
        "limits":{{"activators":null,"condition":null,"keyword":null,"modifiers":[],"once":false,
        "once_each_turn":false,"sorcery":false}}}}}}"#,
        count(1),
        count(1),
        fork_charm().join(",")
    ));
    match ability::ability(&a) {
        Ok(Ability::Activated { body, .. }) => {
            assert_eq!(body.targets.len(), 3);
            assert!(matches!(body.effects.as_slice(), [Effect::Modal(m)] if m.modes.len() == 3));
        }
        other => panic!("not an activated ability: {other:?}"),
    }
}

#[test]
fn a_spell_without_modes_keeps_its_path() {
    let a = json(
        r#"{"kind":"Spell","args":{"announcement":{"modes":null,"targets":[]},
        "body":{"instructions":[]}}}"#,
    );
    assert_eq!(refusal(ability::ability(&a)), "shape:empty body");
}
