//! Alternative-cost branch-gated targets for [`super::spell_routine`]
//! (CR 118.9, 601.2c, 702.96a, 702.148a): `UnpaidAltOnly` targets must only be
//! read in the unpaid branch of `Cond::AltCostPaid`, `PaidAltOnly` only in the
//! paid branch. Their masks live on the face's `ALTERNATIVE` casting record.

use gx_ir::effect::{Body, Effect, TargetKind};
use gx_ir::flow::Cond;

use super::Row;
use crate::filter::Refusal;
use crate::routine;

#[derive(Clone, Copy, PartialEq)]
enum Branch {
    Outside,
    Paid,
    Unpaid,
}

fn note(ctx: Branch, out: &mut [u8; 2], m: u8) {
    if ctx != Branch::Paid {
        out[0] |= m;
    }
    if ctx != Branch::Unpaid {
        out[1] |= m;
    }
}

fn walk(list: &[Effect], ctx: Branch, out: &mut [u8; 2]) {
    for e in list {
        match e {
            Effect::If {
                cond,
                then,
                otherwise,
            } => {
                note(ctx, out, routine::targets::cond_mask(cond));
                let (t_ctx, e_ctx) = match (ctx, cond) {
                    (Branch::Outside, Cond::AltCostPaid) => (Branch::Paid, Branch::Unpaid),
                    (Branch::Outside, Cond::Not(x)) if matches!(**x, Cond::AltCostPaid) => {
                        (Branch::Unpaid, Branch::Paid)
                    }
                    _ => (ctx, ctx),
                };
                walk(then, t_ctx, out);
                walk(otherwise, e_ctx, out);
            }
            Effect::May(v) => walk(v, ctx, out),
            Effect::ForEachPlayer(x) => walk(&x.body, ctx, out),
            Effect::ChooseOne(a) => a.iter().for_each(|v| walk(v, ctx, out)),
            Effect::ChooseAmong(a) => a.iter().for_each(|v| walk(v, ctx, out)),
            Effect::Modal(m) => m.modes.iter().for_each(|(_, v)| walk(v, ctx, out)),
            Effect::ModalPick(p) => p.modal.modes.iter().for_each(|(_, v)| walk(v, ctx, out)),
            other => note(
                ctx,
                out,
                routine::targets::mask(core::slice::from_ref(other)),
            ),
        }
    }
}

/// Validates every `UnpaidAltOnly` / `PaidAltOnly` target of spell body `b`
/// and writes their target masks onto `row`'s alternative-cost casting record.
pub(super) fn apply(row: &mut Row, b: &Body) -> Result<(), Refusal> {
    let (mut unpaid, mut paid) = (0u8, 0u8);
    for (i, t) in b.targets.iter().take(8).enumerate() {
        match t.kind {
            TargetKind::UnpaidAltOnly(_) => unpaid |= 1 << i,
            TargetKind::PaidAltOnly(_) => paid |= 1 << i,
            _ => {}
        }
    }
    if (unpaid | paid) == 0 {
        return Ok(());
    }
    let Some(rec) = row.casting.records.iter_mut().find(|r| r.alternative()) else {
        return Err("compile:alt target without alternative cost".into());
    };
    if crate::walk::all(&b.effects)
        .iter()
        .any(|e| matches!(e, Effect::Modal(_) | Effect::ModalPick(_)))
    {
        return Err("compile:alt target in modes".into());
    }
    if b.divided.is_some() || routine::targets::share_mask(&b.effects) != 0 {
        return Err("compile:alt target divided".into());
    }
    let mut out = [0u8; 2];
    walk(&b.effects, Branch::Outside, &mut out);
    if out[0] & paid != 0 {
        return Err("compile:alt target outside paid branch".into());
    }
    if out[1] & unpaid != 0 {
        return Err("compile:alt target outside unpaid branch".into());
    }
    rec.unpaid_targets = unpaid;
    rec.paid_targets = paid;
    Ok(())
}
