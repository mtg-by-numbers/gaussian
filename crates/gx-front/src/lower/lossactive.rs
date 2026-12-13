//! `gx-front::lower::lossactive`: "whenever an opponent loses life for the
//! first time during each of their turns" (CR 102.1, 119.3, 603.2).
//!
//! The release names the loser as the intersection of "opponents of the
//! controller" and "the active player". That is the opponents' first loss of
//! life this turn ([`TriggerEvent::LosesLife`] of the controller's opponents,
//! counted once) with one more test at the event: its player is the active
//! player, `Cond::ActivePlayerIs(EventSubject)`. The caller puts that test
//! first in the body (`super::ability::triggered`). The pair appears only as
//! the players of a first-time loss of life; any other use of the active
//! player in a player set keeps its refusal.
//!
//! Design: [08-triggers.md](../../../../docs/hld/08-triggers.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::ability::trigger_event;
use super::{Refusal, args, kind, shape};
use crate::json::Value;
use gx_ir::ability::TriggerEvent;
use gx_ir::effect::Effect;
use gx_ir::filter::{PlayerRef, PlayerSet};
use gx_ir::flow::Cond;

/// The member `k` of `v`, or null.
fn field<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

/// Whether `p` is exactly the opponents of the controller together with the
/// active player, in either order.
fn opponents_and_active(p: &Value) -> bool {
    if kind(p) != Some("Intersection") {
        return false;
    }
    let is_opponents =
        |x: &Value| kind(x) == Some("OpponentsOf") && kind(args(x)) == Some("AbilityController");
    let is_active = |x: &Value| kind(x) == Some("One") && kind(args(x)) == Some("Active");
    match args(p).arr().unwrap_or(&[]) {
        [a, b] => (is_opponents(a) && is_active(b)) || (is_active(a) && is_opponents(b)),
        _ => false,
    }
}

/// The event of `v` when it is the first loss of life of "an opponent who is
/// the active player" (`{"FirstEachTurn": {"Player": ...}}`), as the
/// opponents' first loss; `None` for any other event.
pub fn first_loss(v: &Value) -> Option<TriggerEvent> {
    let e = v.get("FirstEachTurn")?.get("Player")?;
    let ok = field(e, "event").str() == Some("LosesLife")
        && super::null(e.get("objects"))
        && opponents_and_active(field(e, "players"));
    ok.then(|| {
        TriggerEvent::NthEachTurn(
            Box::new(TriggerEvent::LosesLife(PlayerSet::Opponents(
                PlayerRef::You,
            ))),
            1,
        )
    })
}

/// Whether kind `k` of ability `a` is the active player of that pair: the one
/// place `PlayerRef::Active` lowers, a triggered ability whose event is the
/// opponents' first loss of life of the turn ([`first_loss`]).
pub fn exempt(a: &Value, k: &str) -> bool {
    k == "PlayerRef::Active"
        && kind(a) == Some("Triggered")
        && first_loss(field(args(a), "event")).is_some()
}

/// The event and leading effect of a triggered ability on `ev`: for the
/// opponents' first loss in their own turn, that event and the active-player
/// test of the event's player (CR 603.4, 102.1) in front of the body; for any
/// other event, `ev` lowered as it is with the `lead` effect the caller has.
pub fn event(ev: &Value, lead: Option<Effect>) -> Result<(TriggerEvent, Option<Effect>), Refusal> {
    let Some(e) = first_loss(ev) else {
        return Ok((trigger_event(ev)?, lead));
    };
    if lead.is_some() {
        return Err(shape("filtered event with an intervening if"));
    }
    Ok((
        e,
        Some(Effect::Intervening(Cond::OnEvent(Box::new(
            Cond::ActivePlayerIs(PlayerRef::EventSubject),
        )))),
    ))
}
