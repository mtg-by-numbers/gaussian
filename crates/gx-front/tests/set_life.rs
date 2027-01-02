//! `Operation::SetLifeTotal` lowers to `Effect::SetLife` over the general
//! player set and general number expression (CR 119.5), and `AmongPlayers` of
//! minimum life among all players lowers to `Expr::LowestLife` (CR 119.1).
//! An exchange of a life total (CR 701.12c, 701.12g) lowers to `Effect::ExchangeLife`. Other life
//! rules ("life total can't change") and other `AmongPlayers` shapes stay refused.

gx_alloc::install!();

use gx_front::ir::arith::Expr;
use gx_front::ir::effect::{Effect, LifeFor};
use gx_front::ir::filter::{ObjRef, PlayerRef, PlayerSet};
use gx_front::ir::value::Value as Num;
use gx_front::json::{Value, parse};
use gx_front::lower::ability;

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

#[test]
fn set_life_total_lowers_with_general_players_and_numbers() {
    let fixed = json(
        r#"{"kind":"SetLifeTotal","args":{"amount":{"kind":"Constant","args":10},
        "players":{"kind":"One","args":{"kind":"Target","args":{"index":0,"slot":0}}}}}"#,
    );
    assert_eq!(
        ability::effect(&fixed).expect("fixed set life lowers"),
        Effect::SetLife(PlayerSet::One(PlayerRef::Target(0)), Num::Fixed(10))
    );

    let doubled = json(
        r#"{"kind":"SetLifeTotal","args":{
        "amount":{"kind":"Multiply","args":[{"kind":"Constant","args":2},
          {"kind":"PlayerNumber","args":{"number":"Life","player":{"kind":"AbilityController"}}}]},
        "players":{"kind":"All"}}}"#,
    );
    assert_eq!(
        ability::effect(&doubled).expect("computed set life lowers"),
        Effect::SetLife(
            PlayerSet::All,
            Num::Expr(Box::new(Expr::Mul(
                Num::Fixed(2),
                Num::Expr(Box::new(Expr::Life(PlayerRef::You))),
            )))
        )
    );

    let lowest = json(
        r#"{"kind":"SetLifeTotal","args":{
        "amount":{"kind":"AmongPlayers","args":{"aggregation":"Minimum","number":"Life","players":{"kind":"All"}}},
        "players":{"kind":"One","args":{"kind":"Bound","args":0}}}}"#,
    );
    assert_eq!(
        ability::effect(&lowest).expect("lowest life lowers"),
        Effect::SetLife(
            PlayerSet::One(PlayerRef::Bound(0)),
            Num::Expr(Box::new(Expr::LowestLife)),
        )
    );
}

#[test]
fn unbuilt_life_rules_and_other_among_players_are_refused() {
    // CR 701.12c: an exchange of life totals whose players stand where nothing reads them.
    let exchange = json(
        r#"{"kind":"Exchange","args":{"kind":"LifeTotals","players":[
        {"kind":"AbilityController"},{"kind":"Target","args":{"index":0,"slot":0}}]}}"#,
    );
    assert!(ability::effect(&exchange).is_err());

    // A total, a number that is no measure and one player are not read.
    for bad in [
        r#"{"aggregation":"Sum","number":"Life","players":{"kind":"All"}}"#,
        r#"{"aggregation":"Maximum","number":"UnspentMana","players":{"kind":"All"}}"#,
        r#"{"aggregation":"Maximum","number":"Life","players":{"kind":"One","args":{"kind":"AbilityController"}}}"#,
    ] {
        let op = json(&format!(
            r#"{{"kind":"SetLifeTotal","args":{{"amount":{{"kind":"AmongPlayers","args":{bad}}},
            "players":{{"kind":"One","args":{{"kind":"AbilityController"}}}}}}}}"#
        ));
        assert!(ability::effect(&op).is_err(), "must refuse {bad}");
    }
}

#[test]
fn an_exchange_of_a_life_total_names_the_other_number() {
    let you = r#"{"kind":"Player","args":{"kind":"AbilityController"}}"#;
    let lower = |what: &str, second: &str| {
        ability::effect(&json(&format!(
            r#"{{"kind":"Exchange","args":{{"kind":"{what}","first":{you},"second":{second}}}}}"#
        )))
    };
    let other = r#"{"kind":"Player","args":{"kind":"Target","args":{"index":0,"slot":0}}}"#;
    let this = r#"{"kind":"Object","args":{"kind":"Source"}}"#;
    // CR 701.12c, 701.12g.
    assert_eq!(
        lower("LifeTotals", other).unwrap(),
        Effect::ExchangeLife(PlayerRef::You, LifeFor::Life(PlayerRef::Target(0)))
    );
    assert_eq!(
        lower("LifeWithPower", this).unwrap(),
        Effect::ExchangeLife(PlayerRef::You, LifeFor::Power(ObjRef::Source))
    );
    assert_eq!(
        lower("LifeWithToughness", this).unwrap(),
        Effect::ExchangeLife(PlayerRef::You, LifeFor::Toughness(ObjRef::Source))
    );
    // A player has no power, an object no life total, and the other exchanges are not read.
    for (what, second) in [("LifeWithPower", other), ("LifeTotals", this), ("TextBoxes", this)] {
        assert!(lower(what, second).is_err(), "must refuse {what}");
    }
}
