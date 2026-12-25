//! `gx-front::lower::lanes::m1p_delayed`: the M1P-17 lane's lowering (CR
//! 603.7, 603.7a, 610.3, 400.7).
//!
//! "Exile target creature. Return it to the battlefield under its owner's
//! control at the beginning of the next end step" is two instructions of the
//! release: a `Move` to exile with result `r`, then a `CreateDelayedTrigger`
//! starting at once, on the beginning of any player's end step, whose one
//! instruction moves the `Transition` of `r` from exile to the battlefield
//! under its owner's control.
//!
//! The pair lowers to the exile and one `Effect::ReturnAtNextEndStep { set:
//! Moved(i), under_owner: true }`, `i` the exile's effect index (CR 603.7a,
//! 610.3). The `ability` hook rewrites the delayed instruction into the lane's
//! own operation kind `ReturnNextEnd` carrying `i` (found as `m1_thisway` finds
//! a mover); the `effect` hook lowers that. A delayed trigger of any other
//! start, expiry, intervening if, event (an upkeep, "your next end step"),
//! body, arrival (tapped, counters, states, another controller) or controller,
//! one that names no earlier exile of its own body, and one nested in a
//! conditional, a choice or a modal body refuses `shape:delayed return`.
//!
//! A delayed body that acts on one object only, the one a move of a target
//! made (`Result`), or the new object the creating trigger's subject became
//! (`EventDestination`, `Query` of it; the source's own death reads it the same
//! way), holds it as `DelayedTrigger.hold = One(TargetBecame(i))` or
//! `One(EventDestination)` and reads `ObjSet::Held` in the body (CR 603.7c,
//! 400.7). The references come from `m1_l19`'s marks through `filter::obj_ref`;
//! two different ones in one body, or one with a named event subject, refuse.
//!
//! A body that names a target, the event's object or the source beside one keeps
//! those objects, by [`held_ref`]; one that pays or adds mana refuses.
//!
//! A trigger with an intervening "if" or a filtered event puts that condition
//! before its body's effects (CR 603.4, 603.2): the lane counts it in the index
//! of the exile or the held set (`m1_thisway::body_map_with`); its `If` and
//! `Optional` arms keep the refusal there.
//!
//! Design: [08-triggers.md](../../../../../docs/hld/08-triggers.md).

use super::m1_thisway::{body_map_with, lowered_copy, with};
use super::{Answer, Hooks, held_ref};
use crate::json::Value;
use crate::lower::ability::instructions;
use crate::lower::{Refusal, args, evsubj, kind, null, shape};
use gx_ir::ability::{Ability, DelayedTrigger};
use gx_ir::effect::Effect;
use gx_ir::filter::{ObjRef, ObjSet, PlayerRef};

/// The parser kinds this lane lowers (joined to `lower::lowered`).
pub const KINDS: &[&str] = &[
    "Operation::CreateDelayedTrigger",
    "DelayedStart::Immediately",
    "ObjectSet::InZone",
];

/// This lane's hooks: each set hook is asked before the shared lowering,
/// and its `None` leaves today's lowering and refusal.
pub const HOOKS: Hooks = Hooks {
    ability: Some(ability),
    effect: Some(effect),
    set: Some(held_set),
    exempt: Some(exempt),
    ..Hooks::NONE
};

/// The lane's own operation kinds a rewritten delayed trigger carries.
const OP: &str = "ReturnNextEnd";
const OP_HELD: &str = "DelayedHeld";
/// Internal `ObjectSet` marker written by [`held_created`] for `ObjSet::Held`.
pub(super) const HELD_SET: &str = "DelayedHeldSet";

fn held_set(v: &Value) -> Answer<ObjSet> {
    (kind(v) == Some(HELD_SET)).then_some(Ok(ObjSet::Held))
}

/// The refusal of every delayed trigger this lane does not lower.
fn denied() -> Refusal {
    shape("delayed return")
}

/// An ability holding the pair, lowered from a copy with the pair rewritten.
fn ability(a: &Value) -> Answer<Ability> {
    match body_map_with(a, &rewrite) {
        Ok(Some(copy)) => Some(lowered_copy(a, &copy)),
        Ok(None) => match modal_created(a) {
            Ok(Some(copy)) => Some(lowered_copy(a, &copy)),
            Ok(None) => None,
            Err(e) => Some(Err(e)),
        },
        Err(e) => Some(Err(e)),
    }
}

/// Rewrites delayed triggers in a branch (`Gift`, `Spree`, `CostBranch`)
/// lowered as its own spell body (`m1_l19::branch` twin).
pub(in crate::lower) fn branch(a: &Value) -> super::m1_thisway::Swap<Value> {
    body_map_with(a, &rewrite)
}

