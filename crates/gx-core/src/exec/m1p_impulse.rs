//! `gx-core::exec` `IMPULSE_EXILE` (CR 406.1, 601.2, 305.1, 611.2a, 513.1):
//! exile the top cards of a library, each playable by their player for a
//! window.
//!
//! `IMPULSE_EXILE seat, n, #window`: the top `n` cards of `seat`'s library
//! (all of them when it holds fewer) move to exile (CR 406.1, 401.2), and
//! each gets one `LinkSet` on the card's new object, in one batch with the moves
//! (the hideaway pattern: the card's object after the move is the next
//! incarnation of its slot): the permission of the routine that the window's `PERMIT`
//! names (`Program::permit_made`), which says how long it lasts and what a cast costs.
//! The positions are `gx_prog::spell::impulse_bits::window`; a bit above them, or a
//! permission the routine does not have, fails.
//!
//! `CHOOSE`, "choose one" (CR 608.2d), exiles the same `n` cards but marks only
//! the cards that set register `s0` holds: the one a `SEARCH` look chose among
//! the top `n` (`TAKE_TOP s1`) just before. The others are exiled with no
//! permission; the pick is made before the move, among the cards the move
//! takes, and a card a replacement keeps from exile is marked by neither.
//!
//! `CONTROLLER`: the controller plays, not the library's owner (CR 108.3).
//!
//! `FACE_DOWN` exiles the card face down, and the player who may play it is the one
//! seat that may look at it (CR 406.3): `TurnFaceDown` leaves the card known to
//! its owner alone, so when that is another player a `Conceal` takes the owner
//! out and a `LookAt` puts the player in, all in the batch of the move: no seat
//! is shown a state in between. The slot's `known` mask is the one thing every
//! redaction reads (12 "Redact"); the cast or the land play turns the card face
//! up (CR 406.3a).
//!
//! This file is declared by `route.rs` with `#[path]`, so `super` is `route`
//! and `super::super` is `exec`.
//!
//! Cost: none until the op runs; then one walk of the top `n` cards of one
//! library and two staged rows per card (three face down, five when it is
//! another player's).

use gx_prog::op::{Arg, Ctx, Opcode};
use gx_prog::spell::impulse_bits::{WINDOW_END, window as w};
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::journal::{FullLog, Journal};
use gx_state::store::ObjRef;
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::derive::{Buffer, Source};

use super::super::{Exec, ExecError};
use super::At;

