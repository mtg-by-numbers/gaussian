//! The madness trigger (CR 702.35a, 702.35b): "When this card is exiled this
//! way, its owner may cast it by paying [cost] rather than paying its mana
//! cost. If that player doesn't, they put this card into their graveyard."
//!
//! "Exiled this way" is the `marks::link::MADNESS` mark that a discard's
//! madness replacement stages on the card the move makes in exile
//! (`replace::rider`, the `routine::MADNESS` entry). Phase 4 of a batch that
//! holds such a `LinkSet` row pends one [`MADNESS`] trigger per marked card
//! still in exile, controlled by its owner ([`pend_exiled`]). Its built-in
//! routine ([`spell`]) offers the cast (`CAST` with `cast_flag::MAY |
//! cast_flag::MADNESS`, a cast during resolution, CR 608.2g, so its timing is
//! ignored) and, when the card is still in exile after it (declined, or no
//! cast could be made), puts it into its owner's graveyard. A card that left
//! exile before the trigger resolves is a new object (CR 400.7): nothing
//! happens.
//!
//! A rebound spell's exile (CR 702.88a) rides the same mark with a value (the
//! seat that controlled the spell, plus one), and writes the delayed upkeep
//! trigger of `trigger::rebound` instead of pending this one.
//!
//! Cost: a program with no madness card ([`Program::has_madness`] false) pays
//! one flag test per batch that is not quiet; otherwise one pass over the
//! batch's rows.

use super::*;
use crate::exec::{cast_flag, zone_code};
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::op::{Ctx, Mode, Opcode};
use gx_prog::spell::{Spell, Timing};

/// The madness trigger's ability code, from the engine mark registry.
pub use crate::marks::routine::MADNESS;

/// The link id of the "exiled this way" mark (`marks::link::MADNESS`).
const MARK: u32 = crate::marks::link::MADNESS as u32;

const fn op(opcode: Opcode, modes: u8, a: u16, b: u16, c: u16) -> Op {
    Op::new(opcode, modes, a, b, c)
}

const REG: u8 = Mode::Reg as u8;
const IMM: u8 = Mode::Imm as u8;

/// Built-in 7-op routine for [`MADNESS`] (CR 702.35a):
/// ```text
/// 0: LOAD r0, ctx.source            // the card in exile
/// 1: TEST r1, #0, r0                // still in exile (CR 400.7)
/// 2: JUMP_IF_NOT r1, #6
/// 3: SET_ADD s0, r0, #0
/// 4: CAST s0, #(MAY | MADNESS), #0xFFFF
/// 5: MOVE r0, #GRAVEYARD, #Effect   // not cast: a cast card is a new object
/// 6: RET
/// ```
const OPS: [Op; 7] = [
    op(
        Opcode::Load,
        REG | (Mode::Ctx as u8) << 2,
        0,
        Ctx::Source as u16,
        0,
    ),
    op(Opcode::Test, REG | IMM << 2 | REG << 4, 1, 0, 0),
    op(Opcode::JumpIfNot, REG | IMM << 2, 1, 6, 0),
    op(Opcode::SetAdd, IMM | REG << 2 | IMM << 4, 0, 0, 0),
    op(
        Opcode::Cast,
        IMM | IMM << 2 | IMM << 4,
        0,
        cast_flag::MAY | cast_flag::MADNESS,
        0xFFFF,
    ),
    op(
        Opcode::Move,
        REG | IMM << 2 | IMM << 4,
        0,
        zone_code::GRAVEYARD as u16,
        Cause::Effect as u16,
    ),
    op(Opcode::Ret, 0, 0, 0, 0),
];

/// [`OPS`] as the wrong engine (scoped point `MadnessDeclineStays`) runs it:
/// a declined card stays in exile.
const OPS_STAYS: [Op; 7] = {
    let mut o = OPS;
    o[5] = op(Opcode::Ret, 0, 0, 0, 0);
    o
};

/// The `Spell` view of [`MADNESS`], resolved through `control::resolve`.
/// Declares one set register (`s0`, high nibble 1) for `SET_ADD` / `CAST`.
pub fn spell() -> Spell<'static> {
    let ops: &'static [Op] = if gx_state::mutant::on("madness-decline-stays") {
        &OPS_STAYS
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
        routine: MADNESS,
        modes: 0,
        x: 0,
        divide: 0,
        gift: false,
    }
}

/// Whether `ev` is a madness mark: the `LinkSet` of [`MARK`].
fn is_mark(ev: &Event) -> bool {
    ev.event_kind() == Some(K::LinkSet) && ev.b & 0xFFFF == MARK
}

/// The seat a rebound mark names (the mark's value less one), `None` for a
/// madness mark, whose value is 0.
fn rebound_seat(ev: &Event) -> Option<u8> {
    ((ev.b >> 16) as u8).checked_sub(1)
}

/// Whether `rows` holds a madness mark, so the batch is never quiet: one flag
/// test when the program has no madness card.
#[inline]
pub fn any(prog: &dyn Program, rows: &[Event]) -> bool {
    (prog.has_madness() || prog.has_rebound()) && rows.iter().any(is_mark)
}

/// Phase 4: one [`MADNESS`] trigger for each card a madness mark of `rows`
/// names that is still in exile, controlled by the card's owner (CR 702.35a,
/// 603.3).
pub fn pend_exiled<J: Journal, L: FullLog + ?Sized, G: EmitStore + ?Sized>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    prog: &dyn Program,
    (rows, batch): (&[Event], u16),
) -> Result<(), TrigError> {
    if !prog.has_madness() && !prog.has_rebound() {
        return Ok(());
    }
    for ev in rows.iter().filter(|e| is_mark(e)) {
        // CR 702.88a: a rebound mark (its value is the spell's controller + 1)
        // writes the delayed upkeep trigger instead.
        if let Some(seat) = rebound_seat(ev) {
            super::rebound::delay_cast::<J, L, G>(g, d, log, ev.a, seat, batch)?;
            continue;
        }
        if !prog.has_madness() {
            continue;
        }
        let owner = {
            let r = g.regions();
            let exile = zone::exile(r.n);
            gx_state::store::resolve(r.slots, ObjRef::from_u32(ev.a))
                .and_then(|si| r.slots.get(usize::from(si)))
                .filter(|s| s.zone == exile)
                .map(|s| s.owner())
        };
        let Some(owner) = owner else {
            continue;
        };
        let p = Pending {
            source: ev.a,
            subject: 0,
            ability: MADNESS,
            amount: 0,
            batch,
            source_lki: NO_LKI,
            subject_lki: NO_LKI,
            controller: owner,
            flags: 0,
            group_at: 0,
            reserve: 0,
        };
        let mut w = [0u16; TRIG_RECORD_WORDS];
        bytes_to_words(&pending_to_bytes(&p), &mut w);
        emit::<J, L, G>(g, d, log, &Event::new(K::TriggerPend, batch), &w)?;
    }
    Ok(())
}
