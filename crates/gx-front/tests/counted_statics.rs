//! Static pumps whose amount is a count (CR 613.4c, 107.1a): "gets +1/+1 for
//! each creature card in your opponents' graveyards" and "equipped creature
//! gets +1/+1 for each artifact and/or enchantment you control" both carry the
//! same `CountObjects` on each side, so they lower to `Change::PumpExpr` of
//! that count rather than to a fixed amount. A pump of two different counts,
//! or of a count times a multiplier other than 1, keeps its `Expr::` refusal.
//! Invented JSON literals only, in the release's shapes.

gx_alloc::install!();

use gx_front::json::{self, Value};
use gx_front::lower;
use gx_front::ogram::FaceRec;
use gx_ir::ability::Ability;
use gx_ir::change::Change;
use gx_ir::filter::{CardType, Filter, ObjSet, PlayerRef, PlayerSet, Relation, Zone};
use gx_ir::statics::{Scope, StaticAbility};
use gx_ir::value::Value as Num;

fn parse(s: &str) -> Value {
    json::parse(s.as_bytes()).expect("sample JSON parses")
}

/// A typed amount `atom` wrapped as a `CountObjects` over `set`.
fn count(set: &str) -> String {
    format!(r#"{{"kind":"CountObjects","args":{set}}}"#)
}

/// A `Zone` object set of `kind` objects under `scope`, filtered by `filter`.
fn zone_set(kind: &str, scope: &str, filter: &str) -> String {
    format!(r#"{{"kind":"Zone","args":{{"kind":"{kind}","scope":{scope},"filter":{filter}}}}}"#)
}

/// The scope "the opponents of the ability's controller's graveyards"
/// (CR 102.3, 404.1).
const OPPONENTS_GRAVEYARDS: &str = r#"{"Players":{"players":{"kind":"OpponentsOf","args":{"kind":"AbilityController"}},"zone":"Graveyard"}}"#;

/// The scope "the battlefield" (a shared zone).
const BATTLEFIELD: &str = r#"{"Shared":"Battlefield"}"#;

/// A graveyard set of `filter` read by the opponents of the ability's
/// controller (CR 102.3, 404.1).
fn opponents_graveyards(filter: &str) -> String {
    zone_set("Card", OPPONENTS_GRAVEYARDS, filter)
}

/// A battlefield set of `filter` read by the ability's controller.
fn your_battlefield(filter: &str) -> String {
    zone_set("Permanent", BATTLEFIELD, filter)
}

fn card_type(t: &str) -> String {
    format!(r#"{{"kind":"CardType","args":"{t}"}}"#)
}

fn controlled_by_you(atom: &str) -> String {
    format!(
        r#"{{"kind":"AllOf","args":[{atom},{{"kind":"ControlledBy","args":{{"kind":"One","args":{{"kind":"AbilityController"}}}}}}]}}"#
    )
}

/// The subject "this object".
const SELF: &str = r#"{"Objects":{"kind":"One","args":{"kind":"Source"}}}"#;
/// The subject "the object this is attached to" (CR 301.5f, 303.4m).
const ATTACHED: &str =
    r#"{"Objects":{"kind":"One","args":{"kind":"AttachedTo","args":{"kind":"Source"}}}}"#;

/// An `Ordinary` static (CR 604.1) whose one change is a pump of `power` and
/// `toughness`, over `affected`.
fn pump_static(affected: &str, power: &str, toughness: &str) -> String {
    format!(
        r#"{{"kind":"Static","args":{{"kind":"Ordinary",
        "affected":{affected},
        "changes":[{{"kind":"Pump","args":{{"power":{power},"toughness":{toughness}}}}}]}}}}"#
    )
}

