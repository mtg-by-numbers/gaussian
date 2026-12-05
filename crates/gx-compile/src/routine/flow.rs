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
//! filter on the source), and an intervening "if" of another shape
//! refuses `engine:intervening if <kind>`. A trigger event's own condition
//! (`Cond::OnEvent`, CR 603.2) gives only the row's `Cond` and no op.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md) "Routine compile"; module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

mod cmps;
mod count;
mod row;

use super::{Compiled, Text, amount, filter_ref_regs, resolve_obj};
use crate::filter::Refusal;
use gx_ir::effect::{Effect, Recipient};
use gx_ir::filter::{Filter, ObjRef, ObjSet, PlayerRef, PlayerSet};
use gx_ir::flow::Cond as C;
use gx_ir::value::{Cmp, Value};
use gx_prog::filter::{prop, seats};
pub(super) use row::cond;

/// Whether `Effect::If { cond, then, otherwise }` is a simultaneous union batch
/// sentinel (`Cond::OnEvent(Cond::All([]))` with empty `otherwise`, CR 608.2f).
fn is_batch(k: &C, otherwise: &[Effect]) -> bool {
    otherwise.is_empty()
        && matches!(k, C::OnEvent(inner) if matches!(&**inner, C::All(v) if v.is_empty()))
}

/// Every single-object arm in `arms`, deduplicated, so zone loops in the same
/// simultaneous batch skip objects already handled by a single-object arm.
fn batch_ones_of(arms: &[Effect]) -> Vec<ObjRef> {
    let mut out = Vec::new();
    for a in arms {
        let one = match a {
            Effect::Destroy(ObjSet::One(o))
            | Effect::DestroyNoRegen(ObjSet::One(o))
            | Effect::Counter(ObjSet::One(o))
            | Effect::Tap(ObjSet::One(o))
            | Effect::Untap(ObjSet::One(o))
            | Effect::Move(ObjSet::One(o), _)
            | Effect::AddCounters {
                on: ObjSet::One(o), ..
            }
            | Effect::Damage {
                to: Recipient::Objects(ObjSet::One(o)),
                ..
            } => Some(*o),
            Effect::Damage {
                to: Recipient::Target(i),
                ..
            } => Some(ObjRef::Target(*i)),
            _ => None,
        };
        if let Some(o) = one
            && !out.contains(&o)
        {
            out.push(o);
        }
    }
    out
}

/// If `then` is a 2+-arm union of single-player `Draw` (or all `Mill`) with an
/// identical amount expression, returns `(is_draw, arms)` for [`union_draw_or_mill`].
fn draw_or_mill_union(then: &[Effect]) -> Option<(bool, Vec<(&PlayerRef, &Value)>)> {
    if then.len() < 2 {
        return None;
    }
    let (is_draw, first_n) = match then.first()? {
        Effect::Draw(PlayerSet::One(_), n) => (true, n),
        Effect::Mill(PlayerSet::One(_), n) => (false, n),
        _ => return None,
    };
    let mut arms = Vec::with_capacity(then.len());
    for e in then {
        match (is_draw, e) {
            (true, Effect::Draw(PlayerSet::One(p), n))
            | (false, Effect::Mill(PlayerSet::One(p), n))
                if n == first_n =>
            {
                arms.push((p, n));
            }
            _ => return None,
        }
    }
    Some((is_draw, arms))
}

