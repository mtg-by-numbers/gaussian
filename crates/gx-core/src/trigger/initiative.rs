//! The initiative's two venture triggers (CR 727.2): at the beginning of the
//! upkeep of the player who has the initiative, and whenever a player takes it,
//! that player ventures into the dungeon the initiative names.
//!
//! Both are one sourceless inherent ability, [`VENTURE`], controlled by the seat
//! that holds the initiative (CR 727.2, an exception to CR 113.8). Its built-in
//! routine is `VENTURE ctx.controller, #1; RET`: the quality 1 offers only the
//! dungeons a venture may begin by naming them (`Dungeon::named`, CR 701.49d), so
//! no dungeon is named here. A taker is any `Designate` of the initiative in a
//! batch, a retaken one too (CR 727.5).
//!
//! Cost: a program with no named dungeon pays one `Program::dungeons` call per
//! batch and per upkeep, and pends nothing.

use super::*;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::op::{Ctx, Mode, Opcode};
use gx_prog::spell::{Spell, Timing};
use gx_state::event::designation;

/// The ability code of both triggers, from the engine mark registry.
pub use crate::marks::routine::INITIATIVE_VENTURE as VENTURE;

/// Built-in routine of [`VENTURE`]: `VENTURE ctx.controller, #1; RET`.
const OPS: [Op; 2] = [
    Op::new(
        Opcode::Venture,
        (Mode::Ctx as u8) | ((Mode::Imm as u8) << 2),
        Ctx::Controller as u16,
        1,
        0,
    ),
    Op::new(Opcode::Ret, 0, 0, 0, 0),
];

/// The `Spell` view of [`VENTURE`], resolved through `control::resolve`.
pub fn spell() -> Spell<'static> {
    Spell {
        cost: [0; 8],
        additional: [0; 8],
        targets: &[],
        ops: &OPS,
        consts: &[],
        // The op saves a register across its choice (`exec::venture`).
        regs: 2,
        timing: Timing::Instant,
        routine: VENTURE,
        modes: 0,
        x: 0,
        divide: 0,
        gift: false,
    }
}

/// Whether the program has a dungeon only a named venture begins.
fn any_named(prog: &dyn Program) -> bool {
    prog.rare() & gx_prog::rare::NAMED != 0
}

/// Whether `rows` holds a seat taking the initiative.
#[inline]
pub fn any_taken(prog: &dyn Program, rows: &[Event]) -> bool {
    rows.iter().any(|ev| {
        ev.event_kind() == Some(K::Designate) && ev.c() & 0xff == u32::from(designation::INITIATIVE)
    }) && any_named(prog)
}

/// Pends [`VENTURE`] for each seat that took the initiative in `rows`.
#[cold]
#[inline(never)]
pub fn pend_taken<J: Journal, L: FullLog + ?Sized, G: EmitStore + ?Sized>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    rows: &[Event],
    batch: u16,
) -> Result<(), TrigError> {
    // Engine point (CR 727.2): taking the initiative ventures nothing.
    if gx_state::mutant::on("initiative-taken-no-venture") {
        return Ok(());
    }
    for ev in rows {
        if ev.event_kind() == Some(K::Designate)
            && ev.c() & 0xff == u32::from(designation::INITIATIVE)
        {
            inherent::pend_venture::<J, L, G>(g, d, log, ev.seat(), batch)?;
        }
    }
    Ok(())
}

/// The beginning of `seat`'s upkeep (CR 503.1, 727.2): when it holds the
/// initiative, [`VENTURE`] pends for it in a batch of its own.
pub fn upkeep<J: Journal, L: FullLog + ?Sized, G: EmitStore + ?Sized>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    prog: &dyn Program,
    seat: u8,
) -> Result<(), TrigError> {
    // Engine point (CR 727.2): the active seat ventures whoever holds it.
    let anyone = gx_state::mutant::on("initiative-upkeep-any-seat");
    if !any_named(prog) || !(anyone || inherent::holds(g, seat, designation::INITIATIVE)) {
        return Ok(());
    }
    let batch = next_batch(g)?;
    inherent::pend_venture::<J, L, G>(g, d, log, seat, batch)
}
