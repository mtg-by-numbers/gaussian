//! A def's `effect` words (w7-effect; CR 611.2): one continuous effect
//! until end of turn, or until end of combat when the word ends `eoc`
//! (CR 500.5a), that its spell makes, with its layer parts and, when the
//! def has no `does`, the routine that makes it (`ADD_EFFECT`; 02 "Op
//! catalogue"). Scope `target` is the spell's target `r0`; `each-yours`
//! and `each` fill set register `s0` from the def's first `filter` and
//! lock it (CR 611.2c). Mutations: `EffectNeverEnds` (`mutant::effects`)
//! makes it with no duration, `PumpIgnored` zeroes its layer-7c pump parts,
//! `EocIsEndOfTurn` (`mutant::pb1`) gives an `eoc` effect the end-of-turn
//! duration.

use super::super::mutant::Mutation;
use super::ability::{ABILITIES, ABILITY_ROUTINES, TRIGGER_ROUTINES};
use super::{INSTANT, SORCERY};
use crate::dsl::{Def, EffectScope, SubEffect, SubOp};
use crate::run::engine::mutant::cr2_layers::M;
use gx_state::event::emit::dur;
use gx_view::ce::part::{Filter, Op, Part, Rel, layer};
use std::borrow::Cow;

/// The def's effect parts, by (routine, part): served for the spell routine
/// (`row + 1`) and every activated, triggered, or granted-triggered ability
/// routine on the same def so `ADD_EFFECT` works from any of them (CR 611.2).
/// Part filters are the scope's, read only when the set is not locked (the
/// `EffectSetNotLocked` engine).
pub(super) fn parts(d: &Def, row: usize, m: Mutation) -> Vec<((u16, u8), Part)> {
    let mut out = Vec::new();
    let mut push = |routine: u16| {
        out.extend(
            d.effects
                .list
                .iter()
                .zip(0u8..)
                .map(|(e, i)| ((routine, i), part(e, m))),
        );
    };
    push(u16::try_from(row + 1).unwrap_or(u16::MAX));
    for k in 0..d.activated.len() {
        if let Some(r) = u16::try_from(row * ABILITIES + k)
            .ok()
            .and_then(|o| ABILITY_ROUTINES.checked_add(o))
        {
            push(r);
        }
    }
    for k in 0..(d.triggered.len() + d.granted_triggers.len()) {
        if let Some(r) = u16::try_from(row * ABILITIES + k)
            .ok()
            .and_then(|o| TRIGGER_ROUTINES.checked_add(o))
        {
            push(r);
        }
    }
    out
}

/// The registers a doubling's per-object routine loads the object's power and
/// toughness into, for its `ModPt` part to read (CR 611.2d, 701.10b).
const DOUBLE_REGS: (i16, i16) = (2, 3);

