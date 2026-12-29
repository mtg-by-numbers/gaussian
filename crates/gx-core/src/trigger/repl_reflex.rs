//! The reflexive trigger of a replacement (CR 603.12, 603.7a, 603.7f): "If a
//! creature an opponent controls would die, exile it instead. When you do,
//! create a token." The replacement exiles the creature as the modified event
//! and stages a `LinkSet` of `marks::link::REPL_REFLEX` right after it
//! (`replace::rider`) on the card the move makes in exile, naming the static
//! ability's object (the trigger's source, 603.7f, which may leave in the same
//! batch), the token's card id and the seat that controls the trigger.
//! Phase 4 of a batch holding such a row pends one [`REPL_REFLEX`] trigger per
//! row ([`pend`]); it goes on the stack the next time a player would receive
//! priority, and two or more of one controller are ordered by that player
//! (603.3b). Its built-in routine ([`spell`]) creates the token the trigger's
//! amount names under its controller; the source need not still be there.
//!
//! Cost: one pass over the rows of a batch for a `LinkSet` of the mark
//! ([`any`]).

use super::*;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::op::{Arg, Ctx, Mode, Opcode};
use gx_prog::spell::{Spell, Timing};

/// The trigger's ability code, from the engine mark registry.
pub use crate::marks::routine::REPL_REFLEX;

const MARK: u32 = crate::marks::link::REPL_REFLEX as u32;

/// The `CREATE_TOKEN` card immediate that means `ctx.event_n` (no card has this
/// id).
pub const EVENT_CARD: u16 = 0xFFFF;

/// A `CREATE_TOKEN` card operand: [`EVENT_CARD`] reads `ctx.event_n`, where the
/// reflexive trigger carries its token's card id; any other operand is as is.
#[inline]
pub fn card_operand(b: Arg) -> Arg {
    match b {
        Arg::Imm(EVENT_CARD) => Arg::Ctx(Ctx::EventN),
        b => b,
    }
}

/// The built-in routine of the trigger `ability` (madness, miracle or [`REPL_REFLEX`]).
pub fn spell_of(ability: u16) -> Option<Spell<'static>> {
    match ability {
        super::madness::MADNESS => Some(super::madness::spell()),
        super::miracle::MIRACLE => Some(super::miracle::spell()),
        REPL_REFLEX => Some(spell()),
        _ => None,
    }
}

/// Built-in 2-op routine for [`REPL_REFLEX`] (CR 111.1, 603.12):
/// ```text
/// 0: CREATE_TOKEN r0, #EVENT_CARD, ctx.controller   // the card id in ctx.event_n
/// 1: RET
/// ```
const OPS: [Op; 2] = [
    Op::new(
        Opcode::CreateToken,
        (Mode::Reg as u8) | (Mode::Imm as u8) << 2 | (Mode::Ctx as u8) << 4,
        0,
        EVENT_CARD,
        Ctx::Controller as u16,
    ),
    Op::new(Opcode::Ret, 0, 0, 0, 0),
];

/// The `Spell` view of [`REPL_REFLEX`], resolved through `control::resolve`.
pub fn spell() -> Spell<'static> {
    Spell {
        cost: [0; 8],
        additional: [0; 8],
        targets: &[],
        ops: &OPS,
        consts: &[],
        regs: 8,
        timing: Timing::Instant,
        routine: REPL_REFLEX,
        modes: 0,
        x: 0,
        divide: 0,
        gift: false,
    }
}

/// The mark of "when you do" of a permanent that entered as a copy: its trigger is an ability of the card.
const COPIED: u32 = crate::marks::link::COPIED_WHEN as u32;

/// Whether `ev` is a reflexive mark: the `LinkSet` of [`MARK`] or of [`COPIED`].
fn is_mark(ev: &Event) -> bool {
    ev.event_kind() == Some(K::LinkSet) && matches!(ev.b & 0xFFFF, MARK | COPIED)
}

/// Whether `rows` holds a reflexive mark, so the batch is never quiet.
#[inline]
pub fn any(rows: &[Event]) -> bool {
    rows.iter().any(is_mark)
}

/// Phase 4: one [`REPL_REFLEX`] trigger for each mark of `rows`, its source the
/// static ability's object and its controller the seat the mark names, its
/// amount the token's card id (CR 603.12, 603.7f); for a mark of a copy, the ability it names, which
/// has the copied object as its event's.
pub fn pend<J: Journal, L: FullLog + ?Sized, G: EmitStore + ?Sized>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    (rows, batch): (&[Event], u16),
) -> Result<(), TrigError>
where
    G::Derived: gx_view::derive::Buffer,
{
    for ev in rows.iter().filter(|e| is_mark(e)) {
        if ev.b & 0xFFFF == COPIED {
            let (routine, ctl) = ((ev.b >> 16) as u16, ev.cause >> 1);
            let ids = (ev.c(), routine, ctl);
            // Engine point (CR 603.7c, wrong): "that creature" is the copy itself.
            let own = gx_state::mutant::on("entry-copy-when-names-the-copy");
            let of = [if own { ev.c() } else { ev.a }];
            let of = if of[0] == 0 { &[][..] } else { &of[..] };
            super::link::reflexive_in::<J, L, G>(g, d, log, ids, 0, (None, None, of), batch)?;
            continue;
        }
        let p = Pending {
            source: ev.c(),
            subject: 0,
            ability: REPL_REFLEX,
            amount: (ev.b >> 16) as u16,
            batch,
            source_lki: NO_LKI,
            subject_lki: NO_LKI,
            controller: ev.cause >> 1,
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
