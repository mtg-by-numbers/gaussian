//! `gx-core::control::resolve::aside`: a routine that runs at once with no object on the stack.
//!
//! Design: [04-control-stack.md](../../../../../docs/hld/04-control-stack.md).
//! Rules: [100 to 105](../../../../../docs/rules/100-105-general.md).
//!
//! What a card revealed from an opening hand does (CR 103.6b): the compiler lets only a body of
//! delayed triggers through (`gx-compile::layout::trigger`), so the routine asks nothing, proposes
//! nothing and never has to wait; a wait refuses.

use gx_prog::op::Ctx as Slot;
use gx_prog::spell::Spell;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;

use crate::control::{Ctx, GameStore, StepError, step};
use crate::exec::{Context, Exec, Routine, Work};

/// Runs `rows` of `source` for `seat`, start to end.
pub(in crate::control) fn run<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (source, seat): (ObjRef, u8),
    rows: &Spell<'_>,
) -> Result<(), StepError> {
    let mut ctx = Context::seats(seat, step::active(cx.g));
    if let Some(s) = ctx.slots.get_mut(Slot::Source as usize) {
        *s = source.to_u32();
    }
    let env = &mut *cx.env;
    let mut ex = Exec::new(
        ctx,
        Work {
            staged: &mut *env.staged,
            payload: &mut *env.staging,
            derive: gx_view::derive::PullCx {
                prog: env.derive.prog,
                work: gx_view::derive::Work::work(&mut env.derive.work),
            },
        },
    );
    ex.explicit_routine = Some(rows.routine);
    let rt = Routine {
        ops: rows.ops,
        consts: rows.consts,
    };
    let r = ex.run::<J, L, G, C>(cx.g, cx.d, cx.log, &mut *env.chance, &rt, super::BUDGET);
    r.map(|_| ()).map_err(|_| StepError::Exec(ex.pc))
}