/// Maps `rewrite` across each modal option's body instructions (each mode is
/// its own body starting at effect 0, CR 700.2a).
fn modal_created(a: &Value) -> Result<Option<Value>, Refusal> {
    let x = args(a);
    match kind(a) {
        Some("WithPresentation") => {
            let inner = x.get("ability").unwrap_or(&Value::Null);
            Ok(modal_created(inner)?.map(|v| with(a, "args", with(x, "ability", v))))
        }
        Some("Spell" | "Triggered" | "Activated") => {
            let ann = x.get("announcement").unwrap_or(&Value::Null);
            let modes = ann.get("modes").unwrap_or(&Value::Null);
            let Some(opts) = modes.get("options").and_then(Value::arr) else {
                return Ok(None);
            };
            let mut out = opts.to_vec();
            let mut changed = false;
            for opt in &mut out {
                let body = opt.get("body").unwrap_or(&Value::Null);
                let Some(ins) = body.get("instructions").and_then(Value::arr) else {
                    continue;
                };
                if let Some(new) = rewrite(ins, 0)? {
                    *opt = with(opt, "body", with(body, "instructions", Value::Arr(new)));
                    changed = true;
                }
            }
            Ok(changed.then(|| {
                let ann = with(ann, "modes", with(modes, "options", Value::Arr(out)));
                with(a, "args", with(x, "announcement", ann))
            }))
        }
        _ => Ok(None),
    }
}

/// The rewritten operation as an effect; any delayed trigger left unrewritten
/// refuses.
fn effect(k: &str, a: &Value) -> Answer<Effect> {
    match k {
        OP => Some(lower(a)),
        OP_HELD => Some(lower_held(a)),
        "CreateDelayedTrigger" if is_next_upkeep(a) => Some(lower_next_upkeep(a)),
        "CreateDelayedTrigger" if immediate_next(a).is_some() => Some(lower_immediate(a, None)),
        "CreateDelayedTrigger" => Some(Err(denied())),
        _ => None,
    }
}

/// Whether `d` is an immediate `CreateDelayedTrigger` with a supported expiry:
/// `Some(true)` for `null` (next occurrence), `Some(false)` for `"EndOfTurn"`.
fn immediate_next(d: &Value) -> Option<bool> {
    if !only(d, &["body", "event", "expires", "intervening_if", "start"])
        || d.get("start").and_then(Value::str) != Some("Immediately")
    {
        return None;
    }
    match d.get("expires") {
        None | Some(Value::Null) => Some(true),
        Some(Value::Str(s)) if s == "EndOfTurn" => Some(false),
        // CR 603.7b, 511.2: "at end of combat" waits for the next end of combat step.
        Some(Value::Str(s)) if s == "EndOfCombat" && at_combat_end(d) => Some(true),
        _ => None,
    }
}

/// Whether the delayed trigger `d` fires as an end of combat step begins (CR 511.1).
fn at_combat_end(d: &Value) -> bool {
    let turn = d.get("event").and_then(|e| e.get("Turn"));
    turn.and_then(|t| t.get("point")).and_then(Value::str) == Some("CombatEnds")
}

/// The kinds that name something of the ability that makes the trigger.
pub(super) const OUTER: &[&str] = &[
    "Target",
    "Targets",
    "Created",
    "Transition",
    "Result",
    "EventSubject",
    "EventDestination",
    "Query",
    "BlockPair",
];

/// Whether `v` names a creating-body reference that a delayed trigger's body
/// cannot read without holding it explicitly (CR 603.7c). A result of one of the
/// body's own instructions, `own`, is none.
fn has_outer_ref(v: &Value, own: &[i64]) -> bool {
    match v {
        Value::Arr(xs) => xs.iter().any(|x| has_outer_ref(x, own)),
        Value::Obj(kv) => {
            !held_ref::reads_own(v, own)
                && (kind(v).is_some_and(|k| OUTER.contains(&k)) || kv.iter().any(|(_, x)| has_outer_ref(x, own)))
        }
        _ => false,
    }
}

/// `f` of `c`, a rewrite of the delayed trigger `d`, lowered in its place; once
/// it lowers, each member of `d` whose rewrite it read is read (#3536).
fn credited<T>(d: &Value, c: Value, f: impl FnOnce(&Value) -> Result<T, Refusal>) -> Result<T, Refusal> {
    let since = crate::fields::mark();
    let out = f(&c);
    if out.is_ok() {
        crate::fields::read_rewritten(since, d, &c);
    }
    out
}

