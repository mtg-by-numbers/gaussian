//! `Operation::SetLifeTotal` lowers to `Effect::SetLife` over the general
//! player set and general number expression (CR 119.5), and `AmongPlayers` of
//! minimum life among all players lowers to `Expr::LowestLife` (CR 119.1).
//! Other life rules ("exchange life totals", CR 701.12; "life total can't
//! change") and other `AmongPlayers` shapes stay refused.

gx_alloc::install!();

use gx_front::ir::arith::Expr;
use gx_front::ir::effect::Effect;
use gx_front::ir::filter::{PlayerRef, PlayerSet};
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
    // CR 701.12: exchanging life totals is a separate operation, still refused.
    let exchange = json(
        r#"{"kind":"Exchange","args":{"kind":"LifeTotals","players":[
        {"kind":"AbilityController"},{"kind":"Target","args":{"index":0,"slot":0}}]}}"#,
    );
    assert!(ability::effect(&exchange).is_err());

    // Other AmongPlayers shapes (highest life, opponents only, cards in hand) stay refused.
    for bad in [
        r#"{"aggregation":"Maximum","number":"Life","players":{"kind":"All"}}"#,
        r#"{"aggregation":"Minimum","number":"Life","players":{"kind":"OpponentsOf","args":{"kind":"AbilityController"}}}"#,
        r#"{"aggregation":"Minimum","number":"CardsInHand","players":{"kind":"All"}}"#,
    ] {
        let op = json(&format!(
            r#"{{"kind":"SetLifeTotal","args":{{"amount":{{"kind":"AmongPlayers","args":{bad}}},
            "players":{{"kind":"One","args":{{"kind":"AbilityController"}}}}}}}}"#
        ));
        assert!(ability::effect(&op).is_err(), "must refuse {bad}");
    }
}
