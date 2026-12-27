//! Static pumps whose amount is the counters of one kind on the static's own
//! source (CR 122.1, 604.3, 613.4c): "this creature gets +1/+1 for each oil
//! counter on it" and "creatures of the chosen type you control get +1/+1 for
//! each charge counter on this" lower to `Change::PumpExpr` of
//! `Expr::CountersOn(kind, Source)`. A count of every kind, or of another
//! object, keeps its `Expr::` refusal. Invented JSON literals only, in the
//! release's shapes.

gx_alloc::install!();

use gx_front::json::{self, Value};
use gx_front::lower;
use gx_front::ogram::FaceRec;
use gx_ir::ability::Ability;
use gx_ir::arith::Expr;
use gx_ir::change::Change;
use gx_ir::effect::Counter;
use gx_ir::filter::ObjRef;
use gx_ir::statics::{Scope, StaticAbility};
use gx_ir::value::Value as Num;

fn parse(s: &str) -> Value {
    json::parse(s.as_bytes()).expect("sample JSON parses")
}

/// "The counters of `kind` on `object`" as the release writes it.
fn counters(kind: &str, object: &str) -> String {
    format!(
        r#"{{"kind":"CountCounters","args":{{"information":"CurrentOrLastKnown","kind":{kind},
        "recipients":{{"kind":"Objects","args":{{"kind":"One","args":{object}}}}}}}}}"#
    )
}

const SOURCE: &str = r#"{"kind":"Source"}"#;
const HOST: &str = r#"{"kind":"AttachedTo","args":{"kind":"Source"}}"#;
const CHARGE: &str = r#"{"Named":"ChargeCounter"}"#;

/// An `Ordinary` static whose one change is a pump of `power` and `toughness`.
fn pump_static(affected: &str, power: &str, toughness: &str) -> String {
    format!(
        r#"{{"kind":"Static","args":{{"kind":"Ordinary","affected":{affected},
        "changes":[{{"kind":"Pump","args":{{"power":{power},"toughness":{toughness}}}}}]}}}}"#
    )
}

const SELF: &str = r#"{"Objects":{"kind":"One","args":{"kind":"Source"}}}"#;
const ATTACHED: &str =
    r#"{"Objects":{"kind":"One","args":{"kind":"AttachedTo","args":{"kind":"Source"}}}}"#;

fn face(ability: &str) -> FaceRec {
    let card = format!(
        r#"{{"characteristics":{{"card_types":["Artifact"],"supertypes":[],"subtypes":[],
            "color_indicator":[],"mana_cost":[{{"Generic":1}}],"power_toughness":null}},
            "abilities":[{ability}]}}"#
    );
    FaceRec {
        oracle_id: "00000000-0000-4000-8000-000000000000".into(),
        name: "Stub Counter Pump".into(),
        pool: true,
        layout: "normal".into(),
        status: "unique".into(),
        readings: 1,
        face_index: 0,
        printed_pt: "None".into(),
        meld: None,
        card: parse(&card),
    }
}

fn statics(f: &FaceRec) -> Result<StaticAbility, String> {
    let card = lower::lower(f)?;
    card.abilities
        .iter()
        .find_map(|a| match a {
            Ability::Static(s) => Some(s.clone()),
            _ => None,
        })
        .ok_or_else(|| "no static".to_string())
}

fn sides(s: &StaticAbility) -> (Num, Num) {
    let [Change::PumpExpr { power, toughness }] = s.changes.as_slice() else {
        panic!("expected one counted pump, got {:?}", s.changes);
    };
    (power.clone(), toughness.clone())
}

fn on_source(k: Counter) -> Num {
    Num::Expr(Box::new(Expr::CountersOn(Some(k), ObjRef::Source)))
}

#[test]
fn a_pump_of_the_counters_on_the_source_lowers_to_a_counted_pump() {
    let n = counters(CHARGE, SOURCE);
    let s = statics(&face(&pump_static(ATTACHED, &n, &n))).expect("lowers");
    assert_eq!(s.scope, Scope::Attached, "CR 301.5f: the creature it equips");
    assert_eq!(sides(&s), (on_source(Counter::Charge), on_source(Counter::Charge)));
}

#[test]
fn a_pump_of_one_side_only_keeps_the_other_side_at_zero() {
    let n = counters(CHARGE, SOURCE);
    let s = statics(&face(&pump_static(SELF, &n, "{\"kind\":\"Constant\",\"args\":0}")))
        .expect("lowers");
    assert_eq!(sides(&s), (on_source(Counter::Charge), Num::Fixed(0)));
}

/// The compile refuses both (`gx-compile::count::counters_on_source`): the walk reads one kind on
/// the source.
#[test]
fn a_count_of_another_object_or_of_every_kind_lowers_as_it_is_read() {
    for (n, k, o) in [
        (counters(CHARGE, HOST), Some(Counter::Charge), ObjRef::AttachedToSource),
        (counters("null", SOURCE), None, ObjRef::Source),
    ] {
        let s = statics(&face(&pump_static(SELF, &n, &n))).expect("lowers");
        let want = Num::Expr(Box::new(Expr::CountersOn(k, o)));
        assert_eq!(sides(&s), (want.clone(), want));
    }
}
