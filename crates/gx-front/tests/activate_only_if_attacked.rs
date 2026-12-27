//! Lowering an activation condition on this turn's attacks (`limits.condition`,
//! CR 602.5b, 508.1a): "you attacked this turn" and "you attacked with N or
//! more creatures this turn" are `ActCond::TurnHistory` of `History::Attacked`
//! for the activator, at least 1 or N. And "activate only if this card is in
//! your graveyard" (CR 113.6b) is a graveyard scope with no condition. The
//! samples are written by hand in the parser's shape: no card text.

gx_alloc::install!();

use gx_front::ir::ability::{Ability, ActCond, Limits};
use gx_front::ir::arith::{History, WatchEdge};
use gx_front::ir::filter::{CardType, Filter, PlayerRef, PlayerSet};
use gx_front::ir::scoped::ScopeZone;
use gx_front::ir::value::Cmp;
use gx_front::json::{Value as J, parse};
use gx_front::lower::ability;

fn json(s: &str) -> J {
    parse(s.as_bytes()).expect("sample JSON parses")
}

/// The body of "gain 1 life": one Effect instruction.
const BODY: &str = r#"{"instructions":[{"kind":"Effect","args":{"operation":{"kind":"GainLife","args":{"players":{"kind":"One","args":{"kind":"AbilityController"}},"amount":{"kind":"Constant","args":1}}}}}]}"#;

const ONE_MANA: &str = r#"{"parts":[{"Mana":[{"Generic":1}]}]}"#;

/// One activated ability costing `cost` whose limits carry `condition`,
/// activated by its controller (`activators` null) or by any player.
fn activated(cost: &str, condition: &str, any_player: bool) -> J {
    json(&activated_text(cost, condition, any_player))
}

fn activated_text(cost: &str, condition: &str, any_player: bool) -> String {
    let who = if any_player {
        r#"{"kind":"All"}"#
    } else {
        "null"
    };
    format!(
        r#"{{"kind":"Activated","args":{{"origin":"Ordinary",
            "cost":{cost},
            "limits":{{"activators":{who},"condition":{condition},"keyword":null,"modifiers":[],"once":false,"once_each_turn":false,"sorcery":false}},
            "body":{BODY}}}}}"#
    )
}

fn lower(condition: &str) -> Result<Ability, String> {
    ability::ability(&activated(ONE_MANA, condition, false))
}

fn limits(condition: &str) -> Limits {
    match lower(condition) {
        Ok(Ability::Activated { limits, .. }) => limits,
        other => panic!("expected an activated ability, got {other:?}"),
    }
}

/// `left` compared with the constant `n` by `cmp`.
fn compare(left: &str, cmp: &str, n: i64) -> String {
    format!(
        r#"{{"kind":"Compare","args":{{"left":{left},"test":{{"kind":"Compare","args":{{"comparison":"{cmp}","value":{{"kind":"Constant","args":{n}}}}}}}}}}}"#
    )
}

/// The history of `event` over `window`, counted by `measure`.
fn history(event: &str, measure: &str, window: &str) -> String {
    format!(
        r#"{{"kind":"EventHistory","args":{{"event":{event},"measure":"{measure}","window":"{window}"}}}}"#
    )
}

const YOU: &str = r#"{"kind":"One","args":{"kind":"AbilityController"}}"#;

