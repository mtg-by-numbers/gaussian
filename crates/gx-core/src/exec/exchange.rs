//! `gx-core::exec` `EXCHANGE_CONTROL` (CR 701.12, 701.12a, 701.12b): swaps
//! control of two battlefield permanents controlled by different players via
//! two indefinite layer-2 continuous control effects in the current batch
//! (reclaimed by the duration watch when the permanent leaves, CR 400.7).
//!
//! If either permanent is missing, stale, not on the battlefield, or phased
//! out (701.12a, 702.26b), or if both have the same layer-2 controller
//! (701.12b), nothing happens. Before staging either `CeAdd` row, two free
//! `CeRecord` slots and staging/payload space are verified for atomicity.
//!
//! This file is declared by `route.rs` with `#[path]`, so `super` is
//! `route` and `super::super` is `exec`.
//!
//! Cost: none unless `EXCHANGE_CONTROL` runs; one `chars` pull, a scan of the
//! `ce_free` bitmask, and two `CeAdd` rows (`RECORD_WORDS` each).

use gx_prog::op::Ctx;
use gx_state::event::emit::{RECORD_WORDS, ce_flag, dur, record_to_words};
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::store::d06_layers::CeRecord;
use gx_state::zone::{self, status};
use gx_view::ce::BUILTIN_CONTROL_ROUTINE;
use gx_view::ce::part::layer;
use gx_view::derive::{Buffer, Source, ViewId};

use super::super::{Exec, ExecError, live};
use super::At;

/// Whether bit `i` of a free mask is set (free).
fn free_bit(words: &[u32], i: usize) -> bool {
    words.get(i / 32).is_some_and(|w| w & (1 << (i % 32)) != 0)
}

/// Slot index and live `ObjRef` when `v` names a phased-in battlefield permanent.
fn bf_perm<G: EmitStore + ?Sized>(g: &mut G, v: u32) -> Option<(usize, u32)> {
    let si = live(g, v)?;
    let r = g.regions();
    let s = r.slots.get(si)?;
    (s.zone == zone::battlefield(r.n) && s.status & status::PHASED_OUT == 0).then_some((
        si,
        ObjRef {
            slot: si as u16,
            incarnation: s.incarnation,
        }
        .to_u32(),
    ))
}

impl Exec<'_> {
    /// Whether `CeRecord` slot `k` is already claimed by a staged `CeAdd` in
    /// the current open batch.
    fn ce_claimed(&self, k: usize) -> bool {
        self.work
            .staged
            .iter()
            .take(self.staged)
            .any(|ev| ev.event_kind() == Some(K::CeAdd) && ev.c() as usize == k)
    }

    /// Finds two distinct free, unclaimed `CeRecord` indices.
    fn two_free_ce<G: EmitStore + ?Sized>(&self, g: &mut G) -> Option<[usize; 2]> {
        let r = g.regions();
        let mut first = None;
        for k in 0..r.ce.len() {
            if !free_bit(r.ce_free, k) || self.ce_claimed(k) {
                continue;
            }
            match first {
                None => first = Some(k),
                Some(k0) => return Some([k0, k]),
            }
        }
        None
    }

    /// Writes one built-in indefinite layer-2 control `CeAdd` row into the
    /// open batch. Caller must have verified staging and payload capacity.
    fn stage_control_ce(
        &mut self,
        src: u32,
        scope: u32,
        controller: u8,
        k: usize,
        pc: u16,
    ) -> Result<(), ExecError> {
        let stall = ExecError::Staging(pc);
        let mut rec = CeRecord {
            src,
            scope,
            routine: BUILTIN_CONTROL_ROUTINE,
            part: 0,
            layer: layer::L2,
            dur_kind: dur::INDEFINITE,
            ..CeRecord::ZERO
        };
        rec.set_controller(controller);
        rec.set_flags(ce_flag::LOCKED);
        let at = self.payload;
        let dst = self
            .work
            .payload
            .get_mut(at..at + RECORD_WORDS)
            .ok_or(stall)?;
        if !record_to_words(&rec, dst) {
            return Err(stall);
        }
        let ev = Event::new(K::CeAdd, 0).with_a(at as u32).with_c(k as u32);
        self.stage(ev, pc)?;
        self.payload += RECORD_WORDS;
        Ok(())
    }

    /// Runs `EXCHANGE_CONTROL` (CR 701.12, 701.12a, 701.12b).
    pub(super) fn exchange_step<
        J: Journal,
        L: FullLog + ?Sized,
        G: EmitStore + Source,
        C: ChanceSource,
    >(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        log: &mut L,
        chance: &mut C,
        at: &At<'_, '_>,
    ) -> Result<(), ExecError>
    where
        G::Derived: Buffer,
    {
        let _ = (log, chance, core::marker::PhantomData::<J>);
        let (op, pc) = (at.ins.op, at.pc);
        let [a, b, _] = at.ins.args;
        let Some(va) = self.val(at.routine, a, pc, op)? else {
            return Ok(());
        };
        let Some(vb) = self.val(at.routine, b, pc, op)? else {
            return Ok(());
        };
        let (Some((sa, obj_a)), Some((sb, obj_b))) = (bf_perm(g, va), bf_perm(g, vb)) else {
            return Ok(());
        };
        if sa == sb {
            return Ok(());
        }
        self.work
            .derive
            .pull(&*g, d, ViewId::Chars)
            .map_err(|e| ExecError::Act {
                pc,
                err: crate::act::ActError::Trigger(crate::trigger::TrigError::Derive(e)),
            })?;
        let view = d.view();
        let (Some(ctl_a), Some(ctl_b)) = (
            gx_view::chars::get(&view, sa).map(|e| e.controller()),
            gx_view::chars::get(&view, sb).map(|e| e.controller()),
        ) else {
            return Ok(());
        };
        if ctl_a == ctl_b {
            return Ok(());
        }
        let stall = ExecError::Staging(pc);
        let [k0, k1] = self.two_free_ce(g).ok_or(stall)?;
        if self.staged.saturating_add(2) > self.work.staged.len()
            || self.payload.saturating_add(2 * RECORD_WORDS) > self.work.payload.len()
        {
            return Err(stall);
        }
        let src = self
            .ctx
            .slots
            .get(Ctx::Source as usize)
            .copied()
            .unwrap_or(0);
        self.stage_control_ce(src, obj_a, ctl_b, k0, pc)?;
        self.stage_control_ce(src, obj_b, ctl_a, k1, pc)
    }
}
