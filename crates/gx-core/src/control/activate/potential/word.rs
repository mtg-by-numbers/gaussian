//! `gx-core::control::activate::potential::word`: the mana word an `ADD_MANA`
//! op adds, and what its source chose for it (CR 607.2, 106.1, 106.6).
//!
//! Design: [05-cast-resolve.md](../../../../../../docs/hld/05-cast-resolve.md), "Mana potential".

use gx_prog::op::d02_ir_program_filters::Op;
use gx_state::event::mana as unit;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;

use super::super::{Ctx, GameStore};
use crate::mana;

/// The mana word an `ADD_MANA` op adds when its amount is a constant or an
/// immediate (a register amount is not known before the ability runs). A word
/// limited to the type its source chose (`unit::OF_TYPE`) is none: its class
/// is a placeholder only [`yield_chosen`] resolves, so a reader of the raw
/// word (the automatic payment) never takes it for a fixed unit.
pub(crate) fn yield_of(op: Op, consts: &[u32]) -> Option<u32> {
    let w = yield_raw(op, consts)?;
    (!unit::of_type(unit::attr(unit::key_of(w)))).then_some(w)
}

/// [`yield_of`] with an `OF_TYPE` placeholder kept.
pub(in crate::control::activate) fn yield_raw(op: Op, consts: &[u32]) -> Option<u32> {
    use gx_prog::op::{Arg, Instr, Opcode};
    if !op.is(Opcode::AddMana) {
        return None;
    }
    let ins = Instr::decode(op).ok()?;
    match ins.args.get(1)? {
        Arg::Const(k) => consts.get(*k as usize).copied(),
        Arg::Imm(v) => Some(u32::from(*v)),
        _ => None,
    }
}

/// `yield_of` with `chosen` and Snow supertype applied (CR 607.2, 106.1,
/// 107.4h, 205.4g): unresolved `CHOSEN` returns `None` (CR 106.5).
#[inline]
pub(in crate::control::activate) fn yield_chosen(
    op: Op,
    consts: &[u32],
    (chosen, snow): (u16, bool),
) -> Option<u32> {
    let w = yield_raw(op, consts)?;
    let colour = (chosen & 0xf) as u8;
    let w = mana::resolved_for(
        w,
        (colour < unit::TYPES as u8).then_some(colour),
        (chosen >> 4) as u8,
    )?;
    Some(mana::with_snow(w, snow))
}

/// What the permanent in `slot` chose as it entered, for the words it adds
/// (CR 607.2): the colour index in the low nibble, as the mana type nibble a
/// `mana::CHOSEN` word resolves to, [`unit::NO_TYPE`] when it chose none (CR
/// 106.5); and above it the rank of its chosen creature type for a word of
/// `mana::OF_TYPE`, 0 for none or for a program with no such mana (CR 106.6).
pub(in crate::control::activate) fn chosen_ty<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    slot: u16,
) -> u16 {
    let colour = crate::chosen::chosen_colour(cx.g, usize::from(slot)).unwrap_or(unit::NO_TYPE);
    let word = u16::from(colour) | u16::from(chosen_rank(cx, slot)) << 4;
    // CR 607.5a: a choice made for other abilities than the permanent has now.
    if word != u16::from(unit::NO_TYPE) && crate::chosen::unlinked(cx.g, usize::from(slot)) {
        return u16::from(unit::NO_TYPE);
    }
    word
}

/// The rank of the creature type the permanent in `slot` chose
/// (`Program::creature_rank`), 0 when none or when no mana of the program is
/// limited to a chosen type.
#[inline]
fn chosen_rank<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    slot: u16,
) -> u8 {
    if !cx.env.restricted_mana || !cx.env.derive.prog.chosen_type_mana() {
        return 0;
    }
    let ty = crate::chosen::chosen_type(cx.g, usize::from(slot)).unwrap_or(0);
    cx.env.derive.prog.creature_rank(ty)
}
