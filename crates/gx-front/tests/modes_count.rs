//! Lowering mode counts and modal triggers (`gx_front::lower::modal`,
//! `gx_front::lower::ability`; CR 700.2, 702.120a, 603.3c).
//!
//! All samples are hand-written JSON in the parser's shape: no card text.

gx_alloc::install!();

use gx_front::ir::ability::{Ability, TriggerEvent};
use gx_front::ir::cost::ManaCost;
use gx_front::ir::effect::Effect;
use gx_front::ir::flow::Cond;
use gx_front::ir::modal::PickBy;
use gx_front::json::{Value, parse};
use gx_front::lower::{ability, anyof, kicker_branch};

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

fn refusal<T>(r: Result<T, String>) -> String {
    r.err().unwrap_or_default()
}

const ARTIFACT: &str = r#"{"chooser":null,"constraints":[],"count":{"Exactly":{"args":1,"kind":"Constant"}},
    "distribute":null,"filter":{"args":"Artifact","kind":"CardType"},
    "kind":{"Object":{"kind":"Permanent","zones":["Battlefield"]}},"players":null,"slot":SLOT}"#;

const DESTROY_TARGET: &str = r#"{"args":{"operation":{"args":{"objects":{"args":{"args":{"index":0,"slot":0},
    "kind":"Target"},"kind":"One"},"regeneration":false},"kind":"Destroy"},
    "result":4294967293},"kind":"Effect"}"#;

const GAIN: &str = r#"{"args":{"operation":{"args":{"amount":{"args":3,"kind":"Constant"},
    "players":{"args":{"kind":"AbilityController"},"kind":"One"}},"kind":"GainLife"},
    "result":4294967292},"kind":"Effect"}"#;

const DRAW: &str = r#"{"args":{"operation":{"args":{"amount":{"args":1,"kind":"Constant"},
    "players":{"args":{"kind":"AbilityController"},"kind":"One"}},"kind":"Draw"},
    "result":4294967291},"kind":"Effect"}"#;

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

fn modes_obj(options: &[String], min: u8, max: u8, surcharge: &str) -> String {
    format!(
        r#"{{"budget":null,"count":{{"maximum":{},"minimum":{}}},
        "mechanism":{{"Announced":{{"chooser":"Controller","method":"PlayerChoice"}}}},
        "options":[{}],
        "rules":{{"acceptance":"Required","availability":"Any","repetition":"OnceEach",
        "surcharge":{surcharge},"targets":"MayShare"}}}}"#,
        count(max),
        count(min),
        options.join(",")
    )
}

fn spell_modes(options: &[String], min: u8, max: u8, surcharge: &str) -> Value {
    json(&format!(
        r#"{{"kind":"Spell","args":{{"announcement":{{"modes":{},"targets":[]}},
        "body":{{"instructions":[]}}}}}}"#,
        modes_obj(options, min, max, surcharge)
    ))
}

/// CR 700.2, 700.2a: a spell choosing two of four modes (`min 2, max 2`) lowers
/// to `Effect::ModalPick` with zero surcharge.
#[test]
fn choose_two_spell_lowers() {
    let opts = vec![
        mode(&[], GAIN),
        mode(&[], DRAW),
        mode(&[ARTIFACT], DESTROY_TARGET),
        mode(&[], GAIN),
    ];
    let a = spell_modes(&opts, 2, 2, "null");
    let Ok(Ability::Spell(b)) = ability::ability(&a) else {
        panic!("choose-two spell should lower");
    };
    assert_eq!(b.targets.len(), 1);
    let [Effect::ModalPick(pick)] = b.effects.as_slice() else {
        panic!("expected ModalPick, got {:?}", b.effects);
    };
    assert_eq!(pick.min, 2);
    assert_eq!(pick.max, 2);
    assert_eq!(pick.surcharge, ManaCost::default());
    let firsts: Vec<u8> = pick.modal.modes.iter().map(|(f, _)| *f).collect();
    assert_eq!(firsts, [0, 0, 0, 1]);
}

