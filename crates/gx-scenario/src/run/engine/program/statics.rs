//! `gx-scenario::run::engine::program::statics`: `subtype` and `static`
//! compiled: face subtype ids and static abilities with their layer parts
//! (layer 4 subtypes, 7c pumps, 6 keyword grants; CR 205.3a, 604, 613).

use super::super::mutant::Mutation;
use super::words::{CREATURE, Ids};
use crate::dsl::{Scope, StaticWords, SubOp};
use gx_prog::filter::Subtypes;
use gx_view::ce::part::{self, Op, Part, Rel, Static, layer};

/// Routine ids of static abilities: `STATIC_ROUTINES + row * 8 + i`, above
/// every triggered ability's; `control-enchanted`'s is `i` 0.
pub(super) const STATIC_ROUTINES: u16 = 0x700;

/// A def's face subtypes, as the mutation reads them.
pub(super) fn face_subtypes(d: &StaticWords, ids: &mut Ids, m: Mutation) -> Subtypes {
    let mut out: Subtypes = [0; gx_prog::filter::SUBTYPE_CELLS];
    if m == Mutation::FaceSubtypesDropped {
        return out;
    }
    for (cell, s) in out.iter_mut().zip(&d.subtypes) {
        *cell = ids.id(s);
    }
    out
}

/// Whom a `static` word's part affects, as the mutation reads it.
fn scope_filter(s: Scope, m: Mutation) -> part::Filter {
    match s {
        Scope::This => part::Filter::SELF,
        Scope::Attached if m == Mutation::AttachedBonusOnSource => part::Filter::SELF,
        Scope::Attached => part::Filter::ATTACHED,
        _ => part::Filter {
            self_only: false,
            types_any: CREATURE,
            ctl: match s {
                _ if m == Mutation::StaticHitsEveryone => Rel::Any,
                Scope::YourCreatures | Scope::OthersYours => Rel::You,
                Scope::Opponents => Rel::Opponent,
                _ => Rel::Any,
            },
            other: matches!(s, Scope::OtherCreatures | Scope::OthersYours),
            attached: false,
        },
    }
}

/// A def's `static` words as statics of row `row`, with their parts by
/// routine: layer 4 for subtypes (none under `SubtypeEffectsDropped`),
/// 7c for `pump` and 6 for `grant` (none under `StaticPumpIgnored`).
pub(super) fn statics(
    d: &StaticWords,
    row: usize,
    first: usize,
    ids: &mut Ids,
    m: Mutation,
) -> (Vec<Static>, Vec<(u16, Part)>) {
    let mut st = Vec::new();
    let mut parts = Vec::new();
    for (i, s) in d.list.iter().enumerate() {
        let subtype = matches!(s.op, SubOp::Add | SubOp::Remove | SubOp::Set);
        if (subtype && m == Mutation::SubtypeEffectsDropped)
            || (!subtype && m == Mutation::StaticPumpIgnored)
        {
            continue;
        }
        let routine = STATIC_ROUTINES + u16::try_from(row * 8 + first + i).unwrap_or(0xff);
        let (layer, op, arg, p, t) = match s.op {
            SubOp::Add => (layer::L4, Op::AddSubtypes, u64::from(ids.id(&s.name)), 0, 0),
            SubOp::Remove => (
                layer::L4,
                Op::RemoveSubtypes,
                u64::from(ids.id(&s.name)),
                0,
                0,
            ),
            SubOp::Set => (layer::L4, Op::SetSubtypes, u64::from(ids.id(&s.name)), 0, 0),
            SubOp::Pump(p, t) => (layer::L7C, Op::ModPt, 0, p, t),
            SubOp::Grant(k) => (layer::L6, Op::AddKeywords, k, 0, 0),
        };
        st.push(Static {
            routine,
            parts: 1,
            zones: 0,
        });
        parts.push((
            routine,
            Part {
                layer,
                op,
                arg,
                p,
                t,
                from_regs: false,
                cda: false,
                filter: scope_filter(s.scope, m),
            },
        ));
    }
    (st, parts)
}
