//! `gx-core::exec::follow`: register object-following helpers (CR 400.7).
//!
//! Design: [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md)
//! and [03-events-journal.md](../../../docs/hld/03-events-journal.md) (D4).

use gx_prog::op::Arg;
use gx_state::event::{EmitStore, EventKind as K};
use gx_state::journal::{FullLog, Journal};
use gx_state::store::ObjRef;
use gx_state::zone::{self, Cause};
use gx_view::derive::{Buffer, Source};

use super::{Exec, ExecError, SEAT_LIMIT};

/// Bit 30 of [`Exec::aux`]: `BATCH_CLOSE` recorded predicted-creation registers
/// in bits 16..=23 ([`UNMADE_SHIFT`]) before flushing. Free at `BATCH_CLOSE`:
/// `create_token` uses the low 16 bits only while its own flush is suspended,
/// `COPY_HAS_TARGETS` is bit 31, and the `Resolve` frame's Siege protector
/// seat uses only the low byte.
const UNMADE_TAG: u32 = 1 << 30;
const UNMADE_SHIFT: u32 = 16;
const UNMADE_MASK: u32 = UNMADE_TAG | (0xFF << UNMADE_SHIFT);

impl Exec<'_> {
    /// Points register `a`, holding `v`, at its slot's object now: a zone
    /// move the `Replace` frame finished left a new incarnation (CR 400.7).
    pub(super) fn follow<G: EmitStore + ?Sized>(&mut self, g: &mut G, a: Arg, v: u32) {
        if v < SEAT_LIMIT {
            return;
        }
        let o = ObjRef::from_u32(v);
        let now = g
            .regions()
            .slots
            .get(o.slot as usize)
            .map(|s| s.incarnation);
        if let Some(now) = now.filter(|&n| n != o.incarnation) {
            let new = ObjRef {
                slot: o.slot,
                incarnation: now,
            };
            self.set(a, new.to_u32());
        }
    }

    /// W3-11: a zone op whose object operand is a register leaves the new
    /// object there (CR 400.7). Outside a batch the move is emitted now and
    /// the slot read back, so a replaced or refused move leaves the register
    /// alone; inside one, the new object is the slot's next incarnation.
    pub(super) fn moved<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        log: &mut L,
        a: Arg,
        obj: ObjRef,
        pc: u16,
    ) -> Result<(), ExecError>
    where
        G::Derived: Buffer,
    {
        let Arg::Reg(_) = a else {
            return Ok(());
        };
        let now = if self.open {
            zone::next_incarnation(obj.incarnation)
        } else {
            self.flush::<J, L, G>(g, d, log, pc)?;
            let slot = obj.slot as usize;
            g.regions()
                .slots
                .get(slot)
                .map_or(obj.incarnation, |s| s.incarnation)
        };
        if now != obj.incarnation {
            let new = ObjRef {
                slot: obj.slot,
                incarnation: now,
            };
            self.set(a, new.to_u32());
        }
        Ok(())
    }

    /// Before `BATCH_CLOSE` flushes, marks in [`Exec::aux`] every live register
    /// holding the predicted `ObjRef` (free slot + next incarnation) of a
    /// staged `Cause::Create` `ZoneMove` row (CR 111.1, 400.7).
    pub(super) fn unmade_watch<G: EmitStore + ?Sized>(&mut self, g: &mut G) {
        let rows = self.work.staged.get(..self.staged).unwrap_or(&[]);
        let slots = g.regions().slots;
        let mut mask = 0u8;
        for e in rows {
            if e.event_kind() != Some(K::ZoneMove) || e.cause != Cause::Create as u8 {
                continue;
            }
            let slot = (e.a & 0xFFFF) as u16;
            let Some(s) = slots.get(usize::from(slot)) else {
                continue;
            };
            let want = ObjRef {
                slot,
                incarnation: zone::next_incarnation(s.incarnation),
            }
            .to_u32();
            for (i, &v) in self.regs.r.iter().enumerate() {
                if self.regs.dead & (1u8 << i) == 0 && v >= SEAT_LIMIT && v == want {
                    mask |= 1u8 << i;
                }
            }
        }
        if mask != 0 {
            self.aux &= !UNMADE_MASK;
            self.aux |= UNMADE_TAG | (u32::from(mask) << UNMADE_SHIFT);
        }
    }

    /// After `BATCH_CLOSE` finishes (either immediately or on `restart` after a
    /// `Replace` frame), kills every watched register whose predicted slot is
    /// still free in the store (CR 111.1, 400.7, 608.2b), then clears the
    /// watch bits in [`Exec::aux`].
    pub(super) fn unmade_settle<G: EmitStore + ?Sized>(&mut self, g: &mut G) {
        if self.aux & UNMADE_TAG == 0 {
            return;
        }
        let mask = ((self.aux >> UNMADE_SHIFT) & 0xFF) as u8;
        let r = g.regions();
        for (i, &v) in self.regs.r.iter().enumerate() {
            if mask & (1u8 << i) == 0 {
                continue;
            }
            let slot = usize::from(ObjRef::from_u32(v).slot);
            if zone::bit(r.free, slot) {
                self.regs.dead |= 1u8 << i;
            }
        }
        self.aux &= !UNMADE_MASK;
    }
}
