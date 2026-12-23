//! `gx-core::exec::choice::forbidden`: what an instruction can't do is no choice (CR 608.2d, 614.17b).
//!
//! An instruction that sacrifices, discards or exiles what a player picks names the move only after the pick, so the
//! op that asks reads on from its own place to a `MOVE_SET` of the same set register: [`leave_out`] takes the objects
//! that can't make that move off the pick list. "You may sacrifice this" and "you may exile it" are a yes or no
//! (`CHOOSE_MAY`) with the move below it: [`only_a_forbidden_move`] says that a yes could do nothing.
//!
//! Cost: one load for each such choice in a program without a card that forbids a move (`Program::has_cant_move`).

use gx_prog::op::{Arg, Ctx as Slot, Instr, Opcode};
use gx_state::event::emit::set_tail;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::d04_control_stack::FrameResolve;
use gx_state::store::{ObjRef, resolve};
use gx_state::zone::Cause;
use gx_view::derive::ViewId;

use super::super::Exec;
use super::library::{posed_filter, posed_instr};
use crate::control::choose::object;
use crate::control::{Ctx, FrameRef, GameStore, StepError};

/// Takes the objects that can't make the move off the pick list of the choice at `frame`: the `MOVE_SET` of set register
/// `reg` that follows at `pc` in the routine of `f`. Before it only ops that read a value into a scalar register may
/// stand. After any other op the list stays whole: "choose a creature, put a counter on it, then sacrifice it" is a
/// legal pick for the counter alone. After the move the register holds what moved, so nothing there reads the pick.
pub(super) fn leave_out<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    frame: u16,
    pc: u16,
    reg: u8,
) -> Result<(), StepError> {
    if !cx.env.derive.prog.has_cant_move() {
        return Ok(());
    }
    for at in pc.. {
        let Some(ins) = posed_instr(cx, f, at) else {
            break;
        };
        match ins.op {
            Opcode::MoveSet if Exec::imm(ins.args[0]) == u16::from(reg) => {
                if let Some(cause) = cause(&ins) {
                    object::leave_out_forbidden(cx, frame, cause)?;
                }
                break;
            }
            // "Its toughness", read of the picks into a scalar register before they move. These write scalar registers
            // and nothing else. A new op stays off this list until somebody shows that it changes nothing in the game.
            Opcode::Load | Opcode::ForEachIn | Opcode::Get | Opcode::Add | Opcode::Next => {}
            _ if gx_state::mutant::on("pick-reads-past-an-effect") => {}
            _ => break,
        }
    }
    Ok(())
}

/// The cause a `MOVE` or `MOVE_SET` names.
fn cause(ins: &Instr) -> Option<Cause> {
    Cause::from_u8(Exec::imm(ins.args[2]) as u8)
}

/// What the guarded ops of a yes or no were read to do so far.
#[derive(Default)]
struct Yes {
    /// The loop that finds the card the source became, by its op's place.
    became: Option<u16>,
    /// The object to move is in the set register.
    added: bool,
    /// The one move, by its cause.
    moved: Option<Cause>,
    /// What moved was counted, so what follows depends on it.
    counted: bool,
}

impl Yes {
    /// Reads the op at `at`: `None` when a yes does something else than the one move of the source.
    fn read(&mut self, at: u16, ins: &Instr) -> Option<()> {
        let [first, second, _] = ins.args;
        let this = Arg::Ctx(Slot::Source);
        if matches!(ins.op, Opcode::Jump | Opcode::JumpIf) {
            return Some(());
        }
        if self.moved.is_some() {
            return match ins.op {
                Opcode::CountSet if self.added => {
                    self.counted = true;
                    Some(())
                }
                Opcode::Reflex if self.counted => Some(()),
                _ => None,
            };
        }
        match ins.op {
            Opcode::Get | Opcode::Eq | Opcode::SetOp | Opcode::Next => {}
            Opcode::ForEachObj if !self.added => self.became = Some(at),
            Opcode::SetAdd if (second == this) == self.became.is_none() => self.added = true,
            Opcode::MoveSet if self.added => self.moved = Some(cause(ins)?),
            Opcode::Move if !self.added && first == this => self.moved = Some(cause(ins)?),
            _ => return None,
        }
        Some(())
    }
}

/// Whether a yes to the `CHOOSE_MAY` into register `reg` whose next op is at `pc` only sacrifices or exiles one object
/// that can't make that move: the ability's own source, or the card it became ("when this dies, you may exile it").
/// The guarded ops then make that one move and count what moved, and what follows ("when you do") reads the count. Any
/// other op is something a yes does, so the question stands.
pub(super) fn only_a_forbidden_move<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    pc: u16,
    reg: u8,
) -> bool {
    cx.env.derive.prog.has_cant_move() && cant_say_yes(cx, f, pc, reg).unwrap_or(false)
}

/// [`only_a_forbidden_move`] in a game with a card that forbids a move; `None` when the ops say more than one move.
fn cant_say_yes<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    pc: u16,
    reg: u8,
) -> Option<bool> {
    let skip = posed_instr(cx, f, pc).filter(|i| i.op == Opcode::JumpIfNot)?;
    let [Arg::Reg(r), Arg::Imm(end), _] = skip.args else {
        return None;
    };
    let mut yes = Yes::default();
    for at in pc.saturating_add(1)..end {
        let ins = posed_instr(cx, f, at)?;
        yes.read(at, &ins)?;
    }
    let cause = yes.moved.filter(|_| r == reg)?;
    let slot = match yes.became {
        Some(at) => became_slot(cx, f, pc, at)?,
        None => source_slot(cx, f)?,
    };
    cx.pull(ViewId::Chars).ok()?;
    Some(object::cant_move(cx, cause, slot))
}

/// The slot of the source of the ability that frame `f` resolves, while that object exists (CR 113.7a, 400.7).
fn source_slot<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Option<usize> {
    let at = usize::from(f.at) + core::mem::offset_of!(FrameResolve, obj);
    let o = ObjRef::from_u32(cx.read(at, 4) as u32);
    let slots = cx.g.regions().slots;
    let ability = slots.get(usize::from(resolve(slots, o)?))?;
    resolve(slots, ObjRef::from_u32(ability.stack_source)).map(usize::from)
}

/// The slot of the one card the guarded loop at `at` goes over (CR 400.7e). "You may exile it" is asked only while the
/// card is there, so the ops before the question have run the same loop, over the same filter, and counted its set.
fn became_slot<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    pc: u16,
    at: u16,
) -> Option<usize> {
    let each = posed_filter(cx, f, at, Opcode::ForEachObj)?;
    let set = (1..pc).find_map(|q| {
        let count = posed_instr(cx, f, q).filter(|i| i.op == Opcode::CountSet)?;
        let next = posed_instr(cx, f, q - 1).filter(|i| i.op == Opcode::Next)?;
        let asked = posed_filter(cx, f, Exec::imm(next.args[0]), Opcode::ForEachObj)?;
        (asked == each).then_some(usize::from(Exec::imm(count.args[1])))
    })?;
    let len = cx.g.regions().slots.len() / 8;
    let held = usize::from(f.at) + FrameResolve::SIZE + set_tail::SETS + set * len;
    let mut members = (0..len).step_by(8).filter_map(|w| {
        let word = cx.read(held + w, 8);
        (word != 0).then(|| (8 * w + word.trailing_zeros() as usize, word.count_ones()))
    });
    let (slot, n) = members.next()?;
    (n == 1 && members.next().is_none()).then_some(slot)
}
