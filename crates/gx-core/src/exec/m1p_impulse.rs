//! `gx-core::exec` `IMPULSE_EXILE` (CR 406.1, 601.2, 305.1, 611.2a, 513.1):
//! exile the top cards of a library, each playable by their player for a
//! window.
//!
//! `IMPULSE_EXILE seat, n, #window`: the top `n` cards of `seat`'s library
//! (all of them when it holds fewer) move to exile (CR 406.1, 401.2), and
//! each gets one `LinkSet` of `marks::link::EXILE_PERMIT` on the card's new
//! object, `seat` the player who may play it, in one batch with the moves
//! (the hideaway pattern: the card's object after the move is the next
//! incarnation of its slot). The window operand is `choose_one | until << 1`
//! (`until` 0 this turn, 1 the end of the seat's next turn, 2 its next end
//! step). The row's value is `control::cast::origin::exile_permit::window`.
//!
//! Bit 0, "choose one" (CR 608.2d), exiles the same `n` cards but marks only
//! the cards that set register `s0` holds: the one a `SEARCH` look chose among
//! the top `n` (`TAKE_TOP s1`) just before. The others are exiled with no
//! permission; the pick is made before the move, among the cards the move
//! takes, and a card a replacement keeps from exile is marked by neither.
//!
//! `until` 3 holds the permission while the card stays in exile, in its own mark
//! `marks::link::EXILE_HELD` (CR 611.2a, 400.7); bit 3 cast only, bit 4 mana of
//! any type (CR 609.4b), bit 5 the controller plays, not the library's owner
//! (CR 108.3), bit 6 any colour (not with 4), bit 7 face down, bits 8 to 12 the
//! program's watch plus one the permission is conditional on (0 none, #4402). The
//! positions are `gx_prog::spell::impulse_bits::window`. Bits 3, 4, 6, 7 and 8 to
//! 12 with another window, a watch past the most a program holds, or any bit
//! above 12, fail.
//!
//! Bit 7 exiles the card face down, and the player who may play it is the one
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
use gx_prog::spell::tally::MAX_WATCHES;
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::journal::{FullLog, Journal};
use gx_state::store::ObjRef;
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::derive::{Buffer, Source};

use super::super::{Exec, ExecError};
use super::At;
use crate::control::cast::origin::exile_permit;
use crate::control::cast::origin::spend::Spend;
use crate::marks::link::{EXILE_HELD, EXILE_PERMIT};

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
        let until = w::UNTIL.get(window) as u8;
        let held = until == 3;
        if unknown(window) || usize::from(w::WATCH.get(window)) > MAX_WATCHES {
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
        // One walk of the library's top `n` cards stages their moves and marks
        // as it goes; an amount whose rows pass the batch's staging fails by
        // name (`ExecError::Staging`), never exiling fewer.
        let r = g.regions();
        let (turn, active, cursor, exile) = (
            r.turn_plan.turn_no,
            r.turn_plan.active,
            r.turn_plan.cursor,
            zone::exile(r.n),
        );
        let (id, value) = if held {
            (EXILE_HELD, held_of(window, player))
        } else {
            (
                EXILE_PERMIT,
                timed_mark(until, player, (turn, active, cursor), window),
            )
        };
        let lib = zone::segment(r.order, r.zones, r.index, zone::library(usize::from(seat)));
        for &si in lib.iter().take(n) {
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
            self.stage(
                Event::new(K::LinkSet, 0)
                    .with_a(after.to_u32())
                    .with_b(u32::from(id) | u32::from(value) << 16),
                pc,
            )?;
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

/// A timed permit's mark: the window `until` of the player, cast only when the
/// window says so (CR 601.2, 305.1).
fn timed_mark(until: u8, player: u8, now: (u32, u8, u8), win: u16) -> u16 {
    exile_permit::window(until, player, now, w::CAST_ONLY.get(win) != 0)
}

/// The held mark's value for `player` under window operand `win`.
fn held_of(win: u16, player: u8) -> u16 {
    let spend = Spend::of(w::ANY_TYPE.get(win) != 0, w::ANY_COLOUR.get(win) != 0);
    exile_permit::held_value(
        player,
        w::CAST_ONLY.get(win) != 0,
        spend,
        w::WATCH.get(win) as u8,
    )
}

/// Whether the op has no meaning for window operand `win`: choose one held, a bit above
/// 12, any type with any colour, or a held window's flag on another window.
fn unknown(win: u16) -> bool {
    let held = w::UNTIL.get(win) == 3;
    let only_held =
        w::ANY_TYPE.mask() | w::ANY_COLOUR.mask() | w::FACE_DOWN.mask() | w::WATCH.mask();
    (w::CHOOSE.get(win) != 0 && held)
        || u32::from(win) >> WINDOW_END != 0
        || (w::ANY_TYPE.get(win) != 0 && w::ANY_COLOUR.get(win) != 0)
        || (!held && win & only_held != 0)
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