/// Generic lowering for `DelayedStart::Immediately` (CR 603.7a, 603.7b, 603.7c).
fn lower_immediate(d: &Value, hold: Option<ObjSet>) -> Result<Effect, Refusal> {
    let Some(next) = immediate_next(d) else {
        return Err(denied());
    };
    let raw_ev = d.get("event").unwrap_or(&Value::Null);
    if raw_ev.get("Turn").and_then(|t| t.get("point")).and_then(Value::str)
        == Some("MainPhaseBegins")
    {
        return Err(denied());
    }
    let (ev, subject) = super::sb_delayed::split_event(raw_ev).map_err(|_| denied())?;
    if has_outer_ref(&ev, &[]) || has_outer_ref(d.get("intervening_if").unwrap_or(&Value::Null), &[]) {
        return Err(denied());
    }
    if hold.is_some() && (subject.is_some() || !null(d.get("intervening_if"))) {
        return Err(denied());
    }
    let body = d.get("body").unwrap_or(&Value::Null);
    if hold.is_none() && has_outer_ref(body, &held_ref::own_results(body)) {
        if subject.is_some() || !null(d.get("intervening_if")) {
            return Err(denied());
        }
        return lower_keeping(d, body);
    }
    let d_clean = with(d, "event", ev.clone());
    match credited(d, d_clean, |c| crate::lower::ability::triggered(c, &ev))? {
        Ability::Triggered { event, body } => Ok(Effect::DelayedTrigger(Box::new(DelayedTrigger {
            event,
            body,
            subject,
            once: true,
            next,
            hold,
            player: None,
        }))),
        _ => Err(denied()),
    }
}

/// [`lower_immediate`] of `d`, whose `body` names something of the creating
/// ability: with the set the trigger holds for it (CR 603.7c).
fn lower_keeping(d: &Value, body: &Value) -> Result<Effect, Refusal> {
    if held_ref::pays(body) {
        return Err(denied());
    }
    let mut made = None;
    if let (Some(b), Some(r)) = (swap_outer(body, &mut made, &made_ref), made) {
        return credited(d, with(d, "body", b), |c| lower_immediate(c, Some(ObjSet::One(r))));
    }
    let kept = held_ref::keep(body);
    // CR 603.7d: on the source's own event "it" is the source the trigger has too.
    if kept.as_ref().is_none_or(|k| k.2)
        && let Some(b) = held_ref::as_source(body)
        && !has_outer_ref(&b, &held_ref::own_results(&b))
    {
        return credited(d, with(d, "body", b), |c| lower_immediate(c, None));
    }
    let (b, hold, alone) = kept.ok_or_else(denied)?;
    // An event about an object of its own is what "that creature" would be.
    if alone && d.get("event").is_none_or(|e| e.get("Turn").is_none()) {
        return Err(denied());
    }
    credited(d, with(d, "body", b), |c| evsubj::holding(alone, || lower_immediate(c, Some(hold))))
}

/// Whether `d` is a `CreateDelayedTrigger` starting next turn on any player's
/// upkeep with no expiry and no intervening "if" (CR 603.7a, 603.7b).
fn is_next_upkeep(d: &Value) -> bool {
    let ev = d.get("event").unwrap_or(&Value::Null);
    let Some(t) = ev.get("Turn") else {
        return false;
    };
    only(d, &["body", "event", "expires", "intervening_if", "start"])
        && d.get("start").and_then(Value::str) == Some("NextTurn")
        && null(d.get("expires"))
        && null(d.get("intervening_if"))
        && ev.obj().is_some_and(|m| m.len() == 1)
        && only(t, &["players", "point"])
        && t.get("point").and_then(Value::str) == Some("UpkeepBegins")
        && t.get("players").is_some_and(|p| kind(p) == Some("All"))
}

/// Internal `PlayerRef` marker [`keep_player`] writes for `PlayerRef::Held`.
pub const HELD_PLAYER: &str = "DelayedHeldPlayer";

/// `body` with each "the controller of target `i`" (one `i`) replaced by [`HELD_PLAYER`],
/// and `i` (CR 603.7c, 608.2h); `None` for any other reference to the creating ability.
fn keep_player(body: &Value) -> Option<(Value, Option<u8>)> {
    fn walk(v: &Value, seen: &mut Option<u8>) -> Option<Value> {
        let all = |xs: &[Value], seen: &mut Option<u8>| xs.iter().map(|x| walk(x, seen)).collect::<Option<Vec<_>>>();
        match v {
            Value::Arr(xs) => all(xs, seen).map(Value::Arr),
            Value::Obj(kv) if kind(v) == Some("ControllerOf") && kind(args(v)) == Some("Target") => {
                let i = crate::lower::filter::target_index(args(args(v))).ok()?;
                if seen.replace(i).is_some_and(|p| p != i) {
                    return None;
                }
                Some(Value::Obj(vec![("kind".to_owned(), Value::Str(HELD_PLAYER.into()))]))
            }
            Value::Obj(_) if matches!(kind(v), Some("Target" | "Targets" | "EventSubject")) => None,
            Value::Obj(kv) => kv.iter().map(|(k, x)| Some((k.clone(), walk(x, seen)?))).collect::<Option<Vec<_>>>().map(Value::Obj),
            other => Some(other.clone()),
        }
    }
    let mut seen = None;
    walk(body, &mut seen).map(|b| (b, seen))
}

