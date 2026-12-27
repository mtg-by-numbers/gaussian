//! `gx-core::exec` `VENTURE seat, quality` (CR 309, 701.49): the seat moves its
//! venture marker along an arrow, asking only among two or more (CR 101.3,
//! 701.49b), or begins a dungeon: a seat with none, or on the bottom room of one,
//! chooses among `Program::dungeons`, and the finished one goes first (CR 701.49a,
//! 701.49c). `quality` is 0 for a venture into the dungeon, which offers the
//! dungeons a venture may begin freely, and 1 for one that names a dungeon
//! (CR 701.49d), which offers only those begun by name (`Dungeon::named`).
//! The marker is the seat facts `DUNGEON` (card id plus one: 0 is none whatever a
//! card's id) and `ROOM`; the dungeon is an object in the command zone. A seat
//! that left ventures nowhere (CR 800.4a). A choice answers into register
//! [`ANSWER`], the last, saved across the suspension as `RESELECT`'s is.
//!
//! Declared by `route.rs` with `#[path]`: `super` is `route`, `super::super` is `exec`.

use gx_prog::op::{Arg, Opcode, REGS};
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::facts::id;
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::derive::Source;

use super::super::{Exec, ExecError, each};
use super::At;
use crate::control::choose::kind;

/// The register the option pick lands in.
const ANSWER: u8 = (REGS - 1) as u8;
/// `aux` bit: the op is waiting on its pick, and `aux` holds the saved register.
const ASKED: u32 = 1 << 31;
/// `aux` bit: the saved register was dead.
const WAS_DEAD: u32 = 1 << 30;
/// The saved register's high half is `aux`'s low sixteen bits, its low half `iter`.
const HIGH: u32 = 0xFFFF;

/// The set bits of `mask`, as room numbers, lowest first.
fn rooms(mask: u16) -> impl Iterator<Item = u8> {
    (0..16u8).filter(move |&r| mask & (1 << r) != 0)
}

