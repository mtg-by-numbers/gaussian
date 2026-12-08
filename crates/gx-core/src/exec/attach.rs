//! `gx-core::exec` attachment ops (CR 701.3; 06 "Attachments"):
//! `ATTACH_TO obj, host` and `UNATTACH obj`.
//!
//! `ATTACH_TO` stages an `Attach` only when it can happen: both objects
//! are live permanents, the host is not the object itself, the object is
//! not already attached to that host (701.3c: nothing happens), and the
//! host is one the attachment may be attached to (701.3b, 303.4j-style
//! refusal: an Aura to what it can enchant, Equipment to a creature,
//! never to a permanent protected from it, 702.16c). An attach that
//! cannot happen does nothing; the object stays where it was.
//! `UNATTACH` stages an `Unattach` for an attached object (701.3d).
//!
//! Cost: these ops run only when a routine names them (equip, an Aura's
//! "attach"); `ATTACH_TO` pulls `chars` once and reads two entries and the
//! attachment's face.

use gx_prog::op::{Instr, Opcode};
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::store::{self, ObjRef};
use gx_state::zone;
use gx_view::derive::{Buffer, Source};

use super::{Exec, ExecError, Routine, live_existing};

impl Exec<'_> {
    /// Runs `ATTACH_TO` or `UNATTACH`.
    pub(super) fn attach_step<G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        routine: &Routine<'_>,
        ins: &Instr,
        pc: u16,
    ) -> Result<(), ExecError>
    where
        G::Derived: Buffer,
    {
        let op = ins.op;
        let [a, b, _] = ins.args;
        let Some(x) = self
            .val(routine, a, pc, op)?
            .and_then(|v| live_existing(g, v))
        else {
            return Ok(());
        };
        let (xs, bf) = {
            let r = g.regions();
            let Some(s) = r.slots.get(x).copied() else {
                return Ok(());
            };
            (s, zone::battlefield(r.n))
        };
        let me = ObjRef {
            slot: x as u16,
            incarnation: xs.incarnation,
        };
        if op == Opcode::Unattach {
            if xs.attached != ObjRef::NONE.to_u32() {
                self.stage(Event::new(K::Unattach, 0).with_a(me.to_u32()), pc)?;
            }
            return Ok(());
        }
        let Some(h) = self
            .val(routine, b, pc, op)?
            .and_then(|v| live_existing(g, v))
        else {
            return Ok(());
        };
        let Some(hs) = g.regions().slots.get(h).copied() else {
            return Ok(());
        };
        let host = ObjRef {
            slot: h as u16,
            incarnation: hs.incarnation,
        };
        let same =
            store::resolve(g.regions().slots, ObjRef::from_u32(xs.attached)) == Some(h as u16);
        if h == x && gx_state::mutant::on("aura-attaches-itself") {
            // Mutant: the self-attach takes the object off its host; a real
            // self-link would corrupt the attachment chain.
            if xs.attached != ObjRef::NONE.to_u32() {
                self.stage(Event::new(K::Unattach, 0).with_a(me.to_u32()), pc)?;
            }
            return Ok(());
        }
        if h == x || same || xs.zone != bf || hs.zone != bf {
            return Ok(());
        }
        // A view stall is a counted `Capacity::View` stall (D5, #481), never
        // a stale read of `chars`.
        self.work
            .derive
            .pull(&*g, d, gx_view::derive::ViewId::Chars)
            .map_err(super::derive_err(pc))?;
        let v = d.view();
        let (Some(e), Some(he)) = (gx_view::chars::get(&v, x), gx_view::chars::get(&v, h)) else {
            return Ok(());
        };
        let prog = self.work.derive.prog;
        // CR 607.2: the host's own entry choice, for a protection quality that
        // asks for it (702.16c, 702.16d).
        let chosen = {
            let r = g.regions();
            if gx_view::chars::protection(&he) & gx_view::chars::PROTECTION_CHOSEN != 0 {
                gx_view::chars::chosen::marks_in(r.links, r.links_free, host.to_u32())
            } else {
                gx_view::chars::chosen::Marks::EMPTY
            }
        };
        if !gx_view::sba_cand::attach::host_fits(prog, &e, &he, chosen) {
            return Ok(());
        }
        let ev = Event::new(K::Attach, 0)
            .with_a(me.to_u32())
            .with_b(host.to_u32());
        self.stage(ev, pc)
    }
}
