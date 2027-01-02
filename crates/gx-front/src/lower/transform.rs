//! `gx-front::lower::transform`: "whenever this transforms" and "transformed", and the other
//! states of a permanent. The action itself is a row of `lower::keyword_act::each`.
//!
//! CR 701.27a: to transform a permanent is to turn it over to its other face.
//! CR 712.6: the two faces are separate sets of characteristics.
//! "Transformed" lowers to [`Filter::Transformed`] (the permanent's back face is up, CR 701.27a); "enters
//! transformed" (`BattlefieldState`) stays refused.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md).

use super::args;
use crate::json::Value;
use gx_ir::effect::Counter;
use gx_ir::filter::{CombatHistory, Designation, Filter, KeywordFamily, Prop, TurnFact, Zone};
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
        // CR 702.128a: the token was made by its card's own embalm ability.
        Some("Embalmed") => marked(Designation::Embalmed),
        Some("Harnessed") => marked(Designation::Harnessed),
        // CR 702.33d: an optional cost was paid, and what the face offers is a kicker; no face
        // that has another such option beside a kicker lowers.
        Some("Kicked") => Some(Filter::AllOf(vec![
            Filter::Designated(Designation::PaidOption),
            Filter::HasFamily(KeywordFamily::Kicker),
        ])),
        Some("Blocked") => Some(Filter::Blocked),
        Some("BlockedThisTurn") => Some(Filter::CombatHistory(CombatHistory::BLOCKED_THIS_TURN)),
        // CR 302.6: `status::SICK` is cleared at its controller's untap step and stays clear across
        // opponents' turns, so "controlled continuously since the beginning of your most recent
        // turn" holds unconditionally; "since the beginning of the turn" holds of the active player.
        Some("ControlledSinceMostRecentTurn") => {
            Some(Filter::ThisTurn(TurnFact::ControlledSinceItBegan))
        }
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
        // CR 700.2.
        Some("Modal") => Some(Filter::HasFamily(KeywordFamily::Modal)),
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