/// CR 601.2b, 700.2, 702.33d: a spell of the same modes kicked and not, "choose both" of them when it is kicked,
/// lowers to one pick with the two counts; kicked modes that say something else refuse.
#[test]
fn choose_both_when_kicked_lowers() {
    let branch = |kicked: &[String]| {
        let cost = r#"{"parts":[{"Mana":[{"Generic":2}]}]}"#;
        let plain = [mode(&[], GAIN), mode(&[ARTIFACT], DESTROY_TARGET)];
        let args = vec![
            ("keyword".into(), Value::Str("Kicker".into())),
            ("cost".into(), json(cost)),
            ("paid".into(), spell_modes(kicked, 2, 2, "null")),
            ("unpaid".into(), spell_modes(&plain, 1, 1, "null")),
        ];
        let a = Value::Obj(vec![
            ("kind".into(), Value::Str("CostBranch".into())),
            ("args".into(), Value::Obj(args)),
        ]);
        kicker_branch::abilities(&a, true, &[]).expect("a kicker branch")
    };
    let lowered = branch(&[mode(&[], GAIN), mode(&[ARTIFACT], DESTROY_TARGET)]);
    let Ok([Ability::Casting(_), Ability::Spell(b)]) = lowered.as_deref() else {
        panic!("a kicker and a spell, got {lowered:?}");
    };
    let [Effect::ModalPick(pick)] = b.effects.as_slice() else {
        panic!("expected ModalPick, got {:?}", b.effects);
    };
    assert_eq!((b.targets.len(), pick.min, pick.max), (1, 1, 2));
    let when = pick.when.as_deref().expect("counts by a condition");
    assert_eq!(when.cond, Cond::Kicked);
    assert_eq!((when.then, when.otherwise), ((2, 2), (1, 1)));
    let other = branch(&[mode(&[], DRAW), mode(&[ARTIFACT], DESTROY_TARGET)]);
    assert_eq!(refusal(other), "shape:modes count");
}

/// CR 700.2, 702.120a: an escalate spell (`min 1, max 3`, mana surcharge `{G}`)
/// lowers to `Effect::ModalPick` with `{G}` surcharge.
#[test]
fn escalate_surcharge_spell_lowers() {
    let opts = vec![
        mode(&[ARTIFACT], DESTROY_TARGET),
        mode(&[], GAIN),
        mode(&[], DRAW),
    ];
    let surcharge = r#"{"parts":[{"Mana":[{"Color":"Green"}]}]}"#;
    let a = spell_modes(&opts, 1, 3, surcharge);
    let Ok(Ability::Spell(b)) = ability::ability(&a) else {
        panic!("escalate spell should lower");
    };
    assert_eq!(b.targets.len(), 1);
    let [Effect::ModalPick(pick)] = b.effects.as_slice() else {
        panic!("expected ModalPick, got {:?}", b.effects);
    };
    assert_eq!(pick.min, 1);
    assert_eq!(pick.max, 3);
    assert_eq!(
        pick.surcharge,
        ManaCost {
            pips: [0, 0, 0, 0, 1, 0],
            ..ManaCost::default()
        }
    );
    let firsts: Vec<u8> = pick.modal.modes.iter().map(|(f, _)| *f).collect();
    assert_eq!(firsts, [0, 1, 1]);
}

