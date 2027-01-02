//! `gx-prog::spell::tested`: the ops of an intervening "if" the trigger row can run
//! itself (CR 603.4). A row of kind [`super::cond::TESTED`] has no test of its own: its
//! routine starts with the condition (`JUMP_IF d, #end`; `RET`), and the row runs those
//! very ops when the event occurs, so both times ask one question.
//!
//! One list for both sides: `gx-compile::layout::tested` refuses a condition with any other
//! op by name, and `gx-core::trigger::cond::tested` runs these and no other.

use crate::filter::prop;
use crate::op::{Arg, Ctx, Instr, Opcode};

/// The ops `start..end` of a routine that ask its condition, as a row's `value`: `None`
/// past what a byte holds.
pub const fn span(start: u16, end: u16) -> Option<i16> {
    if start > end || end > 0x7F {
        return None;
    }
    Some(((start as i16) << 8) | end as i16)
}

/// The first op of the condition and the op after it, of a row's `value`.
pub const fn ops_of(value: i16) -> (u16, u16) {
    ((value >> 8) as u16 & 0x7F, value as u16 & 0x7F)
}

/// Whether a value operand is known as the event occurs: a register, a number, and the
/// seats of the controller, of the turn and of the event.
const fn value(a: Arg) -> bool {
    matches!(
        a,
        Arg::Reg(_)
            | Arg::Imm(_)
            | Arg::Const(_)
            | Arg::Ctx(Ctx::Controller | Ctx::Active | Ctx::EventA)
    )
}

/// Whether a `GET` of property word `p` is one the row reads: a seat's fields and party,
/// and what an object is now.
fn property(p: u16) -> bool {
    let (id, arg) = (p as u8, p >> 8);
    match id {
        prop::PIPS => true,
        prop::PARTY
        | prop::RING_BEARER
        | prop::CONTROLLER
        | prop::OWNER
        | prop::POWER
        | prop::TOUGHNESS
        | prop::MANA_VALUE => arg == 0,
        _ => arg == 0 && prop::SEAT_PROPS.contains(&id),
    }
}

/// Whether the row can run `i` as the event occurs (a filter it names is the caller's to test).
pub fn runs(i: &Instr) -> bool {
    let [a, b, c] = i.args;
    match i.op {
        Opcode::Load => value(b),
        Opcode::Add
        | Opcode::Sub
        | Opcode::Mul
        | Opcode::Min
        | Opcode::Max
        | Opcode::Eq
        | Opcode::Ne
        | Opcode::Lt
        | Opcode::Le => value(b) && value(c),
        // CR 603.4: what the ability's own source is now.
        Opcode::Test => matches!(c, Arg::Ctx(Ctx::Source)),
        // CR 122.1: the counters of one kind that the ability's own source has now.
        Opcode::CountCounters => matches!((b, c), (Arg::Ctx(Ctx::Source), Arg::Imm(1..=0xFF))),
        Opcode::JumpIf | Opcode::JumpIfNot => value(a),
        // CR 508.5: beside what `property` says, the defending player of the ability's own source.
        Opcode::Get => match (b, c) {
            (Arg::Ctx(Ctx::Source), Arg::Imm(p)) => p == u16::from(prop::DEFENDING),
            (_, Arg::Imm(p)) => value(b) && property(p),
            _ => false,
        },
        Opcode::GetTally => value(b),
        Opcode::Jump
        | Opcode::Ret
        | Opcode::Count
        | Opcode::ForEachObj
        | Opcode::ForEachSeat
        | Opcode::Next => true,
        _ => false,
    }
}
