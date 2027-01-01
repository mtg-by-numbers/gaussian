//! An effect with no end that takes every ability from the objects a put
//! just made drops the triggers those objects' arrival pended (CR 603.6a,
//! 613.1f, 614.12, 611.3c) and suppresses their own entry modifiers as they
//! enter (CR 614.12, 613.1f, 611.2e): the removal applies as the permanent
//! enters, so the permanent never had its own enters-tapped, counters, choice,
//! or "when this enters" abilities.
//!
//! The lowered put and the effect on what arrived are two instructions
//! (`gx-front`'s `arrive_changes`), so the put's batch runs before the effect
//! is made. When the put batch is collected into a set register that an
//! immediate `ADD_EFFECT` strips in layer 6, [`Exec::arrival_removes_abilities`]
//! tells `act::entering` to suppress own entry modifiers; when `ADD_EFFECT`
//! runs, [`Exec::drop_arrival_triggers`] drops any own enters triggers the put
//! pended. A trigger of another source, or one that triggered on something
//! other than the object itself, stays.
//!
//! Cost: [`Exec::arrival_removes_abilities`] returns false in one check when
//! the routine has no set registers; [`Exec::drop_arrival_triggers`] does
//! nothing unless the record has a layer-6 `RemoveAll` part over a locked set.

use gx_prog::op::{Instr, Opcode};
use gx_state::event::emit::{COLLECT_NONE, COLLECT_REG, COLLECT_WHAT, pflag, set_tail, trig_put};
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::store::ObjRef;
use gx_view::ce::part::{Op, Program, layer};

use super::{Exec, ExecError, Routine, free};

/// Whether the wrong engine keeps own entry modifiers on an entering permanent with no abilities.
#[inline]
pub(crate) fn keeps_enter_modifiers() -> bool {
    gx_state::mutant::on("arrival-no-abilities-keeps-enter-modifiers")
}

/// Whether the wrong engine keeps own enters triggers on an entering permanent with no abilities.
#[inline]
pub(crate) fn keeps_enter_triggers() -> bool {
    gx_state::mutant::on("arrival-no-abilities-keeps-enter-triggers")
}

/// Whether the record starting at `(rid, part)` has a layer-6 `Op::RemoveAll` part.
pub(super) fn removes_all(prog: &dyn Program, rid: u16, part: u8) -> bool {
    (part..part.saturating_add(gx_view::ce::RECORD_PARTS))
        .map_while(|i| prog.part(rid, i))
        .any(|p| p.op == Op::RemoveAll && p.layer == layer::L6)
}

impl Exec<'_> {
    /// Whether the batch about to flush is collected by `COLLECT_NEXT` into a
    /// set register that an immediate `ADD_EFFECT` removes all abilities from
    /// in layer 6 (CR 614.12, 613.1f, 611.2e).
    #[inline]
    pub(in crate::exec) fn arrival_removes_abilities<G: EmitStore + ?Sized>(
        &self,
        g: &mut G,
        routine: &Routine<'_>,
    ) -> bool {
        if self.sets.is_none() {
            return false;
        }
        self.arrival_removes_abilities_slow(g, routine)
    }

    #[cold]
    #[inline(never)]
    fn arrival_removes_abilities_slow<G: EmitStore + ?Sized>(
        &self,
        g: &mut G,
        routine: &Routine<'_>,
    ) -> bool {
        let Some(at) = self.sets.map(usize::from) else {
            return false;
        };
        let r = g.regions();
        let collect = r
            .frames
            .get(at + set_tail::COLLECT)
            .copied()
            .unwrap_or(COLLECT_NONE);
        if collect == COLLECT_NONE || collect & COLLECT_WHAT != 0 {
            return false;
        }
        let batch = r
            .frames
            .get(at + set_tail::BATCH..at + set_tail::BATCH + 4)
            .and_then(|b| b.try_into().ok())
            .map(u32::from_le_bytes);
        if batch != Some(u32::from(r.header.batch_next)) {
            return false;
        }
        let reg = usize::from(collect & COLLECT_REG);
        let prog = self.work.derive.prog;
        let mut rid = None;
        let mut i = usize::from(self.pc);
        while let Some(&raw) = routine.ops.get(i) {
            let Ok(ins) = Instr::decode(raw) else {
                break;
            };
            if ins.op != Opcode::AddEffect {
                break;
            }
            let a = Self::imm(ins.args[0]);
            let live_scope = a & super::LIVE_SCOPE != 0;
            let set = super::guard::set_reg(a, live_scope);
            if set == reg + 1 {
                let id = *rid.get_or_insert_with(|| self.routine_id(g));
                if removes_all(prog, id, a as u8) {
                    return !keeps_enter_modifiers();
                }
            }
            i += 1;
        }
        false
    }

    /// Stages a drop of each pending trigger the locked set `set` (a set
    /// register plus one) made on arrival, when the record's parts from
    /// `part` of routine `rid` take every ability in layer 6.
    pub(super) fn drop_arrival_triggers<G: EmitStore + ?Sized>(
        &mut self,
        g: &mut G,
        (rid, part, set): (u16, u8, usize),
        pc: u16,
    ) -> Result<(), ExecError> {
        let prog = self.work.derive.prog;
        if set == 0 || !removes_all(prog, rid, part) || keeps_enter_triggers() {
            return Ok(());
        }
        let mut words = [0u16; 2 * super::LOCKED_WORDS_MAX];
        let n = g.regions().slots.len() / 16;
        let t = words.get_mut(..n).ok_or(ExecError::Staging(pc))?;
        self.set_words(g, set - 1, t, pc)?;
        let r = g.regions();
        let mut rows = [0u32; 64];
        let mut k = 0;
        for (row, p) in r.pending.iter().enumerate() {
            let me = ObjRef::from_u32(p.source);
            let in_set = words
                .get(usize::from(me.slot) / 16)
                .is_some_and(|w| w & (1 << (me.slot % 16)) != 0);
            if free(r.pending_free, row)
                || !in_set
                || p.subject != p.source
                || p.flags & pflag::DELAYED != 0
            {
                continue;
            }
            *rows.get_mut(k).ok_or(ExecError::Staging(pc))? = row as u32;
            k += 1;
        }
        for &row in rows.iter().take(k) {
            let ev = Event::new(K::TriggerPut, 0)
                .with_c(row)
                .with_cause(trig_put::DROP);
            self.stage(ev, pc)?;
        }
        Ok(())
    }
}
