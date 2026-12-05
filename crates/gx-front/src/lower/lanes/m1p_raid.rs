//! `gx-front::lower::lanes::m1p_raid`: the M1P-5b lane's lowering, its
//! trigger half. "Whenever you attack" (CR 508.3d: it triggers when its
//! controller declares one or more attackers, once for the declaration)
//! lowers to [`TriggerEvent::AttacksWith`] with any attacker and a minimum of
//! one, the counted declaration `m1_z14` lowers for "whenever you attack with
//! one or more Elves". The release spells it `Player { event: Attacks,
//! objects: null, players }`; objects set, or players that do not lower,
//! refuse by shape. The kind `PlayerEvent::Attacks` is exempted only inside
//! an ability in which every use of it is that trigger event ([`exempt`]):
//! the raid condition ("if you attacked this turn", an `EventHistory` of the
//! same event) is not built and keeps the kind's refusal.

use super::{Answer, Hooks};
use crate::json::Value;
use crate::lower::filter::player_set;
use crate::lower::{Refusal, args, kind, shape};
use gx_ir::ability::TriggerEvent;
use gx_ir::filter::{Filter, PlayerSet};

/// The parser kinds this lane lowers (joined to `lower::lowered`): none; the
/// one it needs is [`exempt`]ed inside the trigger shape.
pub const KINDS: &[&str] = &[];

/// This lane's hooks: the player's attack as a trigger event, and the census
/// exemption.
pub const HOOKS: Hooks = Hooks {
    trigger_event: Some(event),
    exempt: Some(exempt),
    ..Hooks::NONE
};

/// The member `k` of object `v`, null when absent.
fn at<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

/// The `Player` event spec of an attack, if `v` is one.
fn player_attacks(v: &Value) -> Option<&Value> {
    v.get("Player")
        .filter(|p| at(p, "event").str() == Some("Attacks"))
}

/// `{"Player": {"event": "Attacks", ..}}`: this lane's event.
fn event(v: &Value) -> Answer<TriggerEvent> {
    player_attacks(v).map(attacks)
}

/// "Whenever [players] attack" (CR 508.3d): the declaration of one or more
/// attackers by a player of `players`, any attacking creature counted
/// (CR 508.1a).
fn attacks(p: &Value) -> Result<TriggerEvent, Refusal> {
    if !at(p, "objects").is_null() {
        return Err(shape("player attacks objects"));
    }
    // Test-only wrong lowerings (docs/hld/16-scenarios.md, "Oracle faces").
    if crate::toggle::on("player-attacks-per-attacker") {
        return Ok(TriggerEvent::Attacks(Filter::Any));
    }
    let players = if crate::toggle::on("player-attacks-any-player") {
        PlayerSet::All
    } else {
        player_set(at(p, "players"))?
    };
    Ok(TriggerEvent::AttacksWith {
        players,
        attackers: Filter::Any,
        min: 1,
    })
}

/// Counts in `v`: `[uses of the player's attack event, uses that are a
/// triggered ability's own event]`.
fn tally(v: &Value, n: &mut [u32; 2]) {
    if let Some(items) = v.arr() {
        items.iter().for_each(|x| tally(x, n));
    }
    let Some(members) = v.obj() else {
        return;
    };
    if kind(v) == Some("Triggered") && player_attacks(at(args(v), "event")).is_some() {
        n[1] += 1;
    }
    for (k, x) in members {
        if k == "Player" && at(x, "event").str() == Some("Attacks") {
            n[0] += 1;
        }
        tally(x, n);
    }
}

/// Whether `k` is the player's attack event and every use of it in ability
/// `a` is a triggered ability's event (CR 508.3d), never a history read.
fn exempt(a: &Value, k: &str) -> bool {
    if k != "PlayerEvent::Attacks" {
        return false;
    }
    let mut n = [0; 2];
    tally(a, &mut n);
    n[0] > 0 && n[0] == n[1]
}
