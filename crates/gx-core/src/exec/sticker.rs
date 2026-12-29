//! `gx-core::exec::sticker`: putting a sticker on an object (CR 123.3).
//!
//! - `CHOOSE_STICKER rD, seat, #kinds`, with the object in `rD`: the seat chooses one of the stickers of its sheets
//!   that has a kind of the mask (bit `n` is [`Kind`] `n`), is on no object the seat owns and has no ticket cost past
//!   the seat's tickets ([`open`]). `rD` is then `10 * sheet + number`, `sheet` counting the seat's sheets from 0;
//!   dead when there is none, or when the object is gone or not the seat's own (CR 123.3b).
//! - `CHOOSE_STICKER rD, obj, rS`: the place of the word of name sticker `rS` in the name of `obj`, chosen by the
//!   controller of `obj`: after how many of its words (CR 123.6b). 0 unasked for any other sticker, and for an object
//!   without a name.
//! - `PUT_STICKER obj, rS, rP`: its owner pays the ticket cost and the sticker is on `obj` (CR 123.3c), one batch.
//!
//! Design: [15-everything-in.md](../../../../docs/hld/15-everything-in.md), "Stickers and tickets".
//!
//! Cost: only a routine that names an op pays: a pass over the command zone and one over the 64 rows.

use gx_prog::op::{Arg, Opcode};
use gx_prog::sticker::{Kind, kind};
use gx_state::event::emit::sticker::{PER_SHEET, is_public, operand, rows};
use gx_state::event::{EmitStore, Event, EventKind as K, counter};
use gx_state::store::resolve;
use gx_state::store::{ObjRef, d01_store_identity_zones::Slot};
use gx_state::zone;
use gx_view::derive::{Buffer, Program, Source};

use super::route::At;
use super::{Exec, ExecError};
use crate::control::choose::kind as asks;

/// Bit 6 of `ExecError::Choose.kind`: the question is which sticker, its `max` the kinds asked for.
pub(in crate::exec) const STICKER_ERR: u8 = 0x40;

/// The sheets a player may have chosen (CR 123.2a, 123.2b).
const SHEETS: usize = 3;

/// The options of the question which sticker, one for each sticker of each sheet.
pub(in crate::exec) const OPTIONS: u8 = SHEETS as u8 * PER_SHEET;

/// The card of sheet `k` of `seat`, in the order they lie in the command zone.
fn sheet<G: EmitStore + ?Sized>(g: &mut G, prog: &dyn Program, seat: u8, k: usize) -> Option<u16> {
    let r = g.regions();
    let there = zone::segment(r.order, r.zones, r.index, zone::command(r.n));
    let mut own = there
        .iter()
        .filter_map(|&si| r.slots.get(usize::from(si)))
        .filter(|s| s.owner() == seat && prog.sticker_sheet(s.card).is_some());
    own.nth(k).map(|s| s.card)
}

/// The tickets of `seat`.
fn tickets<G: EmitStore + ?Sized>(g: &mut G, seat: u8) -> u16 {
    let r = g.regions();
    counter::of_seat(r.seats, r.seat_facts, usize::from(seat), counter::TICKETS)
}

/// The stickers of `seat` that it may put on an object it owns, of the kinds of `kinds` (CR 123.3, 123.3c):
/// sticker `n` of sheet `k` at bit `10 * k + n`.
pub(in crate::exec) fn open<G: EmitStore + ?Sized>(
    g: &mut G,
    prog: &dyn Program,
    seat: u8,
    kinds: u8,
) -> u32 {
    let has = tickets(g, seat);
    let mut out = 0;
    let mut before = [0u16; SHEETS];
    for k in 0..SHEETS {
        let Some(card) = sheet(g, prog, seat, k) else {
            break;
        };
        // Two copies of a sheet have each sticker twice: the first copy's goes first.
        let same = before.iter().take(k).filter(|&&c| c == card).count();
        if let Some(b) = before.get_mut(k) {
            *b = card;
        }
        for n in 0..PER_SHEET {
            let r = g.regions();
            let on = rows(r.stickers, r.stickers_free)
                .filter(|(_, x)| (x.owner, x.sticker, x.sticker_kind) == (seat, card, n))
                .count();
            // Engine point (CR 123.3): wrong, a sticker on an object can be put on another one too.
            let used = on > same && !gx_state::mutant::on("sticker-used-twice");
            let cost = prog.sticker_sheet(card).map_or(0, |s| s.cost(n));
            let dear = u16::from(cost) > has && !tickets_unasked();
            if kinds >> kind(n) as u8 & 1 != 0 && !used && !dear {
                out |= 1 << (k as u8 * PER_SHEET + n);
            }
        }
    }
    out
}

/// Engine point (CR 123.3c): wrong, a sticker the player can't pay for is offered, and put.
fn tickets_unasked() -> bool {
    gx_state::mutant::on("sticker-without-its-tickets")
}

/// The object `o` names in a zone where it keeps stickers, with its slot (CR 123.5).
fn holder<G: EmitStore + ?Sized>(g: &mut G, o: u32) -> Option<(usize, Slot)> {
    let r = g.regions();
    let si = usize::from(resolve(r.slots, ObjRef::from_u32(o))?);
    let s = *r.slots.get(si)?;
    is_public(s.zone, r.n).then_some((si, s))
}

