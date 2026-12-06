//! `gx-core::exec` hideaway and playing the hidden card (CR 702.75a, 607.2a,
//! 305.2, 305.3, 118.9, 401.4).
//!
//! - `HIDEAWAY set, #link`: for each picked card of the set, one batch: the
//!   `ZoneMove` to exile, `TurnFaceDown` on the new object (only its
//!   controller knows it, CR 406.3a), and a `LinkSet` on the source under
//!   `link` holding the card's tag (CR 607.2a). The link lives as long as
//!   that source object: a source that has left and returned is a new
//!   object, so its new incarnation finds no record (CR 400.7).
//! - `HIDDEN #link`: the card linked to the resolving ability's source under
//!   `link`, if it is still in exile. A land is played as the controller's
//!   land play (CR 305.2, 305.3: its own turn, a land play left), any other
//!   card is turned face up (CR 406.3a) and cast without paying its mana
//!   cost (CR 118.9) through the `Resolve` frame's `Cast` path.
//!
//! A missing, stale or departed link, a card that has left exile, and a
//! land whose turn or land play is not open do nothing. `HIDDEN` asks for
//! its cast once: a card whose cast cannot begin (CR 601.2c: a target that
//! cannot be chosen) is not played and stays in exile.
//!
//! This file is declared by `route.rs` with `#[path]`, so `super` is `route`
//! and `super::super` is `exec`.
//!
//! Cost: none until a hideaway or hidden play runs; then one scan of the
//! links pool (at most 128 eight-byte records) and one batch.

use core::mem::offset_of;

use gx_prog::op::{Ctx, Opcode};
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::journal::{FullLog, Journal};
use gx_state::store::ObjRef;
use gx_state::store::d13_multiplayer::SeatHeader;
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::derive::{Buffer, Source};

use super::super::{Exec, ExecError, cast_flag, live};
use super::At;

/// The land card type bit (02-signature order).
const LAND: u16 = 1 << 8;

/// The card `source` holds a link record under `link` for, if it is still in
/// exile: the record's tag names the slot and the low four incarnation bits
/// (CR 400.7, 607.2a).
fn linked<G: EmitStore + ?Sized>(g: &mut G, link: u16, source: u32) -> Option<u32> {
    let r = g.regions();
    for i in crate::marks::used_rows(r.links_free, r.links.len()) {
        let rec = r.links.get(i)?;
        if rec.owner != source || rec.link != link {
            continue;
        }
        let slot = usize::from(rec.value & 0x0FFF);
        let incarnation = rec.value >> 12;
        let s = r.slots.get(slot)?;
        if s.zone == zone::exile(r.n) && (s.incarnation & 0x000F) == incarnation {
            return Some(
                ObjRef {
                    slot: slot as u16,
                    incarnation: s.incarnation,
                }
                .to_u32(),
            );
        }
    }
    None
}

/// Whether the card in `o` is face down.
fn face_down<G: EmitStore + ?Sized>(g: &mut G, o: u32) -> bool {
    g.regions()
        .slots
        .get(usize::from(ObjRef::from_u32(o).slot))
        .is_some_and(|s| s.status & status::FACE_DOWN != 0)
}

