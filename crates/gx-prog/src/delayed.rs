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
//! | 2 | [`HELD`]: the record owns the live objects in the set register bits 3 to 5 name ([`held`], [`held_of`]; CR 603.7c, 400.7) |
//! | 3 to 5 | the set register `0..=5` when [`HELD`] is set ([`HELD_SHIFT`]) |
//! | 6 | [`PLAYER`]: the record keeps the seat in the register bits 8 to 15 name ([`with_player`], [`player_of`]); invalid with [`NAMED`] (CR 603.7c) |
//! | 7 | [`ONCE`]: it triggers only once (CR 603.7b) |
//! | 8 | [`UNTIL_TURN`]: ends as the controller's next turn begins, or with [`THIS_TURN`] as that turn is cleaned up (without [`NAMED`] and [`PLAYER`]) |
//! | 9 | [`KEEP`]: with [`HELD`], the event object of the creating trigger, when it is gone, is kept as it last existed (CR 608.2h) |
//! | 10 | [`NUMBER`]: the record keeps the number in the register bits 11 to 13 name ([`with_number`], [`number_of`]; CR 603.7c, 608.2h); valid with neither [`NAMED`] nor [`PLAYER`] |
//! | 14 | [`FIRST`]: made only when its controller has no such record of the same card yet; the record keeps the source's card number ([`is_first`]; CR 702.192a); valid with none of [`NAMED`], [`PLAYER`] and [`NUMBER`] |
//! | 15 | [`TURN`]: the record keeps the turn it waits for, for the row's condition `cond::ITS_TURN` ([`is_turn`]; CR 603.7a); valid with none of [`NAMED`], [`NUMBER`] and [`FIRST`]; with [`PLAYER`] the register then has bits 8 to 14 |
//! | 8 to 15 | the link id `LINK` wrote the named object under ([`link_of`]), or with [`PLAYER`] the register of the seat |
//!
//! A reflexive trigger (CR 603.12) is one of those rows too: `REFLEX
//! #(PART | part)` names it by the running routine's effect part `part`
//! ([`PART`]) and puts it at once, so its row's event is never read.

use crate::op::d02_ir_program_filters::Op;
use crate::op::{Arg, Ctx, Instr, Opcode};
use crate::spell::Spell;

/// The `DELAY` filter operand of a compiled card's delayed trigger: the
/// program row's own filter (`gx-view::trig_index::filter::PROGRAM`).
pub const PROGRAM: u16 = 0x8000;
/// With [`PROGRAM`]: the trigger ends with the combat phase it is made in (CR 511.3, 603.7b).
pub const THIS_COMBAT: u16 = 1;
/// With [`PROGRAM`]: what it follows, the object of a [`NAMED`] key or the seat of a [`PLAYER`] key, is
/// what the damage of its event is dealt to (CR 120.3, 603.7c).
pub const DEALT_TO: u16 = 2;
/// With [`PROGRAM`]: `Delayed.source` becomes the single live object held in the [`HELD`] set register
/// (e.g. a haunting card moved into exile, CR 702.55c); an empty set makes no delayed trigger.
pub const SOURCE_HELD: u16 = 4;
/// With [`PROGRAM`]: the row is no ability: right after its event the engine runs its ops once for each
/// object the record holds, with no stack object ("until" an event, CR 610.3).
pub const ONE_SHOT: u16 = 8;

/// Whether the filter operand `f` is a compiled card's ([`PROGRAM`], with any of its bits).
pub const fn is_program(f: u16) -> bool {
    f & !(THIS_COMBAT | DEALT_TO | SOURCE_HELD | ONE_SHOT) == PROGRAM
}

