//! "If a player ..." over every player, the other players or the controller
//! alone (CR 102.1, 102.3, 603.4): an `ExistsPlayer` whose set is not the
//! controller's opponents. A player is you or an opponent, so the test is
//! `Any` of the controller's own form and the opponents' form; the other
//! players are the opponents (free-for-all, CR 102.3); one player is the
//! test with the bound player read as the controller. A life total is the
//! lowest among the players still in the game (CR 119.1, 800.4a).

gx_alloc::install!();

use gx_front::json;
use gx_front::lower;
use gx_ir::arith::{Expr, History};
use gx_ir::filter::PlayerRef;
use gx_ir::flow::Cond;
use gx_ir::value::{Cmp, Value as Num};

/// The `ExistsPlayer` text over `players` with bound player 0 and `cond`.
fn exists(players: &str, cond: &str) -> String {
    format!(
        r#"{{"args":{{"binding":0,"condition":{cond},"players":{players}}},"kind":"ExistsPlayer"}}"#
    )
}

const ALL: &str = r#"{"kind":"All"}"#;
const OTHERS: &str = r#"{"args":{"kind":"AbilityController"},"kind":"OthersThan"}"#;
const YOU: &str = r#"{"args":{"kind":"AbilityController"},"kind":"One"}"#;
const OPPONENTS: &str = r#"{"args":{"kind":"AbilityController"},"kind":"OpponentsOf"}"#;
const OF_ANOTHER: &str = r#"{"args":{"kind":"EventSubject"},"kind":"OpponentsOf"}"#;

/// The bound player's life lost this turn, compared with `n` by `cmp`.
fn lost(measure: &str, cmp: &str, n: i32) -> String {
    format!(
        r#"{{"args":{{"left":{{"args":{{"event":{{"Player":{{"event":"LosesLife","objects":null,"players":{{"args":{{"args":0,"kind":"Bound"}},"kind":"One"}}}}}},"measure":"{measure}","window":"ThisTurn"}},"kind":"EventHistory"}},"test":{{"args":{{"comparison":"{cmp}","value":{{"args":{n},"kind":"Constant"}}}},"kind":"Compare"}}}},"kind":"Compare"}}"#
    )
}

/// The bound player's life total compared with `n` by `cmp`.
fn life(cmp: &str, n: i32) -> String {
    format!(
        r#"{{"args":{{"left":{{"args":{{"number":"Life","player":{{"args":0,"kind":"Bound"}}}},"kind":"PlayerNumber"}},"test":{{"args":{{"comparison":"{cmp}","value":{{"args":{n},"kind":"Constant"}}}},"kind":"Compare"}}}},"kind":"Compare"}}"#
    )
}

/// A count of the bound player's cards in `zone` compared with `n`.
fn cards(zone: &str, cmp: &str, n: i32) -> String {
    format!(
        r#"{{"args":{{"left":{{"args":{{"args":{{"filter":{{"kind":"Any"}},"kind":"Card","scope":{{"Players":{{"players":{{"args":{{"args":0,"kind":"Bound"}},"kind":"One"}},"zone":"{zone}"}}}}}},"kind":"Zone"}},"kind":"CountObjects"}},"test":{{"args":{{"comparison":"{cmp}","value":{{"args":{n},"kind":"Constant"}}}},"kind":"Compare"}}}},"kind":"Compare"}}"#
    )
}

fn lower(text: &str) -> Result<Cond, String> {
    lower::flow::condition(&json::parse(text.as_bytes()).expect("parses"))
}

fn own_lost(n: i32, cmp: Cmp) -> Cond {
    let e = Expr::TurnHistory(
        gx_ir::filter::PlayerSet::One(PlayerRef::You),
        History::LifeLost,
    );
    Cond::Compare(Num::Expr(Box::new(e)), cmp, Num::Fixed(n))
}