impl Exec<'_> {
    /// `VENTURE seat, quality` (module docs).
    pub(super) fn venture_step<G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        at: &At<'_, '_>,
    ) -> Result<(), ExecError> {
        let (op, pc) = (at.ins.op, at.pc);
        let [a, q, _] = at.ins.args;
        let pick = self.take_pick();
        let Some(x) = self.val(at.routine, a, pc, op)? else {
            return Ok(());
        };
        let seat = Self::seat(g, x, pc, op)?;
        let Some(quality) = self.val(at.routine, q, pc, op)? else {
            return Ok(());
        };
        // Engine point (CR 701.49d): the name is ignored, so only free dungeons are offered.
        let named = quality != 0 && !gx_state::mutant::on("venture-ignores-name");
        if each::left(g, seat) {
            return Ok(());
        }
        let ds = self.work.derive.prog.dungeons();
        let (marker, room) = g
            .regions()
            .seat_facts
            .get(usize::from(seat))
            .map_or((0, 0), |f| (f.dungeon, f.room));
        let held = marker
            .checked_sub(1)
            .and_then(|c| ds.iter().find(|d| d.card == c));
        if let Some(d) = held.filter(|d| !d.bottom(room)) {
            let arrows = d.arrows(room);
            let n = arrows.count_ones() as usize;
            let i = self.pick_of(pick, n, seat, pc)?;
            let mut to = rooms(arrows).nth(i).ok_or(ExecError::Operand { pc, op })?;
            if gx_state::mutant::on("venture-skips-room") && !d.bottom(to) {
                to = rooms(d.arrows(to)).next().unwrap_or(to);
            }
            return self.stage_fact(seat, id::ROOM, u16::from(to), pc);
        }
        let offered = || ds.iter().filter(|d| d.named == named);
        let count = offered().count();
        if count == 0 {
            return Ok(());
        }
        let i = self.pick_of(pick, count, seat, pc)?;
        let card = offered().nth(i).ok_or(ExecError::Operand { pc, op })?.card;
        // CR 701.49c, 704.5t: the dungeon whose last room was reached goes.
        if let Some(d) = held
            && let Some(obj) = Self::dungeon_obj(g, seat, d.card)
        {
            let gone = Event::zone_move(0, obj, pack_dest(zone::NONE, Pos::Top), Cause::Cease);
            self.stage(gone, pc)?;
            // CR 701.49c: leaving the bottom room completes the dungeon (CR 309.7).
            if !gx_state::mutant::on("venture-completed-not-counted") {
                let n = g
                    .regions()
                    .seat_facts
                    .get(usize::from(seat))
                    .map_or(0, |f| u16::from(f.dungeons_done));
                self.stage_fact(seat, id::DUNGEONS_DONE, (n + 1).min(0xFF), pc)?;
            }
        }
        // CR 309.2b, 701.49a: the card is in the command zone, the marker on room 1.
        let _dungeon = self.stage_create(g, card, seat, (pc, true))?;
        self.stage_fact(seat, id::DUNGEON, card + 1, pc)?;
        self.stage_fact(seat, id::ROOM, 0, pc)
    }

    /// The option picked among `n`: the answer back from a choice, the only one
    /// unasked, else a suspension on the choice (CR 101.3).
    pub(in crate::exec) fn pick_of(
        &mut self,
        pick: Option<u32>,
        n: usize,
        seat: u8,
        pc: u16,
    ) -> Result<usize, ExecError> {
        match pick {
            Some(i) => Ok(i as usize),
            None if n >= 2 || gx_state::mutant::on("venture-always-asks") => {
                Err(self.ask_option(seat, n, pc))
            }
            None => Ok(0),
        }
    }

    /// Stages `Designate` of seat fact `fact` of `seat` to `value`.
    fn stage_fact(&mut self, seat: u8, fact: u8, value: u16, pc: u16) -> Result<(), ExecError> {
        let ev = Event::new(K::Designate, 0)
            .with_seat(seat)
            .with_c(u32::from(fact) | u32::from(value) << 8);
        self.stage(ev, pc)
    }

    /// The object of `seat`'s dungeon `card` in the command zone. The engine point
    /// `dungeon-shared` takes the first of that card whoever owns it.
    fn dungeon_obj<G: EmitStore + ?Sized>(g: &mut G, seat: u8, card: u16) -> Option<u32> {
        let shared = gx_state::mutant::on("dungeon-shared");
        crate::trigger::room::object_of(g, seat, card, shared)
    }

    /// Takes the pick out of the answer register when the op is back from its
    /// choice, putting the routine's own value back.
    pub(in crate::exec) fn take_pick(&mut self) -> Option<u32> {
        if self.aux & ASKED == 0 {
            return None;
        }
        let pick = self.regs.r.get(usize::from(ANSWER)).copied().unwrap_or(0);
        let saved = (self.aux & HIGH) << 16 | u32::from(self.iter);
        let dead = self.aux & WAS_DEAD != 0;
        if let Some(r) = self.regs.r.get_mut(usize::from(ANSWER)) {
            *r = saved;
        }
        self.regs.dead = (self.regs.dead & !(1 << ANSWER)) | (u8::from(dead) << ANSWER);
        self.aux &= !(ASKED | WAS_DEAD | HIGH);
        self.iter = 0;
        Some(pick)
    }

    /// Suspends on `seat`'s choice among `total` options (`OPTION`), saving the
    /// answer register's value.
    fn ask_option(&mut self, seat: u8, total: usize, pc: u16) -> ExecError {
        // A suspension inside an open batch would split it (D4).
        if self.open {
            return ExecError::BatchNested(pc);
        }
        let Ok(max) = u8::try_from(total) else {
            return ExecError::Operand {
                pc,
                op: Opcode::Venture,
            };
        };
        let i = usize::from(ANSWER);
        let saved = self.regs.r.get(i).copied().unwrap_or(0);
        let dead = self.regs.dead & (1 << ANSWER) != 0;
        self.iter = (saved & 0xFFFF) as u16;
        self.aux = ASKED | if dead { WAS_DEAD } else { 0 } | (saved >> 16);
        self.set(Arg::Reg(ANSWER), 0);
        ExecError::Choose {
            pc,
            kind: kind::OPTION,
            seat,
            min: 1,
            max,
            reg: ANSWER,
        }
    }
}
