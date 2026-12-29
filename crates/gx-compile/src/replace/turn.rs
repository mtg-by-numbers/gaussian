//! `gx-compile::replace::turn`: "during your turn, prevent all damage that
//! would be dealt to you (to this creature)" (CR 102.1, 500.1, 615.1).
//!
//! The row is the inner prevention's, its affected code made the turn-gated one
//! (`gx_view::repl_index::program`): the engine reads the active player in the
//! program filter's cold arm (`gx-core::replace::program_filter`), so a fixed
//! code pays nothing for it. Any other recipient refuses by name.

use super::{ProgFilters, ReplDef, filter, qual, row};
use crate::filter::{Refusal, Subtypes};
use gx_ir::ability::Repl;
use gx_ir::flow::Cond as IrCond;
pub use gx_prog::repl::program::{COND_BASE, PLAYER_YOU_ACTIVE, SELF_ACTIVE};
use gx_prog::spell::{Cond, cond};

impl<'a> ProgFilters<'a> {
    /// [`new`](Self::new) with `conds` for conditional replacement rows (`Program::repl_cond`)
    /// and `bodies` for the rows of `Program::repl_body`.
    pub fn with_conds(
        st: &'a Subtypes,
        rows: &'a mut Vec<gx_prog::filter::Filter>,
        conds: &'a mut Vec<(Cond, u16)>,
        bodies: &'a mut Vec<gx_prog::repl::body::Body>,
    ) -> Self {
        Self {
            st,
            rows,
            conds: Some(conds),
            bodies: Some(bodies),
            made: false,
            keeps_one: false,
            run: None,
        }
    }
}

/// Compiles `inner` into `out` with its recipient code gated on the controller's turn.
pub(super) fn on_your_turn(
    inner: &Repl,
    out: &mut Vec<ReplDef>,
    pf: &mut ProgFilters<'_>,
) -> Result<(), Refusal> {
    let n = out.len();
    row(inner, out, pf)?;
    for d in out.get_mut(n..).unwrap_or_default() {
        d.affected = match d.affected {
            filter::YOU => PLAYER_YOU_ACTIVE,
            filter::SELF => SELF_ACTIVE,
            _ => return Err("engine:turn-gated recipients".into()),
        };
    }
    Ok(())
}

/// Compiles a pure game-state IR condition for a `Program::repl_cond` row
/// (CR 614.1, 615.1, 611.3a, 601.3); `allow_actor` admits event/caster-subject
/// checks (`cond::ACTIVE` bit 1, `tally::EVENT_SEAT`).
pub(crate) fn repl_cond(
    ir_cond: &IrCond,
    st: &Subtypes,
    allow_actor: bool,
) -> Result<Cond, Refusal> {
    let c = if allow_actor {
        crate::routine::m1p::history::row(ir_cond)
            .or_else(|_| crate::routine::flow::row::cond_of_ir(ir_cond, st))?
    } else if let Some(c) = crate::routine::flow::row::standing::row(ir_cond, st)? {
        c
    } else {
        crate::routine::flow::row::cond_of_ir(ir_cond, st)?
    };
    if !cond::OUTSIDE_TRIGGER.contains(&c.kind) {
        let name = cond::name(c.kind);
        return Err(format!("engine:condition {name} outside a trigger"));
    }
    let ok = c.filter.ops_n == 0
        && match c.kind {
            cond::NONE => false,
            cond::ACTIVE => allow_actor || c.value & 2 == 0,
            cond::TURN_HISTORY => c.tally_id().is_some_and(|id| {
                use gx_prog::spell::tally::{ANY_OPPONENT, EVENT_SEAT, WATCH_FROM};
                let actor = id & EVENT_SEAT != 0;
                (!actor || allow_actor) && (id & !(EVENT_SEAT | ANY_OPPONENT)) < WATCH_FROM
            }),
            cond::MAX_SPEED => c.value != 1,
            _ => true,
        };
    if !ok {
        return Err("engine:conditional replacement condition".into());
    }
    Ok(c)
}

/// Compiles `Repl::When { cond, repl }` into `out`, gating each row with `COND_BASE | k`.
pub(super) fn when_cond(
    ir_cond: &IrCond,
    inner: &Repl,
    out: &mut Vec<ReplDef>,
    pf: &mut ProgFilters<'_>,
) -> Result<(), Refusal> {
    let c = repl_cond(ir_cond, pf.st, false)?;
    let n = out.len();
    row(inner, out, pf)?;
    // CR 614.11a: a later draw of one batch is judged by the hand and library
    // the earlier ones leave, which `gx-core::replace::drawn` corrects for a
    // count alone: a seat comparison would read a stale hand.
    let drawn = out.get(n..).unwrap_or_default().iter();
    if matches!(c.kind, cond::OPP_COUNT | cond::OPP_MORE_COUNT) && { drawn }
        .any(|d| d.kind == super::kind::DRAW)
    {
        let name = cond::name(c.kind);
        return Err(format!("engine:condition {name} on a replaced draw"));
    }
    gate(c, out.get_mut(n..).unwrap_or_default(), pf)
}

/// Puts `rows` under the condition `c`: each names a row of `Program::repl_cond`, which holds what it affects.
pub(super) fn gate(c: Cond, rows: &mut [ReplDef], pf: &mut ProgFilters<'_>) -> Result<(), Refusal> {
    let conds = pf
        .conds
        .as_deref_mut()
        .ok_or("engine:conditional replacement rows")?;
    for d in rows {
        if d.affected >= COND_BASE
            || matches!(d.affected, filter::SELF_ANYWHERE | filter::GRAVEYARD_OWNER)
            || matches!(d.qualifier, qual::WON | qual::LOST)
        {
            return Err("engine:conditional replacement affected".into());
        }
        let k = u16::try_from(conds.len())
            .ok()
            .filter(|&k| k <= 0x1FFF)
            .ok_or("engine:conditional replacement rows")?;
        conds.push((c, d.affected));
        d.affected = COND_BASE | k;
    }
    Ok(())
}