/// The `Delayed.expires` of a record that ends with the combat phase (CR 511.3); any other is the number of
/// its last turn, or `u16::MAX` for none. Of an [`UNTIL_TURN`] record that lasts until the end of its
/// controller's next turn it is the turn it is made in.
pub const COMBAT_ENDS: u16 = u16::MAX - 1;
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
/// Key bit: the trigger owns the objects in the set register named by bits
/// [`HELD_SHIFT`] to [`HELD_SHIFT`] + 2 (CR 603.7c, 400.7). With [`NAMED`] its event is about one
/// object and its effect about others.
pub const HELD: u16 = 4;
/// Where the held set register number (`0..=5`) sits in a [`HELD`] key.
pub const HELD_SHIFT: u16 = 3;
/// Key bit: the trigger keeps the seat in the register bits 8 to 15 name (CR
/// 603.7c); no seat there makes no record (CR 608.2b). Invalid with [`NAMED`].
pub const PLAYER: u16 = 0x40;
/// Key bit: the trigger fires once (CR 603.7b).
pub const ONCE: u16 = 0x80;
/// Key bit 8: the trigger lasts until its controller's next turn begins (CR 611.2a,
/// 603.7), or with [`THIS_TURN`] until the end of that turn (CR 514.2); valid only with neither [`NAMED`]
/// nor [`PLAYER`], which fill bits 8 to 15.
pub const UNTIL_TURN: u16 = 0x100;
/// Key bit 9, with [`HELD`]: when the object held is gone already, the record keeps its last-known
/// row (`Delayed.named_lki`), for a body that copies it (CR 603.7c, 608.2h). Only a trigger that holds
/// the one object of the event that made it has the bit; valid with neither [`NAMED`] nor [`PLAYER`],
/// which fill bits 8 to 15.
pub const KEEP: u16 = 0x200;
/// Key bit 10: the record keeps the number in the register bits 11 to 13 name, which the trigger's
/// pending row has as its amount (CR 603.7c, 608.2h). Valid with neither [`NAMED`] nor [`PLAYER`],
/// which fill bits 8 to 15.
pub const NUMBER: u16 = 0x400;
/// Where the register (0 to 7) of a [`NUMBER`] key sits.
pub const NUMBER_SHIFT: u16 = 11;
/// Key bit 14: "if this is the first time a spell you control with this spell's name has resolved
/// this game" (CR 702.192a). The record is made only when its controller has none of this routine
/// and card, it never ends, and its `number` is the source's card number, which the trigger's pending
/// row has as its amount for `COPY_OF_CARD`. Valid with none of [`NAMED`] and [`PLAYER`], which fill
/// bits 8 to 15, and [`NUMBER`], whose number has the same room. ([`AMOUNT`] is the same bit of the
/// `REFLEX` operand, another word.)
pub const FIRST: u16 = 0x4000;
/// Key bit 15: the trigger waits for one turn that is not this one (CR 603.7a, 603.7b). The record's
/// `number` says which, by the condition of its row (`cond::ITS_TURN`): the tag of the extra turn that
/// the op before it added, or the low 16 bits of the number of the turn it is made in. Valid with none of
/// [`NAMED`], which fills bits 8 to 15, and [`NUMBER`] and [`FIRST`], whose number has the same room; a
/// [`PLAYER`] key's register (0 to 15) leaves the bit free.
pub const TURN: u16 = 0x8000;
/// The step qualifier (a step's id plus 1) of a trigger that waits for the next main phase, whether
/// it is a precombat or a postcombat one (CR 505.1); far above the steps' own.
pub const EITHER_MAIN: u8 = 0x40;
/// The step qualifier of a trigger on the second main phase of a turn: the main phase that begins when
/// one has begun before it (CR 505.1b), whatever phases were added or skipped.
pub const SECOND_MAIN: u8 = 0x41;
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

/// `key` with [`PLAYER`] set, keeping the seat in register `reg`.
pub const fn with_player(key: u16, reg: u8) -> u16 {
    key | PLAYER | (reg as u16) << 8
}

/// `key` with [`NUMBER`] set, keeping the number in register `reg`.
pub const fn with_number(key: u16, reg: u8) -> u16 {
    key | NUMBER | (reg as u16 & 7) << NUMBER_SHIFT
}

/// The register [`NUMBER`] names in key `k`; `None` when the bit is clear or its bits are a link
/// id's or a seat register's.
pub const fn number_of(k: u16) -> Option<u8> {
    if k & (NUMBER | NAMED | PLAYER) != NUMBER {
        return None;
    }
    Some((k >> NUMBER_SHIFT & 7) as u8)
}

/// Whether key `k` is of a trigger made the first time only ([`FIRST`]).
pub const fn is_first(k: u16) -> bool {
    k & (FIRST | NUMBER | NAMED | PLAYER) == FIRST
}

/// Whether key `k` keeps the turn it waits for ([`TURN`]).
pub const fn is_turn(k: u16) -> bool {
    let number = k & PLAYER == 0 && k & (FIRST | NUMBER) != 0;
    k & (TURN | NAMED) == TURN && !number
}