/// CR 603.3c, 700.2a: a triggered ability ("whenever this attacks or blocks,
/// choose one") lowers each branch to `Effect::Modal`.
#[test]
fn triggered_choose_one_lowers() {
    let opts = vec![
        mode(&[], GAIN),
        mode(&[], DRAW),
        mode(&[ARTIFACT], DESTROY_TARGET),
    ];
    let m = modes_obj(&opts, 1, 1, "null");
    let single = json(&format!(
        r#"{{"kind":"Triggered","args":{{"announcement":{{"modes":{m},"targets":[]}},
        "body":{{"instructions":[]}},
        "event":{{"Object":{{"event":"Attacks","objects":{{"kind":"SameObject","args":{{"kind":"Source"}}}}}}}},
        "limits":{{}}}}}}"#
    ));
    let Ok(Ability::Triggered {
        event: TriggerEvent::Attacks(_),
        body,
    }) = ability::ability(&single)
    else {
        panic!("modal trigger should lower");
    };
    assert_eq!(body.targets.len(), 1);
    let [Effect::Modal(modal)] = body.effects.as_slice() else {
        panic!("expected Effect::Modal, got {:?}", body.effects);
    };
    let firsts: Vec<u8> = modal.modes.iter().map(|(f, _)| *f).collect();
    assert_eq!(firsts, [0, 0, 0]);

    let attacks_or_blocks = json(&format!(
        r#"{{"kind":"Triggered","args":{{"announcement":{{"modes":{m},"targets":[]}},
        "body":{{"instructions":[]}},
        "event":{{"AnyOf":[
            {{"Object":{{"event":"Attacks","objects":{{"kind":"SameObject","args":{{"kind":"Source"}}}}}}}},
            {{"Object":{{"event":"Blocks","objects":{{"kind":"SameObject","args":{{"kind":"Source"}}}}}}}}
        ]}},
        "limits":{{}}}}}}"#
    ));
    let Ok(list) = anyof::abilities(&attacks_or_blocks).expect("AnyOf trigger") else {
        panic!("modal AnyOf trigger should lower");
    };
    assert_eq!(list.len(), 2);
    for a in &list {
        let Ability::Triggered { body, .. } = a else {
            panic!("expected triggered ability");
        };
        assert!(matches!(body.effects.as_slice(), [Effect::Modal(m)] if m.modes.len() == 3));
    }
}

/// Unsupported surcharges, invalid counts on triggers, and activated modal
/// abilities refuse cleanly by name.
#[test]
fn refusals_match_shape_and_activated_lowers() {
    let opts = vec![mode(&[], GAIN), mode(&[], DRAW), mode(&[], GAIN)];
    // Non-mana surcharge refuses `shape:modes surcharge`.
    let discard = r#"{"parts":[{"Discard":{"count":{"args":1,"kind":"Constant"},"filter":{"kind":"Any"},"random":false}}]}"#;
    assert_eq!(
        refusal(ability::ability(&spell_modes(&opts, 1, 3, discard))),
        "shape:modes surcharge"
    );
    // Multi-part surcharge refuses `shape:modes surcharge`.
    let two_parts = r#"{"parts":[{"Mana":[{"Generic":1}]},{"Mana":[{"Color":"Green"}]}]}"#;
    assert_eq!(
        refusal(ability::ability(&spell_modes(&opts, 1, 3, two_parts))),
        "shape:modes surcharge"
    );
    // Surcharge with `min > 1` refuses `shape:modes surcharge`.
    let green = r#"{"parts":[{"Mana":[{"Color":"Green"}]}]}"#;
    assert_eq!(
        refusal(ability::ability(&spell_modes(&opts, 2, 3, green))),
        "shape:modes surcharge"
    );
    // A triggered ability may choose several modes (CR 700.2d) or up to one (CR
    // 603.3c); more than it has, or none at most, refuses `shape:modes count`.
    let trig = |min, max| {
        let m = modes_obj(&opts, min, max, "null");
        json(&format!(
            r#"{{"kind":"Triggered","args":{{"announcement":{{"modes":{m},"targets":[]}},
        "body":{{"instructions":[]}},
        "event":{{"Object":{{"event":"Attacks","objects":{{"kind":"SameObject","args":{{"kind":"Source"}}}}}}}},
        "limits":{{}}}}}}"#
        ))
    };
    for (min, max) in [(1, 2), (0, 1), (2, 2), (0, 3)] {
        assert!(ability::ability(&trig(min, max)).is_ok(), "{min} to {max}");
    }
    for (min, max) in [(1, 4), (0, 0), (2, 1)] {
        assert_eq!(refusal(ability::ability(&trig(min, max))), "shape:modes count");
    }
    // An activated modal ability lowers like a triggered one (CR 602.2b).
    let m1 = modes_obj(&opts, 1, 1, "null");
    let act = json(&format!(
        r#"{{"kind":"Activated","args":{{"announcement":{{"modes":{m1},"targets":[]}},
        "body":{{"instructions":[]}},"cost":{{"parts":["TapSymbol"]}},
        "limits":{{"activators":null,"condition":null,"keyword":null,"modifiers":[],"once":false,"once_each_turn":false,"sorcery":false}},
        "origin":"Ordinary"}}}}"#
    ));
    assert!(ability::ability(&act).is_ok());
}

