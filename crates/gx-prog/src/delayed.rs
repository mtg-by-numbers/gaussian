//! `gx-prog::delayed`: the operands of `DELAY` for a compiled card's delayed
//! triggered ability (CR 603.7), which `gx-compile` writes and
//! `gx-core::exec::delay` reads.
//!
//! `DELAY #part, #PROGRAM, #key` makes a delayed trigger whose event, subject
//! filter and effect are one of the card's compiled trigger rows that is not
//! printed (the program serves it by routine only). The rows' routine ids are
//! the program's, so the creating routine names the row through its own
//! effect part `part` (a `GrantTrigger` part, which the program resolves to
//! the row's routine id). The key:
//!
//! | Bits | Meaning |
//! |---|---|
//! | 0 | [`THIS_TURN`]: the trigger ends at the turn's cleanup (CR 603.7b, 514.2) |
//! | 1 | [`NAMED`]: only an event whose object is the one linked under the key's link id triggers it (CR 603.7c) |
//! | 7 | [`ONCE`]: it triggers only once (CR 603.7b) |
//! | 8 to 15 | the link id `LINK` wrote the named object under ([`link_of`]) |
//!
//! A reflexive trigger (CR 603.12) is one of those rows too: `REFLEX
//! #(PART | part)` names it by the running routine's effect part `part`
//! ([`PART`]) and puts it at once, so its row's event is never read.

/// The `DELAY` filter operand of a compiled card's delayed trigger: the
/// program row's own filter (`gx-view::trig_index::filter::PROGRAM`).
pub const PROGRAM: u16 = 0x8000;
/// The `REFLEX` routine operand's bit saying the rest is the running
/// routine's effect part that grants the card's unprinted trigger row, not a
/// routine id (CR 603.12).
pub const PART: u16 = 0x8000;
/// The `REFLEX` part operand's bit (with [`PART`]) saying the trigger's row
/// carries an amount: the register the `REFLEX` operand's bits
/// [`AMOUNT_SHIFT`] up name holds it, and the row's routine reads it as
/// `ctx.event_n` ("that much", CR 603.12, 107.1b).
pub const AMOUNT: u16 = 0x4000;
/// Where the amount's register number (0 to 7) sits in the `REFLEX` operand.
pub const AMOUNT_SHIFT: u16 = 8;
/// Key bit: the trigger lasts until end of turn (CR 603.7b).
pub const THIS_TURN: u16 = 1;
/// Key bit: the trigger follows one object (CR 603.7c).
pub const NAMED: u16 = 2;
/// Key bit: the trigger fires once (CR 603.7b).
pub const ONCE: u16 = 0x80;
/// The card-ability link id (CR 607 range) the compiled routine writes the
/// named object under, read back by the `DELAY` that follows it.
pub const LINK: u8 = 0xD7;

/// The key of a delayed trigger: `this_turn`, `named` (under [`LINK`]) and
/// `once`.
pub const fn key(this_turn: bool, named: bool, once: bool) -> u16 {
    let mut k = 0;
    if this_turn {
        k |= THIS_TURN;
    }
    if named {
        k |= NAMED | (LINK as u16) << 8;
    }
    if once {
        k |= ONCE;
    }
    k
}

/// The link id of key `k`.
pub const fn link_of(k: u16) -> u16 {
    k >> 8
}