/// Counts `NextTurn` `CreateDelayedTrigger` nodes in `v`: `(total, lowered)`.
fn scan_next_turn(v: &Value, total: &mut usize, ok: &mut usize) {
    if let Value::Obj(kv) = v {
        if kind(v) == Some("CreateDelayedTrigger")
            && args(v).get("start").and_then(Value::str) == Some("NextTurn")
        {
            *total += 1;
            let d = args(v);
            if is_next_upkeep(d) && keep_player(d.get("body").unwrap_or(&Value::Null)).is_some() {
                *ok += 1;
            }
        }
        kv.iter().for_each(|(_, x)| scan_next_turn(x, total, ok));
    } else if let Value::Arr(xs) = v {
        xs.iter().for_each(|x| scan_next_turn(x, total, ok));
    }
}

/// Exempts `DelayedStart::NextTurn` only when every `NextTurn` delayed trigger
/// in `a` is a next-upkeep trigger whose body reads no creating target.
fn exempt(a: &Value, k: &str) -> bool {
    if k != "DelayedStart::NextTurn" {
        return false;
    }
    let (mut total, mut ok) = (0, 0);
    scan_next_turn(a, &mut total, &mut ok);
    total > 0 && total == ok
}

fn lower_next_upkeep(d: &Value) -> Result<Effect, Refusal> {
    let Some((body, kept)) = keep_player(d.get("body").unwrap_or(&Value::Null)) else {
        return Err(shape("delayed trigger reads the creating targets"));
    };
    let ev = d.get("event").unwrap_or(&Value::Null);
    match credited(d, with(d, "body", body), |c| crate::lower::ability::triggered(c, ev))? {
        Ability::Triggered { event, body } => Ok(Effect::DelayedTrigger(Box::new(DelayedTrigger {
            event,
            body,
            subject: None,
            once: true,
            next: true,
            hold: None,
            player: kept.map(|i| PlayerRef::ControllerOf(ObjRef::Target(i))),
        }))),
        _ => Err(shape("delayed trigger ability")),
    }
}

fn lower(a: &Value) -> Result<Effect, Refusal> {
    let i = a.get("effect").and_then(Value::int).and_then(|i| u8::try_from(i).ok()).ok_or_else(denied)?;
    Ok(Effect::ReturnAtNextEndStep { set: ObjSet::Moved(i), under_owner: true })
}

fn lower_held(a: &Value) -> Result<Effect, Refusal> {
    let i = a.get("effect").and_then(Value::int).and_then(|i| u8::try_from(i).ok()).ok_or_else(denied)?;
    let hold = match a.get("hold").and_then(Value::str) {
        Some("moved") => ObjSet::Moved(i),
        _ => ObjSet::Created(i),
    };
    // The trigger's own members, without the two [`wrap_held`] put beside them.
    let held = a.obj().unwrap_or(&[]).iter().filter(|(k, _)| k != "effect" && k != "hold");
    credited(a, Value::Obj(held.cloned().collect()), |d| lower_immediate(d, Some(hold)))
}

/// Replaces every node of the delayed body `v` matched by `take` (all yielding
/// one equal id `T`) with [`HELD_SET`], refusing if any other outer reference
/// appears; what the body makes itself is none.
pub(super) fn swap_outer<T: PartialEq>(
    v: &Value,
    seen: &mut Option<T>,
    take: &impl Fn(&Value) -> Option<T>,
) -> Option<Value> {
    swap_in(v, &held_ref::own_results(v), seen, take)
}

fn swap_in<T: PartialEq>(
    v: &Value,
    own: &[i64],
    seen: &mut Option<T>,
    take: &impl Fn(&Value) -> Option<T>,
) -> Option<Value> {
    if held_ref::reads_own(v, own) {
        return Some(v.clone());
    }
    if let Some(id) = take(v) {
        if seen.as_ref().is_some_and(|p| *p != id) {
            return None;
        }
        *seen = Some(id);
        return Some(Value::Obj(vec![("kind".to_owned(), Value::Str(HELD_SET.into()))]));
    }
    match v {
        Value::Arr(xs) => xs.iter().map(|x| swap_in(x, own, seen, take)).collect::<Option<Vec<_>>>().map(Value::Arr),
        Value::Obj(kv) => {
            if kind(v).is_some_and(|k| OUTER.contains(&k)) {
                return None;
            }
            kv.iter().map(|(k, x)| Some((k.clone(), swap_in(x, own, seen, take)?))).collect::<Option<Vec<_>>>().map(Value::Obj)
        }
        other => Some(other.clone()),
    }
}