/// A triggered ability with the modes `m`.
fn trigger_with(m: &str) -> Value {
    json(&format!(
        r#"{{"kind":"Triggered","args":{{"announcement":{{"modes":{m},"targets":[]}},
        "body":{{"instructions":[]}},
        "event":{{"Object":{{"event":"Attacks","objects":{{"kind":"SameObject","args":{{"kind":"Source"}}}}}}}},
        "limits":{{}}}}}}"#
    ))
}

/// CR 700.2b, 603.3c: one mode at random and modes that may be declined are a pick decided that
/// way; two at random, and either of a spell, refuse `shape:modes rules`.
#[test]
fn a_trigger_draws_its_mode_or_may_decline() {
    let opts = vec![mode(&[], GAIN), mode(&[], DRAW), mode(&[], GAIN)];
    let of = |n: u8, from: &str, to: &str| {
        let m = modes_obj(&opts, n, n, "null");
        assert!(m.contains(from), "{m}");
        m.replace(from, to)
    };
    let random = |n| of(n, "\"PlayerChoice\"", "\"Random\"");
    let may = of(2, "\"Required\"", "\"MayDecline\"");
    for (m, by, n) in [(random(1), PickBy::Random, 1), (may.clone(), PickBy::MayDecline, 2)] {
        let Ok(Ability::Triggered { body, .. }) = ability::ability(&trigger_with(&m)) else {
            panic!("lowers");
        };
        let [Effect::ModalPick(p)] = &body.effects[..] else {
            panic!("{:?}", body.effects);
        };
        assert_eq!((p.by, p.min, p.max), (by, n, n));
    }
    assert_eq!(refusal(ability::ability(&trigger_with(&random(2)))), "shape:modes rules");
    for m in [random(1), may] {
        let spell = json(&format!(
            r#"{{"kind":"Spell","args":{{"announcement":{{"modes":{m},"targets":[]}},"body":{{"instructions":[]}}}}}}"#
        ));
        assert_eq!(refusal(ability::ability(&spell)), "shape:modes rules");
    }
}

/// CR 700.2c, 115.3: "each mode must target a different player" is read for modes of one target
/// player each; object targets, or a mode with no target, refuse `shape:modes rules`.
#[test]
fn modes_for_different_players_need_a_player_each() {
    let player = ARTIFACT
        .replace(r#"{"Object":{"kind":"Permanent","zones":["Battlefield"]}}"#, r#""Player""#)
        .replace(r#"{"args":"Artifact","kind":"CardType"}"#, r#"{"kind":"Any"}"#)
        .replace(r#""players":null"#, r#""players":{"kind":"All"}"#);
    let of = |a: &[&str], b: &[&str]| {
        let m = modes_obj(&[mode(a, GAIN), mode(b, DRAW)], 1, 2, "null");
        ability::ability(&trigger_with(&m.replace("MayShare", "Distinct")))
    };
    assert_eq!(refusal(of(&[ARTIFACT], &[ARTIFACT])), "shape:modes rules");
    assert_eq!(refusal(of(&[&player], &[])), "shape:modes rules");
    assert!(of(&[&player], &[&player]).is_ok());
}
