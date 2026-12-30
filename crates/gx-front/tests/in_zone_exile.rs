//! Lowering of `ObjectSet::InZone { zone: Exile, objects: Transition { phase: After, result: r } }`
//! in `gx-front::lower::lanes::m1_thisway` (CR 400.7, 406.1, 608.2c; #4077).

gx_alloc::install!();

use gx_front::fields;
use gx_front::json::{Value, parse};
use gx_front::lower::ability::ability;
use gx_front::lower::index::Index;
use gx_front::ogram::{self, Release};
use gx_ir::ability::Ability;
use gx_ir::effect::{Destination, Effect};
use gx_ir::filter::{Filter, ObjRef, ObjSet, PlayerRef, Zone};
use gx_ir::library::{Chosen, Dest, Library};

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

const TARGET_CREATURE: &str = r#"{"chooser":null,"constraints":[],"count":{"Exactly":{"args":1,"kind":"Constant"}},"distribute":null,"filter":{"args":"Creature","kind":"CardType"},"kind":{"Object":{"kind":"Permanent","zones":["Battlefield"]}},"players":null,"slot":0}"#;

const UPTO_TWO_CREATURES: &str = r#"{"chooser":null,"constraints":[],"count":{"UpTo":{"args":2,"kind":"Constant"}},"distribute":null,"filter":{"args":"Creature","kind":"CardType"},"kind":{"Object":{"kind":"Permanent","zones":["Battlefield"]}},"players":null,"slot":0}"#;

const EXILE_TARGET: &str = r#"{"args":{"operation":{"args":{"destination":{"Exile":{"arrival":{"counters":[],"states":[]},"visibility":"FaceUp"}},"objects":{"args":{"args":{"index":0,"slot":0},"kind":"Target"},"kind":"One"},"qualifiers":[]},"kind":"Move"},"result":0},"kind":"Effect"}"#;

const EXILE_TARGETS0: &str = r#"{"args":{"operation":{"args":{"destination":{"Exile":{"arrival":{"counters":[],"states":[]},"visibility":"FaceUp"}},"objects":{"args":0,"kind":"Targets"},"qualifiers":[]},"kind":"Move"},"result":0},"kind":"Effect"}"#;

const BOUNCE_TARGET: &str = r#"{"args":{"operation":{"args":{"destination":{"OwnersHand":{"arrival":{"counters":[],"states":[]}}},"objects":{"args":{"args":{"index":0,"slot":0},"kind":"Target"},"kind":"One"},"qualifiers":[]},"kind":"Move"},"result":0},"kind":"Effect"}"#;

fn in_zone(zone: &str, result: u32, phase: &str) -> String {
    format!(
        r#"{{"args":{{"objects":{{"args":{{"phase":{phase:?},"result":{result}}},"kind":"Transition"}},"zone":{zone:?}}},"kind":"InZone"}}"#
    )
}

fn return_bf_states(objects: &str, controller: &str, tapped: bool, states: &str) -> String {
    format!(
        r#"{{"args":{{"operation":{{"args":{{"destination":{{"Battlefield":{{"arrival":{{"controller":null,"counters":[],"states":[{states}],"tapped":{tapped}}},"controller":{controller}}}}},"objects":{objects},"qualifiers":[]}},"kind":"Move"}},"result":4294967295}},"kind":"Effect"}}"#
    )
}

fn return_bf(objects: &str, controller: &str, tapped: bool) -> String {
    return_bf_states(objects, controller, tapped, "")
}

fn move_dest(objects: &str, dest: &str) -> String {
    format!(
        r#"{{"args":{{"operation":{{"args":{{"destination":{dest},"objects":{objects},"qualifiers":[]}},"kind":"Move"}},"result":4294967295}},"kind":"Effect"}}"#
    )
}

fn spell(targets: &str, instructions: &[&str]) -> Value {
    json(&format!(
        r#"{{"args":{{"announcement":{{"modes":null,"targets":[{targets}]}},"body":{{"instructions":[{}]}}}},"kind":"Spell"}}"#,
        instructions.join(",")
    ))
}

