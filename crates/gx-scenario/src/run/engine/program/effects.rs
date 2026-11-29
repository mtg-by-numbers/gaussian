//! A def's `effect` words (w7-effect; CR 611.2): one continuous effect
//! until end of turn that its spell makes, with its layer parts and, when
//! the def has no `does`, the routine that makes it (`ADD_EFFECT`; 02 "Op
//! catalogue"). Scope `target` is the spell's target `r0`; `each-yours`
//! and `each` fill set register `s0` from the def's first `filter` and
//! lock it (CR 611.2c). Mutations (`mutant::effects`): `EffectNeverEnds`
//! makes it with no duration, `PumpIgnored` drops its layer-7c parts.

use super::super::mutant::{EffectWord, Mutation};
use crate::dsl::{Def, EffectScope, SubEffect, SubOp};
use gx_view::ce::part::{Filter, Op, Part, Rel, layer};

/// The def's effect parts, by (routine, part): routine is the spell's
/// (`row + 1`), parts from 0. Part filters are the scope's, read only
/// when the set is not locked (the `EffectSetNotLocked` engine).
pub(super) fn parts(d: &Def, row: usize, m: Mutation) -> Vec<((u16, u8), Part)> {
    let routine = u16::try_from(row + 1).unwrap_or(u16::MAX);
    d.effects
        .iter()
        .filter(|e| {
            !(m == Mutation::Effects(EffectWord::PumpIgnored) && matches!(e.op, SubOp::Pump(..)))
        })
        .zip(0u8..)
        .map(|(e, i)| ((routine, i), part(e)))
        .collect()
}

fn part(e: &SubEffect) -> Part {
    let (layer, op, arg, p, t) = match (e.control, e.op) {
        (true, _) => (layer::L2, Op::Control, Part::EFFECT_CONTROLLER, 0, 0),
        (_, SubOp::Pump(p, t)) => (layer::L7C, Op::ModPt, 0, p, t),
        (_, SubOp::Grant(k)) => (layer::L6, Op::AddKeywords, k, 0, 0),
        _ => (layer::L7C, Op::ModPt, 0, 0, 0),
    };
    let filter = Filter {
        self_only: false,
        types_any: 0,
        ctl: if e.scope == EffectScope::EachYours {
            Rel::You
        } else {
            Rel::Any
        },
        other: false,
        attached: false,
    };
    Part {
        layer,
        op,
        arg,
        p,
        t,
        from_regs: false,
        cda: false,
        filter,
    }
}

/// The routine that makes the def's effect, when it has `effect` words
/// and no `does`.
pub(super) fn text(d: &Def, m: Mutation) -> Option<String> {
    let first = d.effects.first()?;
    if d.does.is_some() {
        return None;
    }
    let dur = if m == Mutation::Effects(EffectWord::EffectNeverEnds) {
        0
    } else {
        1
    };
    Some(match first.scope {
        EffectScope::Target => format!("ADD_EFFECT #0, r0, #{dur}; RET"),
        EffectScope::EachYours | EffectScope::Each => format!(
            "SET_OP s0, s0, #0; FOR_EACH_OBJ r1, #0, #4; SET_ADD s0, r1, #0; NEXT #1; \
             ADD_EFFECT #256, ctx.self, #{dur}; RET"
        ),
    })
}

/// `d` with its generated routine as `does` (a clone; `d` itself when it
/// has no `effect` words or a `does` of its own).
pub(super) fn with_does(d: &Def, m: Mutation) -> Def {
    let mut d = d.clone();
    if let Some(t) = text(&d, m) {
        d.does = Some(t);
    }
    d
}
