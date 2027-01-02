//! `gx-compile::routine::flow`: conditions, "if" and "you may" (CR 608.2c, 608.2d, 603.4) as routine ops.
//!
//! | IR | Ops | CR |
//! |---|---|---|
//! | `Compare(a, cmp, b)` | `a` and `b` through `routine::amount`, then `LT`/`LE`/`EQ`/`NE rD, a, b` (`Gt`, `Ge`: `LT`, `LE` with the operands swapped) | 107.1 |
//! | `Is(o, f)` | `TEST rD, #filter, o` (a gone object gives 0) | 608.2b |
//! | `Not(Is(o, f))` | `TEST rD, #!filter, o` (negation in the filter, so a gone object still gives 0) | 603.4, 608.2b |
//! | `Not(c)`, `All(v)`, `Any(v)` | `EQ rD, rC, #0`; `MIN` over the parts; `MAX` | |
//! | `If { cond, then, otherwise }` | `cond`, `JUMP_IF rD, #then`, otherwise, `JUMP #end`, then: `then`, end | 608.2c |
//! | `AddManaChoice` outside a mana ability ([`mana_pick`]) | `CHOOSE_VALUE rD, #(OPTION_BASE + n)`, then per type `EQ`, `JUMP_IF_NOT`, `ADD_MANA`, `JUMP #end` | 608.2d, 106.4 |
//! | `May(steps)` | `CHOOSE_MAY rD, ctx.controller`, `JUMP_IF_NOT rD, #end`, `steps`, end | 608.2d |
//! | `May([PutFromHand \| PutAttacking \| ChooseCards { n: 1 }])` | the step alone, its `CHOOSE_HAND` "up to one": one pick list and a done, no yes or no | 608.2d |
//! | `May([ChooseCards { n: 1 }, rest..])` | the same pick list, and `rest` only after a card was picked (`COUNT_SET` before the move) | 608.2c, 608.2d |
//! | `May([Sacrifice { one: true } \| ChooseMove \| Discard(1), rest..])` | one up-to-one `CHOOSE_OBJ`/`CHOOSE_HAND` pick list + `MOVE_SET`, guarding `rest` (or its reflexive trigger) on a non-empty set, no yes or no | 608.2d |
//! | `May([PayMust(p) \| Pay(p)])` or `May([PayMust(p) \| Pay(p), Reflexive { after: 0, .. }])` | `Pay(p)` directly (and the guarded `REFLEX`), so `PAY_COST` tests affordability before posing a choice | 118.3, 118.12, 608.2d |
//! | `Intervening(c)` | `cond`, `JUMP_IF rD, #next`, `RET`, next: (first in the routine) | 603.4 |
//!
//! The jump of an `If` is `JUMP_IF` over an `otherwise` arm that comes first in
//! the ops, so a condition whose register is dead (608.2b: a target it read
//! left) is not taken and the `otherwise` arm runs, or, with none, nothing
//! runs (608.2c: an instruction whose condition cannot be met does nothing).
//! A `JUMP_IF_NOT` onto the `then` arm would run it instead, failing open.
//!
//! A `then` branch that is a set loop keeps its own `BATCH_OPEN` and
//! `BATCH_CLOSE`. An intervening "if" is also tested when the trigger's
//! event occurs: [`cond`] gives the trigger row's `Cond` (a count of
//! battlefield objects passing a filter compared with a number, or a
//! filter on the source; `Any` or `All` of two such tests is a compound row,
//! `row::compound`), and an intervening "if" of another shape
//! refuses `engine:intervening if <kind>`. A trigger event's own condition
//! (`Cond::OnEvent`, CR 603.2) gives only the row's `Cond` and no op.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md) "Routine compile"; module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

mod cmps;
mod count;
pub(super) mod may;
pub(in crate::routine) mod once;
mod prime;
pub(crate) mod row;
mod union;
use super::{Compiled, Text, amount, filter_ref, resolve_obj};
use crate::filter::Refusal;
use gx_ir::discard::Discard;
use gx_ir::effect::{Effect, TargetKind};
use gx_ir::filter::{Filter, ObjRef, PlayerRef, SeatDesignation, Zone};
use gx_ir::flow::Cond as C;
use gx_ir::value::{Cmp, Value};
use gx_prog::filter::prop;
pub(super) use may::{can, can_be_impossible, up_to};
pub(super) use row::cast::prologue as cast_prologue;
pub(super) use row::{cond, members};
pub(super) use union::is_batch;
use union::{act, batch_ones_of, draw_or_mill_union, union_draw_or_mill};

/// The `then` arm an `If` compiles; a wrong compile (`optional-pick-body-dropped`) drops it
/// when it is the body after a pick (CR 608.2c).
fn then_arm<'a>(k: &C, then: &'a [Effect]) -> &'a [Effect] {
    if crate::toggle::on("optional-pick-body-dropped") && pick_guard(k) {
        &[]
    } else {
        then
    }
}

/// Whether `k` is "at least one object was picked" (`Compare(Count(Moved(_)), Ge, 1)`).
fn pick_guard(k: &C) -> bool {
    matches!(
        k,
        C::Compare(Value::Count(s), Cmp::Ge, Value::Fixed(1))
            if matches!(&**s, gx_ir::filter::ObjSet::Moved(_))
    )
}

