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
use gx_ir::filter::{Filter, Relation, Zone};
use gx_ir::flow::Cond;
use gx_ir::players::Seats;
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
/// the lowest life total among the players in the game at most N; any other
/// comparison, or one of another set, asks each player alone (CR 608.2h).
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
    let each = |set, seats, op| {
        let Ok(Cond::SomePlayer(w)) = lower(&exists(set, &life(op, 13))) else {
            panic!("asks each player");
        };
        assert_eq!(w.seats, seats);
        let Cond::Compare(Num::Expr(e), _, Num::Fixed(13)) = &w.cond else {
            panic!("{w:?}");
        };
        assert_eq!(**e, Expr::Life(PlayerRef::Bound(w.binding)));
    };
    each(ALL, Seats::All, "GreaterOrEqual");
    each(OTHERS, Seats::Opponents, "LessOrEqual");
}

/// CR 102.2: the opponents of another player are not the controller's
/// (Oracle id 68f81fcf), and the sizes the next test accepts are never read
/// through that set: the refusal is the players.
#[test]
fn the_other_sets_and_measures_refuse() {
    let damaged = r#"{"args":{"left":{"args":{"event":{"Damage":{"grouping":"SourceRecipient","kind":"Any","recipients":{"Players":{"args":{"args":0,"kind":"Bound"},"kind":"One"}},"source_kind":"Any","sources":{"kind":"Any"},"subject":"Recipient"}},"measure":"TotalAmount","window":"ThisTurn"},"kind":"EventHistory"},"test":{"args":{"comparison":"GreaterOrEqual","value":{"args":1,"kind":"Constant"}},"kind":"Compare"}},"kind":"Compare"}"#;
    let e = lower(&exists(OF_ANOTHER, damaged)).unwrap_err();
    assert!(e.contains("player set OpponentsOf"), "{e}");
    assert!(lower(&exists(OPPONENTS, damaged)).is_ok());
    let e = lower(&exists(OF_ANOTHER, &cards("Hand", "LessOrEqual", 1))).unwrap_err();
    assert!(e.contains("player set OpponentsOf"), "{e}");
}

/// A count of the bound player's permanents of `ty` (a card type), compared with `n`.
fn permanents(ty: &str, cmp: &str, n: i32) -> String {
    format!(
        r#"{{"args":{{"left":{{"args":{{"args":{{"filter":{{"args":[{{"args":"{ty}","kind":"CardType"}},{{"args":{{"args":{{"args":0,"kind":"Bound"}},"kind":"One"}},"kind":"ControlledBy"}}],"kind":"AllOf"}},"kind":"Permanent","scope":{{"Shared":"Battlefield"}}}},"kind":"Zone"}},"kind":"CountObjects"}},"test":{{"args":{{"comparison":"{cmp}","value":{{"args":{n},"kind":"Constant"}}}},"kind":"Compare"}}}},"kind":"Compare"}}"#
    )
}

/// The filter of one opponent's count the front end names: the zone, then
/// what it holds, then whose it is (the engine reads each seat as "you").
fn opp(c: Result<Cond, String>) -> (Filter, Cmp, Num) {
    match c {
        Ok(Cond::OpponentCount(f, op, n)) => (f, op, n),
        other => panic!("not an opponent's count: {other:?}"),
    }
}

/// CR 402.3, 800.4a, 102.2 (Oracle ids f290c2e4, c78783e5): one opponent's
/// hand or graveyard against a constant, at least or at most; "a player" is
/// the controller's own count or one opponent's.
#[test]
fn one_opponents_hand_or_graveyard_against_a_constant() {
    let (f, op, n) = opp(lower(&exists(OPPONENTS, &cards("Graveyard", "GreaterOrEqual", 7))));
    assert_eq!((op, n), (Cmp::Ge, Num::Fixed(7)));
    let Filter::AllOf(v) = f else { panic!("{f:?}") };
    assert!(v.contains(&Filter::Zone(Zone::Graveyard)), "{v:?}");
    assert!(v.contains(&Filter::Owner(Relation::You)), "{v:?}");
    // The other players are the opponents; every player is Any of both.
    assert_eq!(
        lower(&exists(OTHERS, &cards("Hand", "LessOrEqual", 1))),
        lower(&exists(OPPONENTS, &cards("Hand", "LessOrEqual", 1)))
    );
    let all = lower(&exists(ALL, &cards("Hand", "LessOrEqual", 1)));
    let Ok(Cond::Any(v)) = all else { panic!("not Any: {all:?}") };
    assert!(matches!(v.as_slice(), [Cond::Compare(..), Cond::OpponentCount(..)]), "{v:?}");
}

/// CR 109.1, 102.2: the permanents one opponent controls against a constant.
#[test]
fn one_opponents_permanents_against_a_constant() {
    let (f, op, n) = opp(lower(&exists(OPPONENTS, &permanents("Land", "GreaterOrEqual", 7))));
    assert_eq!((op, n), (Cmp::Ge, Num::Fixed(7)));
    assert!(format!("{f:?}").contains("Controller(You)"), "{f:?}");
}

/// CR 402.3: a hand's size is public, what is in it is not: a filter on the
/// cards of a hand refuses. A count of another zone, or against a number of the
/// controller's, asks each player alone.
#[test]
fn what_is_in_a_hand_refuses() {
    let typed = cards("Hand", "LessOrEqual", 1).replace(
        r#"{"kind":"Any"}"#,
        r#"{"args":"Creature","kind":"CardType"}"#,
    );
    let e = lower(&exists(OPPONENTS, &typed)).unwrap_err();
    assert!(e.contains("hand filter"), "{e}");
    let e = lower(&exists(ALL, &typed)).unwrap_err();
    assert!(e.contains("hand filter"), "{e}");
    // CR 401.3: how many cards a library holds is public.
    let c = cards("Library", "LessOrEqual", 1);
    assert!(matches!(lower(&exists(ALL, &c)), Ok(Cond::SomePlayer(_))));
    // CR 402.3: at least as many cards in hand as the controller, a tie counts.
    let mine = r#"{"args":{"args":{"filter":{"kind":"Any"},"kind":"Card","scope":{"Players":{"players":{"args":{"kind":"AbilityController"},"kind":"One"},"zone":"Hand"}}},"kind":"Zone"},"kind":"CountObjects"}"#;
    let tie = cards("Hand", "GreaterOrEqual", 1).replace(r#"{"args":1,"kind":"Constant"}"#, mine);
    let r = lower(&exists(OPPONENTS, &tie));
    assert!(matches!(r, Ok(Cond::SomePlayer(_))), "{r:?}");
}