/// Compiles a union of single-player `Draw` or `Mill` arms (CR 121.2c, 608.2h):
/// evaluates the shared amount once before any zone mutation, then walks live
/// seats in APNAP order via `FOR_EACH_SEAT` so active player acts first and any
/// runtime overlap (e.g. `Target(0) == ctx.controller`) acts once.
fn union_draw_or_mill(
    is_draw: bool,
    arms: &[(&PlayerRef, &Value)],
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let Some(&(_, n0)) = arms.first() else {
        return Ok(());
    };
    c.library = true;
    let amt = amount(n0, c, t)?;
    let mut seen = Vec::with_capacity(arms.len());
    let mut ops = Vec::with_capacity(arms.len());
    for &(p, _) in arms {
        if !seen.contains(p) {
            seen.push(*p);
            ops.push(super::player(p, t)?);
        }
    }
    let r_s = t.reg()?;
    let r_eq = t.reg()?;
    let head = hole(t);
    if ops.first().is_none_or(|op| op != "ctx.controller") {
        t.lines.push(format!("LOAD r{r_eq}, #0"));
    }
    let mut jumps = Vec::with_capacity(ops.len());
    for p_op in &ops {
        t.lines.push(format!("EQ r{r_eq}, r{r_s}, {p_op}"));
        jumps.push(hole(t));
    }
    let skip = hole(t);
    let do_op = t.pc();
    let name = if is_draw { "DRAW" } else { "MILL" };
    t.lines.push(format!("{name} r{r_s}, {amt}"));
    let next_pc = t.pc();
    t.lines.push(format!("NEXT #{head}"));
    let end = t.pc();
    fill(
        t,
        head,
        format!("FOR_EACH_SEAT r{r_s}, #{}, #{end}", seats::ALL),
    );
    for at in jumps {
        fill(t, at, format!("JUMP_IF r{r_eq}, #{do_op}"));
    }
    fill(t, skip, format!("JUMP #{next_pc}"));
    Ok(())
}