impl Exec<'_> {
    /// Runs `HIDEAWAY` or `HIDDEN`.
    pub(super) fn hideaway_step<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        log: &mut L,
        at: &At<'_, '_>,
    ) -> Result<(), ExecError>
    where
        G::Derived: Buffer,
    {
        match at.ins.op {
            Opcode::Hideaway => self.hideaway::<G>(g, at),
            Opcode::Hidden => self.hidden::<J, L, G>(g, d, log, at),
            other => Err(ExecError::Unsupported(other)),
        }
    }

    /// `HIDEAWAY set, #link` (CR 702.75a, 607.2a, 406.3a).
    fn hideaway<G: EmitStore + ?Sized>(
        &mut self,
        g: &mut G,
        at: &At<'_, '_>,
    ) -> Result<(), ExecError> {
        let (ins, pc) = (at.ins, at.pc);
        let op = ins.op;
        let [a, b, _] = ins.args;
        let bad = ExecError::Operand { pc, op };
        let link = Self::imm(b);
        if link > 0x00FF {
            return Err(bad);
        }
        self.need_flush(pc)?;
        let source = self
            .ctx
            .slots
            .get(Ctx::Source as usize)
            .copied()
            .unwrap_or(0);
        let source_live = live(g, source).is_some();
        let (t, reg) = self.set_reg(g, a, pc, op)?;
        let n = g.regions().n;
        let exile = zone::exile(n);
        let mut from = 0;
        while let Some(o) = Self::member_from(g, t, reg, from) {
            let r = ObjRef::from_u32(o);
            from = usize::from(r.slot) + 1;
            let Some(s) = g.regions().slots.get(usize::from(r.slot)) else {
                continue;
            };
            if s.zone != zone::library(usize::from(s.controller()))
                || s.incarnation != r.incarnation
            {
                continue;
            }
            let after = ObjRef {
                slot: r.slot,
                incarnation: zone::next_incarnation(r.incarnation),
            };
            self.stage(
                Event::zone_move(0, o, pack_dest(exile, Pos::Top), Cause::Effect),
                pc,
            )?;
            self.stage(
                Event::new(K::TurnFaceDown, 0)
                    .with_a(after.to_u32())
                    .with_cause(0),
                pc,
            )?;
            if source_live {
                let tag = crate::trigger::link::tag(after.to_u32());
                self.stage(
                    Event::new(K::LinkSet, 0)
                        .with_a(source)
                        .with_b(u32::from(link) | u32::from(tag) << 16),
                    pc,
                )?;
            }
        }
        Ok(())
    }

    /// `HIDDEN #link` (CR 305.2, 305.3, 406.3a, 118.9).
    fn hidden<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        log: &mut L,
        at: &At<'_, '_>,
    ) -> Result<(), ExecError>
    where
        G::Derived: Buffer,
    {
        let (ins, pc) = (at.ins, at.pc);
        let op = ins.op;
        let [a, _, _] = ins.args;
        let bad = ExecError::Operand { pc, op };
        let link = Self::imm(a);
        if link > 0x00FF {
            return Err(bad);
        }
        self.need_flush(pc)?;
        let source = self
            .ctx
            .slots
            .get(Ctx::Source as usize)
            .copied()
            .unwrap_or(0);
        let Some(o) = linked(g, link, source) else {
            return Ok(());
        };
        let (land, n) = {
            let r = g.regions();
            let Some(s) = r
                .slots
                .get(usize::from(ObjRef::from_u32(o).slot))
                .filter(|s| s.zone == zone::exile(r.n))
            else {
                return Ok(());
            };
            (self.work.derive.prog.face(s.card, 0).types & LAND != 0, r.n)
        };
        let ctl = self
            .ctx
            .slots
            .get(Ctx::Controller as usize)
            .copied()
            .unwrap_or(0);
        let seat = Self::seat(g, ctl, pc, op)?;
        if land {
            // CR 305.2, 305.3: a land is played on its controller's turn,
            // while a land play is left.
            let active = {
                let r = g.regions();
                r.header
                    .seat_fields
                    .get(offset_of!(SeatHeader, active))
                    .copied()
            };
            let played = crate::control::land::played(g, seat);
            // CR 305.2: one land, plus a player rule's extra land plays; the
            // limit is read through the same walk control's listing uses.
            let limit = if self.work.derive.prog.has_player_rules() {
                self.work
                    .derive
                    .pull(&*g, d, gx_view::derive::ViewId::Chars)
                    .map_err(super::super::derive_err(pc))?;
                crate::control::land::limit_of(self.work.derive.prog, g, &d.view(), seat)
            } else {
                1
            };
            if active != Some(seat) || played >= limit {
                return Ok(());
            }
            let ev = Event::zone_move(
                0,
                o,
                pack_dest(zone::battlefield(n), Pos::Bottom),
                Cause::Play,
            )
            .with_seat(seat);
            return self.stage(ev, pc);
        }
        // CR 406.3a: turned face up just before it is played; CR 118.9:
        // cast it without paying its mana cost.
        if face_down(g, o) && !gx_state::mutant::on("played-exile-card-stays-face-down") {
            self.stage(Event::new(K::TurnFaceUp, 0).with_a(o), pc)?;
            self.flush::<J, L, G>(g, d, log, pc)?;
        }
        // CR 608.2g, 601.2c: the cast is asked for once. The `Resolve` frame
        // runs this op again when the `Cast` frame pops, and at once when the
        // cast cannot begin (no target to choose, split second, CR 205.4e)
        // and no frame is pushed. The request counts as the op's batch, also
        // when the card was already face up and no batch was emitted, so
        // that re-run restarts past it (`Exec::restart`) and a card that was
        // not cast stays in exile instead of being asked for again for ever.
        self.iter = self.iter.max(1);
        Err(ExecError::Cast {
            pc,
            card: o,
            flags: cast_flag::FREE,
            face: 0,
            mode: 0,
        })
    }
}
