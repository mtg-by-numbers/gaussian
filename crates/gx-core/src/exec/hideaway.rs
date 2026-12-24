//! `gx-core::exec` hideaway and playing the hidden card (CR 702.75a, 607.2a,
//! 305.2, 305.3, 118.9, 401.4).
//!
//! - `HIDEAWAY set, #link`: for each picked card of the set, one batch: the
//!   `ZoneMove` to exile, `TurnFaceDown` on the new object (only its
//!   controller knows it, CR 406.3a), and a `LinkSet` on the source under
//!   `link` holding the card's tag (CR 607.2a), one row per card
//!   (`LINK_BY_VALUE`), so a second exile keeps the first. The link lives as long as
//!   that source object: a source that has left and returned is a new
//!   object, so its new incarnation finds no record (CR 400.7).
//! - `HIDDEN #link`: the card linked to the resolving ability's source under
//!   `link`, if it is still in exile. A land is played as the controller's
//!   land play (CR 305.2, 305.3: its own turn, a land play left), any other
//!   card is cast without paying its mana cost (CR 118.9) through the
//!   `Resolve` frame's `Cast` path, which turns it face up just before it is
//!   played, under the cast's mark (CR 406.3a, 734.1).
//!
//! A missing, stale or departed link, a card that has left exile, and a
//! land whose turn or land play is not open do nothing. `HIDDEN` asks for
//! its cast once: a card whose cast cannot begin (CR 601.2c: a target that
//! cannot be chosen) is not played and stays in exile, face down.
//!
//! This file is declared by `route.rs` with `#[path]`, so `super` is `route`
//! and `super::super` is `exec`.
//!
//! Cost: none until a hideaway or hidden play runs; then one scan of the
//! links pool (every used eight-byte record) and one batch.

use core::mem::offset_of;

use gx_prog::op::{Arg, Ctx, Opcode};
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::store::d04_control_stack::FrameResolve;
use gx_state::store::d13_multiplayer::SeatHeader;
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::derive::{Buffer, Source};

use super::super::{Exec, ExecError, cast_flag, live};
use super::At;
use crate::control::{Ctx as ControlCtx, FrameRef, GameStore};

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

/// Engine point (CR 702.75a): hideaway exiles the card face up. Debug builds
/// only.
#[cold]
fn face_up_point() -> bool {
    gx_state::mutant::on("hideaway-exiles-face-up")
}