/// CR 400.7, 406.1, 608.2c: exiling a target creature then returning exiled
/// cards still in exile to the battlefield under your control or under their
/// owner's control lowers to `MovedWhere(0, Zone(Exile))` and reads every field.
#[test]
fn exile_then_return_to_battlefield_lowers_and_reads_all_fields() {
    let cases = [
        (
            r#"{"Player":{"kind":"AbilityController"}}"#,
            false,
            Dest::Battlefield,
            PlayerRef::You,
        ),
        (
            r#""Owner""#,
            true,
            Dest::BattlefieldUnderOwner,
            PlayerRef::You,
        ),
    ];
    for (ctrl_json, tapped, dest, controller) in cases {
        let ret = return_bf(&in_zone("Exile", 0, "After"), ctrl_json, tapped);
        let v = spell(TARGET_CREATURE, &[EXILE_TARGET, &ret]);
        let (res, ledger) = fields::armed(&v, || ability(&v));
        let Ok(Ability::Spell(body)) = res else {
            panic!("expected spell to lower, got {res:?}");
        };
        assert_eq!(
            body.effects,
            vec![
                Effect::Move(ObjSet::One(ObjRef::Target(0)), Destination::Exile),
                Effect::Library(Box::new(Library::Put {
                    from: Chosen::Set(ObjSet::MovedWhere(0, Box::new(Filter::Zone(Zone::Exile)))),
                    to: dest,
                    tapped,
                    controller,
                })),
            ]
        );
        assert!(
            ledger.unread(&v).is_empty(),
            "unread fields: {:?}",
            ledger.unread(&v)
        );
    }
}

/// CR 400.7, 406.1, 608.2c: moving exiled cards still in exile to hand,
/// graveyard, or bottom of library lowers to `Effect::Move(MovedWhere(0, Zone(Exile)), dest)`.
#[test]
fn exile_then_move_in_zone_exile_to_other_zones_lowers() {
    let cases = [
        (
            r#"{"OwnersHand":{"arrival":{"counters":[],"states":[]}}}"#,
            Destination::Hand,
        ),
        (
            r#"{"OwnersGraveyard":{"arrival":{"counters":[],"states":[]}}}"#,
            Destination::Graveyard,
        ),
        (
            r#"{"Library":{"order":"DestinationDefault","position":"Bottom"}}"#,
            Destination::LibraryBottom,
        ),
    ];
    for (dest_json, dest) in cases {
        let mv = move_dest(&in_zone("Exile", 0, "After"), dest_json);
        let v = spell(TARGET_CREATURE, &[EXILE_TARGET, &mv]);
        let Ok(Ability::Spell(body)) = ability(&v) else {
            panic!("expected spell to lower for {dest:?}");
        };
        assert_eq!(
            body.effects,
            vec![
                Effect::Move(ObjSet::One(ObjRef::Target(0)), Destination::Exile),
                Effect::Move(
                    ObjSet::MovedWhere(0, Box::new(Filter::Zone(Zone::Exile))),
                    dest,
                ),
            ]
        );
    }
}