/// The object a move made or the event's subject became, as `One(..)` of a
/// node the `m1_l19` lane marked (one reading, `filter::obj_ref`): the object
/// the delayed trigger holds as the creating ability resolves (CR 603.7c,
/// 400.7). The source's own move is read as the event's subject, which is the
/// source (`FOLLOW`); an unmarked node, an Aura's host and every other form
/// refuse.
fn made_ref(v: &Value) -> Option<ObjRef> {
    if kind(v) != Some("One") {
        return None;
    }
    let x = args(v);
    // CR 400.7j, 608.2k: the object a cost part of this ability moved, where
    // the payment put it.
    if let Some(k) = crate::lower::filter::paid_object(x, ("After", "Performed")) {
        return Some(ObjRef::Paid(k));
    }
    let r = match kind(x)? {
        "Result" | "Query" | "EventDestination" | "AuraAfterEnchantedLeft" => {
            crate::lower::filter::obj_ref(x).ok()?
        }
        _ => return None,
    };
    match (kind(x)?, r) {
        // CR 400.7, 704.5m: the card an Aura became when its host left.
        ("AuraAfterEnchantedLeft", ObjRef::SourceBecame) => Some(ObjRef::SourceBecame),
        ("Result", ObjRef::TargetBecame(i)) => Some(ObjRef::TargetBecame(i)),
        // CR 400.7, 603.7c: the object a return to the battlefield made.
        ("Result", ObjRef::Returned(k)) => Some(ObjRef::Returned(k)),
        ("Query" | "EventDestination", ObjRef::SourceBecame | ObjRef::EventDestination) => {
            Some(ObjRef::EventDestination)
        }
        _ => None,
    }
}

pub(super) fn can_hold(d: &Value) -> bool {
    immediate_next(d).is_some()
        && null(d.get("intervening_if"))
        && !has_outer_ref(d.get("event").unwrap_or(&Value::Null), &[])
}

/// `inst` with its delayed trigger `d` as an [`OP_HELD`] of body `body2`: the
/// trigger's members stay where the release has them, beside the held set's
/// effect index `n` and `hold`, so what lowering the copy read lines up with
/// the release (#3536).
pub(super) fn wrap_held(inst: &Value, d: &Value, body2: Value, n: i64, hold: &str) -> Value {
    let body2 = held_ref::returned(body2);
    let held = with(&with(&with(d, "body", body2), "effect", Value::Int(n)), "hold", Value::Str(hold.into()));
    let op = Value::Obj(vec![("kind".to_owned(), Value::Str(OP_HELD.into())), ("args".to_owned(), held)]);
    with(inst, "args", with(args(inst), "operation", op))
}

/// Rewrites an immediate `CreateDelayedTrigger` referencing only `Created(r)`
/// of a single earlier `CreateTokens` in `before` into [`OP_HELD`] (CR 603.7c, 400.7).
fn held_created(before: &[Value], inst: &Value, d: &Value, lead: usize) -> Option<Value> {
    if !can_hold(d) {
        return None;
    }
    let mut r = None;
    let body2 = swap_outer(d.get("body")?, &mut r, &|v| match kind(v)? {
        "Created" => args(v).int(),
        // "The token": the one node of a creation's result (CR 111.1).
        "One" if kind(args(v)) == Some("Result") => {
            let x = args(args(v));
            (x.get("phase").and_then(Value::str) == Some("After")).then(|| x.get("result")?.int())?
        }
        _ => None,
    })?;
    let r = r?;
    // A populate makes its token as a token creation does (CR 701.36a).
    let is_create = |x: &Value| {
        let op = args(x).get("operation").unwrap_or(&Value::Null);
        kind(x) == Some("Effect")
            && (kind(op) == Some("CreateTokens")
                || (kind(op) == Some("Keyword")
                    && args(op)
                        .get("action")
                        .is_some_and(|a| a.get("Populate").is_some())))
    };
    let i = before
        .iter()
        .position(|x| is_create(x) && args(x).get("result").and_then(Value::int) == Some(r))?;
    if before.iter().filter(|x| is_create(x)).count() != 1 {
        return None;
    }
    let n = if i == 0
        && args(args(&before[0]).get("operation").unwrap_or(&Value::Null))
            .get("tokens")
            .and_then(Value::arr)
            .is_some_and(|t| t.len() == 1)
    {
        0
    } else {
        let n = instructions(before.get(..i)?).ok()?.len();
        if instructions(before.get(..=i)?).ok()?.len() != n + 1 {
            return None;
        }
        i64::try_from(n).ok()?
    };
    Some(wrap_held(inst, d, body2, n + lead_of(lead), "created"))
}