impl Exec<'_> {
    /// `IMPULSE_EXILE seat, n, #window`.
    pub(super) fn m1p_impulse_step<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source>(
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
        let op: Opcode = ins.op;
        let [a, b, c] = ins.args;
        let bad = ExecError::Operand { pc, op };
        let (Some(who), Some(n)) = (
            self.val(at.routine, a, pc, op)?,
            self.val(at.routine, b, pc, op)?,
        ) else {
            return Ok(());
        };
        // CR 107.1b: a count below zero (a power of -1) is zero cards, never
        // the register's bits read as a huge unsigned number.
        let n = if gx_state::mutant::on("impulse-negative-takes-all") {
            // Engine point: the register read as unsigned, a power of -1 all of the library.
            n as usize
        } else {
            (n as i32).max(0) as usize
        };
        let seat = Self::seat(g, who, pc, op)?;
        let window = Self::imm(c);
        if u32::from(window) >> WINDOW_END != 0 {
            return Err(bad);
        }
        // The wrong engine (`held-permit-for-the-owner`) gives it to the owner.
        let player = if w::CONTROLLER.get(window) != 0
            && !gx_state::mutant::on("held-permit-for-the-owner")
        {
            Self::seat(g, self.ctx_of(Ctx::Controller), pc, op)?
        } else {
            seat
        };
        let picked = (w::CHOOSE.get(window) != 0)
            .then(|| self.set_reg(g, Arg::Imm(0), pc, op))
            .transpose()?
            .map(|(_, at)| at);
        self.need_flush(pc)?;
        // CR 611.2a: each card gets the same permission, of the object it is in exile.
        let mark = self.permission(g, (0, player), w::PERMIT.get(window), (pc, op))?;
        // One walk of the library's top `n` cards stages their moves and marks
        // as it goes; an amount whose rows pass the batch's staging fails by
        // name (`ExecError::Staging`), never exiling fewer.
        let r = g.regions();
        let exile = zone::exile(r.n);
        let lib = (zone::library(usize::from(seat)), r.n);
        for si in zone::cards(r.order, r.zones, r.index, r.slots, lib).take(n) {
            let Some(s) = r.slots.get(usize::from(si)) else {
                continue;
            };
            let o = ObjRef {
                slot: si,
                incarnation: s.incarnation,
            };
            let after = ObjRef {
                slot: o.slot,
                incarnation: zone::next_incarnation(o.incarnation),
            };
            self.stage(
                Event::zone_move(0, o.to_u32(), pack_dest(exile, Pos::Top), Cause::Effect),
                pc,
            )?;
            if w::FACE_DOWN.get(window) != 0 {
                self.stage_down(after, (seat, player), pc)?;
            }
            // The wrong engine `impulse-choose-marks-all` marks every card taken.
            if !chosen(r.frames, picked, si) && !gx_state::mutant::on("impulse-choose-marks-all") {
                continue;
            }
            self.stage(mark.with_a(after.to_u32()), pc)?;
        }
        self.leave_taken::<J, L, G>(g, d, log, (window, n), (pc, op))
    }

    /// CR 608.2c, 603.7c: the cards taken are the objects the exile made, left in the set register
    /// a later instruction reads (the window's result bits): the moves are emitted first, since a
    /// move clears its slot from every set, and the cards are the top `n` of exile.
    fn leave_taken<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        log: &mut L,
        (window, n): (u16, usize),
        (pc, op): (u16, Opcode),
    ) -> Result<(), ExecError>
    where
        G::Derived: Buffer,
    {
        let reg = w::RESULT.get(window);
        if reg == 0 || gx_state::mutant::on("impulse-result-left-empty") {
            return Ok(());
        }
        self.flush::<J, L, G>(g, d, log, pc)?;
        let (_, base) = self.set_reg(g, Arg::Imm(reg - 1), pc, op)?;
        for j in 0..n {
            let r = g.regions();
            let seg = zone::segment(r.order, r.zones, r.index, zone::exile(r.n));
            let Some(&si) = seg.get(j) else { break };
            let at = base + usize::from(si) / 64 * 8;
            let v = Self::word(g, at) | 1 << (si % 64);
            Self::put_word::<J, L, G>(g, d, log, at, v, pc)?;
        }
        Ok(())
    }
}

impl Exec<'_> {
    /// The rows that turn `after` face down, known to `player` alone (CR 406.3).
    fn stage_down(
        &mut self,
        after: ObjRef,
        (seat, player): (u8, u8),
        pc: u16,
    ) -> Result<(), ExecError> {
        self.stage(Event::new(K::TurnFaceDown, 0).with_a(after.to_u32()), pc)?;
        for (kind, who) in looks(seat, player).into_iter().flatten() {
            let row = Event::new(kind, 0).with_a(after.to_u32());
            self.stage(row.with_b(1 << who), pc)?;
        }
        Ok(())
    }
}

/// Whether slot `si` is a card the exile marks: every one without a pick, else
/// the members of the set register at frame offset `picked` (CR 608.2d).
fn chosen(frames: &[u8], picked: Option<usize>, si: u16) -> bool {
    picked.is_none_or(|at| {
        frames
            .get(at + usize::from(si) / 8)
            .is_some_and(|b| b & (1 << (si % 8)) != 0)
    })
}

/// The rows that leave a card `owner` exiled face down known to `player` alone
/// (CR 406.3): none when they are one player, whom `TurnFaceDown` leaves.
fn looks(owner: u8, player: u8) -> [Option<(K, u8)>; 2] {
    let other = owner != player;
    // The wrong engine (`face-down-exile-shown-to-its-owner`) lets the owner look.
    let conceal = other && !gx_state::mutant::on("face-down-exile-shown-to-its-owner");
    [
        conceal.then_some((K::Conceal, owner)),
        other.then_some((K::LookAt, player)),
    ]
}