/// Whether key `k` keeps the last-known row of an object that is gone ([`KEEP`]).
pub const fn keeps(k: u16) -> bool {
    k & (KEEP | HELD | NAMED | PLAYER) == KEEP | HELD
}

/// The register [`PLAYER`] names in key `k`; `None` when the bit is clear or
/// the key is also [`NAMED`] (the link id then fills bits 8 to 15).
pub const fn player_of(k: u16) -> Option<u8> {
    if k & PLAYER == 0 || k & NAMED != 0 {
        return None;
    }
    Some((k >> 8 & 0x7F) as u8)
}

/// The link id of key `k`.
pub const fn link_of(k: u16) -> u16 {
    k >> 8
}

/// Key bits naming set register `s` (`0..=5`) as the delayed trigger's
/// held-object set (CR 603.7c, 400.7).
pub const fn held(s: u8) -> u16 {
    HELD | ((s as u16 & 7) << HELD_SHIFT)
}

/// The set register (`0..=5`) a [`HELD`] key names; `None` when [`HELD`] is
/// clear or the register is out of range (`> 5`).
pub const fn held_of(k: u16) -> Option<u8> {
    if k & HELD == 0 {
        return None;
    }
    let s = ((k >> HELD_SHIFT) & 7) as u8;
    if s <= 5 { Some(s) } else { None }
}

/// Whether the ability `t` reads what its source is (CR 603.7d, 608.2h): it has the source deal damage,
/// reads a value of it, or has a target, which protection or hexproof from a quality of the source
/// makes illegal (CR 702.11d, 702.16b).
pub fn reads_source(t: &Spell<'_>) -> bool {
    const SOURCE: Arg = Arg::Ctx(Ctx::Source);
    let reads = |op: &Op| {
        let damage = op.is(Opcode::DealDamage)
            || op.is(Opcode::DealDamageUnpreventable)
            || op.is(Opcode::DealDamageExcess);
        (damage || op.is(Opcode::Get))
            && Instr::decode(*op).is_ok_and(|i| match damage {
                true => i.args[0] == SOURCE,
                false => i.args[1] == SOURCE,
            })
    };
    !t.targets.is_empty() || t.ops.iter().any(reads)
}

/// The effect parts of the routine of `ops` whose rows are the delayed triggers it makes ([`PROGRAM`]).
pub fn made_by(ops: &[Op]) -> impl Iterator<Item = u8> + '_ {
    let part = |op: &Op| match Instr::decode(*op).ok()?.args {
        [Arg::Imm(part), Arg::Imm(filter), _] if is_program(filter) => u8::try_from(part).ok(),
        _ => None,
    };
    ops.iter()
        .filter(|op| op.is(Opcode::Delay))
        .filter_map(part)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn held_key_round_trips_and_rejects_invalid_combinations() {
        assert_eq!(held_of(0), None);
        assert_eq!(held_of(key(true, false, true)), None);
        assert_eq!(held_of(key(false, true, true)), None);
        for s in 0..=5 {
            assert_eq!(held_of(held(s)), Some(s));
            assert_eq!(held_of(held(s) | ONCE | THIS_TURN), Some(s));
            assert_eq!(held_of(held(s) | key(false, true, true)), Some(s));
            assert_eq!(link_of(held(s) | key(false, true, true)), u16::from(LINK));
        }
        assert_eq!(held_of(HELD | (6 << HELD_SHIFT)), None);
        assert_eq!(held_of(HELD | (7 << HELD_SHIFT)), None);
    }

    #[test]
    fn a_first_key_keeps_a_card_and_nothing_else() {
        assert!(is_first(FIRST));
        for k in [
            0,
            FIRST | NAMED,
            with_player(FIRST, 1),
            with_number(FIRST, 1),
            with_player(0, 0x40),
            key(false, true, false),
        ] {
            assert!(!is_first(k), "{k:#x}");
        }
        assert!(is_turn(TURN | ONCE | held(2)));
        for k in [0, TURN | FIRST, TURN | NAMED, with_number(TURN, 1)] {
            assert!(!is_turn(k), "{k:#x}");
        }
        // The register of a kept player leaves bit 15 free.
        let both = with_player(TURN | ONCE, 13);
        assert!(is_turn(both) && !is_turn(both ^ TURN));
        assert_eq!(player_of(both), Some(13));
        assert_eq!(number_of(FIRST), None);
        assert_eq!(player_of(FIRST), None);
    }
}
