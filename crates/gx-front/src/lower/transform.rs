//! `gx-front::lower::transform`: "whenever this transforms" and "transformed", and the other
//! states of a permanent. The action itself is a row of `lower::keyword_act::each`.
//!
//! CR 701.27a: to transform a permanent is to turn it over to its other face.
//! CR 712.6: the two faces are separate sets of characteristics.
//! "Transformed" lowers to [`Filter::Transformed`] (the permanent's back face is up, CR 701.27a); "enters
//! transformed" (`BattlefieldState`) stays refused.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md).

use super::{args, kind};
use crate::json::Value;
use gx_ir::effect::Counter;
use gx_ir::filter::{
    Arrival, CombatHistory, Designation, Filter, KeywordFamily, ObjRef, Prop, TurnFact, Zone,
};
use gx_ir::value::{Cmp, Value as Num};

/// The filter an `ObjectFilter::State` atom `v` lowers to, or `None` for any
/// other state (a permanent whose back face is up, CR 701.27a; face down,
/// CR 708.2, 406.3; equipped, CR 301.5; enchanted, CR 303.4).
pub fn state(v: &Value) -> Option<Filter> {
    let marked = |d| Some(Filter::Designated(d));
    match args(v).str() {
        // fam-state-condition
        Some("Monstrous") => marked(Designation::Monstrous),
        Some("Renowned") => marked(Designation::Renowned),
        Some("Suspected") => marked(Designation::Suspected),
        Some("Prepared") => marked(Designation::Prepared),
        // CR 702.33d: an optional cost was paid, and what the face offers is a kicker; no face
        // that has another such option beside a kicker lowers.
        Some("Kicked") => Some(Filter::AllOf(vec![
            Filter::Designated(Designation::PaidOption),
            Filter::HasFamily(KeywordFamily::Kicker),
        ])),
        Some("Blocked") => Some(Filter::Blocked),
        Some("BlockedThisTurn") => Some(Filter::CombatHistory(CombatHistory::BLOCKED_THIS_TURN)),
        // CR 302.6: known of the player whose turn it is.
        Some("ControlledSinceTurnBegan") if super::evsubj::of_active_player() => {
            Some(Filter::ThisTurn(TurnFact::ControlledSinceItBegan))
        }
        Some("Nameless") => Some(Filter::Nameless),
        Some("Goaded") => Some(Filter::Goaded),
        // CR 506.5: the only one of its kind.
        Some("AttackingAlone") => Some(Filter::AllOf(vec![Filter::Attacking, Filter::Alone])),
        Some("BlockingAlone") => Some(Filter::AllOf(vec![Filter::Blocking, Filter::Alone])),
        Some("PowerBelowToughness") => Some(Filter::PowerVsToughness(Cmp::Lt)),
        Some("PowerEqualsToughness") => Some(Filter::PowerVsToughness(Cmp::Eq)),
        // CR 208.4b.
        Some("PowerAboveBase") => Some(Filter::BaseSize(Prop::Power, Cmp::Gt, None)),
        Some("PowerDiffersFromBase") => Some(Filter::BaseSize(Prop::Power, Cmp::Ne, None)),
        Some("HasX") => Some(Filter::HasFamily(KeywordFamily::HasX)),
        // CR 113.1a: any text at all is an ability, one a basic land type gives too.
        Some("NoAbilities") => Some(Filter::Not(Box::new(Filter::HasFamily(
            KeywordFamily::AnyAbility,
        )))),
        Some("DoubleFaced") => Some(Filter::HasFamily(KeywordFamily::DoubleFaced)),
        Some("HasAdventure") => Some(Filter::HasFamily(KeywordFamily::Adventure)),
        // CR 702.62b: in exile, with suspend and with a time counter.
        Some("Suspended") => Some(Filter::AllOf(vec![
            Filter::Zone(Zone::Exile),
            Filter::HasFamily(KeywordFamily::Suspend),
            Filter::Counters {
                kind: Counter::Time,
                cmp: Cmp::Ge,
                value: Num::Fixed(1),
            },
        ])),
        Some("Transformed") => Some(Filter::Transformed),
        Some("FaceDown") => Some(Filter::FaceDown),
        Some("Equipped") => Some(Filter::Equipped),
        Some("Enchanted") => Some(Filter::Enchanted),
        Some("Unblocked") => Some(Filter::Unblocked),
        Some("Saddled") => Some(Filter::Designated(Designation::Saddled)),
        Some("HadToAttack") => Some(Filter::HadToAttack),
        // CR 702.95b: paired with another creature.
        Some("Paired") => Some(Filter::Paired { with_source: false }),
        _ => None,
    }
}

