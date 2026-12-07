//! `gx-front::lower::lanes::m1_s11`: the M1S-11 lane's lowering, "exile
//! [an object] until this leaves the battlefield" (CR 610.3).
//!
//! | Parser kind | IR | CR |
//! |---|---|---|
//! | `ReturnAfter { objects: Transition(After, r), duration: WhileOnBattlefield(Source) }` | `Effect::ReturnAfter { objects: Moved(i), until: Source }` | 610.3 |
//!
//! The release states the exile as a `Move` to exile with result `r`, then a
//! `ReturnAfter` naming that move's moved objects. `m1_thisway` resolves the
//! `Transition` to the mover's effect index (an exile read only by this
//! return); this lane lowers the return. Its `WhileOnBattlefield` duration is
//! not a duration the shared lowering reads, so [`exempt`] spares it inside an
//! ability holding such a return, and nowhere else. Any other duration or
//! object refuses `shape:return after`.
//!
//! The other half of the lane, "for each opponent, up to one target ... that
//! player controls" (CR 115.1c):
//!
//! | Release shape | IR | CR |
//! |---|---|---|
//! | the last `TargetSpec` of a spell, activated or triggered ability with no modes, `count: PerPlayer { each: UpTo(Constant 1), players: OpponentsOf(AbilityController) }`, no chooser, constraints or division, the ability's only target | six `TargetKind::UpTo(base, 0)` targets (one for each opponent of up to seven seats), `Body::per_player` holding the slot of the first (0) and `TargetForm::PerPlayer` | 115.1c, 601.2c |
//! | `Targets(s)` of that word | `ObjSet::Union` of its six targets (one batch) | 608.2c |
//!
//! Each target is optional and none continues another, so a later opponent's
//! target stays open when an earlier one is left unchosen; `gx-compile` adds
//! the test that target `j` is controlled by the `j`th opponent in seat
//! order. Any other count, players or position keeps `shape:cost count`.
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use super::super::filter::set;
use super::{Answer, Hooks};
use crate::json::Value;
use crate::lower::{args, kind, shape};
use super::m1_t4::{Map, body_mut, field_mut, inner, mark, rewrite};
use gx_ir::ability::Ability;
use gx_ir::effect::{Effect, TargetForm};
use gx_ir::filter::{ObjRef, ObjSet, PlayerRef, PlayerSet};

/// The parser kinds this lane lowers (joined to `lower::lowered`).
pub const KINDS: &[&str] = &["Operation::ReturnAfter", "Count::PerPlayer"];

/// The targets of one per-opponent word: the opponents of up to seven seats
/// (a union's batch needs two of the eight registers beside its targets).
const SEATS: usize = 6;

/// This lane's hooks: each set hook is asked before the shared lowering,
/// and its `None` leaves today's lowering and refusal.
pub const HOOKS: Hooks = Hooks {
    ability: Some(ability),
    effect: Some(effect),
    exempt: Some(exempt),
    ..Hooks::NONE
};

/// Whether `d` is `WhileOnBattlefield(Source)`: "until this leaves the
/// battlefield" (CR 610.3).
fn while_source(d: &Value) -> bool {
    d.get("WhileOnBattlefield")
        .is_some_and(|w| kind(w) == Some("Source"))
}

/// `ReturnAfter` until the source leaves the battlefield, of the objects an
/// earlier exile moved; `None` for every other operation.
fn effect(k: &str, a: &Value) -> Answer<Effect> {
    if k != "ReturnAfter" {
        return None;
    }
    if !while_source(a.get("duration").unwrap_or(&Value::Null)) {
        return Some(Err(shape("return after")));
    }
    Some(match set(a.get("objects").unwrap_or(&Value::Null)) {
        Ok(objects @ ObjSet::Moved(_)) => Ok(Effect::ReturnAfter {
            objects,
            until: ObjRef::Source,
        }),
        Ok(_) => Err(shape("return after")),
        Err(e) => Err(e),
    })
}

