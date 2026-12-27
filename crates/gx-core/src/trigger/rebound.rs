//! The rebound trigger (CR 702.88a, 702.88b): "At the beginning of your next
//! upkeep, you may cast this card from exile without paying its mana cost."
//!
//! A rebound spell cast from its owner's hand is exiled as it resolves by the
//! rebound replacement entry (`gx_view::repl_index::rebound`), one candidate of
//! the spell's move with any other replacement of it (CR 616.1e); its mark on
//! the card in exile makes [`delay_cast`] write the delayed
//! record [`record`] makes: a once-only `StepBegin` upkeep trigger of the
//! spell's controller (filter `YOUR_SEAT`: their next upkeep, not another
//! player's), naming the card the move makes in exile. Its built-in routine
//! ([`spell`]) offers the cast (`CAST` with `cast_flag::ONE | cast_flag::MAY |
//! cast_flag::FREE`, one pick list of the exiled card with `DONE` declining,
//! CR 608.2d, 608.2g, so its timing is ignored; 702.88b:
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
    Op::new(opcode, modes, a, b, c)
}

const REG: u8 = Mode::Reg as u8;
const IMM: u8 = Mode::Imm as u8;

/// Built-in 6-op routine for [`REBOUND`] (CR 702.88a):
/// ```text
/// 0: LOAD r0, ctx.source            // the card in exile
/// 1: TEST r1, #0, r0                // still in exile (CR 400.7)
/// 2: JUMP_IF_NOT r1, #5
/// 3: SET_ADD s0, r0, #0
/// 4: CAST s0, #(ONE | MAY | FREE), #0xFFFF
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
        cast_flag::ONE | cast_flag::MAY | cast_flag::FREE,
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
        cast_flag::ONE | cast_flag::MAY,
        0xFFFF,
    );
    o
};

/// [`OPS`] as the wrong engine (scoped point `ReboundMayAsksYesNo`) runs it:
/// drops `cast_flag::ONE` so the optional cast poses `YES` / `NO` instead of
/// one pick list with `DONE` (CR 608.2d).
const OPS_YES_NO: [Op; 6] = {
    let mut o = OPS;
    o[4] = op(
        Opcode::Cast,
        IMM | IMM << 2 | IMM << 4,
        0,
        cast_flag::MAY | cast_flag::FREE,
        0xFFFF,
    );
    o
};

/// The `Spell` view of [`REBOUND`], resolved through `control::resolve`.
/// Declares one set register (`s0`, high nibble 1) for `SET_ADD` / `CAST`.
pub fn spell() -> Spell<'static> {
    let ops: &'static [Op] = if gx_state::mutant::on("rebound-cast-pays-mana-cost") {
        &OPS_PAYS
    } else if gx_state::mutant::on("rebound-may-asks-yes-no") {
        &OPS_YES_NO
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
        x: 0,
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
        player: 0,
        reserve: 0,
        number: 0,
    }
}

/// CR 702.88a, 603.7: writes the delayed upkeep trigger of the rebound spell
/// whose exile made the card `named` (still in exile, CR 400.7), controlled by
/// the seat `controller` that controlled the spell (CR 603.7f).
pub fn delay_cast<J: Journal, L: FullLog + ?Sized, G: EmitStore + ?Sized>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    named: u32,
    controller: u8,
    batch: u16,
) -> Result<(), TrigError> {
    let r = g.regions();
    let exile = gx_state::zone::exile(r.n);
    let in_exile = gx_state::store::resolve(r.slots, gx_state::store::ObjRef::from_u32(named))
        .and_then(|si| r.slots.get(usize::from(si)))
        .is_some_and(|s| s.zone == exile);
    if !in_exile {
        return Ok(());
    }
    // The wrong engine (scoped point `ReboundDelayedControllerActive`) gives
    // the delayed trigger to the active player instead.
    let controller = if gx_state::mutant::on("rebound-delayed-controller-active") {
        g.regions().turn_plan.active
    } else {
        controller
    };
    delay::<J, L, G>(g, d, log, &record(controller, named), batch)
}
