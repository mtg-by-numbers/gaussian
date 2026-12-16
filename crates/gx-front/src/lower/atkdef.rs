//! `gx-front::lower::atkdef`: the attack-event lowering family: a creature
//! attacks a defending player or a planeswalker (CR 508.3a, 603.2).
//!
//! A trigger on a creature attacking you, or you or a planeswalker you
//! control, lowers to [`TriggerEvent::AttacksDefender`]: the
//! `Attack` event spec's `attackers` filter, `by` null (no test on the
//! attacking player) and `defenders` the ability's own controller, alone or
//! with the planeswalkers that player controls. Every other shape refuses:
//! another `by` (`shape:attack by`), another defaulter set
//! (`shape:attack defenders`) and an unread key (`shape:attack key`).
//!
//! The body of such a trigger is lowered through [`super::evsubj`], so that
//! "its controller" — `PlayerRef::ControllerOf(EventSubject)`, of the one
//! attacking creature the event names — lowers to
//! `PlayerRef::ControllerOf(ObjRef::EventSubject)` and resolves the creature's
//! controller at resolution time, or its last-known controller if it departed
//! (CR 508.3a, 608.2h).
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::filter::{filter, player_set};
use super::{Refusal, args, kind, shape};
use crate::json::Value;
use core::cell::Cell;
use gx_ir::ability::TriggerEvent;
use gx_ir::filter::{ObjRef, PlayerRef, PlayerSet};
use gx_ir::flow::Cond;

/// The parser kinds this family lowers (joined to `super::lowered`). The two
/// `AttackDefenders` kinds of a `CombatCost` are the `rule` family's; here
/// they are read in the event position.
pub const KINDS: &[&str] = &["EventSpec::Attack"];

/// Bumped whenever this family's lowering changes (`super::families::key`).
pub const VERSION: &str = "atkdef/5";

/// The keys an `Attack` event reads; any other non-inert key refuses
/// (`shape:attack key`).
const KEYS: [&str; 3] = ["attackers", "by", "defenders"];

std::thread_local! {
    /// Whether the ability being lowered is a batched attack-defender trigger
    /// (CR 508.3a, 603.2c): read only by `ControllerOf(EventSubject)`.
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

/// Runs `f`, the lowering of a batched attack-defender trigger's body, with
/// `ControllerOf(EventSubject)` lowered as [`PlayerRef::ActivePlayer`]
/// ([`reads_event_subject`]). Single-creature `AttacksDefender` triggers go
/// through [`super::evsubj`] instead so controller is read at resolution time
/// (CR 608.2h).
pub fn body<T>(event: &TriggerEvent, f: impl FnOnce() -> T) -> T {
    let on = matches!(
        event,
        TriggerEvent::Batch(inner) if matches!(**inner, TriggerEvent::AttacksDefender { .. })
    );
    let _guard = InBodyGuard(IN_BODY.with(|c| c.replace(on)));
    f()
}

/// Whether the body being lowered is a batched attack-defender trigger's, so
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

/// The source's own attack at "a player with the most life" (CR 702.105a,
/// 508.1): `Attacks(this)`; the caller adds dethrone's leading test of the
/// defender when the attack is declared (`flow::Cond::DefenderHasMostLife`).
/// `None` for any other event, including that player set around any other
/// attackers or a test on the attacking player.
pub fn most_life(v: &Value) -> Option<TriggerEvent> {
    let a = v.get("Attack")?;
    let ok = super::null(a.get("by"))
        && matches!(field(a, "defenders").obj(), Some([(k, s)]) if k == "Players" && super::mostlife::is_most_life(s))
        && filter(field(a, "attackers")).ok()?
            == gx_ir::filter::Filter::SameObject(gx_ir::filter::ObjRef::Source);
    ok.then_some(TriggerEvent::Attacks(gx_ir::filter::Filter::SameObject(
        gx_ir::filter::ObjRef::Source,
    )))
}

/// The source's own attack at a player matching a count condition (CR 508.3a,
/// 508.1b, 506.2, 603.2): `Attacks(this)` with [`Cond::DefenderCount`] tested
/// when the attack is declared. `None` for any other attackers, a non-null
/// `by`, a planeswalker defender set, or an unread key.
pub fn defender_count(v: &Value) -> Option<(TriggerEvent, Cond)> {
    let a = v.get("Attack")?;
    if a.obj()
        .unwrap_or(&[])
        .iter()
        .any(|(k, x)| !KEYS.contains(&k.as_str()) && !super::statics::is_inert(x))
    {
        return None;
    }
    if !super::null(a.get("by")) {
        return None;
    }
    let Some([(k, s)]) = field(a, "defenders").obj() else {
        return None;
    };
    if k != "Players" || kind(s) != Some("Matching") {
        return None;
    }
    let src = gx_ir::filter::Filter::SameObject(gx_ir::filter::ObjRef::Source);
    if filter(field(a, "attackers")).ok()? != src {
        return None;
    }
    let sa = args(s);
    let (f, op, n) =
        super::lanes::m1_l17::bound_player_count(field(sa, "binding"), field(sa, "condition"))
            .ok()??;
    Some((TriggerEvent::Attacks(src), Cond::DefenderCount(f, op, n)))
}

/// An attack event of the source at a player satisfying a declaration-time
/// condition: [`most_life`] or [`defender_count`].
pub fn defender_cond(v: &Value) -> Option<(TriggerEvent, Cond)> {
    most_life(v)
        .map(|e| (e, Cond::DefenderHasMostLife))
        .or_else(|| defender_count(v))
}

/// One `Attack` event (CR 508.3a): `attackers`, `by: null` and defenders
/// "you" or "you or a planeswalker you control".
fn attack(a: &Value) -> Result<TriggerEvent, Refusal> {
    for (k, x) in a.obj().unwrap_or(&[]) {
        if !KEYS.contains(&k.as_str()) && !super::statics::is_inert(x) {
            return Err(shape("attack key"));
        }
    }
    // CR 508.3a, 303.4, 701.3a: "a creature attacks enchanted player", any
    // player's creature at the player the source Aura is attached to.
    if let Some([(k, set)]) = field(a, "defenders").obj()
        && k == "Players"
        && player_set(set)
            .is_ok_and(|p| p == PlayerSet::One(PlayerRef::EnchantedBy(ObjRef::Source)))
    {
        if !(super::null(a.get("by")) || kind(field(a, "by")) == Some("All")) {
            return Err(shape("attack by"));
        }
        return Ok(TriggerEvent::AttacksEnchanted {
            attackers: filter(field(a, "attackers"))?,
        });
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