/// Compiles an `If`, `May` or `Intervening` effect `e` into `t`.
pub(super) fn line(e: &Effect, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    if let Some(res) = super::sacrifice::counted_if(e, c, t) {
        return res;
    }
    if let Some(res) = super::until::try_exile_batch(e, c, t) {
        return res;
    }
    super::attach::picked::asked_first(e)?;
    match e {
        Effect::If {
            cond: k,
            then,
            otherwise,
        } if is_batch(k, otherwise) => {
            batch_if(then, c, t)?;
        }
        Effect::If {
            cond: k,
            then,
            otherwise,
        } => {
            // CR 608.2b, 608.2c: a dead condition register does not take the
            // jump, so the `otherwise` arm is the fall-through and the `then`
            // arm sits past an unconditional `JUMP` over it. (A `JUMP_IF_NOT`
            // onto `then`, as 608.2c's plain reading suggests, would run the
            // guarded branch on a condition that cannot be met.)
            let mark = t.next;
            let d = test(k, c, t)?;
            // CR 118.12: "unless they pay {2}. If they do, ..." (both arms: no has a consequence).
            if !otherwise.is_empty() {
                super::pay::unless(k, c, t);
            }
            let jump = hole(t);
            // The condition's result is read by the jump alone: any scratch
            // registers `test` allocated are free for both arms and after.
            t.release(mark, c);
            let (found_before, look_before) = (t.found_live, t.look_used);
            let search_before = t.last_search;
            let p0 = super::pay::ordinal(t);
            let left_before = t.this_way.mark();
            super::created::branch_lines(k, otherwise, c, t)?;
            let left_otherwise = t.this_way.close_arm(left_before);
            let (found_otherwise, look_otherwise) = (t.found_live, t.look_used);
            let search_otherwise = t.last_search;
            let p1 = super::pay::ordinal(t);
            let skip = hole(t);
            let other = t.pc();
            // Only one arm runs, so each may look at a library (CR 608.2c).
            (t.found_live, t.look_used) = (found_before, look_before);
            t.last_search = search_before;
            if matches!(k, gx_ir::flow::Cond::AltCostPaid(_)) && t.effects.len() == 1 {
                t.other_arm = jump..skip;
            }
            super::created::branch_lines(k, then_arm(k, then), c, t)?;
            t.other_arm = 0..0;
            t.this_way.rejoin(left_before, left_otherwise);
            super::pay::close(c, [p0, p1, super::pay::ordinal(t)]);
            t.found_live |= found_otherwise;
            t.look_used |= look_otherwise;
            t.last_search = t.last_search.or(search_otherwise);
            let end = t.pc();
            fill(t, jump, format!("JUMP_IF {d}, #{other}"));
            fill(t, skip, format!("JUMP #{end}"));
        }
        // CR 608.2d: "you may choose one": one decision, "neither" its last option.
        e if super::choose_among::lists(e).is_some() => super::choose_among::effect(e, c, t)?,
        // CR 608.2d: "you may" choose one card of a set is one pick list (a
        // pick per candidate, none the decline) and no yes or no before it:
        // the choice itself is "up to one".
        Effect::May(steps) if up_to_one(steps, PlayerRef::You).is_some() => {
            if let Some(e) = up_to_one(steps, PlayerRef::You) {
                super::line(&e, c, t)?;
            }
        }
        // CR 118.3, 118.12, 608.2d: "you may pay <cost>" (alone or followed by
        // its reflexive trigger) compiles as an optional payment directly, so
        // `PAY_COST` tests affordability before posing a choice (and an
        // any-amount or single-card pick asks one choice without a yes or no).
        Effect::May(steps) if may_pay(steps).is_some() => {
            if let Some(folded) = may_pay(steps) {
                let found_before = t.found_live;
                for i in 0..folded.len() {
                    super::reflexive::step(&folded, i, c, t)?;
                }
                t.found_live |= found_before;
            }
        }
        // CR 608.2d: the controller chooses; no, and the steps are skipped.
        Effect::May(steps) => may::line(steps, c, t)?,
        Effect::MayElse(_) | Effect::MayCast(_) | Effect::MayByElse(..) => may::line_else(e, c, t)?,
        // CR 603.2h, 608.2d: the controller may do the steps, unless the action was taken this turn.
        Effect::MayOnceEachTurn(steps) => once::line(steps, c, t)?,
        // CR 608.2d, 800.4a: the named player chooses (the seat is read first, so
        // a target's controller is read as it last was, CR 608.2h); a player who
        // left the game decides nothing and the steps are skipped.
        Effect::MayBy(who, steps) => may_by(who, steps, c, t)?,
        // CR 603.2: a trigger event's condition is the row's alone.
        Effect::Intervening(C::OnEvent(k)) if t.pc() == t.prologue => cmps::on_event(k, c, t)?,
        // CR 603.10a, 603.4: the subject as it last existed never changes; the row's test holds.
        Effect::Intervening(C::SubjectHadCounters) if t.trigger && t.pc() == t.prologue => {}
        // CR 603.4, 608.2a: false on resolution, the ability does nothing. The
        // target copies precede it but are not effects (CR 608.2h).
        Effect::Intervening(k) if t.pc() == t.prologue => cmps::retest(k, c, t)?,
        Effect::Intervening(_) => return Err("compile:intervening if not first".into()),
        _ => return Err("engine:flow".into()),
    }
    Ok(())
}

/// Compiles `Effect::MayBy(who, steps)`: `CHOOSE_MAY` posed to `who`'s seat.
fn may_by(
    who: &PlayerRef,
    steps: &[Effect],
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    // A suspension inside an open batch would split it (CR 101.4, D4).
    if t.batched {
        return Err("compile:optional decider in a batch".into());
    }
    // One choice of one object by the decider is one pick list, never a yes
    // or no and then a pick: no such form is built for another player.
    let picks = match steps.first() {
        Some(Effect::Sacrifice {
            players: gx_ir::filter::PlayerSet::One(p),
            one: true,
            ..
        }) => p == who,
        Some(Effect::ChooseMove { player: p, .. } | Effect::AttachToChosen { player: p, .. }) => {
            p == who
        }
        Some(Effect::Discard(x)) => matches!(
            **x,
            Discard::Cards { players: gx_ir::filter::PlayerSet::One(p), .. } | Discard::Picked { player: p, .. } if p == *who
        ),
        _ => false,
    };
    if picks || up_to_one(steps, *who).is_some() || may_pay(steps).is_some() {
        return Err("compile:optional pick by another player".into());
    }
    // Wrong compile (rule-wide scenario mutant `MayForced`): never asked.
    if crate::toggle::on("split-found-choice-skipped") {
        return super::created::lines(steps, c, t);
    }
    // A mana ability refuses a `MayBy` in `layout` (CR 605.1a).
    // CR 608.2b, 608.2d: nobody is asked to pick from an empty kept set, or to act on a target
    // that is no longer legal.
    let guard_mark = t.next;
    let first = match steps {
        [Effect::Pick(_), ..] => may::possible(steps, false, c, t)?.map(|x| x.0),
        _ => None,
    };
    let targets = may::required::of_steps(steps, t);
    let none = may::required::emit_live(&targets, first, t)?.map(|can| {
        let at = t.pc() + 2;
        t.lines.push(format!("JUMP_IF {can}, #{at}"));
        t.release(guard_mark, c);
        hole(t)
    });
    let mark = t.next;
    let seat = super::player(who, t)?;
    // Wrong compile (scenario mutant): the controller is asked.
    let seat = if crate::toggle::on("may-by-controller-decides") {
        "ctx.controller".to_string()
    } else {
        seat
    };
    let d = t.reg()?;
    t.lines.push(format!("CHOOSE_MAY r{d}, {seat}"));
    let jump = hole(t);
    t.release(mark, c);
    let found_before = t.found_live;
    may::run_steps(steps, c, t)?;
    t.found_live |= found_before;
    let end = t.pc();
    fill(t, jump, format!("JUMP_IF_NOT r{d}, #{end}"));
    if let Some(none) = none {
        fill(t, none, format!("JUMP #{end}"));
    }
    Ok(())
}

