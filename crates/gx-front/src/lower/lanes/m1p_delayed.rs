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
//! start than now, the ability's own extra turn or your next turn ([`waits`]), expiry, intervening if, event (an upkeep, "your next end step"),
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
//! A body that names what an earlier move of the same list made, with no reader by effect index,
//! holds the kept set of that move ([`held_kept`], asked by `result_set::kept`). One whose event
//! follows a target reads that target as the event's object; one on a step keeps a player beside
//! the object it moves ("under that player's control"). The *owner* of a target is not kept: with
//! no target the player is still chosen (CR 608.2d), and `One(Target)` would be nobody.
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
use crate::lower::results;
use crate::lower::{Refusal, args, evsubj, kind, null, shape};
use gx_ir::ability::{Ability, DelayedTrigger, Followed, Waits};
use gx_ir::effect::Effect;
use gx_ir::filter::{ObjRef, ObjSet, PlayerRef};

/// This lane's hooks: each set hook is asked before the shared lowering,
/// and its `None` leaves today's lowering and refusal.
pub const HOOKS: Hooks = Hooks {
    ability: Some(ability),
    effect: Some(effect),
    set: Some(held_set),
    ..Hooks::NONE
};

/// The lane's own operation kinds a rewritten delayed trigger carries.
const OP: &str = "ReturnNextEnd";
const OP_HELD: &str = "DelayedHeld";
/// Internal `ObjectSet` marker written by [`held_created`] for `ObjSet::Held`.
pub(in crate::lower) const HELD_SET: &str = "DelayedHeldSet";

/// Internal number marker [`keep_number`] writes for `DelayedTrigger.number`.
pub const HELD_NUMBER: &str = "DelayedHeldNumber";
/// Internal `TurnPoint` [`next_main`] writes for `Step::NextMain`.
pub const NEXT_MAIN: &str = "NextMainPhaseBegins";

fn held_set(v: &Value) -> Answer<ObjSet> {
    (kind(v) == Some(HELD_SET)).then_some(Ok(ObjSet::Held))
}

/// The refusal of every delayed trigger this lane does not lower.
fn denied() -> Refusal {
    shape("delayed return")
}

/// An ability holding the pair, lowered from a copy with the pair rewritten.
fn ability(a: &Value) -> Answer<Ability> {
    if let Some(copy) = own_cost(a) {
        return Some(super::m1_thisway::lowered_copy(a, &copy));
    }
    // The rewrite lowers the instructions before a trigger to count them: as the ability's body reads its event.
    match super::m1_t4_read::in_event(a, || body_map_with(a, &rewrite)) {
        Ok(Some(copy)) => Some(lowered_copy(a, &copy)),
        Ok(None) => match modal_created(a) {
            Ok(Some(copy)) => Some(lowered_copy(a, &copy)),
            Ok(None) => None,
            Err(e) => Some(Err(e)),
        },
        Err(e) => Some(Err(e)),
    }
}

/// The activated ability `a`, whose cost moves its own source, with "return this card" in its delayed triggers read
/// as the object that the payment put where it is (CR 400.7j): the source itself is gone then. `None` when no
/// trigger says so.
fn own_cost(a: &Value) -> Option<Value> {
    let x = args(a);
    if kind(a) == Some("WithPresentation") {
        let inner = own_cost(x.get("ability")?)?;
        return Some(with(a, "args", with(x, "ability", inner)));
    }
    if kind(a) != Some("Activated") {
        return None;
    }
    let me = |v: &Value| kind(v) == Some("One") && kind(args(v)) == Some("Source");
    let put = |p: &Value| {
        let from = |k: &str| p.get(k).and_then(|m| m.get("objects")).is_some_and(me);
        if from("Sacrifice") {
            return Some("Graveyard");
        }
        let [one] = p.get("Move")?.get("selections")?.arr()? else {
            return None;
        };
        let to = p.get("Move")?.get("destination")?;
        (one.get("objects").is_some_and(me) && to.get("Exile").is_some()).then_some("Exile")
    };
    let zone = x.get("cost")?.get("parts")?.arr()?.iter().find_map(put)?;
    // Wrong engine (scenario mutant): the trigger looks for the permanent that is gone.
    if crate::toggle::on("own-cost-card-forgotten") {
        return None;
    }
    let became = with(&Value::Obj(vec![("kind".to_owned(), Value::Str("One".into()))]), "args", super::m1_l19::source_moved());
    let mut any = false;
    let body = in_delayed(x.get("body")?, false, &mut any, &|v| {
        let there = kind(v) == Some("InZone") && args(v).get("zone").and_then(Value::str) == Some(zone);
        let card = if there { args(v).get("objects")? } else { v };
        me(card).then(|| became.clone())
    });
    any.then(|| with(a, "args", with(x, "body", body)))
}

/// `v` with each object a move of a delayed trigger's body takes replaced where `new` gives another.
fn in_delayed(v: &Value, inside: bool, any: &mut bool, new: &impl Fn(&Value) -> Option<Value>) -> Value {
    if inside
        && kind(v) == Some("Move")
        && let Some(set) = args(v).get("objects").and_then(new)
    {
        *any = true;
        return with(v, "args", with(args(v), "objects", set));
    }
    let inside = inside || kind(v) == Some("CreateDelayedTrigger");
    match v {
        Value::Arr(xs) => Value::Arr(xs.iter().map(|x| in_delayed(x, inside, any, new)).collect()),
        Value::Obj(kv) => {
            Value::Obj(kv.iter().map(|(k, x)| (k.clone(), in_delayed(x, inside, any, new))).collect())
        }
        other => other.clone(),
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
        "CreateDelayedTrigger" if immediate_next(a).is_some() || theirs(a).is_some() => Some(lower_immediate(a, Kept::default())),
        "CreateDelayedTrigger" => Some(Err(denied())),
        _ => None,
    }
}