impl Exec<'_> {
    /// Runs `HIDEAWAY` or `HIDDEN`.
    pub(super) fn hideaway_step<G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        at: &At<'_, '_>,
    ) -> Result<(), ExecError>
    where
        G::Derived: Buffer,
    {
        match at.ins.op {
            Opcode::Hideaway => self.hideaway::<G>(g, d, at),
            Opcode::Hidden => self.hidden::<G>(g, d, at),
            other => Err(ExecError::Unsupported(other)),
        }
    }

    /// `HIDEAWAY set, #link` (CR 702.75a, 607.2a, 406.3a).
    fn hideaway<G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        at: &At<'_, '_>,
    ) -> Result<(), ExecError>
    where
        G::Derived: Buffer,
    {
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
        let also = self.later_viewer(g, d, source, pc, op)?;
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
            // Engine point (CR 702.75a): the exiled card is left face up.
            if !face_up_point() {
                self.stage(
                    Event::new(K::TurnFaceDown, 0)
                        .with_a(after.to_u32())
                        .with_cause(0),
                    pc,
                )?;
            }
            if let Some(seat) = also {
                self.stage(
                    Event::new(K::LookAt, 0)
                        .with_a(after.to_u32())
                        .with_b(1 << seat),
                    pc,
                )?;
            }
            if source_live {
                let tag = crate::trigger::link::tag(after.to_u32());
                // CR 607.2a: every card the ability exiles stays linked, one
                // row per card. Engine point: a second exile replaces the
                // first card's row, so the first is no longer "exiled with" it.
                let cause = if gx_state::mutant::on("hideaway-link-replaced") {
                    0
                } else {
                    gx_state::event::emit::LINK_BY_VALUE
                };
                self.stage(
                    Event::new(K::LinkSet, 0)
                        .with_a(source)
                        .with_b(u32::from(link) | u32::from(tag) << 16)
                        .with_cause(cause),
                    pc,
                )?;
            }
        }
        Ok(())
    }

    /// CR 702.75a: the player who now controls `source` when that is not the
    /// player who looks and hides the card: the permanent changed hands while
    /// its hideaway ability waited to resolve.
    fn later_viewer<G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        source: u32,
        pc: u16,
        op: Opcode,
    ) -> Result<Option<u8>, ExecError>
    where
        G::Derived: Buffer,
    {
        let Some(si) = live(g, source) else {
            return Ok(None);
        };
        let ctl = self
            .ctx
            .slots
            .get(Ctx::Controller as usize)
            .copied()
            .unwrap_or(0);
        let looked = Self::seat(g, ctl, pc, op)?;
        let Some(now) = g.regions().slots.get(si).map(|s| s.controller()) else {
            return Ok(None);
        };
        if now == looked {
            return Ok(None);
        }
        self.work
            .derive
            .pull(&*g, d, gx_view::derive::ViewId::Chars)
            .map_err(super::super::derive_err(pc))?;
        let prog = self.work.derive.prog;
        Ok(g.regions()
            .slots
            .get(si)
            .is_some_and(|s| crate::control::follow::hides(prog, s, &d.view(), si))
            .then_some(now))
    }

    /// Whether `seat` can play a land now: its own turn with a land play left
    /// (CR 305.2, 305.3). One land, plus a player rule's extra land plays; the
    /// limit is read through the same walk control's listing uses.
    fn land_play_left<G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        seat: u8,
        pc: u16,
    ) -> Result<bool, ExecError>
    where
        G::Derived: Buffer,
    {
        let active = {
            let r = g.regions();
            r.header
                .seat_fields
                .get(offset_of!(SeatHeader, active))
                .copied()
        };
        let played = crate::control::land::played(g, seat);
        let limit = if self.work.derive.prog.has_player_rules() {
            self.work
                .derive
                .pull(&*g, d, gx_view::derive::ViewId::Chars)
                .map_err(super::super::derive_err(pc))?;
            crate::control::land::limit_of(self.work.derive.prog, g, &d.view(), seat)
        } else {
            1
        };
        Ok(active == Some(seat) && played < limit)
    }

    /// Whether `CHOOSE_MAY reg, seat` at `pc` guards solely `HIDDEN` (the
    /// three ops `gx-compile::routine::flow::may::signal` emits) for a land
    /// card when `seat` can play no land: the land play is impossible, so the
    /// instruction to play it is ignored and nothing is asked; the card stays
    /// exiled (CR 305.2a, 305.2b, 608.2d).
    pub(in crate::exec) fn skip_unplayable_hidden<G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        routine: &super::super::Routine<'_>,
        reg: gx_prog::op::Arg,
        seat: u8,
        pc: u16,
    ) -> bool
    where
        G::Derived: Buffer,
    {
        if gx_state::mutant::on("may-hidden-land-always-asks") {
            return false;
        }
        let at = |n: u16| {
            routine
                .ops
                .get(usize::from(pc.wrapping_add(n)))
                .and_then(|&w| gx_prog::op::Instr::decode(w).ok())
        };
        let (Some(jump), Some(hidden)) = (at(1), at(2)) else {
            return false;
        };
        if jump.op != Opcode::JumpIfNot
            || jump.args[0] != reg
            || jump.args[1] != gx_prog::op::Arg::Imm(pc.wrapping_add(3))
            || hidden.op != Opcode::Hidden
        {
            return false;
        }
        let source = self
            .ctx
            .slots
            .get(Ctx::Source as usize)
            .copied()
            .unwrap_or(0);
        let Some(o) = linked(g, Self::imm(hidden.args[0]), source) else {
            return false;
        };
        let land = g
            .regions()
            .slots
            .get(usize::from(ObjRef::from_u32(o).slot))
            .is_some_and(|s| self.work.derive.prog.face(s.card, 0).types & LAND != 0);
        land && matches!(self.land_play_left(g, d, seat, pc), Ok(false))
    }

    /// `HIDDEN #link` (CR 305.2, 305.3, 406.3a, 118.9).
    fn hidden<G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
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
            if !self.land_play_left(g, d, seat, pc)? {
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
        // CR 118.9: cast it without paying its mana cost. CR 406.3a: the
        // cast turns it face up just before it is played, in its `PushSpell`
        // batch under its own mark (`control::cast::begin::push_spell`), so a
        // cast that cannot begin or is not made leaves it face down (CR
        // 601.2e, 734.1). This op emits no batch.
        //
        // CR 608.2g, 601.2c: the cast is asked for once. The `Resolve` frame
        // runs this op again when the `Cast` frame pops, and at once when the
        // cast cannot begin (no target to choose, split second, CR 205.4e)
        // and no frame is pushed. The request counts as the op's batch, so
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

/// The slot of the exiled card a `CHOOSE_MAY reg, seat` guarding solely
/// `HIDDEN #link` offers as one pick list with `DONE` declining (CR 608.2d,
/// 702.75a); `None` when not a hideaway guard, when no card is linked in
/// exile, or when the wrong engine (`hideaway-may-asks-yes-no`) falls back to
/// `YES` / `NO`.
pub(in crate::exec) fn hidden_pick_slot<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut ControlCtx<'_, '_, J, L, G, C>,
    f: FrameRef,
    last: u16,
    reg: u8,
) -> Option<u16> {
    if gx_state::mutant::on("hideaway-may-asks-yes-no") {
        return None;
    }
    let (Some(jump), Some(hidden)) = (
        super::super::choice::posed_instr(cx, f, last.wrapping_add(1)),
        super::super::choice::posed_instr(cx, f, last.wrapping_add(2)),
    ) else {
        return None;
    };
    if jump.op != Opcode::JumpIfNot
        || jump.args[0] != Arg::Reg(reg)
        || jump.args[1] != Arg::Imm(last.wrapping_add(3))
        || hidden.op != Opcode::Hidden
    {
        return None;
    }
    let Arg::Imm(link) = hidden.args[0] else {
        return None;
    };
    let at = usize::from(f.at);
    let o = ObjRef::from_u32(cx.read(at + offset_of!(FrameResolve, obj), 4) as u32);
    let source = {
        let r = cx.g.regions();
        gx_state::store::resolve(r.slots, o)
            .and_then(|si| r.slots.get(usize::from(si)))
            .filter(|s| s.stack_source != 0)
            .map_or(o.to_u32(), |s| s.stack_source)
    };
    linked(cx.g, link, source).map(|raw| ObjRef::from_u32(raw).slot)
}

/// Whether `seat` cannot begin to cast the hidden card in `slot` now: it has no
/// legal target, say (CR 601.2c, 608.2g). `HIDDEN` would then do nothing, so
/// nobody is asked (CR 608.2d). The test is the one its cast begins with
/// (`control::cast::face_payable`), for the same face and with no mana cost
/// paid. A land is not cast: [`Exec::skip_unplayable_hidden`] judges it.
pub(in crate::exec) fn hidden_uncastable<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut ControlCtx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
) -> Result<bool, crate::control::StepError> {
    // Engine point (CR 608.2d): wrong, the player is asked about a card that
    // cannot be cast.
    if gx_state::mutant::on("may-hidden-uncastable-asked") {
        return Ok(false);
    }
    let Some(s) = cx.g.regions().slots.get(usize::from(slot)).copied() else {
        return Ok(false);
    };
    if cx.env.derive.prog.face(s.card, 0).types & LAND != 0 {
        return Ok(false);
    }
    let card = ObjRef {
        slot,
        incarnation: s.incarnation,
    };
    Ok(!crate::control::cast::face_payable(
        cx,
        seat,
        card,
        cast_flag::FREE,
        (0, gx_state::event::emit::cast_as::NORMAL),
    )?)
}
