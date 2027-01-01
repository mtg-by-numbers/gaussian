//! `gx-compile::routine::flow::union`: the simultaneous union batch of an `If` (CR 608.2f):
//! the batch sentinel, the objects its single arms handle, and the shared-amount `Draw` or `Mill` union (CR 121.2c, 608.2h).

use super::super::{Compiled, Text, amount};
use super::{fill, hole};
use crate::filter::Refusal;
use gx_ir::effect::{Effect, Recipient};
use gx_ir::filter::{ObjRef, ObjSet, PlayerRef, PlayerSet};
use gx_ir::flow::Cond as C;
use gx_ir::value::Value;
use gx_prog::filter::seats;

/// Whether `Effect::If { cond, then, otherwise }` is a simultaneous union batch
/// sentinel (`Cond::OnEvent(Cond::All([]))` with empty `otherwise`, CR 608.2f).
pub(crate) fn is_batch(k: &C, otherwise: &[Effect]) -> bool {
    otherwise.is_empty()
        && matches!(k, C::OnEvent(inner) if matches!(&**inner, C::All(v) if v.is_empty()))
}

/// Compiles arm `x` of an open batch. An arm that is itself a batch is an act
/// of its own ("a counter on this and a counter on that", CR 608.2c, 122.1):
/// the members of its union act once each, whatever a sibling arm names, so an
/// object two acts name gets both. Any other arm is a member of the open
/// batch's union and skips what an earlier member handled.
pub(super) fn act(x: &Effect, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    let Effect::If {
        cond,
        then,
        otherwise,
    } = x
    else {
        return super::super::line(x, c, t);
    };
    // Wrong compile (scenario mutant): the acts are one union.
    if !is_batch(cond, otherwise) || crate::toggle::on("separate-acts-are-one-union") {
        return super::super::line(x, c, t);
    }
    let ones = core::mem::take(&mut t.batch_ones);
    let seats = core::mem::take(&mut t.batch_seats);
    let skip = core::mem::replace(&mut t.batch_zone_skip, batch_ones_of(then));
    let lone = core::mem::replace(&mut t.lone, true);
    let res = super::super::line(x, c, t);
    t.lone = lone;
    (t.batch_ones, t.batch_seats, t.batch_zone_skip) = (ones, seats, skip);
    res
}

/// Every single-object arm in `arms`, deduplicated, so zone loops in the same
/// simultaneous batch skip objects already handled by a single-object arm.
pub(super) fn batch_ones_of(arms: &[Effect]) -> Vec<ObjRef> {
    let mut out = Vec::new();
    for a in arms {
        let one = match a {
            Effect::Destroy(ObjSet::One(o))
            | Effect::DestroyNoRegen(ObjSet::One(o))
            | Effect::Counter(ObjSet::One(o), _)
            | Effect::CounterWhen {
                on: ObjSet::One(o), ..
            }
            | Effect::Tap(ObjSet::One(o))
            | Effect::Untap(ObjSet::One(o))
            | Effect::Move(ObjSet::One(o), _)
            | Effect::PutOntoBattlefieldWithCounters {
                set: ObjSet::One(o),
                ..
            }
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
pub(super) fn draw_or_mill_union(then: &[Effect]) -> Option<(bool, Vec<(&PlayerRef, &Value)>)> {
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
pub(super) fn union_draw_or_mill(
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
            ops.push(super::super::player(p, t)?);
        }
    }
    if is_draw {
        return walk("DRAW", &ops, &amt, true, t);
    }
    super::super::mill_this_way::at_once(&amt, c, t, |split, t| walk("MILL", &ops, &amt, split, t))
}

/// The seat loop of [`union_draw_or_mill`]: `name` of `amt` for each seat among `ops`, in one batch unless
/// `split`.
fn walk(
    name: &str,
    ops: &[String],
    amt: &str,
    split: bool,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let r_s = t.reg()?;
    let r_eq = t.reg()?;
    if !split {
        t.lines.push("BATCH_OPEN".into());
    }
    let head = hole(t);
    if ops.first().is_none_or(|op| op != "ctx.controller") {
        t.lines.push(format!("LOAD r{r_eq}, #0"));
    }
    let mut jumps = Vec::with_capacity(ops.len());
    for p_op in ops {
        t.lines.push(format!("EQ r{r_eq}, r{r_s}, {p_op}"));
        jumps.push(hole(t));
    }
    let skip = hole(t);
    let do_op = t.pc();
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
    if !split {
        t.lines.push("BATCH_CLOSE".into());
    }
    Ok(())
}
