//! The rebound trigger (CR 702.88a, 702.88b): "At the beginning of your next
//! upkeep, you may cast this card from exile without paying its mana cost."
//!
//! A rebound spell cast from its owner's hand is exiled as it resolves
//! (`control::cast::origin::rebound::leave`), which writes the delayed
//! record [`record`] makes: a once-only `StepBegin` upkeep trigger of the
//! spell's controller (filter `YOUR_SEAT`: their next upkeep, not another
//! player's), naming the card the move makes in exile. Its built-in routine
//! ([`spell`]) offers the cast (`CAST` with `cast_flag::MAY | cast_flag::FREE`,
//! a cast during resolution, CR 608.2g, so its timing is ignored; 702.88b:
//! without paying its mana cost is an alternative cost, CR 118.9). A card
//! that left exile before then is a new object (CR 400.7): nothing happens.
//! A card not cast stays in exile.
//!
//! Cost: none until a rebound spell resolves; the record is an ordinary
//! delayed record (`trig_index`'s delayed walk).

use super::*;
use crate::exec::cast_flag;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::op::{Ctx, Mode, Opcode};
use gx_prog::spell::{Spell, Timing};
use gx_state::store::d08_triggers::Delayed;

/// The rebound trigger's routine id, from the engine mark registry.
pub use crate::marks::routine::REBOUND;

const fn op(opcode: Opcode, modes: u8, a: u16, b: u16, c: u16) -> Op {
    Op {
        opcode: opcode as u8,
        modes,
        a,
        b,
        c,
    }
}

const REG: u8 = Mode::Reg as u8;
const IMM: u8 = Mode::Imm as u8;

/// Built-in 6-op routine for [`REBOUND`] (CR 702.88a):
/// ```text
/// 0: LOAD r0, ctx.source            // the card in exile
/// 1: TEST r1, #0, r0                // still in exile (CR 400.7)
/// 2: JUMP_IF_NOT r1, #5
/// 3: SET_ADD s0, r0, #0
/// 4: CAST s0, #(MAY | FREE), #0xFFFF
/// 5: RET                            // not cast: it stays in exile
/// ```
const OPS: [Op; 6] = [
    op(
        Opcode::Load,
        REG | (Mode::Ctx as u8) << 2,
        0,
        Ctx::Source as u16,
        0,
    ),
    op(Opcode::Test, REG | IMM << 2 | REG << 4, 1, 0, 0),
    op(Opcode::JumpIfNot, REG | IMM << 2, 1, 5, 0),
    op(Opcode::SetAdd, IMM | REG << 2 | IMM << 4, 0, 0, 0),
    op(
        Opcode::Cast,
        IMM | IMM << 2 | IMM << 4,
        0,
        cast_flag::MAY | cast_flag::FREE,
        0xFFFF,
    ),
    op(Opcode::Ret, 0, 0, 0, 0),
];

/// [`OPS`] as the wrong engine (scoped point `ReboundCastPaysManaCost`) runs
/// it: the cast pays the card's mana cost.
const OPS_PAYS: [Op; 6] = {
    let mut o = OPS;
    o[4] = op(
        Opcode::Cast,
        IMM | IMM << 2 | IMM << 4,
        0,
        cast_flag::MAY,
        0xFFFF,
    );
    o
};

/// The `Spell` view of [`REBOUND`], resolved through `control::resolve`.
/// Declares one set register (`s0`, high nibble 1) for `SET_ADD` / `CAST`.
pub fn spell() -> Spell<'static> {
    let ops: &'static [Op] = if gx_state::mutant::on("rebound-cast-pays-mana-cost") {
        &OPS_PAYS
    } else {
        &OPS
    };
    Spell {
        cost: [0; 8],
        additional: [0; 8],
        targets: &[],
        ops,
        consts: &super::siege::EXILE_FILTER,
        regs: (1 << 4) | 8,
        timing: Timing::Instant,
        routine: REBOUND,
        modes: 0,
        x: false,
        divide: 0,
        gift: false,
    }
}

/// The delayed record a rebound spell's exile writes (CR 702.88a, 603.7):
/// at the beginning of `controller`'s next upkeep, once, for the card
/// `named` in exile (CR 603.7d: the spell's controller controls it).
pub fn record(controller: u8, named: u32) -> Delayed {
    // The wrong engine (scoped point `ReboundAnyUpkeep`) fires at the next
    // upkeep of any player.
    let subject_filter = if gx_state::mutant::on("rebound-any-upkeep") {
        0
    } else {
        filter::YOUR_SEAT
    };
    Delayed {
        source: named,
        named,
        routine: REBOUND,
        subject_filter,
        named_lki: NO_LKI,
        expires: u16::MAX,
        kind: K::StepBegin as u8,
        qualifier: crate::control::step::id::UPKEEP + 1,
        controller,
        // CR 603.7b: once only; the wrong engine (scoped point
        // `ReboundNotOnce`) keeps the record after it fires.
        flags: u8::from(!gx_state::mutant::on("rebound-not-once")),
        reserve: 0,
    }
}
