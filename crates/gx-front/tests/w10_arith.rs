//! The arith family's lowering (`gx_front::lower::arith`): a computed
//! number (CR 107.1) lowers to `Expr`, and anything it does not take refuses
//! by its `Expr::` kind as before. The arith family edits this file alone.
//!
//! - `Multiply`, `Add`, `Subtract` of two numbers, nested (107.1);
//! - `Divide`, rounding down when the text says none (107.1a);
//! - `Aggregate` of `Maximum` or `Sum` over a set of a power, toughness or
//!   mana value;
//! - `CountPlayers` of all players or the opponents of you (102.1);
//! - `PlayerNumber` `Life` of a player the lowering names (119.1);
//! - a tree deeper than four refuses `shape:expression depth`.

gx_alloc::install!();

use gx_front::json::{Value, parse};
use gx_front::lower::{arith, filter};
use gx_ir::arith::{Expr, Round};
use gx_ir::filter::{CardType, Filter, ObjSet, PlayerRef, PlayerSet, Prop, Relation, Zone};
use gx_ir::value::Value as Num;

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

fn refusal<T>(r: Result<T, String>) -> String {
    r.err().unwrap_or_default()
}

fn ex(e: Expr) -> Num {
    Num::Expr(Box::new(e))
}

fn lower(s: &str) -> Result<Num, String> {
    filter::number(&json(s))
}

const TWO: &str = r#"{"kind":"Constant","args":2}"#;
const X: &str = r#"{"kind":"AnnouncedX"}"#;
const YOU: &str = r#"{"kind":"AbilityController"}"#;
const MINE: &str = r#"{"kind":"Zone","args":{"kind":"Permanent","scope":{"Shared":"Battlefield"},
    "filter":{"kind":"AllOf","args":[{"kind":"CardType","args":"Creature"},
        {"kind":"ControlledBy","args":{"kind":"One","args":{"kind":"AbilityController"}}}]}}}"#;

fn my_creatures() -> ObjSet {
    ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter: Filter::AllOf(vec![
            Filter::Permanent,
            Filter::AllOf(vec![
                Filter::Type(CardType::Creature),
                Filter::Controller(Relation::You),
            ]),
        ]),
    }
}

#[test]
fn arith_registers_its_kinds() {
    for k in [
        "Expr::Multiply",
        "Expr::Add",
        "Expr::Subtract",
        "Expr::Divide",
        "Rounding::Down",
        "Rounding::Up",
        "Expr::Aggregate",
        "Aggregation::Maximum",
        "Aggregation::Sum",
        "Expr::CountPlayers",
        "PlayerSet::OpponentsAttackedBy",
        "Expr::PlayerNumber",
        "PlayerNumber::Life",
        "PlayerNumber::CommanderColorIdentity",
        "Operation::BindValue",
        "Expr::BoundValue",
        "Expr::ObjectProperty",
        "Information::CurrentOrLastKnown",
        "ObjectSet::CostObjects",
        "CostObjectView::Inputs",
        "PaymentRef::Activation",
        "PaymentRef::Casting",
        "ObjectPhase::Before",
        "Expr::TimesKicked",
        "Aggregation::Minimum",
        "Expr::ManaSpent",
        "SpentManaAggregation::Count",
        "SpentManaAggregation::DistinctColors",
        "SpentManaAggregation::MaximumPerColor",
        "Expr::CountDistinct",
        "DistinctProperty::Powers",
        "DistinctProperty::BasicLandTypes",
        "DistinctProperty::CardTypes",
        "DistinctProperty::Colors",
        "Expr::PartySize",
        "Expr::ConvokeCount",
        "Expr::TimesResolvedThisTurn",
        "Expr::AmongPlayers",
        "DistinctProperty::ManaValues",
        "DistinctProperty::CreatureTypes",
        "Expr::LargestSharedGroup",
        "DistinctProperty::ColorPairs",
        "DistinctProperty::CounterTypes",
    ] {
        assert!(arith::KINDS.contains(&k), "{k}");
    }
    assert_eq!(arith::KINDS.len(), 45);
}