/// CR 400.7, 110.2a, 608.2d, 608.2f: multi-target exiles and `Optional` bodies
/// wrapping both exile and return lower cleanly with `MovedWhere(_, Zone(Exile))`.
#[test]
fn multi_target_and_optional_exile_return_lower() {
    let ret = return_bf(&in_zone("Exile", 0, "After"), r#""Owner""#, false);
    let multi = spell(UPTO_TWO_CREATURES, &[EXILE_TARGETS0, &ret]);
    let Ok(Ability::Spell(body)) = ability(&multi) else {
        panic!("expected multi-target blink spell to lower");
    };
    assert_eq!(body.targets.len(), 2);
    assert!(matches!(
        body.effects.last(),
        Some(Effect::Library(l)) if matches!(
            l.as_ref(),
            Library::Put {
                from: Chosen::Set(ObjSet::MovedWhere(0, f)),
                to: Dest::BattlefieldUnderOwner,
                tapped: false,
                ..
            } if **f == Filter::Zone(Zone::Exile)
        )
    ));

    let opt = format!(
        r#"{{"args":{{"body":{{"instructions":[{EXILE_TARGET},{ret}]}},"decider":{{"kind":"AbilityController"}}}},"kind":"Optional"}}"#
    );
    let trig = json(&format!(
        r#"{{"args":{{"announcement":{{"modes":null,"targets":[{TARGET_CREATURE}]}},"body":{{"instructions":[{opt}]}},"event":{{"ZoneChange":{{"from":null,"objects":{{"args":{{"kind":"Source"}},"kind":"SameObject"}},"to":"Battlefield"}}}},"intervening_if":null,"limits":{{"per_turn":null,"total":null}}}},"kind":"Triggered"}}"#
    ));
    let Ok(Ability::Triggered { body, .. }) = ability(&trig) else {
        panic!("expected optional blink trigger to lower");
    };
    assert_eq!(
        body.effects,
        vec![Effect::May(vec![
            Effect::Move(ObjSet::One(ObjRef::Target(0)), Destination::Exile),
            Effect::Library(Box::new(Library::Put {
                from: Chosen::Set(ObjSet::MovedWhere(0, Box::new(Filter::Zone(Zone::Exile)))),
                to: Dest::BattlefieldUnderOwner,
                tapped: false,
                controller: PlayerRef::You,
            })),
        ])]
    );
}

/// Non-exile zones, `Before` phase, non-exile movers, and missing result ids
/// stay refused as `ObjectSet::InZone`.
#[test]
fn unsupported_in_zone_shapes_stay_refused() {
    let cases = [
        (EXILE_TARGET, in_zone("Graveyard", 0, "After")),
        (EXILE_TARGET, in_zone("Exile", 0, "Before")),
        (EXILE_TARGET, in_zone("Exile", 99, "After")),
        (BOUNCE_TARGET, in_zone("Exile", 0, "After")),
    ];
    for (first, obj) in cases {
        let ret = return_bf(&obj, r#"{"Player":{"kind":"AbilityController"}}"#, false);
        let v = spell(TARGET_CREATURE, &[first, &ret]);
        assert_eq!(
            ability(&v).expect_err("must refuse"),
            "ObjectSet::InZone",
            "{obj}"
        );
    }
}

/// CR 712.11a, 714.4, 110.2a: returning an exiled object to the battlefield
/// transformed lowers to `Dest::BattlefieldTurned` under either the
/// ability's controller or each card's own owner (`OwnerOf(SourceCard)`),
/// reading every field; with counters it enters with them (CR 122.6), and extra
/// states refuse `shape:arrival`.
#[test]
fn return_to_battlefield_transformed_lowers_and_reads_all_fields() {
    let cases = [
        (
            r#"{"Player":{"kind":"AbilityController"}}"#,
            false,
            PlayerRef::You,
        ),
        (r#""Owner""#, false, PlayerRef::OwnerOf(ObjRef::SourceCard)),
        (r#""Owner""#, true, PlayerRef::OwnerOf(ObjRef::SourceCard)),
    ];
    for (ctrl_json, tapped, controller) in cases {
        let ret = return_bf_states(
            &in_zone("Exile", 0, "After"),
            ctrl_json,
            tapped,
            r#""Transformed""#,
        );
        let v = spell(TARGET_CREATURE, &[EXILE_TARGET, &ret]);
        let (res, ledger) = fields::armed(&v, || ability(&v));
        let Ok(Ability::Spell(body)) = res else {
            panic!("expected transformed return to lower, got {res:?}");
        };
        assert_eq!(
            body.effects,
            vec![
                Effect::Move(ObjSet::One(ObjRef::Target(0)), Destination::Exile),
                Effect::Library(Box::new(Library::Put {
                    from: Chosen::Set(ObjSet::MovedWhere(0, Box::new(Filter::Zone(Zone::Exile)))),
                    to: Dest::BattlefieldTurned(gx_ir::library::Turned::Transformed),
                    tapped,
                    controller,
                })),
            ]
        );
        assert!(
            ledger.unread(&v).is_empty(),
            "unread fields: {:?}",
            ledger.unread(&v)
        );
    }

    // Transformed with counters: they are put on what enters.
    let with_counter = format!(
        r#"{{"args":{{"operation":{{"args":{{"destination":{{"Battlefield":{{"arrival":{{"controller":null,"counters":[[{{"PowerToughness":[1,1]}},{{"args":1,"kind":"Constant"}}]],"states":["Transformed"],"tapped":false}},"controller":"Owner"}}}},"objects":{},"qualifiers":[]}},"kind":"Move"}},"result":4294967295}},"kind":"Effect"}}"#,
        in_zone("Exile", 0, "After")
    );
    let v = spell(TARGET_CREATURE, &[EXILE_TARGET, &with_counter]);
    let Ok(Ability::Spell(body)) = ability(&v) else {
        panic!("a transformed return with a counter lowers");
    };
    let [_, Effect::Library(put), counters] = body.effects.as_slice() else {
        panic!("the exile, the put and its counters: {:?}", body.effects);
    };
    let turned = Dest::BattlefieldTurned(gx_ir::library::Turned::Transformed);
    assert!(matches!(&**put, Library::Put { to, .. } if *to == turned), "{put:?}");
    assert_eq!(
        *counters,
        Effect::AddCounters {
            on: ObjSet::Entering(1),
            counter: gx_ir::effect::Counter::PlusOne,
            count: gx_ir::value::Value::Fixed(1),
        }
    );

    // Multiple arrival states stay refused.
    let multi_state = return_bf_states(
        &in_zone("Exile", 0, "After"),
        r#"{"Player":{"kind":"AbilityController"}}"#,
        false,
        r#""Transformed",{"Attacking":{"defender":null}}"#,
    );
    let v = spell(TARGET_CREATURE, &[EXILE_TARGET, &multi_state]);
    assert_eq!(ability(&v).expect_err("must refuse"), "shape:arrival");
}

/// CR 400.7, 406.1, 608.2c: real pool cards spanning single-target, multi-target,
/// optional, source-self, modal triggered, class, and granted-trigger exiles
/// lower cleanly in the pinned release.
#[test]
fn real_pool_cards_lower() {
    let Some(dir) = ogram::default_dir() else {
        println!("in_zone_exile: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = Release::open(&dir).expect("the pinned release checks");
    let index = Index::open(&rel).expect("lowered cache index");
    for id in [
        "00b36996-43c6-42a5-892c-c7c8864cf973",
        "09ef446c-a13d-49d9-a94c-cd5f5a2d440b",
        "0fd57894-b917-41c8-a394-360d1d31b236",
        "1225bee2-c829-4a93-9f75-3495277c23bc",
        "162421d2-8761-437f-bed9-578b61c96f1f",
        "33869ba6-13e5-4e48-8963-92f7965648fb",
        "4405db13-7b36-4dc2-9a5d-1d31d568abf5",
        "96e6d220-87db-4dab-abaa-e80c9577d89a",
        "a4ae71c8-ea1b-4fa4-9e47-cf00ab60c5ee",
        "a8995df6-99a7-41a7-bd3e-f34643b27947",
        "ad0070db-6454-41cb-861f-8f5b8fc2a3b8",
        "b9432430-df01-497d-b025-7576dce830e4",
        "c7bdbf7a-8054-4e91-bb32-84f47e98553c",
        "ee679e57-4f0b-4ad4-9bfd-f331f4a5fba5",
    ] {
        let card = index
            .lower_one(id)
            .unwrap_or_else(|e| panic!("lower_one({id}): {e:?}"))
            .unwrap_or_else(|| panic!("expected {id} to lower"));
        let dbg = format!("{:?}", card.card.abilities);
        assert!(
            dbg.contains("Zone(Exile)"),
            "{id}: expected Zone(Exile) in lowered abilities, got {dbg}"
        );
        if id == "a8995df6-99a7-41a7-bd3e-f34643b27947" {
            assert!(
                dbg.contains("BattlefieldTurned(Transformed)"),
                "{id}: expected BattlefieldTurned(Transformed) in lowered abilities, got {dbg}"
            );
        }
    }
}
