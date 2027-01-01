//! Which ops read an amount from an operand (CR 107.1b).
//!
//! Design: [02-ir-program-filters.md, "Op catalogue"](../../../../docs/hld/02-ir-program-filters.md#op-catalogue).
//! A number used as an amount is 0 when a calculation makes it negative (CR 107.1b),
//! unless it sets or changes power, toughness, life or the like. Every op with a `val`
//! operand is on exactly one list here: [`AMOUNTS`] (the operand is an amount: a negative
//! number is 0), or [`NOT_AMOUNTS`] (it is a number, a word, a seat set or a value that is
//! not an amount, and why). `gx-core`'s `amount_negative` test runs every [`AMOUNTS`] row
//! with -1 and `i32::MIN` and checks the op does nothing, and fails for a `val`-slot op on
//! neither list, so a new op takes a side when it is added.

use super::Opcode;

/// Ops whose `val` operand at the index is an amount: a negative number is 0 (CR 107.1b).
pub const AMOUNTS: [(Opcode, usize); 19] = [
    (Opcode::Discard, 1),
    (Opcode::Mill, 1),
    (Opcode::Draw, 1),
    (Opcode::Scry, 1),
    (Opcode::Surveil, 1),
    (Opcode::TakeTop, 2),
    (Opcode::AddCounters, 2),
    (Opcode::RemoveCounters, 2),
    (Opcode::GainLife, 1),
    (Opcode::LoseLife, 1),
    (Opcode::PayLife, 1),
    (Opcode::RemoveDamage, 1),
    (Opcode::DealDamage, 2),
    (Opcode::DealDamageUnpreventable, 2),
    (Opcode::DealDamageExcess, 2),
    (Opcode::ImpulseExile, 1),
    (Opcode::Roll, 1),
    (Opcode::Shield, 1),
    (Opcode::CopyCard, 1),
];

/// Ops with a `val` operand that is not an amount, each with the reason.
pub const NOT_AMOUNTS: [(Opcode, &str); 32] = [
    (
        Opcode::ForEachSeat,
        "a set of players: its code, or the word that keeps who was in it",
    ),
    (
        Opcode::CopyOfCard,
        "the number of a card, which a record kept",
    ),
    (
        Opcode::Reselect,
        "a seat plus one, 0 for every defender, and a bit for who chooses",
    ),
    (Opcode::Return, "a result, signed"),
    (
        Opcode::OrderCopies,
        "a count of copies the routine made, never negative",
    ),
    (Opcode::JumpIf, "a truth value"),
    (Opcode::JumpIfNot, "a truth value"),
    (Opcode::Call, "a routine's argument, signed"),
    (Opcode::Load, "a register copy, signed"),
    (Opcode::EventStore, "a register copy, signed"),
    (Opcode::Add, "signed arithmetic (CR 107.1)"),
    (Opcode::Sub, "signed arithmetic (CR 107.1)"),
    (Opcode::Mul, "signed arithmetic (CR 107.1)"),
    (Opcode::Div, "signed arithmetic (CR 107.1)"),
    (Opcode::DivUp, "signed arithmetic (CR 107.1)"),
    (Opcode::Min, "signed arithmetic (CR 107.1)"),
    (Opcode::Max, "signed arithmetic (CR 107.1)"),
    (Opcode::Eq, "a signed compare"),
    (Opcode::Ne, "a signed compare"),
    (Opcode::Lt, "a signed compare"),
    (Opcode::Le, "a signed compare"),
    (Opcode::Follow, "a subject, not a number"),
    (Opcode::ChooseSeat, "a seat set"),
    (Opcode::Reveal, "a seat mask"),
    (
        Opcode::SetLife,
        "sets life: the CR 107.1b exception, a negative total is real (CR 119.5)",
    ),
    (Opcode::AddMana, "a mana word"),
    (Opcode::ChooseSticker, "the kinds of sticker to choose from"),
    (
        Opcode::PutSticker,
        "a sheet, and the number of a sticker on it",
    ),
    (Opcode::PoolCount, "a mana type"),
    (Opcode::Designate, "a designation's value"),
    (
        Opcode::Cast,
        "a mana value cap, 0xFFFF for none, with `FACE_FILTER` a filter, or with `BY` a seat",
    ),
    (
        Opcode::ChooseNumber,
        "the most a player may choose; unsupported in `exec` (`exec_routes`), so no run: move it to `AMOUNTS` when it is built",
    ),
];

/// The operand index of `op`'s amount, if it has one.
pub fn amount_operand(op: Opcode) -> Option<usize> {
    AMOUNTS.iter().find(|(o, _)| *o == op).map(|&(_, i)| i)
}