/// Whether `e` moves what an earlier instruction picked: such a set is moved whole, not from within a
/// batch ("exile a creature they chose and their graveyard", CR 608.2c, 608.2f).
fn picked_before(e: &Effect) -> bool {
    matches!(e, Effect::Move(gx_ir::filter::ObjSet::Moved(k), _) if super::pick::kept(*k))
}

/// Whether `e` only deals damage, in one instruction or several at once (CR 608.2c).
pub(super) fn deals(e: &Effect) -> bool {
    match e {
        Effect::Damage { .. } | Effect::DamageFrom { .. } | Effect::DamageExcess { .. } => true,
        Effect::Unpreventable(x) => deals(x),
        Effect::If {
            cond,
            then,
            otherwise,
        } => is_batch(cond, otherwise) && then.iter().all(deals),
        _ => false,
    }
}

/// Whether `e` itself is an instruction that deals damage, a fight included (CR 120.1, 701.14a).
pub(super) fn hurts(e: &Effect) -> bool {
    matches!(
        e,
        Effect::Damage { .. }
            | Effect::DamageFrom { .. }
            | Effect::DamageExcess { .. }
            | Effect::Fight { .. }
            | Effect::FightEach { .. }
    )
}

/// Compiles the `then` arm of a batched `If` into `t`: damage dealt together is one step, and leaves
/// what it was dealt to for a later instruction.
fn batch_if(then: &[Effect], c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    if !t.batched && then.iter().all(deals) {
        let what = super::damage::COLLECTED;
        return super::results::acting(what, c, t, |c, t| one_batch(then, c, t));
    }
    one_batch(then, c, t)
}

/// [`batch_if`] without what it leaves (see [`is_batch`]).
fn one_batch(then: &[Effect], c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    if !t.batched
        && let Some(Effect::Move(_, dest)) = then.first()
        && (t.this_way.read()
            || then.iter().any(picked_before)
            // CR 607.2a: each card exiled together gets its link, so they are moved as one set.
            || super::linked::writes(*dest))
        && then
            .iter()
            .all(|e| matches!(e, Effect::Move(_, d) if d == dest))
    {
        let sets = then
            .iter()
            .filter_map(|e| match e {
                Effect::Move(s, _) => Some(s.clone()),
                _ => None,
            })
            .collect();
        return super::sacrifice::move_this_way(&gx_ir::filter::ObjSet::Union(sets), *dest, c, t);
    }
    if t.batched {
        let prev = core::mem::replace(&mut t.dedup_seats, true);
        if !prev {
            t.batch_seats.clear();
        }
        let lone = t.lone;
        t.lone &= then.len() == 1;
        let mark = t.next;
        let res: Result<(), Refusal> = then.iter().try_for_each(|x| {
            super::line(x, c, t)?;
            t.release(mark, c);
            Ok(())
        });
        t.lone = lone;
        t.dedup_seats = prev;
        if !prev {
            t.batch_seats.clear();
        }
        res?;
    } else if let Some((is_draw, arms)) = draw_or_mill_union(then) {
        union_draw_or_mill(is_draw, &arms, c, t)?;
    } else {
        super::seats::check_union(then, t)?;
        // CR 121.2: draws and mills are not grouped into one simultaneous batch.
        let wrap = !then
            .iter()
            .all(|x| matches!(x, Effect::Draw(..) | Effect::Mill(..)));
        let open = t.lines.len();
        if wrap {
            t.lines.push("BATCH_OPEN".into());
        }
        t.batched = true;
        t.dedup_seats = true;
        t.batch_ones.clear();
        t.batch_seats.clear();
        t.batch_zone_skip = batch_ones_of(then);
        t.after_batch.clear();
        let mark = t.next;
        // CR 611.2e: what is on the objects as they enter is on those of each arm.
        let enter = t.entering.clone();
        let res: Result<(), Refusal> = then.iter().try_for_each(|x| {
            if !crate::toggle::on("entering-first-arm-only") {
                t.entering.clone_from(&enter);
            }
            act(x, c, t)?;
            t.release(mark, c);
            Ok(())
        });
        t.batched = false;
        t.dedup_seats = false;
        t.batch_ones.clear();
        t.batch_seats.clear();
        t.batch_zone_skip.clear();
        if let Err(err) = res {
            t.after_batch.clear();
            return Err(err);
        }
        if wrap {
            super::players::unflushed(t.lines.get(open..).unwrap_or_default())?;
            t.lines.push("BATCH_CLOSE".into());
        }
        super::dest::flush_after_batch(t)?;
    }
    Ok(())
}

/// The effect "you may" (or `decider` may) wraps when it is one choice of one
/// card of `decider`'s own hand, graveyard or milled set (CR 608.2d):
/// `PutFromHand`, `PutAttacking` or a one-card `ChooseCards`, the last made
/// "up to one". The choice then stands alone as a pick list with no yes or no
/// before it.
fn up_to_one(steps: &[Effect], decider: PlayerRef) -> Option<Effect> {
    // Wrong compiles (CR 608.2d): the yes or no comes back before the list,
    // by its own toggle or by the rule-wide `MayForced`'s real-card toggle.
    if crate::toggle::on("may-set-yes-no") || crate::toggle::on("split-found-choice-skipped") {
        return None;
    }
    match steps {
        [e @ (Effect::PutFromHand { upto: 1, .. } | Effect::PutAttacking { .. })]
            if decider == PlayerRef::You =>
        {
            Some(e.clone())
        }
        [Effect::ChooseCards(x)] if x.n == 1 && x.player == decider => {
            let mut x = x.clone();
            x.upto = true;
            Some(Effect::ChooseCards(x))
        }
        // What is kept for a later instruction is what the list picked (CR 608.2c).
        [Effect::Kept(id, e)] if matches!(**e, Effect::ChooseCards(_)) => {
            let one = up_to_one(std::slice::from_ref(&**e), decider)?;
            Some(Effect::Kept(*id, Box::new(one)))
        }
        _ => None,
    }
}