/// An invented 1/1 creature whose one ability is `ability`.
fn face(ability: &str) -> FaceRec {
    let card = format!(
        r#"{{"characteristics":{{"card_types":["Creature"],"supertypes":[],"subtypes":[],
            "color_indicator":[],"mana_cost":[{{"Generic":1}}],
            "power_toughness":[1,1]}},
            "abilities":[{ability}]}}"#
    );
    FaceRec {
        oracle_id: "00000000-0000-4000-8000-000000000000".into(),
        name: "Stub Counted Pump".into(),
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

/// The one `Ability::Static` a face lowers to.
fn lowered_static(f: &FaceRec) -> StaticAbility {
    let card = lower::lower(f).expect("the face lowers");
    let statics: Vec<&StaticAbility> = card
        .abilities
        .iter()
        .filter_map(|a| match a {
            Ability::Static(s) => Some(s),
            _ => None,
        })
        .collect();
    let [s] = statics.as_slice() else {
        panic!("expected one static ability, got {}", statics.len());
    };
    (*s).clone()
}

/// The `PumpExpr` change of a lowered static, as its two sides.
fn pump_expr(s: &StaticAbility) -> (Num, Num) {
    let [Change::PumpExpr { power, toughness }] = s.changes.as_slice() else {
        panic!("expected one counted pump, got {:?}", s.changes);
    };
    (power.clone(), toughness.clone())
}

#[test]
fn a_count_of_the_opponents_graveyards_lowers_to_a_counted_pump() {
    let set = opponents_graveyards(&card_type("Creature"));
    let n = count(&set);
    let f = face(&pump_static(SELF, &n, &n));
    let s = lowered_static(&f);
    assert_eq!(s.scope, Scope::This);
    assert_eq!(s.cond, None);
    // Both sides are the one count (CR 613.4c): the pump adds it to each.
    assert_eq!(
        pump_expr(&s),
        (
            Num::Count(Box::new(graveyard_creatures())),
            Num::Count(Box::new(graveyard_creatures()))
        )
    );
}

/// The set the first test counts: the opponents' graveyards' creature cards.
fn graveyard_creatures() -> ObjSet {
    ObjSet::Zone {
        zone: Zone::Graveyard,
        players: Some(PlayerSet::Opponents(PlayerRef::You)),
        filter: Filter::AllOf(vec![Filter::Card, Filter::Type(CardType::Creature)]),
    }
}

#[test]
fn an_any_of_types_count_lowers_to_a_counted_pump() {
    // CR 205.2a: "artifact and/or enchantment you control" is one `AnyOf`.
    let kinds = r#"{"kind":"AnyOf","args":[{"kind":"CardType","args":"Artifact"},
        {"kind":"CardType","args":"Enchantment"}]}"#;
    let set = your_battlefield(&controlled_by_you(kinds));
    let n = count(&set);
    let f = face(&pump_static(ATTACHED, &n, &n));
    let s = lowered_static(&f);
    assert_eq!(s.scope, Scope::Attached, "CR 301.5f, 303.4m");
    assert_eq!(
        pump_expr(&s),
        (
            Num::Count(Box::new(your_artifacts_and_enchantments())),
            Num::Count(Box::new(your_artifacts_and_enchantments()))
        )
    );
}

/// The set the any-of test counts: the battlefield's artifacts and
/// enchantments its controller controls.
fn your_artifacts_and_enchantments() -> ObjSet {
    ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter: Filter::AllOf(vec![
            Filter::Permanent,
            Filter::AllOf(vec![
                Filter::AnyOf(vec![
                    Filter::Type(CardType::Artifact),
                    Filter::Type(CardType::Enchantment),
                ]),
                Filter::Controller(Relation::You),
            ]),
        ]),
    }
}

#[test]
fn a_count_of_a_card_type_lowers_to_a_counted_pump_of_that_type() {
    let n = count(&your_battlefield(&card_type("Creature")));
    let f = face(&pump_static(SELF, &n, &n));
    assert_eq!(
        pump_expr(&lowered_static(&f)).0,
        Num::Count(Box::new(ObjSet::Zone {
            zone: Zone::Battlefield,
            players: None,
            filter: Filter::AllOf(vec![Filter::Permanent, Filter::Type(CardType::Creature)]),
        }))
    );
}

#[test]
fn two_different_counts_refuse_by_their_expression_kind() {
    // "gets +1/+1 for each ..." only: two counts would be two amounts, and a
    // static part carries one.
    let one = count(&your_battlefield(&card_type("Creature")));
    let other = count(&opponents_graveyards(&card_type("Creature")));
    let f = face(&pump_static(SELF, &one, &other));
    assert_eq!(
        lower::lower(&f),
        Err("Expr::CountObjects".to_owned()),
        "two counts: today's refusal by the expression kind"
    );
}

#[test]
fn scaled_counted_pumps_lower_and_out_of_range_multiplier_refuses() {
    use gx_ir::arith::Expr;
    let one = count(&your_battlefield(&card_type("Creature")));
    let set = ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter: Filter::AllOf(vec![Filter::Permanent, Filter::Type(CardType::Creature)]),
    };
    let neg = format!(r#"{{"kind":"Multiply","args":[{{"kind":"Constant","args":-1}},{one}]}}"#);
    let zero = r#"{"kind":"Constant","args":0}"#;
    let f = face(&pump_static(ATTACHED, &neg, zero));
    assert_eq!(
        pump_expr(&lowered_static(&f)),
        (
            Num::Expr(Box::new(Expr::Mul(
                Num::Fixed(-1),
                Num::Count(Box::new(set)),
            ))),
            Num::Fixed(0),
        )
    );
    let huge = format!(r#"{{"kind":"Multiply","args":[{{"kind":"Constant","args":10}},{one}]}}"#);
    let f_huge = face(&pump_static(SELF, &huge, &huge));
    assert_eq!(lower::lower(&f_huge), Err("Expr::Multiply".to_owned()));
}

#[test]
fn a_count_times_one_lowers_to_that_count() {
    // The one multiplier that adds nothing lowers, so a card that spells a
    // single count as `1 x count` is the same part.
    let one = count(&your_battlefield(&card_type("Creature")));
    let once = format!(r#"{{"kind":"Multiply","args":[{{"kind":"Constant","args":1}},{one}]}}"#);
    let f = face(&pump_static(SELF, &once, &once));
    assert_eq!(
        pump_expr(&lowered_static(&f)).0,
        Num::Count(Box::new(ObjSet::Zone {
            zone: Zone::Battlefield,
            players: None,
            filter: Filter::AllOf(vec![Filter::Permanent, Filter::Type(CardType::Creature)]),
        }))
    );
}
