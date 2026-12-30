//! `gx-core::exec` `HIDE_ANSWER r, seat` and `REVEAL_ANSWERS #how` (CR 101.4, 608.2c): "each player
//! secretly chooses ..., then those choices are revealed".
//!
//! Design: [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md) (op catalogue).
//!
//! The players choose one after another in turn order (CR 101.4), and as a rule a player knows what those before
//! them chose (101.4b). A text that says "secretly" takes that away: the others see that a seat has chosen, not
//! what. So the routine never keeps an answer in a register that a later question could be asked beside:
//! `HIDE_ANSWER` is the op right after the question. It moves the answer into a row of
//! [`SECRET_CHOICE`](crate::marks::link::SECRET_CHOICE) on the resolving object and leaves 0 in the register. No
//! decision lies between the two, so no save, seat view or search world is ever taken in between.
//!
//! `REVEAL_ANSWERS #0` shows every row of the resolving object to all players in one batch, `#1` frees them, as the
//! last op of the routine. [`read`] is `GET`'s: it reads no row that isn't shown.
//!
//! - The rows belong to the spell or ability that asked, so a copy of it, or a second one, has its own (CR 707.10).
//! - The answer of a seat that leaves later has been chosen and counts among the others (CR 800.4i). For one that leaves
//!   while it is asked another player chooses (CR 800.4g), and that number counts as the departed player's. Who chose
//!   it knows it, not who was asked ([`chosen_by`]).
//! - With no room for a row the game ends by the name of the pool that is full; no answer is dropped.
//!
//! Who may read a hidden row is `gx_state::event::emit::secret`'s. Declared by `route.rs` with `#[path]`.

use gx_prog::filter::secret as mode;
use gx_prog::op::{Ctx, Instr, Opcode};
use gx_state::event::emit::{LINK_APPEND, secret};
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_view::derive::Source;

use super::super::{Exec, ExecError};
use super::At;
use crate::marks::link::SECRET_CHOICE;

/// The word a secret answer is delivered as when `by` chose it for another (CR 800.4g): `HIDE_ANSWER` takes it apart.
pub(crate) const fn chosen_by(answer: u32, by: u8) -> u32 {
    answer | (by as u32 + 1) << BY
}

/// Where [`chosen_by`] keeps the seat, above the answer; nothing there says that who was asked chose.
const BY: u32 = secret::ANSWER.trailing_ones();

/// The question whose answer the `HIDE_ANSWER` at `pc` moves, which is the op before it, and whether that asks for a
/// player (CR 701.38b) and not for a number or a word.
pub(crate) fn asked_before(pc: u16, op: impl Fn(u16) -> Option<Instr>) -> Option<(Instr, bool)> {
    let asks = op(pc.checked_sub(1)?)?;
    Some((asks, asks.op == Opcode::ChooseSeat))
}