fn part(e: &SubEffect, m: Mutation) -> Part {
    let (layer, op, arg, p, t) = match (e.control, e.op) {
        (true, _) => (
            layer::L2,
            Op::Control,
            e.control_seat.map_or(Part::EFFECT_CONTROLLER, u64::from),
            0,
            0,
        ),
        (_, SubOp::Pump(..)) if m == Mutation::PumpIgnored => (layer::L7C, Op::ModPt, 0, 0, 0),
        (_, SubOp::Pump(p, t)) => (layer::L7C, Op::ModPt, 0, p, t),
        // CR 613.4c read wrongly: doubling becomes a +2/+2 pump, so the size
        // does not follow what the earlier effects made.
        (_, SubOp::Double) if m == Mutation::Cr2Layers(M::DoubleAddsTwo) => {
            (layer::L7C, Op::ModPt, 0, 2, 2)
        }
        // CR 701.10b, 611.2c: the doubling gives each object +X/+Y, fixed as
        // the effect begins; the routine reads them into `r2`/`r3` per object.
        (_, SubOp::Double) if m == Mutation::Cr2Layers(M::DoubleReadsLive) => {
            (layer::L7C, Op::Double, 0, 0, 0)
        }
        // CR 701.10b: X is the power and Y the toughness; `PtSwapped` gives
        // each side the other's.
        (_, SubOp::Double)
            if m == Mutation::Cr2Keywords(
                crate::run::engine::mutant::cr2_keywords::M::PtSwapped,
            ) =>
        {
            (layer::L7C, Op::ModPt, 0, DOUBLE_REGS.1, DOUBLE_REGS.0)
        }
        (_, SubOp::Double) => (layer::L7C, Op::ModPt, 0, DOUBLE_REGS.0, DOUBLE_REGS.1),
        (_, SubOp::Grant(k)) => (layer::L6, Op::AddKeywords, k, 0, 0),
        _ => (layer::L7C, Op::ModPt, 0, 0, 0),
    };
    let filter = Filter {
        ctl: if e.scope == EffectScope::EachYours {
            Rel::You
        } else {
            Rel::Any
        },
        ..Filter::default()
    };
    Part {
        ext: 0,
        layer,
        op,
        arg,
        p,
        t,
        from_regs: e.op == SubOp::Double
            && !matches!(
                m,
                Mutation::Cr2Layers(M::DoubleAddsTwo | M::DoubleReadsLive)
            ),
        cda: false,
        filter,
    }
}

/// The routine that makes the def's effect, when it has `effect` words
/// and no `does`.
pub(super) fn text(d: &Def, m: Mutation) -> Option<String> {
    let first = d.effects.list.first()?;
    if d.does.is_some()
        || (d.types & (INSTANT | SORCERY) == 0
            && (!d.triggered.is_empty() || !d.activated.is_empty()))
    {
        return None;
    }
    let dur = if m == Mutation::EffectNeverEnds {
        dur::INDEFINITE
    } else if first.eoc && m != Mutation::EocIsEndOfTurn {
        // CR 500.5a: until end of combat, ended as the combat phase ends.
        dur::END_OF_COMBAT
    } else {
        dur::END_OF_TURN
    };
    if first.op == SubOp::Double {
        // CR 701.10b, 611.2c: one effect per object of the set, each fixed at
        // the object's power and toughness as the doubling begins.
        let (p, t) = (
            gx_prog::filter::prop::POWER,
            gx_prog::filter::prop::TOUGHNESS,
        );
        return Some(format!(
            "FOR_EACH_OBJ r1, #0, #5; GET r2, r1, #{p}; GET r3, r1, #{t}; \
             ADD_EFFECT #0, r1, #{dur}; NEXT #0; RET"
        ));
    }
    Some(match first.scope {
        EffectScope::Target => format!("ADD_EFFECT #0, r0, #{dur}; RET"),
        EffectScope::EachYours | EffectScope::Each => format!(
            "SET_OP s0, s0, #0; FOR_EACH_OBJ r1, #0, #4; SET_ADD s0, r1, #0; NEXT #1; \
             ADD_EFFECT #256, ctx.self, #{dur}; RET"
        ),
    })
}

/// `d` with its generated routine as `does` (cloned only when `effect` or
/// `play-free` words generate a routine; borrowed otherwise).
pub(super) fn with_does<'a>(d: &'a Def, m: Mutation) -> Cow<'a, Def> {
    if d.does.is_none()
        && let Some(pf) = &d.effects.play_free
    {
        let mut owned = d.clone();
        owned.filters.insert(0, pf.filter.clone());
        owned.does = Some(
            "SET_OP s0, s0, #0; FOR_EACH_OBJ r1, #0, #4; SET_ADD s0, r1, #0; NEXT #1; \
             CAST s0, #65, #65535; RET"
                .to_owned(),
        );
        return Cow::Owned(owned);
    }
    match text(d, m) {
        Some(t) => {
            let mut owned = d.clone();
            owned.does = Some(t);
            Cow::Owned(owned)
        }
        None => Cow::Borrowed(d),
    }
}
