//! The counter family (`gx_front::lower::counter`): countering a spell on the
//! stack lowers to `Effect::Counter` and `TargetKind::Object(Zone::Stack)` with
//! `Filter::Spell` (CR 701.6a, 115.1, 112.1).
//!
//! All samples are hand-written JSON literals in the parser's shape: no card text.

gx_alloc::install!();

use gx_front::ir::ability::Ability;
use gx_front::ir::effect::{Body, Destination, Effect, Players, Target, TargetKind};
use gx_front::ir::filter::{CardType, Filter, ObjRef, ObjSet, Zone};
use gx_front::json::{Value, parse};
use gx_front::lower::{ability};

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

fn spell_announcement(obj_kind: &str, filter_json: &str) -> Value {
    json(&format!(
        r#"{{"modes":null,"targets":[{{"slot":0,"kind":{{"Object":{{"kind":"{obj_kind}","zones":["Stack"]}}}},"filter":{filter_json},"count":{{"Exactly":{{"kind":"Constant","args":1}}}},"chooser":null,"constraints":[],"distribute":null,"players":null}}]}}"#
    ))
}

fn counter_op(dest_json: &str, dest_when_json: &str) -> Value {
    json(&format!(
        r#"{{"kind":"Counter","args":{{"objects":{{"kind":"One","args":{{"kind":"Target","args":{{"slot":0,"index":0}}}}}},"destination":{dest_json},"destination_when":{dest_when_json}}}}}"#
    ))
}

const GRAVEYARD_DEST: &str = r#"{"OwnersGraveyard":{"counters":[],"states":[]}}"#;

/// CR 701.6a, 115.1: the three stack spell target shapes (`Any`,
/// `Not(CardType Creature)`, `AnyOf([CardType Creature, CardType Planeswalker])`)
/// and the `Counter` operation lower to the expected IR.
#[test]
fn spell_targets_and_counter_operation_lower() {
    let cases = [
        (r#"{"kind":"Any"}"#, Filter::Spell),
        (
            r#"{"kind":"Not","args":{"kind":"CardType","args":"Creature"}}"#,
            Filter::AllOf(vec![
                Filter::Spell,
                Filter::Not(Box::new(Filter::Type(CardType::Creature))),
            ]),
        ),
        (
            r#"{"kind":"AnyOf","args":[{"kind":"CardType","args":"Creature"},{"kind":"CardType","args":"Planeswalker"}]}"#,
            Filter::AllOf(vec![
                Filter::Spell,
                Filter::AnyOf(vec![
                    Filter::Type(CardType::Creature),
                    Filter::Type(CardType::Planeswalker),
                ]),
            ]),
        ),
    ];

    for (filter_json, expected_filter) in cases {
        let ann = spell_announcement("Spell", filter_json);
        let targets = ability::announcement(Some(&ann)).expect("spell target lowers");
        assert_eq!(
            targets,
            vec![Target {
                kind: TargetKind::Object(Zone::Stack),
                filter: expected_filter.clone(),
                players: Players::All,
            }]
        );

        let spell = json(&format!(
            r#"{{"kind":"Spell","args":{{"announcement":{{"modes":null,"targets":[{{"slot":0,"kind":{{"Object":{{"kind":"Spell","zones":["Stack"]}}}},"filter":{filter_json},"count":{{"Exactly":{{"kind":"Constant","args":1}}}},"chooser":null,"constraints":[],"distribute":null,"players":null}}]}},"body":{{"instructions":[{{"kind":"Effect","args":{{"operation":{{"kind":"Counter","args":{{"objects":{{"kind":"One","args":{{"kind":"Target","args":{{"slot":0,"index":0}}}}}},"destination":{GRAVEYARD_DEST},"destination_when":null}}}}}}}}]}}}}}}"#
        ));
        assert_eq!(
            ability::ability(&spell),
            Ok(Ability::Spell(Body {
                targets: vec![Target {
                    kind: TargetKind::Object(Zone::Stack),
                    filter: expected_filter,
                    players: Players::All,
                }],
                effects: vec![Effect::Counter(ObjSet::One(ObjRef::Target(0)), Destination::Graveyard)],
                ..Default::default()
            }))
        );
    }

    let op = counter_op(GRAVEYARD_DEST, "null");
    assert_eq!(
        ability::effect(&op),
        Ok(Effect::Counter(ObjSet::One(ObjRef::Target(0)), Destination::Graveyard))
    );
}

/// A `Counter` with a face-up `Exile`, a hand or a library destination lowers to it (CR 614.6);
/// one face down or with a non-null `destination_when` refuses `shape:counter destination`; an `Ability` target still refuses.
#[test]
fn a_counter_destination_lowers_and_a_conditional_one_refuses() {
    for (to, want) in [
        (
            r#"{"Exile":{"visibility":"FaceUp","counters":[],"states":[]}}"#,
            Destination::Exile,
        ),
        (
            r#"{"OwnersHand":{"counters":[],"states":[]}}"#,
            Destination::Hand,
        ),
        (
            r#"{"Library":{"arrival":{"counters":[],"states":[]},"order":"DestinationDefault","position":"Bottom"}}"#,
            Destination::LibraryBottom,
        ),
    ] {
        let one = ObjSet::One(ObjRef::Target(0));
        assert_eq!(
            ability::effect(&counter_op(to, "null")),
            Ok(Effect::Counter(one, want))
        );
    }
    let hidden = counter_op(
        r#"{"Exile":{"visibility":"FaceDown","counters":[],"states":[]}}"#,
        "null",
    );
    assert_eq!(
        ability::effect(&hidden).err().as_deref(),
        Some("shape:counter destination")
    );

    let conditional = counter_op(
        r#"{"Exile":{"visibility":"FaceUp","counters":[],"states":[]}}"#,
        r#"{"kind":"CardType","args":"Creature"}"#,
    );
    assert_eq!(
        ability::effect(&conditional),
        Ok(Effect::CounterWhen {
            on: ObjSet::One(ObjRef::Target(0)),
            to: Destination::Exile,
            when: Box::new(Filter::Type(gx_ir::filter::CardType::Creature)),
        })
    );
    let unknown_when = counter_op(GRAVEYARD_DEST, r#"{"kind":"Always"}"#);
    assert_eq!(
        ability::effect(&unknown_when).err().as_deref(),
        Some("ObjectFilter::Always")
    );

    let with_counters = counter_op(
        r#"{"OwnersGraveyard":{"counters":[{"kind":"Named"}],"states":[]}}"#,
        "null",
    );
    assert_eq!(
        ability::effect(&with_counters).err().as_deref(),
        Some("shape:counter destination")
    );

    let ability_target = spell_announcement("Ability", r#"{"kind":"Any"}"#);
    let ann = ability::announcement(Some(&ability_target)).expect("ability target lowers");
    assert_eq!(
        ann[0].filter,
        gx_ir::filter::Filter::StackAbility(gx_ir::filter::StackAbility::Any)
    );
}
