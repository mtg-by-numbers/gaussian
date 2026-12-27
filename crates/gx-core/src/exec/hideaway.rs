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
//! - `HIDDEN #link`, or `#link | HIDDEN_CAST`: the card linked to the resolving ability's source under
//!   `link`, if it is still in exile. Its faces and halves are the options a
//!   `CAST` has (`control::resolve::begin_cast::options_of`, CR 709.3, 712.9,
//!   716.3); a card with two or more asks the frame, which keeps those that can
//!   be played and asks which when two are left. A land is played as the
//!   controller's land play (CR 305.2, 305.3: its own turn, a land play left);
//!   never with `HIDDEN_CAST` ("you may cast that card", CR 305.9);
//!   any other face is cast without paying its mana cost (CR 118.9) through the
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
use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::store::d04_control_stack::FrameResolve;
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::Program;
use gx_view::derive::{Buffer, Source};

use super::super::{Exec, ExecError, cast_flag, live};
use super::At;
use crate::control::land::LAND;
use crate::control::{Ctx as ControlCtx, FrameRef, GameStore};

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
            Opcode::Hidden => self.hidden(g, at),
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

    /// `HIDDEN #link` (CR 305.2, 305.3, 406.3a, 118.9, 709.3, 712.9).
    fn hidden<G: EmitStore>(&mut self, g: &mut G, at: &At<'_, '_>) -> Result<(), ExecError> {
        let (ins, pc) = (at.ins, at.pc);
        let op = ins.op;
        let [a, _, _] = ins.args;
        let bad = ExecError::Operand { pc, op };
        let (link, flags) = link_flags(Self::imm(a));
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
        let (card, n) = {
            let r = g.regions();
            let Some(s) = r
                .slots
                .get(usize::from(ObjRef::from_u32(o).slot))
                .filter(|s| s.zone == zone::exile(r.n))
            else {
                return Ok(());
            };
            (*s, r.n)
        };
        let ctl = self
            .ctx
            .slots
            .get(Ctx::Controller as usize)
            .copied()
            .unwrap_or(0);
        let seat = Self::seat(g, ctl, pc, op)?;
        let prog = self.work.derive.prog;
        let (options, mask) = hidden_options(prog, &card, n);
        let (face, mode) = if self.aux & cast_flag::FACE_ASKED != 0 {
            // The frame has asked, or found that nothing can be played.
            let Some(picked) = self.face_asked(g, o) else {
                return Ok(());
            };
            picked
        } else {
            match options.into_iter().flatten().next() {
                Some(one) if mask.count_ones() == 1 && !is_land(prog, card.card, one.0) => one,
                // CR 709.3, 712.9, 716.3: the frame keeps the options that can be
                // played, a land's by its controller's land plays, and asks.
                _ => {
                    return Err(ExecError::Cast {
                        pc,
                        card: o,
                        flags,
                        face: cast_flag::ASK_FACE,
                        mode: mask,
                    });
                }
            }
        };
        if is_land(prog, card.card, face) {
            return self.play_land(g, (o, face, seat), pc);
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
            face,
            mode,
        })
    }
}

impl Exec<'_> {
    /// `seat` plays the card `o` as the land its face `face` is (CR 305.1, 305.2): the frame has
    /// found the land play open (`control::resolve::begin_cast::filter_options`).
    pub(in crate::exec) fn play_land<G: EmitStore + ?Sized>(
        &mut self,
        g: &mut G,
        (o, face, seat): (u32, u8, u8),
        pc: u16,
    ) -> Result<(), ExecError> {
        // CR 712.9: it enters with the face it is played as up (`b`).
        let to = pack_dest(zone::battlefield(g.regions().n), Pos::Bottom);
        let ev = Event::zone_move(0, o, to, Cause::Play)
            .with_seat(seat)
            .with_b(u32::from(face));
        self.stage(ev, pc)
    }
}

