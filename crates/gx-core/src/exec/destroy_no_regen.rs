//! `gx-core::exec` `DESTROY_NO_REGEN` (CR 701.8, 701.19c): "destroy ... It
//! can't be regenerated". The op is `DESTROY`'s (`exec::step`): only a
//! permanent is destroyed (CR 701.8a), an indestructible one is not (CR
//! 702.12b), and the `ZoneMove` (cause `Destroy`) to its owner's graveyard
//! carries [`NO_REGEN`], so `replace::regen` offers no regeneration shield
//! for it (CR 701.19c). Every other replacement still applies.
//!
//! This file is declared by `route.rs` with `#[path]`, so `super` is `route`
//! and `super::super` is `exec`.

use gx_state::event::emit::NO_REGEN;
use gx_state::event::{EmitStore, Event};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::derive::{Buffer, Source};

use super::super::obj_ops::live_existing;
use super::super::{Exec, ExecError};
use super::At;

impl Exec<'_> {
    /// `DESTROY_NO_REGEN obj` (CR 701.8, 701.19c): `DESTROY obj` whose
    /// destruction no regeneration shield can replace. A dead operand or an
    /// object that is not a permanent does nothing (CR 608.2b, 701.8a).
    pub(super) fn destroy_no_regen_step<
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
        let (ins, pc) = (at.ins, at.pc);
        let a = ins.args[0];
        let Some(v) = self.val(at.routine, a, pc, ins.op)? else {
            return Ok(());
        };
        let Some(si) = live_existing(g, v) else {
            return Ok(());
        };
        let n = g.regions().n;
        let Some((inc, zn, owner)) = g
            .regions()
            .slots
            .get(si)
            .map(|s| (s.incarnation, s.zone, s.owner() as usize))
        else {
            return Ok(());
        };
        // CR 701.8a: only a permanent is destroyed; CR 702.12b: an
        // indestructible one is not.
        if zn != zone::battlefield(n) || self.indestructible(g, d, si, pc)? {
            return Ok(());
        }
        let obj = ObjRef {
            slot: si as u16,
            incarnation: inc,
        };
        let to = pack_dest(zone::graveyard(owner), Pos::Top);
        let ev = Event::zone_move(0, obj.to_u32(), to, Cause::Destroy).with_flags(NO_REGEN);
        self.stage(ev, pc)?;
        self.moved_via::<J, L, G, C>(g, d, log, (a, obj), (pc, chance))
    }
}
