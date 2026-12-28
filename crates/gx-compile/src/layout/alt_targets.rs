//! Alternative-cost branch-gated targets for [`super::spell_routine`]
//! (CR 118.9, 601.2c, 702.96a, 702.148a): `UnpaidAltOnly` targets must only be
//! read in the unpaid branch of `Cond::AltCostPaid`, `PaidAltOnly` only in the
//! paid branch. Their masks live on the face's `ALTERNATIVE` casting record.

use gx_ir::effect::{Body, Effect, TargetKind};
use gx_ir::flow::Cond;

use super::Row;
use crate::filter::Refusal;
use crate::routine;

const OUTSIDE: u8 = 0;
const PAID: u8 = 1;
const UNPAID: u8 = 2;

fn note(ctx: u8, out: &mut [u8; 2], m: u8) {
    out[0] |= if ctx != PAID { m } else { 0 };
    out[1] |= if ctx != UNPAID { m } else { 0 };
}

fn walk(list: &[Effect], ctx: u8, out: &mut [u8; 2]) {
    for e in list {
        match e {
            Effect::If {
                cond,
                then,
                otherwise,
            } => {
                note(ctx, out, routine::targets::cond_mask(cond));
                let (t, f) = match (ctx, cond) {
                    (OUTSIDE, Cond::AltCostPaid(_)) => (PAID, UNPAID),
                    (OUTSIDE, Cond::Not(x)) if matches!(**x, Cond::AltCostPaid(_)) => {
                        (UNPAID, PAID)
                    }
                    _ => (ctx, ctx),
                };
                walk(then, t, out);
                walk(otherwise, f, out);
            }
            Effect::May(v) | Effect::MayOnceEachTurn(v) => walk(v, ctx, out),
            Effect::MayBy(p, v) => {
                note(ctx, out, routine::targets::player_mask(*p));
                walk(v, ctx, out);
            }
            Effect::ForEachPlayer(x) => walk(&x.body, ctx, out),
            Effect::MayByElse(p, a) => {
                note(ctx, out, routine::targets::player_mask(*p));
                a.iter().for_each(|v| walk(v, ctx, out));
            }
            Effect::ChooseAmongBy(p, a) => {
                note(ctx, out, routine::targets::player_mask(*p));
                a.iter().for_each(|v| walk(v, ctx, out));
            }
            Effect::GainControlThen(p, o, v) => {
                let om = match *o {
                    gx_ir::filter::ObjRef::Target(i) if i < 8 => 1u8 << i,
                    _ => 0,
                };
                note(ctx, out, routine::targets::player_mask(*p) | om);
                walk(v, ctx, out);
            }
            Effect::ChooseOne(a) | Effect::MayElse(a) | Effect::MayCast(a) => {
                a.iter().for_each(|v| walk(v, ctx, out))
            }
            Effect::ChooseAmong(a) | Effect::ChooseSubset(a) => {
                a.iter().for_each(|v| walk(v, ctx, out))
            }
            Effect::Modal(m) => m.modes.iter().for_each(|(_, v)| walk(v, ctx, out)),
            Effect::ModalPick(p) => p.modal.modes.iter().for_each(|(_, v)| walk(v, ctx, out)),
            Effect::ModalWeighted(p) => p
                .pick
                .modal
                .modes
                .iter()
                .for_each(|(_, v)| walk(v, ctx, out)),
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
    if crate::walk::all(&b.effects).iter().any(|e| {
        matches!(
            e,
            Effect::Modal(_) | Effect::ModalPick(_) | Effect::ModalWeighted(_)
        )
    }) {
        return Err("compile:alt target in modes".into());
    }
    if b.divided.is_some() || routine::targets::share_mask(&b.effects) != 0 {
        return Err("compile:alt target divided".into());
    }
    let mut out = [0u8; 2];
    walk(&b.effects, OUTSIDE, &mut out);
    match (out[0] & paid != 0, out[1] & unpaid != 0) {
        (true, _) => return Err("compile:alt target outside paid branch".into()),
        (_, true) => return Err("compile:alt target outside unpaid branch".into()),
        _ => {}
    }
    (rec.unpaid_targets, rec.paid_targets) = (unpaid, paid);
    Ok(())
}