/// Rewrites an immediate `CreateDelayedTrigger` referencing an earlier
/// top-level `Move` (`InZone(Exile, Transition(After, r))`, `Transition(After, r)`,
/// or `One(Result(After, r))` of a search put via `found_read`) into [`OP_HELD`]
/// (CR 603.7c, 400.7).
fn held_exiled(before: &[Value], inst: &Value, d: &Value, lead: usize) -> Option<Value> {
    if !can_hold(d) {
        return None;
    }
    let mut r = None;
    let body2 = swap_outer(d.get("body")?, &mut r, &|v| {
        if let Ok(Some(t)) = crate::lower::found_read::resolve(before, before.len(), v)
            && let Some(eff) = t.get(super::m1_thisway::EFFECT).and_then(Value::int)
        {
            return Some((eff, true));
        }
        after_exile(v).map(|id| (id, false))
    })?;
    let (r, found) = r?;
    if found {
        return Some(wrap_held(inst, d, body2, r + lead_of(lead), "moved"));
    }
    if let Ok(n) = exile_index(before, before.len(), r) {
        return Some(wrap_held(inst, d, body2, n + lead_of(lead), "moved"));
    }
    let n = put_bf_index(before, r)?;
    Some(wrap_held(inst, d, body2, n + lead_of(lead), "created"))
}

/// The result id `v` names: the "after" `Transition` of an earlier move, bare
/// or as `InZone { Exile, .. }` ("those cards that are still exiled"). What a
/// delayed trigger holds is each object as the move made it, which it is only
/// while it stays there (CR 603.7c, 400.7), so both forms are one read.
fn after_exile(v: &Value) -> Option<i64> {
    let t = match kind(v)? {
        "InZone" if args(v).get("zone").and_then(Value::str) == Some("Exile") => {
            args(v).get("objects")?
        }
        "Transition" => v,
        _ => return None,
    };
    let after = args(t).get("phase").and_then(Value::str) == Some("After");
    (kind(t) == Some("Transition") && after).then(|| args(t).get("result").and_then(Value::int))?
}

/// Effect index of an earlier `Move` of a `Zone` set, or of the cards an earlier mill left that pass a
/// test, onto the battlefield (`created::is_creation`, CR 400.7).
fn put_bf_index(before: &[Value], r: i64) -> Option<i64> {
    let i = before
        .iter()
        .position(|x| kind(x) == Some("Effect") && args(x).get("result").and_then(Value::int) == Some(r))?;
    let op = args(&before[i]).get("operation").unwrap_or(&Value::Null);
    let objects = args(op).get("objects").unwrap_or(&Value::Null);
    (kind(op) == Some("Move")
        && args(op).get("destination").and_then(|d| d.get("Battlefield")).is_some()
        && (kind(objects) == Some("Zone") || super::m1_earlier::matching(objects)))
    .then_some(())?;
    let marked = super::m1_earlier::prefix(before, i).ok()?;
    let upto = marked.as_deref().or(before.get(..=i))?;
    let n = instructions(before.get(..i)?).ok()?.len();
    (instructions(upto).ok()?.len() == n + 1).then(|| i64::try_from(n).ok())?
}

/// Rewrites the immediate `CreateDelayedTrigger` `inst` (its arguments `d`) that reads the cards of
/// the exile whose result is `r` ("those cards that are still exiled") into [`OP_HELD`] holding
/// `ObjSet::Moved(n)`, `n` the effect index of the exile (CR 603.7c, 400.7, 608.2c). The exile is the
/// impulse lane's one effect, which leaves the cards in a set register for it (`IMPULSE_EXILE`).
pub(super) fn held_taken(inst: &Value, d: &Value, (r, n): (i64, i64)) -> Option<Value> {
    if !can_hold(d) {
        return None;
    }
    let mut seen = None;
    let body = swap_outer(d.get("body")?, &mut seen, &|v| {
        after_exile(v).filter(|&x| x == r)
    })?;
    seen?;
    Some(wrap_held(inst, d, body, n, "moved"))
}

/// The instructions with each delayed trigger that reads the cards a pair exiled rewritten to hold
/// them (`m1p_delayed::held_taken`): the immediate trigger, after the permission, whose body counts
/// the exile's result. `lead` is the effects a trigger's own condition puts first.
pub(super) fn held_after(ins: &[Value], lead: usize) -> Result<Option<Vec<Value>>, Refusal> {
    let mut out: Option<Vec<Value>> = None;
    for (i, inst) in ins.iter().enumerate() {
        let Some(top) = super::m1p_impulse::exile(inst) else { continue };
        let Some((_, _, false)) = super::m1p_impulse::permission_after(ins, i, &top) else {
            continue;
        };
        let used = i + 2;
        for (j, later) in ins.iter().enumerate().skip(used) {
            let op = args(later).get("operation").unwrap_or(&Value::Null);
            if kind(later) != Some("Effect") || kind(op) != Some("CreateDelayedTrigger") {
                continue;
            }
            let n = instructions(&ins[..i])?.len() + lead;
            let n = i64::try_from(n).map_err(|_| shape("impulse result"))?;
            if let Some(v) = super::m1p_delayed::held_taken(later, args(op), (top.result, n)) {
                out.get_or_insert_with(|| ins.to_vec())[j] = v;
            }
        }
    }
    Ok(out)
}