/// An `ObjectFilter::History` atom `v`: "was activated this turn" (CR 700.10), "was put into a
/// graveyard (from the battlefield) this turn" (CR 404.1),
/// or "that convoked it / this spell" (CR 702.51c); or an
/// `ObjectFilter::ArrivedThisTurn` atom ([`arrived`]).
pub fn history(v: &Value) -> Option<Filter> {
    let a = args(v);
    if kind(v) == Some("ArrivedThisTurn") {
        return arrived(a);
    }
    let ev = a.get("event")?;
    if ev.str() == Some("Attacked")
        && let Some(whose) = a.get("window").and_then(|w| w.get("LastTurnOf"))
    {
        return last_attack(whose);
    }
    let win = a.get("window").and_then(Value::str)?;
    if ev.str() == Some("AbilityActivated") && win == "ThisTurn" {
        return Some(Filter::ActivatedThisTurn);
    }
    // CR 700.4, 404.1: a card put into a graveyard from the battlefield, or from anywhere.
    if win == "ThisTurn" {
        match ev.str() {
            Some("DiedOrPutFromBattlefield") => {
                return Some(Filter::ArrivedThisTurn(Arrival::From(Zone::Battlefield)));
            }
            Some("PutIntoGraveyard") => return Some(Filter::ArrivedThisTurn(Arrival::Anywhere)),
            Some("Milled") => return Some(Filter::ArrivedThisTurn(Arrival::Milled)),
            // CR 702.29a: a card is cycled by discarding it.
            Some("Discarded" | "CycledOrDiscarded") => {
                return Some(Filter::ArrivedThisTurn(Arrival::Discarded));
            }
            _ => {}
        }
        // CR 120.3, 603.10a: dealt damage by this object.
        if (ev.get("DamagedBy")).is_some_and(|by| kind(by) == Some("Source")) {
            return Some(Filter::WasDealtDamageBy(ObjRef::Source));
        }
    }
    if win == "ThisGame"
        && let Some(who) = ev.get("Convoked")
    {
        let is_src = match kind(who) {
            Some("Source") => true,
            Some("EventSubject") => super::evsubj::self_enter(),
            _ => false,
        };
        if is_src {
            return Some(Filter::ConvokedSource);
        }
    }
    None
}

/// "It attacked during its controller's last turn", or during yours (CR 508.1).
fn last_attack(whose: &Value) -> Option<Filter> {
    let yours = match kind(whose)? {
        "AbilityController" => true,
        "ControllerOf" if kind(args(whose)) == Some("Candidate") => false,
        _ => return None,
    };
    Some(Filter::AttackedLastTurn { yours })
}

/// "Put into a graveyard from the battlefield / from a library / from anywhere
/// this turn" (CR 400.7, 404.1, 500.4): any other `from` is `None`, the
/// arrival code (`gx_state::facts::arrived`) folding the other zones together.
fn arrived(a: &Value) -> Option<Filter> {
    let from = a.get("from")?;
    match from.str() {
        _ if from.is_null() => Some(Filter::ArrivedThisTurn(Arrival::Anywhere)),
        Some("Battlefield") => Some(Filter::ArrivedThisTurn(Arrival::From(Zone::Battlefield))),
        Some("Library") => Some(Filter::ArrivedThisTurn(Arrival::From(Zone::Library))),
        _ => None,
    }
}
