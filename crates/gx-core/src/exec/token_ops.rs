//! `gx-core::exec` CREATE_EMBLEM, MANIFEST (CR 114, 701.40): the tokens lane's
//! family.
//!
//! `CREATE_EMBLEM #card, who` (CR 114.1, 114.2): a new object of the
//! emblem face `card` in the command zone, owned and controlled by seat `who`.
//! An emblem is not a token, so no token status is set and no state-based
//! action ceases it (CR 111.7 is about tokens); it is not a permanent, so it
//! never reaches the battlefield (CR 114.5).
//!
//! `MANIFEST dst, who, #kind` (CR 701.40a): the top card of seat `who`'s
//! library is put onto the battlefield face down as a 2/2 creature
//! (CR 708.2a), turned face down in the same batch as it enters (CR 708.3),
//! and only its controller may look at it (CR 708.5). Kind 0 is manifest;
//! cloak (701.58) and manifest dread (701.62) are not built and end the
//! routine [`ExecError::Unsupported`].
//!
//! This file is declared by `route.rs` with `#[path]`, so `super` is
//! `route` and `super::super` is `exec`.
//!
//! Cost: none; it runs only for these two ops.

use gx_prog::op::Opcode;
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::derive::{Buffer, Source};

use super::super::{Exec, ExecError, live};
use super::At;

impl Exec<'_> {
    /// Runs one of CREATE_EMBLEM, MANIFEST (CR 114, 701.40).
    pub(super) fn token_ops_step<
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
        let _ = chance;
        let (ins, pc) = (at.ins, at.pc);
        let op = ins.op;
        let [a, b, c] = ins.args;
        match op {
            Opcode::CreateEmblem => {
                let Some(who) = self.val(at.routine, b, pc, op)? else {
                    return Ok(());
                };
                let seat = Self::seat(g, who, pc, op)?;
                let card = Self::imm(a);
                self.stage_create(g, card, seat, pc)
            }
            Opcode::Manifest => {
                // Manifest only: cloak and manifest dread need face-down
                // profiles the card table does not carry.
                if Self::imm(c) != 0 {
                    return Err(ExecError::Unsupported(op));
                }
                let Some(who) = self.val(at.routine, b, pc, op)? else {
                    return Ok(());
                };
                let seat = Self::seat(g, who, pc, op)?;
                self.manifest::<J, L, G>(g, d, log, a, seat, pc)
            }
            _ => Err(ExecError::Unsupported(op)),
        }
    }

    /// Stages the creation of an emblem of face `card` for `seat` in the
    /// command zone (CR 114.1). No free slot is a capacity refusal.
    fn stage_create<G: EmitStore + ?Sized>(
        &mut self,
        g: &mut G,
        card: u16,
        seat: u8,
        pc: u16,
    ) -> Result<(), ExecError> {
        let (slot, cmd) = {
            let r = g.regions();
            let slot = (0..r.slots.len())
                .find(|&i| zone::bit(r.free, i))
                .ok_or(ExecError::Staging(pc))?;
            (slot, zone::command(r.n))
        };
        let ev = Event::zone_move(
            0,
            slot as u32 | u32::from(card) << 16,
            pack_dest(cmd, Pos::Top),
            Cause::Create,
        )
        .with_b(u32::from(card) | u32::from(seat) << 24);
        self.stage(ev, pc)
    }

    /// `MANIFEST` (CR 701.40a): the top card of `seat`'s library onto the
    /// battlefield and turned face down (a 2/2, CR 708.2a) in one batch;
    /// register `a` holds it after. An empty library manifests nothing.
    fn manifest<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        log: &mut L,
        a: gx_prog::op::Arg,
        seat: u8,
        pc: u16,
    ) -> Result<(), ExecError>
    where
        G::Derived: Buffer,
    {
        let (obj, bf) = {
            let r = g.regions();
            let lib = zone::segment(r.order, r.zones, r.index, zone::library(seat as usize));
            let Some(&slot) = lib.first() else {
                return Ok(());
            };
            let Some(s) = r.slots.get(slot as usize) else {
                return Ok(());
            };
            (
                ObjRef {
                    slot,
                    incarnation: s.incarnation,
                },
                zone::battlefield(r.n),
            )
        };
        // The card is the same object after the move, one incarnation on
        // (CR 400.7): the face-down row names that one.
        let after = ObjRef {
            slot: obj.slot,
            incarnation: zone::next_incarnation(obj.incarnation),
        };
        debug_assert!(live(g, obj.to_u32()).is_some());
        self.stage(
            Event::zone_move(0, obj.to_u32(), pack_dest(bf, Pos::Top), Cause::Effect),
            pc,
        )?;
        self.stage(Event::new(K::TurnFaceDown, 0).with_a(after.to_u32()), pc)?;
        self.moved::<J, L, G>(g, d, log, a, obj, pc)
    }
}