/// The player `who` declared attackers.
fn player_attacks(who: &str) -> String {
    format!(r#"{{"Player":{{"event":"Attacks","objects":null,"players":{who}}}}}"#)
}

/// Creatures passing `objects` attacked.
fn objects_attack(objects: &str) -> String {
    format!(r#"{{"Object":{{"event":"Attacks","objects":{objects}}}}}"#)
}

const YOUR_CREATURES: &str = r#"{"kind":"AllOf","args":[{"kind":"CardType","args":"Creature"},{"kind":"ControlledBy","args":{"kind":"One","args":{"kind":"AbilityController"}}}]}"#;

fn attacked(n: u8) -> Option<ActCond> {
    Some(ActCond::TurnHistory {
        who: PlayerSet::One(PlayerRef::You),
        history: History::Attacked,
        cmp: Cmp::Ge,
        n,
    })
}

#[test]
fn you_attacked_this_turn_is_one_attacker_or_more() {
    let you = history(&player_attacks(YOU), "Occurrences", "ThisTurn");
    assert_eq!(limits(&compare(&you, "GreaterOrEqual", 1)).cond, attacked(1));
    // "More than none" is the same count, kept as it is written.
    let more = ActCond::TurnHistory {
        who: PlayerSet::One(PlayerRef::You),
        history: History::Attacked,
        cmp: Cmp::Gt,
        n: 0,
    };
    assert_eq!(limits(&compare(&you, "Greater", 0)).cond, Some(more));
}

#[test]
fn you_attacked_with_n_creatures_is_n_attackers_or_more() {
    let yours = history(&objects_attack(YOUR_CREATURES), "Occurrences", "ThisTurn");
    assert_eq!(limits(&compare(&yours, "GreaterOrEqual", 2)).cond, attacked(2));
    assert_eq!(limits(&compare(&yours, "GreaterOrEqual", 3)).cond, attacked(3));
}

#[test]
fn another_attack_history_refuses() {
    let refused = |c: &str, why: &str| assert_eq!(lower(c).err().as_deref(), Some(why), "{c}");
    let you = history(&player_attacks(YOU), "Occurrences", "ThisTurn");
    // CR 508.1a: "attacked twice" is not two attackers; "didn't attack" is no attacker.
    refused(&compare(&you, "GreaterOrEqual", 2), "shape:attack count");
    refused(&compare(&you, "Equal", 1), "shape:attack count");
    let counted = |who, cmp, n| {
        Some(ActCond::TurnHistory {
            who,
            history: History::Attacked,
            cmp,
            n,
        })
    };
    let me = PlayerSet::One(PlayerRef::You);
    assert_eq!(limits(&compare(&you, "Less", 1)).cond, counted(me, Cmp::Lt, 1));
    let yours = history(&objects_attack(YOUR_CREATURES), "Occurrences", "ThisTurn");
    assert_eq!(limits(&compare(&yours, "Equal", 2)).cond, counted(me, Cmp::Eq, 2));
    // Another window.
    let combat = history(&objects_attack(YOUR_CREATURES), "Occurrences", "ThisCombat");
    refused(&compare(&combat, "GreaterOrEqual", 2), "shape:attack count window");
    // Creatures of no named player: every player's attackers.
    let any = history(
        &objects_attack(r#"{"kind":"CardType","args":"Creature"}"#),
        "Occurrences",
        "ThisTurn",
    );
    let every = ActCond::Watched {
        who: PlayerSet::All,
        edge: WatchEdge::Attacked,
        filter: Box::new(Filter::Type(CardType::Creature)),
        cmp: Cmp::Ge,
        n: 2,
    };
    assert_eq!(limits(&compare(&any, "GreaterOrEqual", 2)).cond, Some(every));
    // Any player activating it: the tally read is the controller's.
    let one = compare(&you, "GreaterOrEqual", 1);
    let any_player = ability::ability(&activated(ONE_MANA, &one, true));
    assert_eq!(
        any_player.err().as_deref(),
        Some("shape:activation limits")
    );
}

/// "This card is in `zone` of `who`": the source in that zone.
fn source_in(zone: &str, who: &str) -> String {
    format!(
        r#"{{"kind":"ObjectMatches","args":{{"object":{{"kind":"Source"}},"filter":{{"kind":"InZone","args":{{"Players":{{"players":{who},"zone":"{zone}"}}}}}}}}}}"#
    )
}

#[test]
fn in_your_graveyard_is_a_graveyard_scope_without_the_condition() {
    match lower(&source_in("Graveyard", YOU)) {
        Ok(Ability::Scoped(s)) => {
            assert_eq!(s.zone, ScopeZone::Graveyard);
            assert!(!s.cycling);
            match &s.ability {
                Ability::Activated { limits, .. } => assert_eq!(*limits, Limits::default()),
                other => panic!("expected an activated ability, got {other:?}"),
            }
        }
        other => panic!("expected a graveyard scope, got {other:?}"),
    }
}

#[test]
fn in_your_graveyard_inside_a_graveyard_scope_is_one_scope() {
    let inner = activated_text(ONE_MANA, &source_in("Graveyard", YOU), false);
    let scoped = json(&format!(
        r#"{{"kind":"Scoped","args":{{"ability":{inner},"condition":null,"zones":["Graveyard"]}}}}"#
    ));
    match ability::ability(&scoped) {
        Ok(Ability::Scoped(s)) => {
            assert_eq!(s.zone, ScopeZone::Graveyard);
            assert!(matches!(&s.ability, Ability::Activated { limits, .. } if limits.cond.is_none()));
        }
        other => panic!("expected one graveyard scope, got {other:?}"),
    }
}

#[test]
fn another_zone_or_a_tap_or_any_player_keeps_a_refusal() {
    // The source in a hand, or in an opponent's graveyard: no scope.
    let opp = r#"{"kind":"Opponents","args":{"kind":"AbilityController"}}"#;
    assert!(lower(&source_in("Hand", YOU)).is_err());
    assert!(lower(&source_in("Graveyard", opp)).is_err());
    // A card in a graveyard has no tapped state (CR 113.6b).
    let tap = ability::ability(&activated(
        r#"{"parts":["TapSymbol"]}"#,
        &source_in("Graveyard", YOU),
        false,
    ));
    assert_eq!(tap.err().as_deref(), Some("shape:scoped tap"));
    let any = ability::ability(&activated(ONE_MANA, &source_in("Graveyard", YOU), true));
    assert_eq!(
        any.err().as_deref(),
        Some("shape:scoped graveyard any player")
    );
}