/// Whether `d` is a `CreateDelayedTrigger` that waits from now on, or for one turn ([`waits`]), with a supported expiry:
/// `Some(true)` for `null` (next occurrence), `Some(false)` for `"EndOfTurn"`.
fn immediate_next(d: &Value) -> Option<bool> {
    if !only(d, &["body", "event", "expires", "intervening_if", "start"]) {
        return None;
    }
    if waits(d).is_some() {
        return Some(true);
    }
    if d.get("start").and_then(Value::str) != Some("Immediately") {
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

/// The `start` [`theirs`] writes for a trigger that waits for a step of the player it keeps.
const THEIR_STEP: &str = "NextStepOfKept";
/// The same for a step of that player's next turn.
const THEIR_TURN: &str = "NextTurnOfKept";

/// The delayed trigger `d` on "their next upkeep", or a step of "that player's next turn", of one player that the
/// creating ability names, and that player, whom it keeps (CR 603.7a, 603.7c): the event is any player's step, and
/// the start says whose is waited for.
fn theirs(d: &Value) -> Option<(Value, PlayerRef)> {
    let (ev, start) = (d.get("event")?, d.get("start")?);
    let turn = ev.get("Turn")?;
    let players = turn.get("players").filter(|p| kind(p) == Some("One"))?;
    let who = args(players);
    if !has_outer_ref(players, &[]) || !null(d.get("expires")) || !null(d.get("intervening_if")) {
        return None;
    }
    let mark = match start.get("PlayersNextTurn") {
        Some(p) if p == who => THEIR_TURN,
        None if start.str() == Some("Immediately") => THEIR_STEP,
        _ => return None,
    };
    let player = crate::lower::filter::player_ref(who).ok()?;
    let all = Value::Obj(vec![("kind".to_owned(), Value::Str("All".into()))]);
    let ev = with(ev, "Turn", with(turn, "players", all));
    let d = with(&with(d, "event", ev), "start", Value::Str(mark.into()));
    Some((d, player))
}

/// The one later turn that the delayed trigger `d` waits for (CR 603.7a, 603.7b): the extra turn that the
/// ability itself adds, or its controller's next one, whose steps its event then names, or that of the player it
/// keeps ([`theirs`]).
fn waits(d: &Value) -> Option<Waits> {
    let start = d.get("start")?;
    let turn = d.get("event").and_then(|e| e.get("Turn"))?;
    if !null(d.get("expires")) || !null(d.get("intervening_if")) {
        return None;
    }
    let you = |v: &Value| kind(v) == Some("AbilityController");
    if let Some(theirs) = [(THEIR_STEP, Waits::TheirStep), (THEIR_TURN, Waits::TheirNextTurn)]
        .into_iter()
        .find_map(|(k, w)| (start.str() == Some(k)).then_some(w))
    {
        return Some(theirs);
    }
    if start.get("ExtraTurn").is_some() {
        return Some(Waits::ExtraTurn);
    }
    let players = turn.get("players")?;
    let yours = kind(players) == Some("One") && you(args(players));
    (start.get("PlayersNextTurn").is_some_and(you) && yours).then_some(Waits::YourNextTurn)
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
    "BoundValue",
    "Transition",
    "Result",
    "EventSubject",
    "EventDestination",
    "EventStackObject",
    "Query",
    "BlockPair",
    "AttachedToCurrentOrLastKnown",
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
pub(super) fn credited<T>(d: &Value, c: Value, f: impl FnOnce(&Value) -> Result<T, Refusal>) -> Result<T, Refusal> {
    let since = crate::fields::mark();
    let out = f(&c);
    if out.is_ok() {
        crate::fields::read_rewritten(since, d, &c);
    }
    out
}

/// What a delayed trigger keeps of the ability that makes it (CR 603.7c).
#[derive(Default)]
struct Kept {
    /// Its objects.
    hold: Option<ObjSet>,
    /// A number, as it is when the trigger is made (CR 608.2h).
    number: Option<gx_ir::value::Value>,
    /// A player (CR 608.2h).
    player: Option<PlayerRef>,
}

impl Kept {
    fn set(hold: ObjSet) -> Self {
        Self { hold: Some(hold), ..Self::default() }
    }
}

/// `ev` with "the main phase" read as either one: a delayed trigger waits for the next, whichever
/// it is (CR 505.1, 603.7b).
fn next_main(ev: &Value) -> Value {
    let turn = ev.get("Turn").unwrap_or(&Value::Null);
    if turn.get("point").and_then(Value::str) != Some("MainPhaseBegins") {
        return ev.clone();
    }
    with(ev, "Turn", with(turn, "point", Value::Str(NEXT_MAIN.into())))
}

/// `body` with the one number that names something of the creating ability ("that spell's mana
/// value") read as the number the trigger keeps, and that number (CR 603.7c, 608.2h). `None` when
/// the body names anything else of that ability.
fn keep_number(body: &Value) -> Option<(Value, Value)> {
    let (new, number) = swap_number(body, &["ObjectProperty", "ManaSpent", "CountObjects", "CountCounters", "BoundValue"])?;
    (!has_outer_ref(&new, &held_ref::own_results(body))).then_some((new, number))
}

/// `body` with its one number of one of the `kinds` that names something of the creating ability read as
/// the number the trigger keeps, and that number.
fn swap_number(body: &Value, kinds: &[&str]) -> Option<(Value, Value)> {
    fn walk(v: &Value, (own, kinds): (&[i64], &[&str]), seen: &mut Option<Value>) -> Option<Value> {
        if kind(v).is_some_and(|k| kinds.contains(&k)) && has_outer_ref(v, own) {
            let same = seen.get_or_insert_with(|| v.clone()) == v;
            return same.then(|| Value::Obj(vec![("kind".to_owned(), Value::Str(HELD_NUMBER.into()))]));
        }
        match v {
            Value::Arr(xs) => xs.iter().map(|x| walk(x, (own, kinds), seen)).collect::<Option<Vec<_>>>().map(Value::Arr),
            Value::Obj(kv) => kv
                .iter()
                .map(|(k, x)| Some((k.clone(), walk(x, (own, kinds), seen)?)))
                .collect::<Option<Vec<_>>>()
                .map(Value::Obj),
            other => Some(other.clone()),
        }
    }
    let (own, mut seen) = (held_ref::own_results(body), None);
    let new = walk(body, (&own, kinds), &mut seen)?;
    Some((new, seen?))
}

/// Generic lowering for `DelayedStart::Immediately` (CR 603.7a, 603.7b, 603.7c).
fn lower_immediate(d: &Value, kept: Kept) -> Result<Effect, Refusal> {
    if let Some((new, player)) = theirs(d).filter(|_| kept.player.is_none()) {
        return lower_theirs(d, new, Kept { player: Some(player), ..kept });
    }
    let Some(next) = immediate_next(d) else {
        return Err(denied());
    };
    let raw_ev = d.get("event").unwrap_or(&Value::Null);
    let main = next_main(raw_ev);
    let (ev, subject) = super::sb_delayed::split_event(&main).map_err(|_| denied())?;
    if has_outer_ref(&ev, &[]) || has_outer_ref(d.get("intervening_if").unwrap_or(&Value::Null), &[]) {
        return Err(denied());
    }
    let iif = d.get("intervening_if");
    if kept.hold.is_some() && !null(iif) && iif != Some(&still_held()) {
        return Err(denied());
    }
    let body = d.get("body").unwrap_or(&Value::Null);
    if let Some(Followed::Target(i)) = subject.filter(|_| only_targets(body)) {
        // CR 603.7c: the target the event follows is the event's object, in the body too.
        let b = super::sb_delayed::followed(body, i);
        if !has_target(&b) {
            let c = with(&with(d, "event", ev.clone()), "body", b);
            return credited(d, c, |c| made(c, &ev, subject, next, kept));
        }
    }
    if kept.hold.is_none() && kept.number.is_none() && has_outer_ref(body, &held_ref::own_results(body)) {
        if matches!(subject, Some(Followed::Target(_))) || !null(iif) {
            return Err(denied());
        }
        return lower_reading(d, kept);
    }
    let d_clean = with(d, "event", ev.clone());
    credited(d, d_clean, |c| made(c, &ev, subject, next, kept))
}

/// [`lower_immediate`] of `new`, the trigger `d` as [`theirs`] reads it, with that player in `kept`: the body may
/// name the player too ("under that player's control"), and no other one.
fn lower_theirs(d: &Value, new: Value, kept: Kept) -> Result<Effect, Refusal> {
    let new = match keep_player(d.get("body").unwrap_or(&Value::Null)) {
        Some((b, Some(p))) if Some(p) == kept.player => with(&new, "body", b),
        Some((_, Some(_))) => return Err(denied()),
        _ => new,
    };
    credited(d, new, |c| lower_immediate(c, kept))
}

/// [`lower_immediate`] of `d`, whose `body` reads something of the creating ability and no target alone.
fn lower_reading(d: &Value, kept: Kept) -> Result<Effect, Refusal> {
    let body = d.get("body").unwrap_or(&Value::Null);
    let step = d.get("event").is_some_and(|e| e.get("Turn").is_some());
    // Only a step's trigger keeps a number: another event has an amount of its own.
    if step
        && kept.player.is_none()
        && let Some((b, n)) = keep_number(body)
    {
        let number = Some(crate::lower::filter::number(&n)?);
        return credited(d, with(d, "body", b), |c| lower_immediate(c, Kept { number, ..Kept::default() }));
    }
    // The event's object is gone, so the counters it had stay the number they were (CR 608.2h, 603.10a),
    // beside the object the trigger holds.
    if step
        && kept.player.is_none()
        && evsubj::subject_left()
        && let Some((b, n)) = swap_number(body, &["CountCounters"])
    {
        let number = Some(crate::lower::filter::number(&n)?);
        return credited(d, with(d, "body", b), |c| lower_keeping(c, Kept { number, ..kept }));
    }
    lower_keeping(d, kept)
}

/// The delayed trigger `c` on the event `ev` with what its body reads of its own moves, "each card put
/// into your graveyard this way", marked as an ability's body has it (CR 608.2c).
fn own_moves(c: &Value, ev: &Value) -> Result<Option<Value>, Refusal> {
    let Some(ins) = c.get("body").and_then(|b| b.get("instructions")).and_then(Value::arr) else {
        return Ok(None);
    };
    let lead = usize::from(crate::lower::ability::trigger_has_lead(c, ev));
    let new = match super::m1_thisway::shifted(ins, lead)? {
        None => super::shown_set::rewrite(ins, lead)?,
        new => new,
    };
    let body = |new| with(c.get("body").unwrap_or(&Value::Null), "instructions", Value::Arr(new));
    Ok(new.map(|new| with(c, "body", body(new))))
}

/// The delayed trigger `c` on the event `ev`, which follows `subject`, with what it keeps.
fn made(c: &Value, ev: &Value, subject: Option<Followed>, next: bool, kept: Kept) -> Result<Effect, Refusal> {
    let plain = crate::lower::ability::triggered(c, ev);
    let own = if plain.is_err() { own_moves(c, ev)? } else { None };
    match own.map_or(plain, |c| crate::lower::ability::triggered(&c, ev))? {
        Ability::Triggered { event, mut body } => {
            // Wrong lowering (scenario mutant): the choice is made as the trigger is made.
            let now = kept.hold.is_some() && crate::toggle::on("delayed-may-asked-now");
            let asked = matches!(body.effects[..], [Effect::May(_)]) && now;
            if let [Effect::May(steps)] = &mut body.effects[..]
                && asked
            {
                body.effects = core::mem::take(steps);
            }
            let later = Effect::DelayedTrigger(Box::new(DelayedTrigger {
                event,
                body,
                subject,
                once: true,
                next,
                hold: kept.hold,
                player: kept.player,
                number: kept.number,
                first: false,
                waits: waits(c),
                combat: false,
            }));
            Ok(if asked { Effect::May(vec![later]) } else { later })
        }
        _ => Err(denied()),
    }
}

/// Whether the body `v` names a target of the creating ability and nothing else of it.
fn only_targets(v: &Value) -> bool {
    fn other(v: &Value) -> bool {
        match v {
            Value::Arr(xs) => xs.iter().any(other),
            Value::Obj(kv) => kind(v).is_some_and(|k| k != "Target" && OUTER.contains(&k)) || kv.iter().any(|(_, x)| other(x)),
            _ => false,
        }
    }
    has_target(v) && !other(v)
}

/// Whether `v` names a target.
fn has_target(v: &Value) -> bool {
    match v {
        Value::Arr(xs) => xs.iter().any(has_target),
        Value::Obj(kv) => kind(v) == Some("Target") || kv.iter().any(|(_, x)| has_target(x)),
        _ => false,
    }
}

/// [`lower_immediate`] of `d`, whose `body` names something of the creating
/// ability: with the set the trigger holds for it (CR 603.7c), beside the number or the player it has `kept` already.
fn lower_keeping(d: &Value, had: Kept) -> Result<Effect, Refusal> {
    let body = d.get("body").unwrap_or(&Value::Null);
    let sac_body;
    let body = if let Some(b) = held_ref::sacrifice_if(body) {
        sac_body = b;
        &sac_body
    } else {
        body
    };
    if held_ref::pays(body) {
        return Err(denied());
    }
    let mut made = None;
    if let (Some(b), Some(r)) = (swap_outer(body, &mut made, &made_ref), made) {
        return credited(d, with(d, "body", b), |c| lower_immediate(c, Kept { hold: Some(ObjSet::One(r)), ..had }));
    }
    let kept = held_ref::keep(body);
    // CR 603.7d: on the source's own event "it" is the source the trigger has too.
    if kept.as_ref().is_none_or(|k| k.2)
        && let Some(b) = held_ref::as_source(body)
        && !has_outer_ref(&b, &held_ref::own_results(&b))
    {
        return credited(d, with(d, "body", b), |c| lower_immediate(c, had));
    }
    if kept.is_none()
        && had.player.is_none()
        && d.get("event").is_some_and(|e| e.get("Turn").is_some())
        && let Some((b, Some(player))) = keep_player(body)
    {
        // "Put it onto the battlefield under that player's control": a player beside the object.
        let mut made = None;
        let b = swap_outer(&b, &mut made, &made_ref).ok_or_else(denied)?;
        let kept = Kept { hold: made.map(ObjSet::One), player: Some(player), ..had };
        return credited(d, with(d, "body", b), |c| lower_immediate(c, kept));
    }
    let (b, hold, alone) = kept.ok_or_else(denied)?;
    // An event about an object of its own is what "that creature" would be.
    if alone && d.get("event").is_none_or(|e| e.get("Turn").is_none()) {
        return Err(denied());
    }
    credited(d, with(d, "body", b), |c| evsubj::holding(alone, || lower_immediate(c, Kept { hold: Some(hold), ..had })))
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

/// Internal marker of the token of an earlier creation that a delayed trigger's event is about, by the
/// creation's effect index ([`follows_created`]).
pub(super) const FOLLOWED: &str = "DelayedFollowed";

/// Internal `PlayerRef` marker [`keep_player`] writes for `PlayerRef::Held`.
pub const HELD_PLAYER: &str = "DelayedHeldPlayer";

/// `body` with each naming of one player through a target (the target player, or the controller of
/// a target) replaced by [`HELD_PLAYER`], and that player (CR 603.7c, 608.2h); `None` for any other reference to the creating ability.
fn keep_player(body: &Value) -> Option<(Value, Option<PlayerRef>)> {
    fn walk(v: &Value, seen: &mut Option<PlayerRef>) -> Option<Value> {
        let all = |xs: &[Value], seen: &mut Option<PlayerRef>| xs.iter().map(|x| walk(x, seen)).collect::<Option<Vec<_>>>();
        let target = |t: &Value| crate::lower::filter::target_index(args(t)).ok();
        let player = match kind(v) {
            Some("ControllerOf") if kind(args(v)) == Some("Target") => Some(PlayerRef::ControllerOf(ObjRef::Target(target(args(v))?))),
            Some("One") if kind(args(v)) == Some("Target") => Some(crate::lower::filter::player_ref(args(v)).ok()?),
            _ => None,
        };
        // `Player: X`, a member that names one player.
        let member = v.obj().and_then(|m| m.first()).filter(|m| m.0 == "Player" && kind(&m.1) == Some("Target"));
        let player = match member {
            Some((_, t)) => Some(crate::lower::filter::player_ref(t).ok()?),
            None => player,
        };
        if let Some(p) = player {
            if seen.replace(p).is_some_and(|q| q != p) {
                return None;
            }
            let held = Value::Obj(vec![("kind".to_owned(), Value::Str(HELD_PLAYER.into()))]);
            return Some(match kind(v) {
                Some("One") => with(v, "args", held),
                None => with(v, "Player", held),
                _ => held,
            });
        }
        match v {
            Value::Arr(xs) => all(xs, seen).map(Value::Arr),
            Value::Obj(_) if matches!(kind(v), Some("Target" | "Targets" | "EventSubject")) => None,
            Value::Obj(kv) => kv.iter().map(|(k, x)| Some((k.clone(), walk(x, seen)?))).collect::<Option<Vec<_>>>().map(Value::Obj),
            other => Some(other.clone()),
        }
    }
    let mut seen = None;
    walk(body, &mut seen).map(|b| (b, seen))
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
            player: kept,
            number: None,
            first: false,
            waits: Some(Waits::NextTurn),
            combat: false,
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
        Some("affected") => ObjSet::Affected(i),
        _ => ObjSet::Created(i),
    };
    // The trigger's own members, without the two [`wrap_held`] put beside them.
    let held = a.obj().unwrap_or(&[]).iter().filter(|(k, _)| k != "effect" && k != "hold");
    credited(a, Value::Obj(held.cloned().collect()), |d| lower_immediate(d, Kept::set(hold)))
}

/// Replaces every node of the delayed body `v` matched by `take` (all yielding
/// one equal id `T`) with [`HELD_SET`], refusing if any other outer reference
/// appears; what the body makes itself is none.
pub(in crate::lower) fn swap_outer<T: PartialEq>(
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
        let held = Value::Obj(vec![("kind".to_owned(), Value::Str(HELD_SET.into()))]);
        // Where the text says they are, which a later "put into a graveyard this way" asks.
        let zone = args(v).get("zone").filter(|_| kind(v) == Some("InZone"));
        return Some(zone.map_or(held.clone(), |z| {
            with(&held, "args", Value::Obj(vec![("zone".to_owned(), z.clone())]))
        }));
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
pub(super) fn made_ref(v: &Value) -> Option<ObjRef> {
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
        "Result" | "Query" | "EventDestination" | "EventStackObject" | "AuraAfterEnchantedLeft" => {
            crate::lower::filter::obj_ref(x).ok()?
        }
        _ => return None,
    };
    match (kind(x)?, r) {
        // CR 400.7, 704.5m: the card an Aura became when its host left.
        ("AuraAfterEnchantedLeft", ObjRef::SourceBecame) => Some(ObjRef::SourceBecame),
        ("Result", ObjRef::TargetBecame(i)) => Some(ObjRef::TargetBecame(i)),
        ("Result", ObjRef::SourceBecame) => Some(ObjRef::SourceBecame),
        // CR 400.7, 603.7c: the object a return to the battlefield made.
        ("Result", ObjRef::Returned(k)) => Some(ObjRef::Returned(k)),
        // The object a text has beside its event's, a card that a replaced move put into exile.
        ("EventStackObject", ObjRef::EventOther) => Some(ObjRef::EventOther),
        ("Query" | "EventDestination", ObjRef::SourceBecame | ObjRef::EventDestination) => {
            Some(ObjRef::EventDestination)
        }
        _ => None,
    }
}

pub(in crate::lower) fn can_hold(d: &Value) -> bool {
    null(d.get("intervening_if")) && can_hold_if(d)
}

/// [`can_hold`] of a trigger that may have an "if" ([`with_if`]).
fn can_hold_if(d: &Value) -> bool {
    theirs(d).is_some()
        || immediate_next(d).is_some()
            && d.get("event").is_some_and(|e| !has_outer_ref(e, &[]) || only_targets(e))
}

/// `inst` with its delayed trigger `d` as an [`OP_HELD`] of body `body2`: the
/// trigger's members stay where the release has them, beside the held set's
/// effect index `n` and `hold`, so what lowering the copy read lines up with
/// the release (#3536).
pub(in crate::lower) fn wrap_held(inst: &Value, d: &Value, body2: Value, n: i64, hold: &str) -> Value {
    let body2 = held_ref::returned(body2);
    let held = with(&with(&with(d, "body", body2), "effect", Value::Int(n)), "hold", Value::Str(hold.into()));
    let op = Value::Obj(vec![("kind".to_owned(), Value::Str(OP_HELD.into())), ("args".to_owned(), held)]);
    with(inst, "args", with(args(inst), "operation", op))
}

/// The instruction of `x` that makes tokens: itself, or the one a loop over objects does for each, whose tokens
/// are all made at once (CR 608.2f). A populate makes its token as a token creation does (CR 701.36a).
fn makes_tokens(x: &Value) -> Option<&Value> {
    if matches!(kind(x), Some("ForEachObject" | "ForEachPlayer")) {
        let body = args(x).get("body").and_then(|b| b.get("instructions"));
        let [one] = body.and_then(Value::arr)? else {
            return None;
        };
        return makes_tokens(one);
    }
    let op = args(x).get("operation").unwrap_or(&Value::Null);
    let populates = || {
        args(op)
            .get("action")
            .is_some_and(|a| a.get("Populate").is_some())
    };
    let makes = kind(op) == Some("CreateTokens") || (kind(op) == Some("Keyword") && populates());
    (kind(x) == Some("Effect") && makes).then_some(x)
}

/// The effect index of the one creation in `before`, whose result is `r`.
fn created_index(before: &[Value], r: i64) -> Option<i64> {
    let i = before.iter().position(|x| {
        makes_tokens(x).is_some_and(|x| args(x).get("result").and_then(Value::int) == Some(r))
    })?;
    if before.iter().filter(|x| makes_tokens(x).is_some()).count() != 1 {
        return None;
    }
    let op = args(&before[i]).get("operation").unwrap_or(&Value::Null);
    if i == 0 && args(op).get("tokens").and_then(Value::arr).is_some_and(|t| t.len() == 1) {
        return Some(0);
    }
    let upto = before.get(..=i)?;
    // A copy of what an earlier instruction moved is one effect, but lowers only once that move is kept
    // (`result_set::kept`), so what comes before it is counted alone.
    let copies_moved = args(op).get("tokens").and_then(Value::arr).is_some_and(|t| {
        let of = t.first().and_then(|t| t.get("recipe")?.get("Copy")?.get("object"));
        t.len() == 1 && of.and_then(kind) == Some("Result")
    });
    results::index(before.get(..i)?, upto).unwrap_or_else(|_| {
        if copies_moved && crate::lower::picks::is_pick(upto, i.checked_sub(1)?).is_none() {
            return i64::try_from(results::start(before.get(..i)?).ok()?).ok();
        }
        // "Choose a creature and create a copy of it": the pick is read with the creation alone (`pick_read`).
        crate::lower::picks::is_pick(upto, i.checked_sub(1)?)?;
        i64::try_from(results::start(upto).ok()?.checked_sub(1)?).ok()
    })
}

/// Rewrites an immediate `CreateDelayedTrigger` whose event is about the token an earlier instruction in
/// `before` made ("when that token leaves the battlefield") into one that names the creation by its effect
/// index ([`FOLLOWED`]; CR 603.7c).
fn follows_created(before: &[Value], inst: &Value, d: &Value, lead: usize) -> Option<Value> {
    let ev = d.get("event")?;
    let [(name, inner)] = ev.obj()? else {
        return None;
    };
    let set = inner.get("objects").filter(|o| kind(o) == Some("InSet") && kind(args(o)) == Some("Created"))?;
    let n = created_index(before, args(args(set)).int()?)? + lead_of(lead);
    let it = Value::Obj(vec![
        ("kind".to_owned(), Value::Str(FOLLOWED.into())),
        ("args".to_owned(), Value::Int(n)),
    ]);
    let ev = with(ev, name, with(inner, "objects", with(set, "args", it)));
    let op = args(inst).get("operation")?;
    Some(with(inst, "args", with(args(inst), "operation", with(op, "args", with(d, "event", ev)))))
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
    let n = created_index(before, r?)?;
    Some(wrap_held(inst, d, body2, n + lead_of(lead), "created"))
}

/// Rewrites an immediate `CreateDelayedTrigger` whose body names only the group an earlier effect acted
/// on ("those creatures") into [`OP_HELD`]: it holds the group fixed as that effect began (CR 603.7c, 611.2c).
fn held_affected(before: &[Value], inst: &Value, d: &Value, lead: usize) -> Option<Value> {
    if !can_hold(d) {
        return None;
    }
    let mut r = None;
    let body2 = swap_outer(d.get("body")?, &mut r, &|v| {
        args(v).int().filter(|_| kind(v) == Some("Affected"))
    })?;
    let acts = &["CreateContinuousEffect", "SetTapped"];
    let (n, _) = crate::lower::results::mover(before, before.len(), r?, acts).ok()??;
    Some(wrap_held(inst, d, body2, n + lead_of(lead), "affected"))
}

/// Rewrites an immediate `CreateDelayedTrigger` referencing an earlier
/// top-level `Move` (`InZone(Exile, Transition(After, r))`, `Transition(After, r)`,
/// or `One(Result(After, r))` of a search put via `found_read`) into [`OP_HELD`]
/// (CR 603.7c, 400.7).
fn held_exiled(before: &[Value], inst: &Value, d: &Value, lead: usize) -> Option<Value> {
    if !can_hold_if(d) {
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
        return can_hold(d).then(|| wrap_held(inst, d, body2, r + lead_of(lead), "moved"));
    }
    let d = &with_if(d, r, false)?;
    if let Ok(n) = exile_index(before, before.len(), r) {
        return Some(wrap_held(inst, d, body2, n + lead_of(lead), "moved"));
    }
    let n = put_bf_index(before, r)?;
    Some(wrap_held(inst, d, body2, n + lead_of(lead), "created"))
}

/// The `Query` of a cost part of the payment that result `r` made, before it: the
/// object a player paid as the ability resolved (CR 400.7j, 608.2h).
fn paid_query(v: &Value, r: i64) -> Option<i64> {
    if kind(v) != Some("Query") || args(v).get("index").and_then(Value::int) != Some(0) {
        return None;
    }
    let (payment, k, phase, view) =
        crate::lower::filter::cost_objects(args(v).get("objects")?)?;
    (payment.get("Resolution").and_then(Value::int) == Some(r)
        && k == 0
        && phase == "Before"
        && view == "Inputs")
        .then_some(r)
}

/// Rewrites an immediate `CreateDelayedTrigger` whose body reads the object the
/// payment before it made (`CostObjects Before Inputs` of the `PayCost` result
/// `r`) into [`OP_HELD`] holding the set the action that was paid for moved
/// (CR 603.7c, 400.7, 608.2h).
fn held_paid(
    outer: &[Value],
    done: &[Value],
    inst: &Value,
    d: &Value,
    lead: usize,
) -> Option<Value> {
    if done.is_empty() || !can_hold(d) {
        return None;
    }
    let pay = outer.last()?;
    let op = args(pay).get("operation").filter(|_| kind(pay) == Some("Effect"))?;
    if kind(op) != Some("PayCost") {
        return None;
    }
    let r = args(pay).get("result")?.int()?;
    let mut seen = None;
    let body = swap_outer(d.get("body")?, &mut seen, &|v| paid_query(v, r))?;
    seen?;
    let n = i64::try_from(results::start(outer.get(..outer.len().checked_sub(1)?)?).ok()?).ok()?;
    Some(wrap_held(inst, d, body, n + lead_of(lead), "moved"))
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

/// The instruction `inst` that makes a delayed trigger, holding what the move of result `r` made, the
/// one thing of the creating ability its body names, kept under `id` (CR 603.7c, 400.7). "It" is
/// read only of a move of one object (`single`).
pub(in crate::lower) fn held_kept(inst: &Value, r: i64, id: i64, single: bool) -> Option<Value> {
    let op = args(inst).get("operation").filter(|_| kind(inst) == Some("Effect"))?;
    let d = args(op);
    if kind(op) != Some("CreateDelayedTrigger") || !can_hold_if(d) {
        return None;
    }
    let mut seen = None;
    let body = swap_outer(d.get("body")?, &mut seen, &|v| {
        after_exile(v).or_else(|| after_one(v).filter(|_| single)).filter(|&x| x == r)
    })?;
    seen?;
    Some(wrap_held(inst, &with_if(d, r, true)?, body, id, "moved"))
}

/// The condition of a trigger that holds a set: some card of the set has not moved.
fn still_held() -> Value {
    let node = |k: &str, a: Value| Value::Obj(vec![("kind".to_owned(), Value::Str(k.into())), ("args".to_owned(), a)]);
    let obj = |m: [(&str, Value); 2]| Value::Obj(m.map(|(k, v)| (k.to_owned(), v)).into());
    let held = Value::Obj(vec![("kind".to_owned(), Value::Str(HELD_SET.into()))]);
    let some = [("comparison", Value::Str("Greater".into())), ("value", node("Constant", Value::Int(0)))];
    node(
        "Compare",
        obj([("left", node("CountObjects", held)), ("test", node("Compare", obj(some)))]),
    )
}

/// The trigger `d` with its "if" asked of the set it is to hold, the cards that the exile of result
/// `r` moved: "if any of those cards remain exiled", "if you haven't cast the card" (CR 603.4, 400.7).
/// `d` itself when it has none; `None` when it asks something else.
///
/// `unsaid`: a trigger that puts the card still in exile into its owner's graveyard has the "if" too.
/// The parsed card (`b3488947`) gives it as the zone of the card alone.
fn with_if(d: &Value, r: i64, unsaid: bool) -> Option<Value> {
    let c = d.get("intervening_if");
    if null(c) {
        let has = unsaid && unplayed(d);
        return Some(if has { with(d, "intervening_if", still_held()) } else { d.clone() });
    }
    let c = c?;
    let x = args(c);
    let (count, test) = (x.get("left")?, x.get("test")?);
    let (cmp, value) = (args(test).get("comparison")?, args(test).get("value")?);
    let some = [c, count, test, value].map(kind) == [Some("Compare"), Some("CountObjects"), Some("Compare"), Some("Constant")]
        && (cmp.str(), args(value).int()) == (Some("Greater"), Some(0));
    (some && remaining(args(count)) == Some(r)).then(|| {
        crate::fields::read(c);
        with(d, "intervening_if", still_held())
    })
}

/// The result id of the exile whose cards, those of them still in exile, are the set `v`.
fn remaining(v: &Value) -> Option<i64> {
    let a = args(v);
    let exile = |z: &Value| {
        kind(z) == Some("Zone")
            && args(z).get("kind").and_then(Value::str) == Some("Card")
            && args(z).get("scope").and_then(|s| s.get("Shared")).and_then(Value::str) == Some("Exile")
    };
    let member = |f: Option<&Value>| f.filter(|f| kind(f) == Some("InSet")).and_then(|f| after_exile(args(f)));
    match kind(v)? {
        "InZone" => after_exile(v).or_else(|| after_one(v)),
        "Zone" if exile(v) => member(a.get("filter")),
        "Matching" => {
            let z = a.get("objects").filter(|z| exile(z))?;
            (args(z).get("filter").and_then(kind) == Some("Any")).then(|| member(a.get("filter")))?
        }
        _ => None,
    }
}

/// Whether the trigger `d` puts a card still in exile into its owner's graveyard.
fn unplayed(d: &Value) -> bool {
    let ins = d.get("body").and_then(|b| b.get("instructions")).and_then(Value::arr);
    ins.is_some_and(|ins| {
        ins.iter().any(|i| {
            let mv = args(i).get("operation").filter(|o| kind(o) == Some("Move")).map(args);
            mv.is_some_and(|m| {
                m.get("destination").is_some_and(|x| x.get("OwnersGraveyard").is_some())
                    && m.get("objects").is_some_and(|o| kind(o) == Some("InZone"))
            })
        })
    })
}

/// The result id of "it", the one object a move made, bare or still in exile.
fn after_one(v: &Value) -> Option<i64> {
    let one = match kind(v)? {
        "InZone" if args(v).get("zone").and_then(Value::str) == Some("Exile") => args(v).get("objects")?,
        _ => v,
    };
    let x = args(one);
    let after = kind(one) == Some("One")
        && kind(x) == Some("Result")
        && args(x).get("phase").and_then(Value::str) == Some("After")
        && matches!(args(x).get("index").and_then(Value::int), None | Some(0));
    after.then(|| args(x).get("result").and_then(Value::int))?
}

/// Effect index of an earlier `Move` of a `Zone` set, or of the cards an earlier mill or reveal
/// left that pass a test, onto the battlefield (`created::is_creation`, CR 400.7).
fn put_bf_index(before: &[Value], r: i64) -> Option<i64> {
    let i = before
        .iter()
        .position(|x| kind(x) == Some("Effect") && args(x).get("result").and_then(Value::int) == Some(r))?;
    let op = args(&before[i]).get("operation").unwrap_or(&Value::Null);
    let objects = args(op).get("objects").unwrap_or(&Value::Null);
    (kind(op) == Some("Move")
        && args(op).get("destination").and_then(|d| d.get("Battlefield")).is_some()
        && (kind(objects) == Some("Zone")
            || crate::lower::results::matching(objects)
            || super::shown_set::tested(objects)))
    .then_some(())?;
    let marked = crate::lower::results::prefix(before, i).ok()?;
    let upto = marked.as_deref().or(before.get(..=i))?;
    results::index(before.get(..i)?, upto).ok()?
}

/// Rewrites the immediate `CreateDelayedTrigger` `inst` (its arguments `d`) that reads the cards of
/// the exile whose result is `r` ("those cards that are still exiled") into [`OP_HELD`] holding
/// `ObjSet::Moved(n)`, `n` the effect index of the exile (CR 603.7c, 400.7, 608.2c). The exile is the
/// impulse lane's one effect, which leaves the cards in a set register for it (`IMPULSE_EXILE`).
pub(super) fn held_taken(inst: &Value, d: &Value, (r, n): (i64, i64)) -> Option<Value> {
    if !can_hold_if(d) {
        return None;
    }
    let mut seen = None;
    let body = swap_outer(d.get("body")?, &mut seen, &|v| {
        after_exile(v).filter(|&x| x == r)
    })?;
    seen?;
    Some(wrap_held(inst, &with_if(d, r, false)?, body, n, "moved"))
}

/// The instructions with each delayed trigger that reads the cards a pair exiled rewritten to hold
/// them (`m1p_delayed::held_taken`): the immediate trigger, after the permission, whose body counts
/// the exile's result. `lead` is the effects a trigger's own condition puts first.
pub(in crate::lower) fn held_after(ins: &[Value], lead: usize) -> Result<Option<Vec<Value>>, Refusal> {
    let mut out: Option<Vec<Value>> = None;
    for (i, inst) in ins.iter().enumerate() {
        let Some(top) = crate::lower::player_rule::top::exile(inst) else { continue };
        let Some((_, _, false)) = crate::lower::player_rule::top::permission_after(ins, i, &top) else {
            continue;
        };
        let used = i + 2;
        for (j, later) in ins.iter().enumerate().skip(used) {
            let op = args(later).get("operation").unwrap_or(&Value::Null);
            if kind(later) != Some("Effect") || kind(op) != Some("CreateDelayedTrigger") {
                continue;
            }
            let n = i64::try_from(results::start(&ins[..i])? + lead)
                .map_err(|_| shape("impulse result"))?;
            if let Some(v) = super::m1p_delayed::held_taken(later, args(op), (top.result, n)) {
                out.get_or_insert_with(|| ins.to_vec())[j] = v;
            }
        }
    }
    Ok(out)
}

/// Rewrites `CreateDelayedTrigger` inside a nested arm (`If` branch or `Optional`):
/// local `CreateTokens` first, else outer `Move` to exile. `done` is what the player did for the arm, a part of
/// the same list then ([`done_for`]).
fn rewrite_arm((outer, done): (&[Value], &[Value]), body: &Value, lead: usize) -> Option<Value> {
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
        let before = [done, &nested[..k]].concat();
        let made = || held_created(&before, inst, d, 0);
        if let Some(v) = follows_created(&before, inst, d, 0)
            .or_else(made)
            .or_else(|| held_exiled(outer, inst, d, lead))
            .or_else(|| held_paid(outer, done, inst, d, lead))
        {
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
    if crate::lower::ability::trigger_has_lead(x, x.get("event").unwrap_or(&Value::Null)) {
        return None;
    }
    let body = x.get("body")?;
    let new = rewrite(body.get("instructions").and_then(Value::arr)?, 0).ok()??;
    let body = with(body, "instructions", Value::Arr(new));
    Some(with(inst, "args", with(args(inst), "operation", with(op, "args", with(x, "body", body)))))
}

/// The instructions of what a player may do, in the payment before the "if you do" at `j` of `ins`: the shared
/// lowering makes one list of them and its arm (`pay_by_doing`, CR 118.12).
fn done_for(ins: &[Value], j: usize) -> Option<&[Value]> {
    let c = args(&ins[j]).get("condition").filter(|c| kind(c) == Some("PaymentChosen"))?;
    let pay = args(ins.get(j.checked_sub(1)?)?);
    let op = pay.get("operation").filter(|o| kind(o) == Some("PayCost"))?;
    let [part] = args(op).get("cost")?.get("parts")?.arr()? else {
        return None;
    };
    let list = part.get("PlayerAction")?.get("body")?.get("instructions")?.arr()?;
    (pay.get("result")?.int() == args(c).int()).then_some(list)
}

/// Rewrites one top-level instruction at `j` of `ins`, if needed.
fn rewrite_inst(ins: &[Value], j: usize, inst: &Value, lead: usize) -> Option<Value> {
    match kind(inst)? {
        "If" => {
            let mut a = args(inst).clone();
            let mut hit = false;
            for arm in ["then", "otherwise"] {
                let done = done_for(ins, j).filter(|_| arm == "then").unwrap_or(&[]);
                if let Some(new) = rewrite_arm((&ins[..j], done), a.get(arm).unwrap_or(&Value::Null), lead) {
                    a = with(&a, arm, new);
                    hit = true;
                }
            }
            hit.then(|| with(inst, "args", a))
        }
        "Optional" => {
            let a = args(inst);
            let new = rewrite_arm((&ins[..j], &[]), a.get("body").unwrap_or(&Value::Null), lead)?;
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
                .or_else(|| follows_created(&ins[..j], inst, d, lead))
                .or_else(|| held_created(&ins[..j], inst, d, lead))
                .or_else(|| held_exiled(&ins[..j], inst, d, lead))
                .or_else(|| held_affected(&ins[..j], inst, d, lead))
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
    results::index(before.get(..first).unwrap_or(&[]), before.get(..=i).unwrap_or(&[]))?
        .ok_or_else(denied)
}