/// `Duration::WhileOnBattlefield` inside an ability that holds a return until
/// its source leaves (CR 610.3): the return reads it.
fn exempt(a: &Value, k: &str) -> bool {
    k == "Duration::WhileOnBattlefield" && holds_return(a)
}

/// Whether `v` holds a `ReturnAfter` operation whose duration is
/// `WhileOnBattlefield(Source)`.
fn holds_return(v: &Value) -> bool {
    match v {
        Value::Obj(m) => {
            (kind(v) == Some("ReturnAfter")
                && while_source(args(v).get("duration").unwrap_or(&Value::Null)))
                || m.iter().any(|(_, x)| holds_return(x))
        }
        Value::Arr(xs) => xs.iter().any(holds_return),
        _ => false,
    }
}

/// Whether spec `t` is "for each opponent, up to one target ..." with
/// nothing else on it (module table).
fn per_opponent(t: &Value) -> bool {
    let plain = |k: &str| t.get(k).is_none_or(|v| v.is_null() || v.arr() == Some(&[]));
    let Some(c) = t.get("count").and_then(|c| c.get("PerPlayer")) else {
        return false;
    };
    let one = c.get("each").and_then(|e| e.get("UpTo")).is_some_and(|u| {
        kind(u) == Some("Constant") && args(u).int() == Some(1)
    });
    let opponents = c.get("players").is_some_and(|p| {
        kind(p) == Some("OpponentsOf") && kind(args(p)) == Some("AbilityController")
    });
    one && opponents && plain("chooser") && plain("constraints") && plain("distribute")
}

/// A spell, activated or triggered ability whose last target is the
/// per-opponent word (module table): its targets spread one for each seat,
/// lowered by the shared lowering, then marked as the word.
fn ability(a: &Value) -> Answer<Ability> {
    let mut out = a.clone();
    let x = inner(&mut out)?;
    if !matches!(
        x.get("kind").and_then(Value::str),
        Some("Spell" | "Activated" | "Triggered")
    ) {
        return None;
    }
    let args = field_mut(x, "args")?;
    let ann = args.get("announcement")?;
    let specs = ann.get("targets")?.arr()?.to_vec();
    let (last, rest) = specs.split_last()?;
    if !per_opponent(last) {
        return None;
    }
    if !ann.get("modes").is_none_or(Value::is_null) || !rest.is_empty() {
        return Some(Err(shape("cost count")));
    }
    let at = rest.len();
    let mut targets = rest.to_vec();
    for j in 0..SEATS {
        let mut t = last.clone();
        *field_mut(&mut t, "count")? = Value::Null;
        *field_mut(&mut t, "slot")? = Value::Int((at + j) as i64);
        targets.push(t);
    }
    let map = Map {
        start: (0..=at as i64).collect(),
        count: (0..at).map(|_| 1).chain([SEATS as i64]).collect(),
    };
    let Value::Obj(fields) = args else {
        return None;
    };
    for (key, v) in fields.iter_mut() {
        if key == "announcement" {
            *field_mut(v, "targets")? = Value::Arr(core::mem::take(&mut targets));
        } else {
            rewrite(v, &map);
        }
    }
    Some(super::super::ability::ability(&out).and_then(|mut ab| {
        let body = body_mut(&mut ab).ok_or_else(|| shape("cost count"))?;
        let spec = body.targets.get(at).cloned().ok_or_else(|| shape("cost count"))?;
        let places: Vec<_> = (0..body.targets.len()).map(|i| (i >= at).then_some(0)).collect();
        mark(&mut body.targets, &places)?;
        body.per_player = Some((
            at as u8,
            TargetForm::PerPlayer {
                spec,
                players: PlayerSet::Opponents(PlayerRef::You),
                min: 0,
                max: 1,
            },
        ));
        Ok(ab)
    }))
}