/// Rewrites `CreateDelayedTrigger` inside a nested arm (`If` branch or `Optional`):
/// local `CreateTokens` first, else outer `Move` to exile.
fn rewrite_arm(outer: &[Value], body: &Value, lead: usize) -> Option<Value> {
    let nested = body.get("instructions").and_then(Value::arr)?;
    let mut out: Option<Vec<Value>> = None;
    for (k, inst) in nested.iter().enumerate() {
        let op = args(inst).get("operation").unwrap_or(&Value::Null);
        if kind(inst) != Some("Effect") || kind(op) != Some("CreateDelayedTrigger") {
            if let Some(v) = own_body(inst, op) {
                out.get_or_insert_with(|| nested.to_vec())[k] = v;
            }
            continue;
        }
        let d = args(op);
        if let Some(v) = held_created(&nested[..k], inst, d, 0).or_else(|| held_exiled(outer, inst, d, lead)) {
            out.get_or_insert_with(|| nested.to_vec())[k] = v;
        }
    }
    out.map(|v| with(body, "instructions", Value::Arr(v)))
}

/// Rewrites the body of the trigger the instruction `inst` (operation `op`) makes,
/// whose own instructions make what its delayed trigger names: a reflexive
/// trigger's (CR 603.12), or one that lasts this turn (CR 603.7b).
fn own_body(inst: &Value, op: &Value) -> Option<Value> {
    if kind(inst) != Some("Effect") || !matches!(kind(op), Some("ReflexiveTrigger" | "CreateTrigger")) {
        return None;
    }
    let x = args(op);
    let filtered = x.get("event").is_some_and(|e| crate::lower::flow::filtered(e).is_some());
    if filtered || !null(x.get("intervening_if")) {
        return None;
    }
    let body = x.get("body")?;
    let new = rewrite(body.get("instructions").and_then(Value::arr)?, 0).ok()??;
    let body = with(body, "instructions", Value::Arr(new));
    Some(with(inst, "args", with(args(inst), "operation", with(op, "args", with(x, "body", body)))))
}

/// Rewrites one top-level instruction at `j` of `ins`, if needed.
fn rewrite_inst(ins: &[Value], j: usize, inst: &Value, lead: usize) -> Option<Value> {
    match kind(inst)? {
        "If" => {
            let mut a = args(inst).clone();
            let mut hit = false;
            for arm in ["then", "otherwise"] {
                if let Some(new) = rewrite_arm(&ins[..j], a.get(arm).unwrap_or(&Value::Null), lead) {
                    a = with(&a, arm, new);
                    hit = true;
                }
            }
            hit.then(|| with(inst, "args", a))
        }
        "Optional" => {
            let a = args(inst);
            let new = rewrite_arm(&ins[..j], a.get("body").unwrap_or(&Value::Null), lead)?;
            Some(with(inst, "args", with(a, "body", new)))
        }
        "Effect" => {
            let op = args(inst).get("operation").unwrap_or(&Value::Null);
            if kind(op) != Some("CreateDelayedTrigger") {
                return own_body(inst, op);
            }
            if is_next_upkeep(args(op)) {
                return None;
            }
            let d = args(op);
            one(ins, j, inst, d, lead)
                .ok()
                .or_else(|| held_created(&ins[..j], inst, d, lead))
                .or_else(|| held_exiled(&ins[..j], inst, d, lead))
        }
        _ => None,
    }
}

/// The instructions with each delayed return or held immediate trigger
/// rewritten; `Ok(None)` when the body holds none needing a rewrite.
fn rewrite(ins: &[Value], lead: usize) -> Result<Option<Vec<Value>>, Refusal> {
    let mut out: Option<Vec<Value>> = None;
    for (j, inst) in ins.iter().enumerate() {
        if let Some(v) = rewrite_inst(ins, j, inst, lead) {
            out.get_or_insert_with(|| ins.to_vec())[j] = v;
        }
    }
    Ok(out)
}

/// The effects a trigger's own condition puts before its body's, as an index.
fn lead_of(lead: usize) -> i64 {
    i64::try_from(lead).unwrap_or(0)
}

