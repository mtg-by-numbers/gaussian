//! "Cards in graveyards can't enter the battlefield" (CR 614.17d, 614.17c):
//! the release's `CantEnter` ability, a card filter and a `from`, lowers to
//! `Repl::CantEnter`; a `from` the lane does not read keeps the refusal.

gx_alloc::install!();

use gx_front::ir::filter::{CardType, Filter, Zone};
use gx_front::json::{Value, parse};
use gx_front::lower::ability;
use gx_ir::ability::{Ability, Repl};

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

fn cant_enter(cards: &str, from: &str) -> Value {
    json(&format!(
        r#"{{"args":{{"cards":{cards},"from":{from}}},"kind":"CantEnter"}}"#
    ))
}

const CREATURE: &str = r#"{"args":"Creature","kind":"CardType"}"#;

fn players(zone: &str, who: &str) -> String {
    format!(r#"{{"Players":{{"players":{{"kind":"{who}"}},"zone":"{zone}"}}}}"#)
}

#[test]
fn a_named_zone_or_none_lowers() {
    for (from, want) in [
        ("null", None),
        (&*players("Graveyard", "All"), Some(Zone::Graveyard)),
        (&*players("Library", "All"), Some(Zone::Library)),
    ] {
        assert_eq!(
            ability::ability(&cant_enter(CREATURE, from)).expect("lowers"),
            Ability::Replacement(Repl::CantEnter {
                cards: Filter::Type(CardType::Creature),
                from: want,
            })
        );
    }
}

#[test]
fn another_zone_or_one_players_zone_stays_refused() {
    for from in [players("Hand", "All"), players("Graveyard", "You")] {
        assert!(ability::ability(&cant_enter(CREATURE, &from)).is_err());
    }
}
