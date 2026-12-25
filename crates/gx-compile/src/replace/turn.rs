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
use gx_prog::spell::{Cond, cond};

/// The source's controller, as a player only, while it is their turn (the
/// view's `program::PLAYER_YOU_ACTIVE`).
pub const PLAYER_YOU_ACTIVE: u16 = 0xC003;
/// The source itself, while its controller's turn it is (the view's
/// `program::SELF_ACTIVE`).
pub const SELF_ACTIVE: u16 = 0xC004;
/// Base code of a conditional replacement row (`program::COND_BASE`; CR 614.1, 615.1, 611.3a).
pub const COND_BASE: u16 = 0xE000;

impl<'a> ProgFilters<'a> {
    /// [`new`](Self::new) with `conds` for conditional replacement rows (`Program::repl_cond`).
    pub fn with_conds(
        st: &'a Subtypes,
        rows: &'a mut Vec<gx_prog::filter::Filter>,
        conds: &'a mut Vec<(Cond, u16)>,
    ) -> Self {
        Self {
            st,
            rows,
            conds: Some(conds),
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

/// Compiles `Repl::When { cond, repl }` into `out`, gating each row with `COND_BASE | k`.
pub(super) fn when_cond(
    ir_cond: &IrCond,
    inner: &Repl,
    out: &mut Vec<ReplDef>,
    pf: &mut ProgFilters<'_>,
) -> Result<(), Refusal> {
    let c = crate::routine::flow::row::cond_of_ir(ir_cond, pf.st)?;
    let ok = c.filter.ops_n == 0
        && (matches!(
            c.kind,
            cond::COUNT
                | cond::SOURCE
                | cond::ATTACHED
                | cond::SUM_POWER_AT_LEAST
                | cond::LIFE
                | cond::LOWEST_LIFE
                | cond::OPPONENTS
                | cond::MONARCH
                | cond::CITYS_BLESSING
                | cond::RENOWNED
        ) || (c.kind == cond::TURN_HISTORY
            && c.tally_id()
                .is_some_and(|id| id < gx_prog::spell::tally::WATCH_FROM))
            || (c.kind == cond::MAX_SPEED && c.value != 1));
    if !ok {
        return Err("engine:conditional replacement condition".into());
    }
    let n = out.len();
    row(inner, out, pf)?;
    let conds = pf
        .conds
        .as_deref_mut()
        .ok_or("engine:conditional replacement rows")?;
    for d in out.get_mut(n..).unwrap_or_default() {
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