/// The link `HIDDEN`'s operand names, and the flags its card is offered under: free, and
/// played, so that a land counts, unless the operand says cast (CR 305.9, 608.2g).
fn link_flags(operand: u16) -> (u16, u16) {
    let link = operand & !cast_flag::HIDDEN_CAST;
    // Engine point (CR 305.9): wrong, "you may cast that card" plays a land too.
    let cast = operand != link && !gx_state::mutant::on("hidden-cast-plays-a-land");
    let play = if cast { 0 } else { cast_flag::PLAY };
    (link, cast_flag::FREE | play)
}

/// Whether face `face` of `card` is a land.
pub(in crate::exec) fn is_land(prog: &dyn Program, card: u16, face: u8) -> bool {
    prog.face(card, face).types & LAND != 0
}

/// The faces and halves the hidden card in slot `s` may be played as, and the
/// mask of them: `control::resolve::begin_cast::options_of`, the table every cast
/// during a resolution reads (CR 709.3, 712.9, 716.3).
fn hidden_options(prog: &dyn Program, s: &Slot, n: usize) -> ([Option<(u8, u8)>; 3], u8) {
    let o = crate::control::resolve::begin_cast::options_of(prog, s, n);
    let mask = o
        .iter()
        .enumerate()
        .fold(0, |m, (i, x)| m | u8::from(x.is_some()) << i);
    // Engine point (CR 709.3a, 712.9): wrong, only the first face or half counts.
    if gx_state::mutant::on("hidden-card-first-face-only") {
        return (o, 1);
    }
    (o, mask)
}

/// The slot of the exiled card a `CHOOSE_MAY reg, seat` guarding solely
/// `HIDDEN #link` offers as one pick list with `DONE` declining (CR 608.2d,
/// 702.75a), and the flags it is offered under ([`link_flags`]); `None` when not a hideaway guard, when no card is linked in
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
) -> Option<(u16, u16)> {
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
    let Arg::Imm(operand) = hidden.args[0] else {
        return None;
    };
    let (link, flags) = link_flags(operand);
    let at = usize::from(f.at);
    let o = ObjRef::from_u32(cx.read(at + offset_of!(FrameResolve, obj), 4) as u32);
    let source = {
        let r = cx.g.regions();
        gx_state::store::resolve(r.slots, o)
            .and_then(|si| r.slots.get(usize::from(si)))
            .filter(|s| s.stack_source != 0)
            .map_or(o.to_u32(), |s| s.stack_source)
    };
    linked(cx.g, link, source).map(|raw| (ObjRef::from_u32(raw).slot, flags))
}

/// Whether `seat` can play the hidden card in `slot` under `flags` as none of its faces
/// or halves now: no legal target, say (CR 601.2c, 608.2g), or a land with no land play left
/// (305.2a, 305.2b). `HIDDEN` would then do nothing, so nobody is asked (608.2d). The
/// test is the one its play begins with (`begin_cast::filter_options`).
pub(in crate::exec) fn hidden_unplayable<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut ControlCtx<'_, '_, J, L, G, C>,
    seat: u8,
    (slot, flags): (u16, u16),
) -> Result<bool, crate::control::StepError> {
    let (prog, n) = (cx.env.derive.prog, cx.seats());
    let Some(s) = cx.g.regions().slots.get(usize::from(slot)).copied() else {
        return Ok(false);
    };
    let (options, mask) = hidden_options(prog, &s, n);
    let land = options
        .iter()
        .flatten()
        .any(|&(face, _)| is_land(prog, s.card, face));
    // Engine points (CR 608.2d): wrong, the player is asked about a land that
    // cannot be played, or about a card that cannot be cast.
    if (land && gx_state::mutant::on("may-hidden-land-always-asks"))
        || (!land && gx_state::mutant::on("may-hidden-uncastable-asked"))
    {
        return Ok(false);
    }
    let card = ObjRef {
        slot,
        incarnation: s.incarnation,
    };
    let of = (seat, card, flags);
    Ok(crate::control::resolve::begin_cast::filter_options(cx, of, mask, false)? == 0)
}