/// Whether object `v` has no member outside `keys` that carries anything.
fn only(v: &Value, keys: &[&str]) -> bool {
    v.obj().is_none_or(|m| {
        m.iter()
            .all(|(k, x)| keys.contains(&k.as_str()) || x.is_null())
    })
}

/// The delayed trigger `d` (the instruction at `j` of `ins`) as the lane's
/// operation, or its refusal.
fn one(ins: &[Value], j: usize, inst: &Value, d: &Value, lead: usize) -> Result<Value, Refusal> {
    let body = d.get("body").and_then(|b| b.get("instructions"));
    let [moved] = body.and_then(Value::arr).unwrap_or(&[]) else {
        return Err(denied());
    };
    let immediate = d.get("start").and_then(Value::str) == Some("Immediately");
    if !null(d.get("expires"))
        || !null(d.get("intervening_if"))
        || !immediate
        || !next_end_step(d.get("event").unwrap_or(&Value::Null))
    {
        return Err(denied());
    }
    let i = exile_index(ins, j, returned(moved)?)? + lead_of(lead);
    let at = |k: &str, v: Value| (k.to_owned(), v);
    let op = Value::Obj(vec![
        at("kind", Value::Str(OP.into())),
        at("args", Value::Obj(vec![at("effect", Value::Int(i))])),
    ]);
    Ok(with(inst, "args", with(args(inst), "operation", op)))
}

/// Whether `ev` is the beginning of any player's end step (CR 513.1).
fn next_end_step(ev: &Value) -> bool {
    let Some(t) = ev.get("Turn") else {
        return false;
    };
    only(t, &["players", "point"])
        && ev.obj().is_some_and(|m| m.len() == 1)
        && t.get("point").and_then(Value::str) == Some("EndStepBegins")
        && t.get("players").is_some_and(|p| kind(p) == Some("All"))
}

/// The result `r` a delayed instruction returns from exile: a plain `Move` of
/// the `Transition` of `r` from exile to the battlefield under its owner's
/// control, untapped, with no counters or states.
fn returned(inst: &Value) -> Result<i64, Refusal> {
    let op = args(inst).get("operation").unwrap_or(&Value::Null);
    let m = args(op);
    let to = m.get("destination").and_then(|d| d.get("Battlefield"));
    let to = to.unwrap_or(&Value::Null);
    let from = m.get("objects").unwrap_or(&Value::Null);
    let moved = args(from).get("objects").unwrap_or(&Value::Null);
    let arrival = to.get("arrival").unwrap_or(&Value::Null);
    let clean = crate::lower::empty(arrival.get("counters"))
        && crate::lower::empty(arrival.get("states"))
        && null(arrival.get("controller"))
        && matches!(
            arrival.get("tapped"),
            None | Some(Value::Null | Value::Bool(false))
        )
        && only(arrival, &["counters", "states", "controller", "tapped"]);
    let plain = kind(inst) == Some("Effect")
        && kind(op) == Some("Move")
        && only(m, &["destination", "objects", "qualifiers"])
        && crate::lower::empty(m.get("qualifiers"))
        && only(to, &["arrival", "controller"])
        && to.get("controller").and_then(Value::str) == Some("Owner")
        && kind(from) == Some("InZone")
        && args(from).get("zone").and_then(Value::str) == Some("Exile")
        && kind(moved) == Some("Transition")
        && args(moved).get("phase").and_then(Value::str) == Some("After");
    match args(moved).get("result").and_then(Value::int) {
        Some(r) if plain && clean => Ok(r),
        _ => Err(denied()),
    }
}

/// The effect index of the exile before instruction `j` of `ins` whose result
/// is `r`: a `Move` to exile that lowers to exactly one effect (CR 608.2c).
fn exile_index(ins: &[Value], j: usize, r: i64) -> Result<i64, Refusal> {
    let before = ins.get(..j).unwrap_or(&[]);
    let i = before
        .iter()
        .position(|x| kind(x) == Some("Effect") && args(x).get("result").and_then(Value::int) == Some(r))
        .ok_or_else(denied)?;
    let op = args(before.get(i).unwrap_or(&Value::Null)).get("operation").unwrap_or(&Value::Null);
    if kind(op) != Some("Move") || args(op).get("destination").and_then(|d| d.get("Exile")).is_none() {
        return Err(denied());
    }
    // CR 608.2d: the choice of what is exiled and the exile are one effect.
    let selected = kind(args(op).get("objects").unwrap_or(&Value::Null)) == Some("Selected");
    let first = if selected { i.checked_sub(1).ok_or_else(denied)? } else { i };
    let n = instructions(before.get(..first).unwrap_or(&[]))?.len();
    (instructions(before.get(..=i).unwrap_or(&[]))?.len() == n + 1)
        .then(|| i64::try_from(n).ok())
        .flatten()
        .ok_or_else(denied)
}
