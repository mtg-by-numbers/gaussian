//! A static pump whose amount is the greatest mana value among the
//! controller's commanders in the command zone and on the battlefield
//! (CR 613.4c, 202.3, 903.3), in the release's `Pump`/`Aggregate` shape.
//! Invented JSON literals only, in the release's shapes.

gx_alloc::install!();

use gx_front::json::{self, Value};
use gx_front::lower;
use gx_front::ogram::FaceRec;
use gx_ir::ability::Ability;
use gx_ir::arith::Expr;
use gx_ir::change::Change;
use gx_ir::filter::{Filter, ObjSet, Prop, Relation, Zone};
use gx_ir::value::Value as Num;

fn parse(s: &str) -> Value {
    json::parse(s.as_bytes()).expect("sample JSON parses")
}

fn face(static_ability: &str) -> FaceRec {
    let card = format!(
        r#"{{"characteristics":{{"card_types":["Artifact"],"supertypes":[],
            "subtypes":["Equipment"],"color_indicator":[],"mana_cost":[{{"Generic":2}}],
            "power_toughness":null}},"abilities":[{static_ability}]}}"#
    );
    FaceRec {
        oracle_id: "00000000-0000-4000-8000-000000000000".into(),
        name: "Stub Banner".into(),
        pool: true,
        layout: "normal".into(),
        status: "unique".into(),
        readings: 1,
        face_index: 0,
        printed_pt: "Absent".into(),
        meld: None,
        card: parse(&card),
    }
}

/// An `Aggregate` of `Maximum` over `ManaValue` across a two-arm `Union`:
/// the command zone's commander cards and the battlefield's commander
/// permanents, each owned by the ability's controller.
fn aggregate(command_filter: &str, battlefield_filter: &str) -> String {
    format!(
        r#"{{"kind":"Aggregate","args":{{"aggregation":"Maximum","property":"ManaValue",
        "objects":{{"kind":"Union","args":[
          {{"kind":"Zone","args":{{"kind":"Card","scope":{{"Shared":"Command"}},
            "filter":{command_filter}}}}},
          {{"kind":"Zone","args":{{"kind":"Permanent","scope":{{"Shared":"Battlefield"}},
            "filter":{battlefield_filter}}}}}
        ]}}}}}}"#
    )
}

fn pump(command_filter: &str, battlefield_filter: &str) -> String {
    let x = aggregate(command_filter, battlefield_filter);
    format!(
        r#"{{"kind":"Static","args":{{"kind":"Ordinary","affected":{{"Objects":
        {{"kind":"One","args":{{"kind":"AttachedTo","args":{{"kind":"Source"}}}}}}}},
        "changes":[{{"kind":"Pump","args":{{"power":{x},"toughness":{x}}}}}]}}}}"#
    )
}

const COMMANDER: &str = r#"{"kind":"AllOf","args":[{"kind":"State","args":"Commander"},
    {"kind":"OwnedBy","args":{"kind":"One","args":{"kind":"AbilityController"}}}]}"#;
const NOT_COMMANDER: &str = r#"{"kind":"AllOf","args":[{"kind":"CardType","args":"Creature"},
    {"kind":"OwnedBy","args":{"kind":"One","args":{"kind":"AbilityController"}}}]}"#;

/// The one static change of the face.
fn change(a: &str) -> Vec<Change> {
    let card = lower::lower(&face(a)).expect("the face lowers");
    card.abilities
        .iter()
        .find_map(|x| match x {
            Ability::Static(s) => Some(s.changes.clone()),
            _ => None,
        })
        .expect("a static ability")
}

#[test]
fn a_pump_of_the_greatest_commander_mana_value_lowers() {
    // CR 613.4c, 202.3, 903.3: "equipped creature gets +X/+X, where X is the
    // greatest mana value among your commanders".
    let changes = change(&pump(COMMANDER, COMMANDER));
    let [Change::PumpExpr { power, toughness }] = changes.as_slice() else {
        panic!("one pump of a computed amount");
    };
    assert_eq!(power, toughness, "one amount on both sides");
    let Num::Expr(e) = power else {
        panic!("a computed amount, got {power:?}");
    };
    let Expr::Most(Prop::ManaValue, ObjSet::Union(arms)) = &**e else {
        panic!("the greatest mana value over the union, got {e:?}");
    };
    assert_eq!(arms.len(), 2, "the command zone and the battlefield");
    let mut zones = Vec::new();
    for arm in arms {
        let ObjSet::Zone {
            zone,
            players,
            filter,
        } = arm
        else {
            panic!("a zone arm, got {arm:?}");
        };
        assert!(players.is_none(), "every player's zone, read by the filter");
        assert!(
            has_commander_and_owner(filter),
            "a commander its controller owns: {filter:?}"
        );
        zones.push(*zone);
    }
    assert_eq!(
        zones,
        vec![Zone::Command, Zone::Battlefield],
        "one arm per zone, in the release's order"
    );
}

/// Whether the filter holds the commander atom and the controller's owner
/// relation (CR 903.3, 108.3).
fn has_commander_and_owner(f: &Filter) -> bool {
    match f {
        Filter::AllOf(v) => v.iter().all(has_commander_and_owner),
        Filter::Commander | Filter::Owner(Relation::You) => true,
        Filter::Card | Filter::Permanent => true,
        _ => false,
    }
}

#[test]
fn a_union_over_two_zones_is_read_for_any_cards() {
    // The same shape over creatures, not commanders: the greatest over both zones.
    let changes = change(&pump(NOT_COMMANDER, NOT_COMMANDER));
    let [Change::PumpExpr { power, toughness }] = &changes[..] else {
        panic!("one pump: {changes:?}");
    };
    assert_eq!(power, toughness);
    let Num::Expr(x) = power else {
        panic!("a computed number: {power:?}");
    };
    let Expr::Most(Prop::ManaValue, ObjSet::Union(arms)) = &**x else {
        panic!("the greatest mana value of a union: {x:?}");
    };
    let zones = arms.iter().map(|s| match s {
        ObjSet::Zone { zone, .. } => *zone,
        other => panic!("a zone: {other:?}"),
    });
    assert_eq!(zones.collect::<Vec<_>>(), [Zone::Command, Zone::Battlefield]);
}