/// CR 107.1: "twice X", a sum, a difference, nested.
#[test]
fn a_product_a_sum_and_a_difference_lower() {
    let pair = |k: &str| format!(r#"{{"kind":"{k}","args":[{TWO},{X}]}}"#);
    assert_eq!(
        lower(&pair("Multiply")),
        Ok(ex(Expr::Mul(Num::Fixed(2), Num::X)))
    );
    assert_eq!(
        lower(&pair("Add")),
        Ok(ex(Expr::Add(Num::Fixed(2), Num::X)))
    );
    assert_eq!(
        lower(&pair("Subtract")),
        Ok(ex(Expr::Sub(Num::Fixed(2), Num::X)))
    );
    let nested = format!(r#"{{"kind":"Add","args":[{},{TWO}]}}"#, pair("Multiply"));
    assert_eq!(
        lower(&nested),
        Ok(ex(Expr::Add(
            ex(Expr::Mul(Num::Fixed(2), Num::X)),
            Num::Fixed(2)
        )))
    );
}

/// An operand the lowering does not take names its own kind.
#[test]
fn an_operand_that_refuses_refuses_the_expression() {
    let e = format!(r#"{{"kind":"Add","args":[{TWO},{{"kind":"EventAmount"}}]}}"#);
    assert_eq!(refusal(lower(&e)), "Expr::EventAmount");
    let one = format!(r#"{{"kind":"Add","args":[{TWO}]}}"#);
    assert_eq!(refusal(lower(&one)), "shape:operands");
}

/// CR 107.1a: no rounding stated is down; "Up" and "Down" are as stated.
#[test]
fn a_division_rounds_as_stated_or_down() {
    let div = |r: &str| {
        format!(
            r#"{{"kind":"Divide","args":{{"numerator":{{"kind":"PlayerNumber","args":
                {{"number":"Life","player":{YOU}}}}},"denominator":{TWO}{r}}}}}"#
        )
    };
    let life = ex(Expr::Life(PlayerRef::You));
    let want = |r| Ok(ex(Expr::Div(life.clone(), Num::Fixed(2), r)));
    assert_eq!(lower(&div(r#","rounding":"Up""#)), want(Round::Up));
    assert_eq!(lower(&div(r#","rounding":"Down""#)), want(Round::Down));
    assert_eq!(lower(&div("")), want(Round::Down));
    assert_eq!(lower(&div(r#","rounding":null"#)), want(Round::Down));
    assert_eq!(
        refusal(lower(&div(r#","rounding":"Nearest""#))),
        "Rounding::Nearest"
    );
}

/// The greatest, the least and the total of a characteristic over a set.
#[test]
fn the_greatest_and_the_total_lower() {
    let agg = |a: &str, p: &str| {
        format!(
            r#"{{"kind":"Aggregate","args":{{"aggregation":"{a}","objects":{MINE},"property":"{p}"}}}}"#
        )
    };
    assert_eq!(
        lower(&agg("Maximum", "Power")),
        Ok(ex(Expr::Most(Prop::Power, my_creatures())))
    );
    assert_eq!(
        lower(&agg("Sum", "ManaValue")),
        Ok(ex(Expr::Sum(Prop::ManaValue, my_creatures())))
    );
    assert_eq!(
        lower(&agg("Sum", "Toughness")),
        Ok(ex(Expr::Sum(Prop::Toughness, my_creatures())))
    );
    assert_eq!(
        lower(&agg("Minimum", "Power")),
        Ok(ex(Expr::Least(Prop::Power, my_creatures())))
    );
    // Not this family's: today's refusal by the kind.
    assert_eq!(
        refusal(lower(&agg("Maximum", "Loyalty"))),
        "Expr::Aggregate"
    );
}

/// CR 102.1, 102.3: all players, or the opponents of you; any other set of
/// players is today's refusal.
#[test]
fn a_count_of_players_lowers_for_all_and_for_opponents() {
    let count = |p: &str| format!(r#"{{"kind":"CountPlayers","args":{p}}}"#);
    assert_eq!(
        lower(&count(r#"{"kind":"All"}"#)),
        Ok(ex(Expr::Players(PlayerSet::All)))
    );
    assert_eq!(
        lower(&count(&format!(r#"{{"kind":"OpponentsOf","args":{YOU}}}"#))),
        Ok(ex(Expr::Players(PlayerSet::Opponents(PlayerRef::You))))
    );
    assert_eq!(
        refusal(lower(&count(&format!(r#"{{"kind":"One","args":{YOU}}}"#)))),
        "Expr::CountPlayers"
    );
    assert_eq!(
        refusal(lower(&count(r#"{"kind":"Intersection","args":[]}"#))),
        "Expr::CountPlayers"
    );
}

/// CR 119.1: a life total of a player the lowering names, a for-each loop's
/// included; another number of a player is today's refusal.
#[test]
fn a_life_total_lowers() {
    let n = |what: &str, p: &str| {
        format!(r#"{{"kind":"PlayerNumber","args":{{"number":"{what}","player":{p}}}}}"#)
    };
    assert_eq!(lower(&n("Life", YOU)), Ok(ex(Expr::Life(PlayerRef::You))));
    let target = r#"{"kind":"Target","args":{"slot":1,"index":0}}"#;
    assert_eq!(
        lower(&n("Life", target)),
        Ok(ex(Expr::Life(PlayerRef::Target(1))))
    );
    // A for-each loop's player is the players family's (w11-players).
    assert_eq!(
        lower(&n("Life", r#"{"kind":"Bound","args":0}"#)),
        Ok(ex(Expr::Life(PlayerRef::Bound(0))))
    );
    assert_eq!(refusal(lower(&n("Speed", YOU))), "Expr::PlayerNumber");
}

/// Four levels lower; a fifth refuses `shape:expression depth`.
#[test]
fn a_tree_deeper_than_four_refuses() {
    let mut s = X.to_owned();
    for depth in 1..=5 {
        s = format!(r#"{{"kind":"Add","args":[{s},{TWO}]}}"#);
        let r = lower(&s);
        if depth <= 4 {
            assert!(r.is_ok(), "depth {depth}");
        } else {
            assert_eq!(refusal(r), "shape:expression depth");
        }
    }
}

/// Another `Expr::` kind is today's refusal, by its kind.
#[test]
fn another_kind_is_refused_as_before() {
    assert!(arith::number(&json(r#"{"kind":"Sum","args":[]}"#)).is_none());
    assert_eq!(refusal(lower(r#"{"kind":"Sum","args":[]}"#)), "Expr::Sum");
}