/// Compiles `Effect::May(steps)` as one up-to-one pick list whose empty answer
/// skips `rest` (or its reflexive trigger) when `steps[0]` is a single-object
/// choice by `You` (CR 608.2d); `None` for any other `May`.
fn try_may_pick(
    steps: &[Effect],
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Option<Result<(), Refusal>> {
    use gx_ir::effect::Destination;
    use gx_ir::filter::{ObjSet, PlayerSet, Zone};
    if crate::toggle::on("may-set-yes-no")
        || crate::toggle::on("split-found-choice-skipped")
        || t.batched
    {
        return None;
    }
    let (first, rest) = steps.split_first()?;
    let run = match first {
        Effect::Sacrifice {
            players: PlayerSet::One(PlayerRef::You),
            set:
                ObjSet::Zone {
                    zone: Zone::Battlefield,
                    players: None,
                    ..
                },
            one: true,
        } => super::sacrifice::line_optional(first, c, t),
        Effect::ChooseMove {
            player: PlayerRef::You,
            set:
                ObjSet::Zone {
                    zone: Zone::Battlefield,
                    players: None,
                    ..
                },
            to: Destination::Hand,
        } => super::sacrifice::choose_move_optional(first, c, t),
        // CR 603.12: "you may exile a creature you control. When you do".
        Effect::ChooseAct(x)
            if super::reflexive::moves_picked(x)
                && matches!(rest, [Effect::Reflexive { after: 0, .. }]) =>
        {
            super::choose_act::one_act(x, true, c, t)
        }
        Effect::AttachToChosen {
            player: PlayerRef::You,
            ..
        } => super::attach::choose_host(first, true, c, t),
        // CR 608.2d: "you may attach" is the pick, of none too.
        Effect::KeywordAct(a) => return super::attach::may(a, rest, c, t),
        // CR 608.2d: "you may put a card ... onto the battlefield" lowered as `May([Pick(1), Put])`
        // is one up-to-one pick list with `ENTER`, no yes or no before it.
        Effect::Pick(x) => return may_pick_put(x, rest, c, t),
        // CR 608.2d: one card of the hand to a zone, then more steps: the pick
        // list is the question, and what follows runs only when a card moved.
        Effect::ChooseCards(x) if x.n == 1 && x.player == PlayerRef::You && !rest.is_empty() => {
            reserve_for_rest(rest, t);
            let mut x = x.clone();
            x.upto = true;
            super::line(&Effect::ChooseCards(x), c, t)
        }
        // CR 608.2d, 400.6, 508.4: one card put from hand onto the battlefield
        // (plain, tapped, or tapped and attacking), then steps reading the
        // permanent that arrived (`Created`).
        Effect::PutFromHand { upto: 1, .. } | Effect::PutAttacking { .. }
            if !rest.is_empty()
                && super::created::any_reads(rest)
                && !super::sacrifice::names_set(t, 0) =>
        {
            return Some(may_put_entered(first, rest, c, t));
        }
        Effect::Discard(x)
            if matches!(
                **x,
                Discard::Cards {
                    players: PlayerSet::One(PlayerRef::You),
                    count: Value::Fixed(1),
                    random: false,
                }
            ) =>
        {
            if c.in_mana_ability() {
                return Some(Err("engine:discard in a mana ability".into()));
            }
            may_discard_one(c, t)
        }
        Effect::ChoosePermanent(PlayerRef::You, set) if !rest.is_empty() => {
            return Some(may_choose_permanent(set, rest, None, c, t));
        }
        Effect::Discard(x) => super::discard::may(x, c, t)?,
        _ => return None,
    };
    Some(run.and_then(|()| may_pick_rest(rest, c, t)))
}

/// Folds `May([Pick(1), put])` into one up-to-one pick list with `ENTER` when `put` puts the
/// picked card directly onto the battlefield under `You` or its owner (CR 608.2d).
fn may_pick_put(
    x: &gx_ir::effect::Pick,
    rest: &[Effect],
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Option<Result<(), Refusal>> {
    if rest.len() != 1
        || x.by != PlayerRef::You
        || x.up_to
        || x.pile
        || x.votes
        || x.at_random
        || x.each.is_some()
        || !x.also.is_empty()
        || x.rest.is_some()
        || x.n != Some(Value::Fixed(1))
    {
        return None;
    }
    let mut up = x.clone();
    up.up_to = true;
    if !super::pick::put_of_kept(&up, &rest[0]) {
        return None;
    }
    let pair = [Effect::Pick(Box::new(up)), rest[0].clone()];
    Some(super::created::lines(&pair, c, t))
}

/// Drops members of set register `set` that are not currently on the
/// battlefield (CR 400.7, 614.1a: a replacement may have redirected an entering
/// card to exile or another zone).
fn filter_set_battlefield(set: u8, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    let mark = t.next;
    let bf = super::filter_ref(c, &Filter::Zone(gx_ir::filter::Zone::Battlefield), t)?;
    let (o, ok) = (t.reg()?, t.reg()?);
    let head = t.pc();
    t.lines.push(String::new());
    t.lines.push(format!("TEST r{ok}, {bf}, r{o}"));
    let keep = hole(t);
    t.lines.push(format!("SET_ADD s{set}, r{o}, #1"));
    let next = t.pc();
    t.lines.push(format!("NEXT #{head}"));
    let end = t.pc();
    fill(t, head, format!("FOR_EACH_IN r{o}, s{set}, #{end}"));
    fill(t, keep, format!("JUMP_IF r{ok}, #{next}"));
    t.release(mark, c);
    Ok(())
}

/// Optional single-card put from hand onto the battlefield (plain, tapped, or
/// attacking) whose following steps read `Created(0)` (CR 608.2c, 608.2d).
/// Arms `COLLECT_NEXT s0` only inside the taken branch and filters `s0` to
/// permanents actually on the battlefield before running `rest`.
fn may_put_entered(
    first: &Effect,
    rest: &[Effect],
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let (chosen, skip) = match first {
        Effect::PutFromHand {
            filter,
            upto,
            tapped,
        } => super::put_from_hand::line_collected(filter, *upto, *tapped, c, t)?,
        Effect::PutAttacking { from } => super::m1p::combat::put_attacking_collected(from, c, t)?,
        _ => return Err("engine:flow".into()),
    };
    filter_set_battlefield(0, c, t)?;
    let mark = t.next;
    let d = t.reg()?;
    t.lines.push(format!("COUNT_SET r{d}, s0, #0"));
    let entered = hole(t);
    t.release(mark, c);
    let found_before = t.found_live;
    let step_mark = t.next;
    for i in 0..rest.len() {
        super::reflexive::step(rest, i, c, t)?;
        t.release(step_mark, c);
    }
    t.found_live |= found_before;
    let end = t.pc();
    fill(t, skip, format!("JUMP_IF_NOT r{chosen}, #{end}"));
    fill(t, entered, format!("JUMP_IF_NOT r{d}, #{end}"));
    Ok(())
}

/// The optional pick's discard of one card from the caster's hand (CR 701.9a): a hand pick
/// of up to one, then the move.
fn may_discard_one(c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    let set = super::sacrifice::free_set(t, "discard")?;
    let mark = t.next;
    let f = filter_ref(c, &Filter::Any, t)?;
    let seat = super::player(&PlayerRef::You, t)?;
    let k = t.reg()?;
    super::emit_choose_hand_word(k, &seat, 0, 1, gx_prog::op::choose_hand::HAND, c, t);
    t.lines.push(format!("CHOOSE_HAND r{set}, {f}, r{k}"));
    t.next = mark;
    t.lines.push(format!("MOVE_SET s{set}, #3, #4"));
    super::results::record_discard(t, true);
    Ok(())
}

/// Compiles `May([ChoosePermanent(You, set), rest..])` as one up-to-one pick
/// list over `set` (`min = 0, max = 1`); with no candidate or on `DONE`,
/// `FOR_EACH_IN` skips `rest` (CR 608.2c, 608.2d). `once` is the mark of "only once each turn",
/// written when something was picked (CR 603.2h).
fn may_choose_permanent(
    set: &gx_ir::filter::ObjSet,
    rest: &[Effect],
    once: Option<u8>,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    if c.in_mana_ability() {
        return Err("engine:choose one in a mana ability".into());
    }
    let reg = t.reg()?;
    t.lines.push(format!("LOAD r{reg}, #0"));
    let set_reg = super::attach::pick(set, &PlayerRef::You, (0, 1), c, t)?;
    let head = hole(t);
    if let Some(idx) = once {
        t.lines.push(format!("ONCE_MARK #{idx}"));
    }
    t.picked.push(reg);
    let found_before = t.found_live;
    let step_mark = t.next;
    for i in 0..rest.len() {
        super::reflexive::step(rest, i, c, t)?;
        t.release(step_mark, c);
    }
    t.found_live |= found_before;
    let end = t.pc();
    fill(t, head, format!("FOR_EACH_IN r{reg}, s{set_reg}, #{end}"));
    Ok(())
}

/// The register with the number of objects the pick just written chose, counted before they move:
/// whoever chose one did it, wherever another effect puts it (CR 118.11, 118.12).
fn count_picked(t: &mut Text<'_>) -> Result<u8, Refusal> {
    let moves = |l: &String| l.starts_with("MOVE_SET s");
    let at = t.lines.iter().rposition(moves).ok_or("engine:flow")?;
    let line = t.lines.get(at).ok_or("engine:flow")?.clone();
    let set = line
        .strip_prefix("MOVE_SET s")
        .and_then(|l| l.split(',').next())
        .ok_or("engine:flow")?;
    // No line jumps over the move, and the move reads no register given out here.
    let jumps = |l: &String| l.starts_with("JUMP") || l.starts_with("FOR_EACH");
    if (t.lines.iter()).any(|l| jumps(l) && jump_past(l, at)) {
        return Err("engine:flow".into());
    }
    let mut d = t.reg()?;
    while line.split([' ', ',']).any(|w| w == format!("r{d}")) {
        d = t.reg()?;
    }
    let late = must_arrive();
    let count = format!("COUNT_SET r{d}, s{set}, #0");
    let at = at + usize::from(late);
    t.lines.insert(at, count);
    super::results::line_added(at, t);
    Ok(d)
}

/// Wrong compile (scenario mutant, CR 118.11): a card that does not arrive is no payment.
fn must_arrive() -> bool {
    crate::toggle::on("put-card-must-arrive")
}

/// Whether the jump or loop `l` goes past line `at`.
fn jump_past(l: &str, at: usize) -> bool {
    let to = l.rsplit('#').next().and_then(|n| n.parse::<usize>().ok());
    to.is_none_or(|to| to > at)
}

/// The steps after an optional pick run only when the pick chose an object (CR 608.2d): a
/// lone reflexive trigger runs as itself, anything else behind the count of what was picked.
fn may_pick_rest(rest: &[Effect], c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    if rest.is_empty() {
        return Ok(());
    }
    if let [e] = rest
        && super::reflexive::trigger(e).is_some_and(|x| x.0 == 0)
    {
        super::reflexive::first_of_may(rest, c, t)?;
        return super::line(e, c, t);
    }
    let mark = t.next;
    let d = count_picked(t)?;
    let jump = hole(t);
    t.release(mark, c);
    let found_before = t.found_live;
    let was_quiet = t.this_way.quiet;
    if t.this_way.read() {
        t.this_way.quiet = true;
    }
    let res = super::created::lines(rest, c, t);
    t.this_way.quiet = was_quiet;
    res?;
    t.found_live |= found_before;
    let end = t.pc();
    // Wrong compiles (scenario mutants, CR 118.12): the steps run always, or never.
    let to = match (
        crate::toggle::on("put-card-arm-always"),
        crate::toggle::on("put-card-arm-never"),
    ) {
        (true, _) => format!("JUMP #{}", jump + 1),
        (_, true) => format!("JUMP #{end}"),
        _ => format!("JUMP_IF_NOT r{d}, #{end}"),
    };
    fill(t, jump, to);
    Ok(())
}

/// Reserves `s0` ahead of a pick whose moved set `rest` reads when a step of
/// `rest` collects created objects into `s0` (CR 608.2c).
fn reserve_for_rest(rest: &[Effect], t: &mut Text<'_>) {
    if t.this_way.read()
        && (0..rest.len()).any(|i| super::created::collects(rest, i))
        && !super::sacrifice::names_set(t, 0)
    {
        t.lines.push("SET_OP s0, s0, #0".into());
    }
}

/// Folds `Effect::May` wrapping a single payment (optionally followed by its
/// reflexive trigger, CR 118.3, 118.12, 608.2d) into an optional `Effect::Pay`
/// so `PAY_COST` checks affordability before posing any choice.
fn may_pay(steps: &[Effect]) -> Option<Vec<Effect>> {
    match steps {
        [Effect::PayMust(p) | Effect::Pay(p)] => Some(vec![Effect::Pay(p.clone())]),
        [
            Effect::PayMust(p) | Effect::Pay(p),
            refl @ Effect::Reflexive { after: 0, .. },
        ] => Some(vec![Effect::Pay(p.clone()), refl.clone()]),
        // CR 118.12, 608.2d: "you may tap (or exile) N things. When you do": N
        // or nothing, so a payment the controller may refuse.
        [first, refl @ Effect::Reflexive { after: 0, .. }] => {
            super::reflexive::chosen_payment(first).map(|p| super::reflexive::folded(p, refl))
        }
        _ => None,
    }
}

/// Compiles "add `amount` mana of one type among `colours`" outside a mana
/// ability: the type is chosen as the effect resolves (CR 608.2d, 106.4),
/// `CHOOSE_VALUE rD, #(OPTION_BASE + n), ctx.controller` posing one option
/// per type in W U B R G C order, then one `ADD_MANA` arm per option. A
/// choice limited to the commander's identity (CR 903.4f) refuses here.
pub(super) fn mana_pick(e: &Effect, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    let Effect::AddManaChoice {
        colours,
        amount,
        identity,
    } = e
    else {
        return Err("engine:flow".into());
    };
    let (amount, identity) = (*amount, *identity);
    let n = u16::try_from(colours.len()).unwrap_or(u16::MAX);
    if identity || !(2..=gx_prog::op::OPTION_MAX).contains(&n) {
        return Err("engine:mana choice outside an ability".into());
    }
    let d = t.reg()?;
    let e = t.reg()?;
    t.lines.push(format!(
        "CHOOSE_VALUE r{d}, #{}, {}",
        gx_prog::op::OPTION_BASE + n,
        t.mana_seat()
    ));
    let mut ends = Vec::new();
    for (i, &m) in colours.iter().enumerate() {
        let k = c.adds.len();
        c.adds.push((super::mana_index(m), amount));
        let last = i + 1 == colours.len();
        let skip = (!last).then(|| {
            t.lines.push(format!("EQ r{e}, r{d}, #{i}"));
            hole(t)
        });
        t.lines.push(format!("ADD_MANA {}, k{k}", t.mana_seat()));
        if let Some(at) = skip {
            ends.push(hole(t));
            let next = t.pc();
            fill(t, at, format!("JUMP_IF_NOT r{e}, #{next}"));
        }
    }
    let end = t.pc();
    for at in ends {
        fill(t, at, format!("JUMP #{end}"));
    }
    Ok(())
}

/// A placeholder line, filled once the jump's target is known.
pub(super) fn hole(t: &mut Text<'_>) -> usize {
    let at = t.pc();
    t.lines.push(String::new());
    at
}

pub(super) fn fill(t: &mut Text<'_>, at: usize, l: String) {
    if let Some(x) = t.lines.get_mut(at) {
        *x = l;
    }
}

/// A register operand of `v`'s own, or a new register; never one [`Text::holds`]
/// (a bound value or the held resolutions count: later reads need it).
fn dst(v: &[&str], t: &mut Text<'_>) -> Result<String, Refusal> {
    let bound = |s: &str| t.holds(s);
    let clobber = crate::toggle::on("bound-count-clobbered");
    match v
        .iter()
        .find(|s| s.starts_with('r') && (clobber || !bound(s)))
    {
        Some(r) => Ok((*r).to_owned()),
        None => Ok(format!("r{}", t.reg()?)),
    }
}

/// CR 121.6c, 614.11b: `Not(Compare(Count(MovedWhere(k, f)), >= 1 | > 0))` on
/// a drawn card negates in the filter (`TEST rD, #!f, rN`), so a dead register
/// (replaced draw or empty library) still tests 0 rather than flipping 0 to 1.
fn drawn_not_test(x: &C, c: &mut Compiled, t: &mut Text<'_>) -> Result<Option<String>, Refusal> {
    let (C::Compare(Value::Count(s), Cmp::Ge, Value::Fixed(1))
    | C::Compare(Value::Count(s), Cmp::Gt, Value::Fixed(0))) = x
    else {
        return Ok(None);
    };
    let Some((f, reg)) = super::results::read(s).and_then(|r| Some((r.filter?, r.card(t)?))) else {
        return Ok(None);
    };
    let nf = Filter::Not(Box::new(f.clone()));
    let f = filter_ref(c, &nf, t)?;
    let d = t.reg()?;
    t.lines.push(format!("TEST r{d}, {f}, r{reg}"));
    Ok(Some(format!("r{d}")))
}

/// The ops that leave 1 in a register when `k` holds, else 0; the register.
///
/// `Not(Is(o, f))` pushes the negation into the filter (`Is(o, Not(f))`), as
/// [`fold`] does: `TEST` returns 0 for a dead or gone object regardless of the
/// filter (CR 603.4, 608.2b), whereas a trailing `EQ r, r, #0` would flip 0 to
/// 1. Other `Not` shapes keep the `EQ` path.
pub(super) fn test(k: &C, c: &mut Compiled, t: &mut Text<'_>) -> Result<String, Refusal> {
    Ok(match k {
        // CR 508.1, 508.4: "if you attacked this turn".
        C::Compare(l, op, r) if super::m1p::raid::is_history(l) => {
            super::m1p::raid::compare(l, *op, r, t)?
        }
        C::Compare(l, op, r) => {
            let a = amount(l, c, t)?;
            let least = match (op, r) {
                (Cmp::Gt, Value::Expr(e)) => super::players::least_of_opponents(e, c, t),
                _ => None,
            };
            let b = least.unwrap_or_else(|| amount(r, c, t))?;
            super::m1p::history::compares(l, r, c, t);
            let d = dst(&[&a, &b], t)?;
            let (name, x, y) = match op {
                Cmp::Lt => ("LT", &a, &b),
                Cmp::Le => ("LE", &a, &b),
                Cmp::Gt => ("LT", &b, &a),
                Cmp::Ge => ("LE", &b, &a),
                Cmp::Eq => ("EQ", &a, &b),
                Cmp::Ne => ("NE", &a, &b),
            };
            t.lines.push(format!("{name} {d}, {x}, {y}"));
            d
        }
        C::Prime(n) => prime::test(n, c, t)?,
        C::Is(o, f) => is_cond(*o, f, c, t)?,
        C::Not(x) => match &**x {
            C::Is(o, f) if !matches!(o, ObjRef::Paid(_)) && !asks_bearer(*o, f) => {
                test(&C::Is(*o, Filter::Not(Box::new(f.clone()))), c, t)?
            }
            _ => {
                if let Some(r) = drawn_not_test(x, c, t)? {
                    return Ok(r);
                }
                let r = test(x, c, t)?;
                super::pay::unless(x, c, t);
                t.lines.push(format!("EQ {r}, {r}, #0"));
                r
            }
        },
        C::All(v) | C::Any(v) => {
            let name = if matches!(k, C::All(_)) { "MIN" } else { "MAX" };
            let Some((first, rest)) = v.split_first() else {
                // An empty "all" holds, an empty "any" does not.
                let d = t.reg()?;
                let one = u8::from(matches!(k, C::All(_)));
                t.lines.push(format!("LOAD r{d}, #{one}"));
                return Ok(format!("r{d}"));
            };
            let acc = test(first, c, t)?;
            for x in rest {
                let r = test(x, c, t)?;
                t.lines.push(format!("{name} {acc}, {acc}, {r}"));
            }
            acc
        }
        C::OnEvent(_) => return Err("compile:event condition in a routine".into()),
        C::Paid(n) => return super::pay::cond(*n, c, t),
        // CR 702.33d, 702.33e: total times kicked > 0.
        C::Kicked => self_flag(prop::KICKS, t)?,
        // CR 702.33b, 702.33f: kicked with the `n`th kicker cost.
        C::KickedWith(0) => self_flag(prop::KICK_0, t)?,
        C::KickedWith(1) => self_flag(prop::KICK_1, t)?,
        C::KickedWith(_) => return Err("compile:kicked with n".into()),
        // CR 702.174k: the source's gift was promised.
        C::GiftPromised => self_flag(prop::GIFT_PROMISED, t)?,
        // CR 603.4: the controller against the other seats.
        C::OpponentHasMore(m) => super::players::opponent_more(m, false, false, c, t)?,
        C::Leads(p, m) => super::players::leads(p, m, c, t)?,
        C::HighestAmong(p, f) => super::players::highest(*p, f, c, t)?,
        // CR 726.2, 726.3, 702.179e, 608.2c: seat-valued designation checks.
        C::Holds(d, p) => seat_prop(p, designation(*d), t)?,
        // CR 701.24a, 608.2c: whether the search before searched the library.
        C::Can(e) => return may::act(e, c, t),
        C::LibrarySearched => super::library::library_searched(t)?,
        C::MaxSpeed(p) => seat_prop(p, prop::MAX_SPEED, t)?,
        C::AttacksEnchanted(p) => seat_prop(p, prop::ATTACKS_ENCHANTED, t)?,
        // CR 732.1: the game's designation, read as the instruction runs.
        C::DayNight(d) => super::keyword_act::day_night_is(*d, t)?,
        C::FlipWon => cmps::flip_won(t)?,
        C::FlipWonBy(p) => cmps::flip_won_by(p, t)?,
        C::Kept(p) => super::players::kept::test(p, t)?,
        // CR 102.1, 608.2h: each player is asked alone.
        C::SomePlayer(x) => super::players::who(x, false, c, t)?,
        // Seam M1-IR2 (M1L-22): no routine op reads the subject's counters yet.
        C::SubjectHadCounters
        | C::SubjectCounters(..)
        | C::TributeNotPaid
        | C::DeclaredAttacker => cmps::not_built()?,
        // CR 603.2, 608.2h (seam M1Z-3): built by M1Z-13.
        C::EventSubjectIs(f) => super::m1z_13::event_subject_is(f, c, t)?,
        // CR 500.1, 603.4 (seam M1-combat): built by M1Z-8.
        C::DuringStep(st) => cmps::step_now(*st, t)?,
        C::DuringCombat | C::FirstTurns(_) | C::SorceryTime(_) => cmps::not_built()?,
        C::During(p, whose) => cmps::period_now(*p, *whose, t)?,
        // CR 702.105a, 508.1, 603.4: the source's defending player, again as it resolves.
        C::DefenderHasMostLife => super::players::defender_most_life(t)?,
        // CR 102.1 (seam M1P): built by the history lane.
        C::ActivePlayerIs(p) => super::m1p::history::active(p, t)?,
        C::SamePlayer(a, b) => super::m1p::history::same(a, b, t)?,
        // CR 102.2, 120.3a, 500.4: some opponent's tally of this turn.
        C::OpponentHistory(h, op, n) => super::m1p::history::opponent(*h, *op, n, c, t)?,
        // CR 122.1f, 102.2, 800.4a: some living opponent's seat counters.
        C::OpponentCounters(k, op, n) => super::counter::opponent_counters(*k, *op, n, c, t)?,
        // CR 102.2, 402.3, 800.4a: one living opponent's count of a filter.
        C::OpponentCount(f, op, n) => super::players::opponent_count(f, *op, n, c, t)?,
        C::EchoDue | C::AltCostPaid(_) | C::Renowned | C::SourceCast(_) | C::SourceCastByYou(_) => {
            row::source_test(k, t)?
        }
        // CR 603.2: a condition of the event, the row's alone.
        C::SpellCastFrom(_)
        | C::SpellCastFromCaster(_)
        | C::DefenderCount(..)
        | C::Caused(..)
        | C::FirstStepDraw
        | C::Crafting
        | C::PlayerAttackedYou { .. } => return cmps::not_built(),
    })
}

/// Whether the body's own object has a nonzero property `code`.
fn self_flag(code: u8, t: &mut Text<'_>) -> Result<String, Refusal> {
    let d = t.reg()?;
    t.lines.push(format!("GET r{d}, ctx.self, #{code}"));
    t.lines.push(format!("NE r{d}, r{d}, #0"));
    Ok(format!("r{d}"))
}

/// The `GET` code that asks a seat for designation `d` (CR 726.2, 727.2): the property of the monarch
/// reads any designation, its id in the high byte.
fn designation(d: SeatDesignation) -> u16 {
    u16::from(match d {
        SeatDesignation::Monarch => prop::MONARCH,
        SeatDesignation::Initiative => {
            return u16::from(prop::MONARCH) | (d as u16) << 8;
        }
        SeatDesignation::CitysBlessing => prop::CITYS_BLESSING,
        SeatDesignation::EnduringStory => prop::ENDURING_STORY,
    })
}

/// Seat-valued `GET` property test (`prop::MONARCH`, `prop::MAX_SPEED`).
fn seat_prop(p: &PlayerRef, code: impl Into<u16>, t: &mut Text<'_>) -> Result<String, Refusal> {
    let code = code.into();
    let seat = super::player(p, t)?;
    let d = t.reg()?;
    t.lines.push(format!("GET r{d}, {seat}, #{code}"));
    Ok(format!("r{d}"))
}

/// Whether `f` asks in which zone an object is ("if it's on the battlefield").
fn asks_where(f: &Filter) -> bool {
    match f {
        Filter::Zone(_) => true,
        Filter::AnyOf(v) => !v.is_empty() && v.iter().all(asks_where),
        Filter::AllOf(v) => v.iter().any(asks_where),
        _ => false,
    }
}

/// Compiles `Cond::Is(o, f)` (paid-object `ctx.x`, counter pre-read, or `TEST`, CR 400.7j, 608.2h).
fn is_cond(o: ObjRef, f: &Filter, c: &mut Compiled, t: &mut Text<'_>) -> Result<String, Refusal> {
    if matches!(o, ObjRef::Paid(_)) && !t.paid_cond.is_empty() {
        return paid_test(f, c, t);
    }
    if let Some(r) = bearer_test(o, f, t)? {
        return Ok(r);
    }
    if let Some(r) = super::counters_on::answered(o, f, c, t)? {
        return Ok(r);
    }
    // CR 702.185a: a target that was cast for its warp cost.
    if matches!((o, f), (ObjRef::Target(_), Filter::Warped)) {
        let o = info_obj(o, t)?;
        return row::alt::of(&o, gx_ir::casting::AltCost::Warp, t);
    }
    super::counter_test::guard(o, f, &t.lines, t.targets.len())?;
    // Test-only wrong compile (CR 608.2c): the test of a revealed target is inverted.
    let flipped;
    let f = if crate::toggle::on("direct-reveal-inverts-filter") && matches!(o, ObjRef::Target(_)) {
        flipped = Filter::Not(Box::new(f.clone()));
        &flipped
    } else {
        f
    };
    if let Some(r) = revealed_card(o, f, t)? {
        return Ok(r);
    }
    let here = o == ObjRef::Source && asks_where(f);
    let now = super::targets::asks_zone(f);
    let f = match spell_filter(o, f, t) {
        Some(pf) => super::place_filter(c, &pf),
        None => filter_ref(c, f, t)?,
    };
    let o = match o {
        ObjRef::Target(i) if now => format!("r{i}"),
        _ => info_obj(o, t)?,
    };
    let d = t.reg()?;
    t.lines.push(format!("TEST r{d}, {f}, {o}"));
    if here {
        only_live(d, &o, t)?;
    }
    Ok(format!("r{d}"))
}

/// The test of the type of a face-down permanent an ability targets ("Reveal target face-down
/// permanent. If it's a creature card", CR 701.20a, 708.2a): the permanent is a 2/2 creature
/// whatever it is, so the question is about its printed card. `None` for any other test.
fn revealed_card(o: ObjRef, f: &Filter, t: &mut Text<'_>) -> Result<Option<String>, Refusal> {
    let (ObjRef::Target(i), Filter::Type(ty)) = (o, f) else {
        return Ok(None);
    };
    let down = (t.targets.get(usize::from(i))).is_some_and(|x| x.filter == Filter::FaceDown);
    // Test-only wrong compile: the test reads the permanent.
    if !down || crate::toggle::on("revealed-card-test-reads-permanent") {
        return Ok(None);
    }
    if *ty != gx_ir::filter::CardType::Creature {
        return Err("engine:revealed card type".into());
    }
    let o = info_obj(o, t)?;
    let d = t.reg()?;
    let probe = gx_prog::op::face_can::pack_creature_card(d);
    t.lines.push(format!("SET_FACE {o}, #0, #{probe}"));
    Ok(Some(format!("r{d}")))
}

/// The test `r{d}` of the object `o` that asks where it is (CR 400.7, 603.4: "if it's on the
/// battlefield") is no for one that left. `TEST` answers for a departed one as it last existed (CR
/// 608.2h); `BASE_PT` does not: its register is dead, the jump is not taken and the answer is no.
pub(super) fn only_live(d: u8, o: &str, t: &mut Text<'_>) -> Result<(), Refusal> {
    let live = t.reg()?;
    t.lines.push(format!("BASE_PT r{live}, {o}, #1"));
    t.lines.push(format!("EQ r{live}, r{live}, r{live}"));
    t.lines.push(format!("JUMP_IF r{live}, #{}", t.pc() + 2));
    t.lines.push(format!("LOAD r{d}, #0"));
    Ok(())
}

/// Whether the test asks if the source is its controller's Ring-bearer, or if there is one at all
/// (CR 701.54e).
fn asks_bearer(o: ObjRef, f: &Filter) -> bool {
    match o {
        ObjRef::RingBearer => *f == Filter::Any,
        ObjRef::Source => *f == Filter::SameObject(ObjRef::RingBearer),
        _ => false,
    }
}

/// The register that is 1 when the test of [`asks_bearer`] holds, else 0; `None` for any other test.
/// No Ring-bearer leaves the register of the comparison dead, the jump is not taken and the answer is no.
fn bearer_test(o: ObjRef, f: &Filter, t: &mut Text<'_>) -> Result<Option<String>, Refusal> {
    if !asks_bearer(o, f) {
        return Ok(None);
    }
    let bearer = super::guards::ring_bearer(t)?;
    let (d, same) = (t.reg()?, t.reg()?);
    let with = match o {
        ObjRef::RingBearer => bearer.as_str(),
        _ => "ctx.self",
    };
    t.lines.push(format!("LOAD r{d}, #1"));
    t.lines.push(format!("EQ r{same}, {bearer}, {with}"));
    t.lines.push(format!("JUMP_IF r{same}, #{}", t.pc() + 2));
    t.lines.push(format!("LOAD r{d}, #0"));
    Ok(Some(format!("r{d}")))
}

/// The filter `f` when it asks if the target `o`, a spell on the stack, was kicked (CR 702.33d).
/// `None` for any other test, which [`filter_ref`] compiles or refuses.
fn spell_filter(o: ObjRef, f: &Filter, t: &Text<'_>) -> Option<gx_prog::filter::Filter> {
    let ObjRef::Target(i) = o else {
        return None;
    };
    let spell = TargetKind::Object(Zone::Stack);
    (t.targets.get(usize::from(i))?.kind == spell)
        .then(|| crate::filter::compile_spell(f, t.st).ok())
        .flatten()
        .filter(gx_prog::filter::Filter::reads_paid_option)
}

/// The test `f` of the paid object, read from its bit of `ctx.x`: one filter
/// or two, the first the lowest bit (`spell_legs::MATCHES`).
fn paid_test(f: &Filter, c: &mut Compiled, t: &mut Text<'_>) -> Result<String, Refusal> {
    c.x = true;
    let at = t.paid_cond.iter().position(|x| x == f);
    let d = t.reg()?;
    match (t.paid_cond.len(), at) {
        (1, _) => t.lines.push(format!("NE r{d}, ctx.x, #0")),
        (2, Some(1)) => t.lines.push(format!("LT r{d}, #1, ctx.x")),
        (2, Some(0)) => {
            t.lines.push(format!("LT r{d}, #1, ctx.x"));
            t.lines.push(format!("MUL r{d}, r{d}, #2"));
            t.lines.push(format!("NE r{d}, r{d}, ctx.x"));
        }
        _ => return Err("compile:paid object two reads".into()),
    }
    Ok(format!("r{d}"))
}

/// Object operand for an information read (`Cond::Is` / `TEST`, CR 608.2h):
/// reads a target through its saved pre-move copy when the body moves it.
fn info_obj(o: ObjRef, t: &mut Text<'_>) -> Result<String, Refusal> {
    match o {
        ObjRef::Target(i) => Ok(format!("r{}", t.copy(i))),
        _ => resolve_obj(o, t),
    }
}