/// CR 102.1, 603.4 (Oracle id 3268251a): "a player lost N or more life this
/// turn" is the controller's own tally or some opponent's, each one's own.
#[test]
fn a_player_is_you_or_an_opponent() {
    let c = exists(ALL, &lost("TotalAmount", "GreaterOrEqual", 4));
    assert_eq!(
        lower(&c),
        Ok(Cond::Any(vec![
            own_lost(4, Cmp::Ge),
            Cond::OpponentHistory(History::LifeLost, Cmp::Ge, Num::Fixed(4)),
        ]))
    );
}

/// CR 102.3 (Oracle id 3b9d587c): the other players are the opponents; "lost
/// life" is a loss of at least one point (CR 119.3).
#[test]
fn the_other_players_are_the_opponents() {
    let c = exists(OTHERS, &lost("Occurrences", "Greater", 0));
    assert_eq!(
        lower(&c),
        Ok(Cond::OpponentHistory(
            History::LifeLost,
            Cmp::Ge,
            Num::Fixed(1)
        ))
    );
    let c = exists(OTHERS, &lost("TotalAmount", "GreaterOrEqual", 3));
    assert_eq!(
        lower(&c),
        Ok(Cond::OpponentHistory(
            History::LifeLost,
            Cmp::Ge,
            Num::Fixed(3)
        ))
    );
}

/// CR 603.4, 102.1 (Oracle id aef4ab0e): one player, the controller, is the
/// test with the bound player read as the controller.
#[test]
fn one_player_is_the_controller() {
    let active = r#"{"args":{"args":0,"kind":"Bound"},"kind":"PlayerIsActive"}"#;
    assert_eq!(
        lower(&exists(YOU, active)),
        Ok(Cond::ActivePlayerIs(PlayerRef::You))
    );
    assert_eq!(
        lower(&exists(YOU, &lost("TotalAmount", "GreaterOrEqual", 4))),
        Ok(own_lost(4, Cmp::Ge))
    );
}

/// CR 119.1, 800.4a (Oracle id 0eec9984): "a player has N or less life" is
/// the lowest life total among the players in the game at most N; a bound
/// player's other comparison, or one of another set, refuses.
#[test]
fn a_life_total_of_some_player_is_the_lowest() {
    assert_eq!(
        lower(&exists(ALL, &life("LessOrEqual", 13))),
        Ok(Cond::Compare(
            Num::Expr(Box::new(Expr::LowestLife)),
            Cmp::Le,
            Num::Fixed(13)
        ))
    );
    assert!(lower(&exists(ALL, &life("GreaterOrEqual", 13))).is_err());
    assert!(lower(&exists(OTHERS, &life("LessOrEqual", 13))).is_err());
}

/// CR 102.2: the opponents of another player are not the controller's
/// (Oracle id 68f81fcf), and a hand or graveyard size of some player stays
/// refused (Oracle ids c78783e5, c68964df): the refusal is the players.
#[test]
fn the_other_sets_and_measures_refuse() {
    let damaged = r#"{"args":{"left":{"args":{"event":{"Damage":{"grouping":"SourceRecipient","kind":"Any","recipients":{"Players":{"args":{"args":0,"kind":"Bound"},"kind":"One"}},"source_kind":"Any","sources":{"kind":"Any"},"subject":"Recipient"}},"measure":"TotalAmount","window":"ThisTurn"},"kind":"EventHistory"},"test":{"args":{"comparison":"GreaterOrEqual","value":{"args":1,"kind":"Constant"}},"kind":"Compare"}},"kind":"Compare"}"#;
    let e = lower(&exists(OF_ANOTHER, damaged)).unwrap_err();
    assert!(e.contains("exists player players"), "{e}");
    assert!(lower(&exists(OPPONENTS, damaged)).is_ok());
    for c in [
        cards("Hand", "LessOrEqual", 1),
        cards("Graveyard", "GreaterOrEqual", 20),
    ] {
        assert!(lower(&exists(ALL, &c)).is_err(), "{c}");
    }
}
