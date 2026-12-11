//! `gx-core::exec::counters`: the counter reader `COUNT_COUNTERS` and
//! `MOVE_COUNTERS` share over one slot (CR 122; [01](../../../../docs/hld/01-store-identity-zones.md)
//! "counter cells").
//!
//! Design: [02 "Op catalogue"](../../../../docs/hld/02-ir-program-filters.md#op-catalogue);
//! CR 107.2, 122.1. Counters of one kind live in one of three inline cells
//! (kind 8 bits, count 24) or in the counter spill pool, so a read walks the
//! cells this slot holds and stops at the first one of the kind. An ability
//! has no counters (122.1): `stack_source` marks a stack ability (a spell's
//! is 0), and a triggered ability keeps its event's amount in `counters_1`
//! (`08-triggers.md` "Event words"), so its cells are never counters.
//!
//! Cost: up to three cell compares, then the slot's spill chain.

use gx_prog::op::{Ctx, Instr};
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::zone;

use super::{Exec, ExecError, Routine, live_existing};

/// Counters of kind `id` on slot `si`: the inline cells, then the spill chain (01).
pub(crate) fn counters_on<G: EmitStore + ?Sized>(g: &mut G, si: usize, id: u8) -> u32 {
    let r = g.regions();
    let Some(s) = r.slots.get(si) else {
        return 0;
    };
    // CR 122.1: a counter is put on a permanent, a player or a card, never on
    // an ability.
    if s.stack_source != 0 {
        return 0;
    }
    // CR 122.1: kind 0 is no kind, the operand "of every kind": the total of
    // every cell the slot holds (each kind sits in one cell).
    let all = id == 0;
    let mut total = 0u32;
    for c in [s.counters_0, s.counters_1, s.counters_2] {
        if c != 0 && (all || c & 0xff == id as u32) {
            if !all {
                return c >> 8;
            }
            total = total.saturating_add(c >> 8);
            // Mutant: the total stops at the first kind (CR 122.1 broken).
            if gx_state::mutant::on("count-all-kinds-first-only") {
                return total;
            }
        }
    }
    let (mut cell, mut steps) = (s.spill, 0);
    while cell != zone::END && steps < r.counter_spill.len() {
        let Some(&c) = r.counter_spill.get(cell as usize) else {
            break;
        };
        if c.cell != 0 && (all || c.cell & 0xff == id as u32) {
            if !all {
                return c.cell >> 8;
            }
            total = total.saturating_add(c.cell >> 8);
        }
        cell = c.next;
        steps += 1;
    }
    total
}

impl Exec<'_> {
    /// `MOVE_COUNTERS`: CR 122.5 moves counters of kind `c & 0xff` from `a` to
    /// `b` in one batch. High byte `c >> 8` caps how many move (`0` = every
    /// counter of that kind, `1..=255` = up to that many).
    pub(super) fn move_counters<G: EmitStore + ?Sized>(
        &mut self,
        g: &mut G,
        routine: &Routine<'_>,
        ins: &Instr,
        pc: u16,
    ) -> Result<(), ExecError> {
        let op = ins.op;
        let [a, b, c] = ins.args;
        let (Some(from), Some(to)) = (self.val(routine, a, pc, op)?, self.val(routine, b, pc, op)?)
        else {
            return Ok(());
        };
        let word = Self::imm(c);
        let id = (word & 0xff) as u8;
        let cap = u32::from(word >> 8);
        if id == 0 {
            return Err(ExecError::Operand { pc, op });
        }
        let (Some(fs), Some(ts)) = (live_existing(g, from), live_existing(g, to)) else {
            return Ok(());
        };
        // CR 122.5, 122.1: counters cannot move onto the same object, to/from
        // an ability, or onto an object that is not on the battlefield.
        // Engine point (`gx-scenario` `mutant::rules_scn_vz_a`): skips the
        // destination zone check.
        let r = g.regions();
        let bf = zone::battlefield(r.n);
        if fs == ts
            || r.slots.get(fs).is_none_or(|s| s.stack_source != 0)
            || r.slots.get(ts).is_none_or(|s| {
                s.stack_source != 0
                    || (s.zone != bf && !gx_state::mutant::on("move-counters-ignores-dest-zone"))
            })
        {
            return Ok(());
        }
        let have = counters_on(g, fs, id).min(0xFFFF);
        let n = if cap == 0 { have } else { have.min(cap) };
        if n > 0 {
            let cw = u32::from(id) | n << 8;
            self.stage(Event::new(K::RemoveCounters, 0).with_a(from).with_c(cw), pc)?;
            self.stage(
                Event::new(K::AddCounters, 0)
                    .with_a(to)
                    .with_b(self.ctx_of(Ctx::Source))
                    .with_seat(self.ctx_of(Ctx::Controller) as u8)
                    .with_c(cw),
                pc,
            )?;
        }
        Ok(())
    }
}