/// Compiles an `If`, `May` or `Intervening` effect `e` into `t`.
pub(super) fn line(e: &Effect, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    match e {
        Effect::If {
            cond: k,
            then,
            otherwise,
        } if is_batch(k, otherwise) => {
            if t.batched {
                for x in then {
                    super::line(x, c, t)?;
                }
            } else if let Some((is_draw, arms)) = draw_or_mill_union(then) {
                union_draw_or_mill(is_draw, &arms, c, t)?;
            } else {
                super::seats::check_union(then, t.targets)?;
                // CR 121.2: draws and mills are not grouped into one simultaneous batch.
                let wrap = !then
                    .iter()
                    .all(|x| matches!(x, Effect::Draw(..) | Effect::Mill(..)));
                if wrap {
                    t.lines.push("BATCH_OPEN".into());
                }
                t.batched = true;
                t.batch_ones.clear();
                t.batch_seats.clear();
                t.batch_zone_skip = batch_ones_of(then);
                let res = then.iter().try_for_each(|x| super::line(x, c, t));
                t.batched = false;
                t.batch_ones.clear();
                t.batch_seats.clear();
                t.batch_zone_skip.clear();
                res?;
                if wrap {
                    t.lines.push("BATCH_CLOSE".into());
                }
            }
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
            let d = test(k, c, t)?;
            let jump = hole(t);
            // The test of a bound count against a number is read by the jump
            // alone: its fresh register is free for the arms and the next
            // branch (a ladder of them, "investigate once for each ...").
            if let (C::Compare(Value::Bound(_), _, Value::Fixed(_)), Some(n)) =
                (k, d.strip_prefix('r').and_then(|n| n.parse::<u8>().ok()))
                && n + 1 == t.next
                && !t.bound_values.iter().any(|b| b.1 == n)
            {
                t.next = n;
            }
            for x in otherwise {
                super::line(x, c, t)?;
            }
            let skip = hole(t);
            let other = t.pc();
            super::created::lines(then, c, t)?;
            let end = t.pc();
            fill(t, jump, format!("JUMP_IF {d}, #{other}"));
            fill(t, skip, format!("JUMP #{end}"));
        }
        // CR 608.2d: "you may choose one": one decision, with "neither" its last option.
        Effect::May(steps) if matches!(steps.as_slice(), [Effect::ChooseOne(_)]) => {
            if let [Effect::ChooseOne(arms)] = steps.as_slice() {
                choose_one(arms, true, c, t)?;
            }
        }
        Effect::ChooseOne(arms) => choose_one(arms, false, c, t)?,
        // CR 608.2d: the controller chooses; no, and the steps are skipped.
        Effect::May(steps) => {
            // A mana ability refuses a `May` in `layout` (CR 605.1a).
            let d = t.reg()?;
            t.lines.push(format!("CHOOSE_MAY r{d}, ctx.controller"));
            let jump = hole(t);
            for x in steps {
                super::line(x, c, t)?;
            }
            let end = t.pc();
            fill(t, jump, format!("JUMP_IF_NOT r{d}, #{end}"));
        }
        // CR 603.2: a trigger event's condition is the row's alone.
        Effect::Intervening(C::OnEvent(_)) if t.pc() == t.prologue => {}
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

/// Compiles "choose one of two instruction lists" (CR 608.2d, 700.2):
/// `CHOOSE_VALUE rD, #(OPTION_BASE + n), ctx.controller` poses the numbered
/// options, option 0 the first list and option 1 the second; with `neither`
/// (the "may" around the choice) option 2 does neither. One decision, so a
/// reader never sees a yes or no.
fn choose_one(
    arms: &[Vec<Effect>; 2],
    neither: bool,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let d = t.reg()?;
    let n = if neither { 3 } else { 2 };
    t.lines.push(format!(
        "CHOOSE_VALUE r{d}, #{}, ctx.controller",
        gx_prog::op::OPTION_BASE + n
    ));
    let none = if neither {
        let e = t.reg()?;
        t.lines.push(format!("EQ r{e}, r{d}, #2"));
        Some((e, hole(t)))
    } else {
        None
    };
    let second = hole(t);
    for x in &arms[0] {
        super::line(x, c, t)?;
    }
    let skip = hole(t);
    let at_second = t.pc();
    for x in &arms[1] {
        super::line(x, c, t)?;
    }
    let end = t.pc();
    if let Some((e, at)) = none {
        fill(t, at, format!("JUMP_IF r{e}, #{end}"));
    }
    fill(t, second, format!("JUMP_IF r{d}, #{at_second}"));
    fill(t, skip, format!("JUMP #{end}"));
    Ok(())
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
        "CHOOSE_VALUE r{d}, #{}, ctx.controller",
        gx_prog::op::OPTION_BASE + n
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
        t.lines.push(format!("ADD_MANA ctx.controller, k{k}"));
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
fn hole(t: &mut Text<'_>) -> usize {
    let at = t.pc();
    t.lines.push(String::new());
    at
}

fn fill(t: &mut Text<'_>, at: usize, l: String) {
    if let Some(x) = t.lines.get_mut(at) {
        *x = l;
    }
}

/// A register operand of `v`'s own, or a new register; never one that holds
/// a bound value, which later reads of the binding still need (CR 608.2h).
fn dst(v: &[&str], t: &mut Text<'_>) -> Result<String, Refusal> {
    let bound = |s: &str| t.bound_values.iter().any(|b| s == format!("r{}", b.1));
    let clobber = crate::toggle::on("bound-count-clobbered");
    match v
        .iter()
        .find(|s| s.starts_with('r') && (clobber || !bound(s)))
    {
        Some(r) => Ok((*r).to_owned()),
        None => Ok(format!("r{}", t.reg()?)),
    }
}

/// The ops that leave 1 in a register when `k` holds, else 0; the register.
///
/// `Not(Is(o, f))` pushes the negation into the filter (`Is(o, Not(f))`), as
/// [`fold`] does: `TEST` returns 0 for a dead or gone object regardless of the
/// filter (CR 603.4, 608.2b), whereas a trailing `EQ r, r, #0` would flip 0 to
/// 1. Other `Not` shapes keep the `EQ` path.
fn test(k: &C, c: &mut Compiled, t: &mut Text<'_>) -> Result<String, Refusal> {
    Ok(match k {
        // CR 508.1, 508.4: "if you attacked this turn".
        C::Compare(l, op, r) if super::m1p::raid::is_history(l) => {
            super::m1p::raid::compare(l, *op, r, t)?
        }
        C::Compare(l, op, r) => {
            let (a, b) = (amount(l, c, t)?, amount(r, c, t)?);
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
        C::Is(o, f) => {
            super::counter_test::guard(*o, f, &t.lines, t.targets.len())?;
            let f = filter_ref_regs(c, f, t)?;
            let o = info_obj(*o, t)?;
            let d = t.reg()?;
            t.lines.push(format!("TEST r{d}, {f}, {o}"));
            format!("r{d}")
        }
        C::Not(x) => match &**x {
            C::Is(o, f) => test(&C::Is(*o, Filter::Not(Box::new(f.clone()))), c, t)?,
            _ => {
                let r = test(x, c, t).inspect(|_| super::pay::unless(x, t))?;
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
        C::Kicked => {
            let d = t.reg()?;
            t.lines
                .push(format!("GET r{d}, ctx.self, #{}", prop::KICKS));
            t.lines.push(format!("NE r{d}, r{d}, #0"));
            format!("r{d}")
        }
        // CR 702.33b, 702.33f: kicked with the `n`th kicker cost.
        C::KickedWith(n) => {
            let p = match n {
                0 => prop::KICK_0,
                1 => prop::KICK_1,
                _ => return Err("compile:kicked with n".into()),
            };
            let d = t.reg()?;
            t.lines.push(format!("GET r{d}, ctx.self, #{p}"));
            t.lines.push(format!("NE r{d}, r{d}, #0"));
            format!("r{d}")
        }
        // CR 702.174k: the source's gift was promised.
        C::GiftPromised => {
            let d = t.reg()?;
            t.lines
                .push(format!("GET r{d}, ctx.self, #{}", prop::GIFT_PROMISED));
            t.lines.push(format!("NE r{d}, r{d}, #0"));
            format!("r{d}")
        }
        // CR 603.4: the controller against the other seats.
        C::OpponentHasMore(m) => super::players::opponent_more(m, false, c, t)?,
        C::HighestAmong(p, f) => super::players::highest(*p, f, c, t)?,
        // CR 726.2, 726.3, 608.2c: the seat's monarch designation, read when
        // the branch is reached; 0 for every seat with no monarch.
        C::Monarch(p) => {
            let seat = super::player(p, t)?;
            let d = t.reg()?;
            t.lines
                .push(format!("GET r{d}, {seat}, #{}", prop::MONARCH));
            format!("r{d}")
        }
        // Seam M1-IR2 (M1L-22): no routine op reads the subject's counters yet.
        C::SubjectHadCounters => return Err("engine:condition not built".into()),
        // CR 603.2, 608.2h (seam M1Z-3): built by M1Z-13.
        C::EventSubjectIs(f) => super::m1z_13::event_subject_is(f, c, t)?,
        // CR 500.1, 603.4 (seam M1-combat): built by M1Z-8.
        C::DuringStep(_) => return Err("engine:condition not built".into()),
        // CR 102.1 (seam M1P): built by the history lane.
        C::ActivePlayerIs(p) => super::m1p::history::active(p, t)?,
        // CR 102.2, 120.3a, 500.4: some opponent's tally of this turn.
        C::OpponentHistory(h, op, n) => super::m1p::history::opponent(*h, *op, n, c, t)?,
    })
}

/// Object operand for an information read (`Cond::Is` / `TEST`, CR 608.2h):
/// reads a target through its saved pre-move copy when the body moves it.
fn info_obj(o: ObjRef, t: &mut Text<'_>) -> Result<String, Refusal> {
    match o {
        ObjRef::Target(i) => Ok(format!("r{}", t.copy(i))),
        _ => resolve_obj(o, t),
    }
}