impl Exec<'_> {
    /// `CHOOSE_STICKER` and `PUT_STICKER` (module doc).
    pub(super) fn sticker_step<G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        at: &At<'_, '_>,
    ) -> Result<(), ExecError>
    where
        G::Derived: Buffer,
    {
        match at.ins.op {
            Opcode::ChooseSticker => self.choose_sticker_step(g, d, at),
            _ => self.put_sticker_step(g, at),
        }
    }

    /// `CHOOSE_STICKER` (module doc).
    fn choose_sticker_step<G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        at: &At<'_, '_>,
    ) -> Result<(), ExecError>
    where
        G::Derived: Buffer,
    {
        let (op, pc) = (at.ins.op, at.pc);
        let [dst, who, what] = at.ins.args;
        let Arg::Reg(reg) = dst else {
            return Err(ExecError::Operand { pc, op });
        };
        // A suspension inside an open batch would split it (D4).
        if self.open {
            return Err(ExecError::BatchNested(pc));
        }
        let object = self.val(at.routine, dst, pc, op)?;
        let who = self.val(at.routine, who, pc, op)?;
        let Arg::Imm(kinds) = what else {
            let s = self.val(at.routine, what, pc, op)?;
            self.kill(dst);
            return match (who, s) {
                (Some(o), Some(s)) => self.choose_place(g, d, (o, s, reg), pc),
                _ => Ok(()),
            };
        };
        self.kill(dst);
        let (Some(o), Some(who)) = (object, who) else {
            return Ok(());
        };
        let seat = Self::seat(g, who, pc, op)?;
        if !holder(g, o).is_some_and(|(_, s)| s.owner() == seat) {
            return Ok(());
        }
        let open = open(g, self.work.derive.prog, seat, kinds as u8);
        match open.count_ones() {
            0 => Ok(()),
            1 => {
                self.set(dst, open.trailing_zeros());
                Ok(())
            }
            _ => {
                self.set(dst, 0);
                Err(ExecError::Choose {
                    pc: pc.wrapping_add(1),
                    kind: asks::OPTION | STICKER_ERR,
                    seat,
                    min: 0,
                    max: kinds as u8,
                    reg,
                })
            }
        }
    }

    /// The place of the word of sticker `s` in the name of the object `o`, into register `reg` (CR 123.6b).
    fn choose_place<G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        (o, s, reg): (u32, u32, u8),
        pc: u16,
    ) -> Result<(), ExecError>
    where
        G::Derived: Buffer,
    {
        self.set(Arg::Reg(reg), 0);
        let number = (s % u32::from(PER_SHEET)) as u8;
        let Some((si, _)) = holder(g, o).filter(|_| kind(number) == Kind::Name) else {
            return Ok(());
        };
        self.pull_chars(g, d, pc)?;
        let entry = gx_view::chars::get(&d.view(), si);
        let words = entry.map_or(0, |e| {
            gx_view::ce::sticker::words_in(self.work.derive.prog, e.name)
        });
        let Some(e) = entry.filter(|_| words != 0) else {
            return Ok(());
        };
        let places = u8::try_from(words + 1).map_err(|_| ExecError::Number(pc))?;
        let seat = e.controller();
        Err(super::choice::option::one(
            pc.wrapping_add(1),
            seat,
            (places, 0),
            reg,
        ))
    }

    /// `PUT_STICKER` (module doc).
    fn put_sticker_step<G: EmitStore + ?Sized>(
        &mut self,
        g: &mut G,
        at: &At<'_, '_>,
    ) -> Result<(), ExecError> {
        let (op, pc) = (at.ins.op, at.pc);
        let [o, s, place] = at.ins.args.map(|a| self.val(at.routine, a, pc, op));
        let (Some(o), Some(s), Some(place)) = (o?, s?, place?) else {
            return Ok(());
        };
        let Some((_, slot)) = holder(g, o) else {
            return Ok(());
        };
        let (seat, prog) = (slot.owner(), self.work.derive.prog);
        let per = u32::from(PER_SHEET);
        let (k, number) = ((s / per) as usize, (s % per) as u8);
        let Some(card) = sheet(g, prog, seat, k) else {
            return Ok(());
        };
        let cost = prog.sticker_sheet(card).map_or(0, |x| x.cost(number));
        if u16::from(cost) > tickets(g, seat) && !tickets_unasked() {
            return Ok(());
        }
        // Engine point (CR 123.3c): wrong, the sticker is put without paying.
        if cost != 0 && !gx_state::mutant::on("sticker-is-free") {
            let paid = Event::new(K::RemoveCounters, 0)
                .with_seat(seat)
                .with_c(u32::from(counter::TICKETS) | u32::from(cost) << 8);
            self.stage(paid, pc)?;
        }
        let put = Event::new(K::StickerPut, 0)
            .with_seat(seat)
            .with_a(o)
            .with_b(place)
            .with_c(operand(card, number));
        self.stage(put, pc)
    }
}
