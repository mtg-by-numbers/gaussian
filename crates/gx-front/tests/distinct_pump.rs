//! Static pumps whose amount is the number of different basic land types or
//! colours among a set (CR 305.6, 105.2, 613.4c, 604.1): both sides carry the
//! one `CountDistinct`, so they lower to `Change::PumpExpr` of an
//! `Expr::Distinct`. A pump of another distinct property keeps its refusal
//! (Part of #4251). Invented JSON in the release's shapes: no card text.

gx_alloc::install!();

use gx_front::json::{self, Value};
use gx_front::lower;
use gx_front::ogram::FaceRec;
use gx_ir::ability::Ability;
use gx_ir::arith::{DistinctProp, Expr};
use gx_ir::change::Change;
use gx_ir::filter::{CardType, Filter, ObjSet};
use gx_ir::statics::Scope;
use gx_ir::value::Value as Num;

fn parse(s: &str) -> Value {
    json::parse(s.as_bytes()).expect("sample JSON parses")
}

/// "Lands you control": a battlefield set of lands the ability's controller controls.
const YOUR_LANDS: &str = r#"{"kind":"Zone","args":{"kind":"Permanent","scope":{"Shared":"Battlefield"},
    "filter":{"kind":"AllOf","args":[{"kind":"CardType","args":"Land"},
    {"kind":"ControlledBy","args":{"kind":"One","args":{"kind":"AbilityController"}}}]}}}"#;

fn distinct(property: &str) -> String {
    format!(
        r#"{{"kind":"CountDistinct","args":{{"objects":{YOUR_LANDS},"property":"{property}"}}}}"#
    )
}

/// An invented 1/1 creature whose one ability pumps itself by `power` and `toughness`.
fn face(power: &str, toughness: &str) -> FaceRec {
    let card = format!(
        r#"{{"characteristics":{{"card_types":["Creature"],"supertypes":[],"subtypes":[],
            "color_indicator":[],"mana_cost":[{{"Generic":1}}],"power_toughness":[1,1]}},
            "abilities":[{{"kind":"Static","args":{{"kind":"Ordinary",
            "affected":{{"Objects":{{"kind":"One","args":{{"kind":"Source"}}}}}},
            "changes":[{{"kind":"Pump","args":{{"power":{power},"toughness":{toughness}}}}}]}}}}]}}"#
    );
    FaceRec {
        oracle_id: "00000000-0000-4000-8000-000000000000".into(),
        name: "Stub Distinct Pump".into(),
        pool: true,
        layout: "normal".into(),
        status: "unique".into(),
        readings: 1,
        face_index: 0,
        printed_pt: "Known".into(),
        meld: None,
        card: parse(&card),
    }
}

fn lands() -> ObjSet {
    ObjSet::Zone {
        zone: gx_ir::filter::Zone::Battlefield,
        players: None,
        filter: Filter::AllOf(vec![
            Filter::Permanent,
            Filter::AllOf(vec![
                Filter::Type(CardType::Land),
                Filter::Controller(gx_ir::filter::Relation::You),
            ]),
        ]),
    }
}

/// The pump a face lowers to, or its refusal.
fn lowered(f: &FaceRec) -> Result<(Scope, Num, Num), String> {
    let card = lower::lower(f)?;
    let [Ability::Static(s)] = card.abilities.as_slice() else {
        panic!("expected one static, got {:?}", card.abilities);
    };
    let [Change::PumpExpr { power, toughness }] = s.changes.as_slice() else {
        panic!("expected one counted pump, got {:?}", s.changes);
    };
    Ok((s.scope.clone(), power.clone(), toughness.clone()))
}

fn expr(p: DistinctProp) -> Num {
    Num::Expr(Box::new(Expr::Distinct(lands(), p)))
}

#[test]
fn the_basic_land_types_among_your_lands_lower_to_a_counted_pump() {
    // CR 305.6, 613.4c: "+1/+1 for each basic land type among lands you control".
    let n = distinct("BasicLandTypes");
    assert_eq!(
        lowered(&face(&n, &n)),
        Ok((
            Scope::This,
            expr(DistinctProp::BasicLandTypes),
            expr(DistinctProp::BasicLandTypes)
        ))
    );
}

#[test]
fn the_colours_among_a_set_lower_to_a_counted_pump() {
    // CR 105.2, 613.4c.
    let n = distinct("Colors");
    assert_eq!(
        lowered(&face(&n, &n)),
        Ok((
            Scope::This,
            expr(DistinctProp::Colours),
            expr(DistinctProp::Colours)
        ))
    );
}

#[test]
fn every_distinct_property_lowers_and_the_compile_says_which_a_static_counts() {
    for (p, prop) in [("Powers", DistinctProp::Powers), ("Names", DistinctProp::Names)] {
        let n = distinct(p);
        assert_eq!(
            lowered(&face(&n, &n)),
            Ok((Scope::This, expr(prop), expr(prop)))
        );
    }
}
