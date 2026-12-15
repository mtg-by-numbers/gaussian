//! A this-turn history read as an amount (CR 119.3, 120.3a): the life one
//! target player lost, the life lost by every player, and the damage dealt to
//! the controller or to one target lower to that player's tally,
//! `Expr::TurnHistory`. Another measure, window, recipient, source or event
//! kind refuses by shape.

gx_alloc::install!();

use gx_front::json;
use gx_front::lower;
use gx_ir::arith::{Expr, History};
use gx_ir::filter::{PlayerRef, PlayerSet};
use gx_ir::value::Value as Num;

const TARGET: &str = r#"{"args":{"args":{"index":0,"slot":0},"kind":"Target"},"kind":"One"}"#;
const OPPONENTS: &str = r#"{"args":{"kind":"AbilityController"},"kind":"OpponentsOf"}"#;
const YOU: &str = r#"{"args":{"kind":"AbilityController"},"kind":"One"}"#;

/// A life event of `players` as the release spells it.
fn life(event: &str, players: &str) -> String {
    format!(
        r#"{{"args":{{"event":{{"Player":{{"event":"{event}","objects":null,"players":{players}}}}},"measure":"TotalAmount","window":"ThisTurn"}},"kind":"EventHistory"}}"#
    )
}

/// All damage dealt to `players` as the release spells it.
fn damage(players: &str) -> String {
    format!(
        r#"{{"args":{{"event":{{"Damage":{{"grouping":"SourceRecipient","kind":"Any","recipients":{{"Players":{players}}},"source_kind":"Any","sources":{{"kind":"Any"}},"subject":"Recipient"}}}},"measure":"TotalAmount","window":"ThisTurn"}},"kind":"EventHistory"}}"#
    )
}

fn lower(s: &str) -> Result<Num, String> {
    lower::filter::number(&json::parse(s.as_bytes()).expect("parses"))
}

fn tally(who: PlayerSet, h: History) -> Num {
    Num::Expr(Box::new(Expr::TurnHistory(who, h)))
}

/// CR 119.3: a target's life lost, and every player's, are tallies.
#[test]
fn life_lost_by_a_target_or_by_all_lowers_to_the_tally() {
    assert_eq!(
        lower(&life("LosesLife", TARGET)),
        Ok(tally(PlayerSet::One(PlayerRef::Target(0)), History::LifeLost))
    );
    assert_eq!(
        lower(&life("LosesLife", r#"{"kind":"All"}"#)),
        Ok(tally(PlayerSet::All, History::LifeLost))
    );
    assert_eq!(
        lower(&life("GainsLife", YOU)),
        Ok(tally(PlayerSet::One(PlayerRef::You), History::LifeGained))
    );
}

/// CR 120.3a: damage dealt to the controller or a target is `DamageTaken`.
#[test]
fn damage_dealt_to_a_player_lowers_to_the_tally() {
    for (p, r) in [(YOU, PlayerRef::You), (TARGET, PlayerRef::Target(0))] {
        assert_eq!(
            lower(&damage(p)),
            Ok(tally(PlayerSet::One(r), History::DamageTaken))
        );
    }
}

/// CR 102.2, 102.3, 119.3, 120.3a: what "your opponents" lost or were dealt is
/// every seat's tally less the controller's own.
#[test]
fn the_opponents_total_is_every_seat_less_the_controllers() {
    let every = |h| tally(PlayerSet::All, h);
    let own = |h| tally(PlayerSet::One(PlayerRef::You), h);
    let less = |h| Ok(Num::Expr(Box::new(Expr::Sub(every(h), own(h)))));
    assert_eq!(
        lower(&life("LosesLife", OPPONENTS)),
        less(History::LifeLost)
    );
    assert_eq!(
        lower(&life("GainsLife", OPPONENTS)),
        less(History::LifeGained)
    );
    assert_eq!(lower(&damage(OPPONENTS)), less(History::DamageTaken));
    // Opponents of a chosen player are not the controller's.
    let of_target = OPPONENTS.replace("AbilityController", "EventSubject");
    assert!(lower(&life("LosesLife", &of_target)).is_err());
    assert!(lower(&damage(&of_target)).is_err());
}

/// Every other measure, window, source or recipient refuses.
#[test]
fn every_other_shape_refuses() {
    let d = damage(YOU);
    for (from, to) in [
        (r#""TotalAmount""#, r#""Occurrences""#),
        (r#""ThisTurn""#, r#""ThisGame""#),
        (r#""source_kind":"Any""#, r#""source_kind":"Permanent""#),
        (r#""sources":{"kind":"Any"}"#, r#""sources":{"kind":"Source"}"#),
        (r#""Players""#, r#""Objects""#),
    ] {
        assert!(d.contains(from), "{from}");
        assert!(lower(&d.replacen(from, to, 1)).is_err(), "{to} must refuse");
    }
    let l = life("LosesLife", TARGET);
    assert!(lower(&l.replacen("TotalAmount", "Occurrences", 1)).is_err());
    assert!(lower(&l.replacen(r#""objects":null"#, r#""objects":{"kind":"Any"}"#, 1)).is_err());
    assert!(lower(&life("LosesLife", r#"{"kind":"OpponentsOf"}"#)).is_err());
}
