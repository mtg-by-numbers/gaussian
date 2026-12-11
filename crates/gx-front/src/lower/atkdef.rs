//! `gx-front::lower::atkdef`: the attack-event lowering family: a creature
//! attacks a defending player or a planeswalker (CR 508.3a, 603.2).
//!
//! "Whenever a creature attacks you" and "whenever a creature attacks you or a
//! planeswalker you control" lower to [`TriggerEvent::AttacksDefender`]: the
//! `Attack` event spec's `attackers` filter, `by` null (no test on the
//! attacking player) and `defenders` the ability's own controller, alone or
//! with the planeswalkers that player controls. Every other shape refuses:
//! another `by` (`shape:attack by`), another defaulter set
//! (`shape:attack defenders`) and an unread key (`shape:attack key`).
//!
//! The body of such a trigger is lowered with [`body`], so that "its
//! controller" — `PlayerRef::ControllerOf(EventSubject)`, of the one object the
//! event names — lowers to [`PlayerRef::ActivePlayer`] (CR 102.1, 508.1a: only
//! the active player declares attackers). Anywhere else `ControllerOf` of the
//! event's object keeps its kind refusal.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::filter::{filter, player_set};
use super::{Refusal, shape};
use crate::json::Value;
use core::cell::Cell;
use gx_ir::ability::TriggerEvent;
use gx_ir::filter::{PlayerRef, PlayerSet};

/// The parser kinds this family lowers (joined to `super::lowered`). The two
/// `AttackDefenders` kinds of a `CombatCost` are the `rule` family's; here
/// they are read in the event position.
pub const KINDS: &[&str] = &["EventSpec::Attack"];

/// Bumped whenever this family's lowering changes (`super::families::key`).
pub const VERSION: &str = "atkdef/1";

/// The keys an `Attack` event reads; any other non-inert key refuses
/// (`shape:attack key`).
const KEYS: [&str; 3] = ["attackers", "by", "defenders"];

std::thread_local! {
    /// Whether the ability being lowered hears a creature attack its
    /// controller (CR 508.3a): read only by `ControllerOf(EventSubject)`.
    static IN_BODY: Cell<bool> = const { Cell::new(false) };
}

/// Restores the previous [`IN_BODY`] flag when dropped, so an early `?` return
/// cannot leave it set for the next ability.
struct InBodyGuard(bool);

impl Drop for InBodyGuard {
    fn drop(&mut self) {
        IN_BODY.with(|c| c.set(self.0));
    }
}

/// Runs `f`, the lowering of an attack trigger's body, with
/// `ControllerOf(EventSubject)` lowered when `event` names a defender
/// ([`reads_event_subject`]).
pub fn body<T>(event: &TriggerEvent, f: impl FnOnce() -> T) -> T {
    let on = match event {
        TriggerEvent::AttacksDefender { .. } => true,
        TriggerEvent::Batch(inner) => matches!(**inner, TriggerEvent::AttacksDefender { .. }),
        _ => false,
    };
    let _guard = InBodyGuard(IN_BODY.with(|c| c.replace(on)));
    f()
}

/// Whether the body being lowered is an attack trigger's, so
/// `ControllerOf(EventSubject)` is the attacking player
/// ([`PlayerRef::ActivePlayer`]).
pub fn reads_event_subject() -> bool {
    IN_BODY.with(Cell::get)
}

/// The event an `EventSpec` `v` of kind `Attack` lowers to, or `None` for
/// today's `EventSpec::Attack` refusal (`super::ability::trigger_event`).
pub fn event(v: &Value) -> Option<Result<TriggerEvent, Refusal>> {
    Some(attack(v.get("Attack")?))
}

/// One `Attack` event (CR 508.3a): `attackers`, `by: null` and defenders
/// "you" or "you or a planeswalker you control".
fn attack(a: &Value) -> Result<TriggerEvent, Refusal> {
    for (k, x) in a.obj().unwrap_or(&[]) {
        if !KEYS.contains(&k.as_str()) && !super::statics::is_inert(x) {
            return Err(shape("attack key"));
        }
    }
    // A test on the attacking player is another event ("a [player] attacks").
    if !super::null(a.get("by")) {
        return Err(shape("attack by"));
    }
    let walkers = match field(a, "defenders").obj() {
        Some([(k, set)]) if k == "Players" || k == "PlayersAndPlaneswalkers" => {
            if player_set(set)? != PlayerSet::One(PlayerRef::You) {
                return Err(shape("attack defenders"));
            }
            k == "PlayersAndPlaneswalkers"
        }
        _ => return Err(shape("attack defenders")),
    };
    Ok(TriggerEvent::AttacksDefender {
        attackers: filter(field(a, "attackers"))?,
        walkers,
    })
}

/// The member `k` of `v`, or null.
fn field<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}