impl Exec<'_> {
    /// The object the answers belong to: the one that resolves, which may be gone (CR 608.2m).
    fn asks(&self) -> u32 {
        match self.stack_obj {
            0 => self
                .ctx
                .slots
                .get(Ctx::Source as usize)
                .copied()
                .unwrap_or(0),
            o => o,
        }
    }

    /// The two ops of this module.
    pub(super) fn secret_step<G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        at: &At<'_, '_>,
    ) -> Result<(), ExecError> {
        match at.ins.op {
            Opcode::HideAnswer => self.hide_answer_step(g, at),
            _ => self.reveal_answers_step(g, at),
        }
    }

    /// `HIDE_ANSWER r, seat`.
    fn hide_answer_step<G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        at: &At<'_, '_>,
    ) -> Result<(), ExecError> {
        let (ins, pc) = (at.ins, at.pc);
        let bad = ExecError::Operand { pc, op: ins.op };
        let [r, who, _] = ins.args;
        let word = self.val(at.routine, r, pc, ins.op)?.unwrap_or(0);
        let who = self.val(at.routine, who, pc, ins.op)?.ok_or(bad)?;
        let seat = Self::seat(g, who, pc, ins.op)?;
        // No register shows it to the player who is asked next.
        self.set(r, 0);
        let by = (word >> BY)
            .checked_sub(1)
            .map_or(Ok(seat), |s| u8::try_from(s).map_err(|_| bad))?;
        let row = secret::row(seat, by, word & u32::from(secret::ANSWER)).ok_or(bad)?;
        let op = |k: u16| Instr::decode(*at.routine.ops.get(usize::from(k))?).ok();
        let of_player = asked_before(pc, op).is_some_and(|(_, player)| player);
        let row = row | if of_player { secret::PLAYER } else { 0 };
        self.stage(set(self.asks(), row), pc)
    }

    /// `REVEAL_ANSWERS #how`.
    fn reveal_answers_step<G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        at: &At<'_, '_>,
    ) -> Result<(), ExecError> {
        let (owner, pc) = (self.asks(), at.pc);
        let forget = match Self::imm(at.ins.args[0]) {
            mode::SHOW => false,
            mode::FORGET => true,
            _ => return Err(ExecError::Operand { pc, op: at.ins.op }),
        };
        for at in 0..g.regions().links.len() {
            let r = g.regions();
            let Some(l) = r
                .links
                .get(at)
                .filter(|l| l.link == SECRET_CHOICE && l.owner == owner)
            else {
                continue;
            };
            let value = l.value;
            // One that all know already is shown once.
            if !forget && value & secret::SHOWN != 0 {
                continue;
            }
            // Wrong on purpose under a mutant: who left before the answers were shown has none (CR 800.4a).
            let gone = gx_state::mutant::on("secret-answer-of-who-left-dropped")
                && super::super::each::left(g, secret::seat(value));
            self.stage(Event::new(K::LinkClear, 0).with_c(at as u32), pc)?;
            if !forget && !gone {
                self.stage(set(owner, value | secret::SHOWN), pc)?;
            }
        }
        Ok(())
    }

    /// `GET`'s answer to a property that is a choice: `CHOSEN`, or [`prop::SECRET`](gx_prog::filter::prop::SECRET).
    pub(in crate::exec) fn choice_of<G: EmitStore + ?Sized>(
        &self,
        g: &mut G,
        p: u8,
        v: u32,
        arg: u8,
    ) -> Option<u32> {
        if p == gx_prog::filter::prop::SECRET {
            return self.secret_of(g, v, arg);
        }
        crate::chosen::value(g, self.stack_obj, v, arg).map(u32::from)
    }

    /// `GET`'s answer to [`prop::SECRET`](gx_prog::filter::prop::SECRET): what `how` asks of the answers shown.
    fn secret_of<G: EmitStore + ?Sized>(&self, g: &mut G, v: u32, how: u8) -> Option<u32> {
        let owner = self.asks();
        let r = g.regions();
        let rows = r
            .links
            .iter()
            .filter(|l| l.link == SECRET_CHOICE && l.owner == owner);
        let mut shown = rows.map(|l| l.value).filter(|v| v & secret::SHOWN != 0);
        let answer = |v: u16| u32::from(v & secret::ANSWER);
        match how {
            mode::OF_SEAT => shown.find(|&x| u32::from(secret::seat(x)) == v).map(answer),
            mode::MOST => shown.map(answer).max(),
            mode::LEAST => shown.map(answer).min(),
            mode::HOW_MANY => Some(shown.filter(|&x| answer(x) == v).count() as u32),
            _ => None,
        }
    }
}

/// One more row of `owner`: two answers of one seat may be equal.
fn set(owner: u32, row: u16) -> Event {
    Event::new(K::LinkSet, 1)
        .with_a(owner)
        .with_b(u32::from(SECRET_CHOICE) | u32::from(row) << 16)
        .with_cause(LINK_APPEND)
}
