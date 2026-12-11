//! Intrinsic basic-land mana abilities granted in layer 4 (CR 305.6, 305.7).

use crate::chars::{self, ch_flag};
use crate::derive::Program;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::op::{Ctx, Mode, Opcode};
use gx_prog::spell::{Ability, Spell, Timing};
use gx_prog::subtype_kinds::ty;
use gx_state::event::mana;
use gx_state::store::d06_layers::ChEntry;

/// First built-in routine id for the five intrinsic basic-land mana abilities
/// (`0xFFF0..=0xFFF4` in WUBRG order, below `ce::builtin`'s `0xFFFB..=0xFFFE`).
pub const BASIC_MANA_ROUTINE_BASE: u16 = 0xFFF0;

const ADD_MANA_MODES: u8 = (Mode::Ctx as u8) | ((Mode::Const as u8) << 2);
const BASIC_OPS: [Op; 2] = [
    Op::new(
        Opcode::AddMana,
        ADD_MANA_MODES,
        Ctx::Controller as u16,
        0,
        0,
    ),
    Op::new(Opcode::Ret, 0, 0, 0, 0),
];
const W_CONST: [u32; 1] = [mana::word(mana::key(0, 0, mana::GENERIC), 1)];
const U_CONST: [u32; 1] = [mana::word(mana::key(0, 1, mana::GENERIC), 1)];
const B_CONST: [u32; 1] = [mana::word(mana::key(0, 2, mana::GENERIC), 1)];
const R_CONST: [u32; 1] = [mana::word(mana::key(0, 3, mana::GENERIC), 1)];
const G_CONST: [u32; 1] = [mana::word(mana::key(0, 4, mana::GENERIC), 1)];

const fn make_basic(colour: u16, consts: &'static [u32]) -> Ability<'static> {
    Ability {
        cost: [0; 8],
        tap: true,
        mana: true,
        effect: Spell {
            ops: &BASIC_OPS,
            consts,
            routine: BASIC_MANA_ROUTINE_BASE + colour,
            timing: Timing::Instant,
            ..Spell::EMPTY
        },
        costs: &[],
        identity: 0,
        zone: 0,
        any_player: false,
    }
}

/// Intrinsic `{T}: Add {W/U/B/R/G}` mana ability for basic land `colour` (`0..5`).
pub const fn basic_ability(colour: usize) -> Ability<'static> {
    match colour {
        0 => make_basic(0, &W_CONST),
        1 => make_basic(1, &U_CONST),
        2 => make_basic(2, &B_CONST),
        3 => make_basic(3, &R_CONST),
        _ => make_basic(4, &G_CONST),
    }
}

/// The intrinsic basic-land mana abilities of WUBRG mask `mask`, in WUBRG order.
pub fn basic_abilities<'p>(mask: u8) -> impl Iterator<Item = Ability<'p>> {
    (0..5usize)
        .filter(move |c| mask >> c & 1 != 0)
        .map(|c| -> Ability<'p> { basic_ability(c) })
}

/// Resolves a built-in basic-land mana routine id (`0xFFF0..=0xFFF4`) to its [`Ability`].
pub const fn basic_ability_by_routine(routine: u16) -> Option<Ability<'static>> {
    match routine.checked_sub(BASIC_MANA_ROUTINE_BASE) {
        Some(c) if c < 5 => Some(basic_ability(c as usize)),
        _ => None,
    }
}

fn subtype_basic_mask(basics: [u16; 5], subtypes: &[u16]) -> u8 {
    basics.iter().enumerate().fold(0u8, |m, (c, &id)| {
        m | if id != 0 && subtypes.contains(&id) {
            1u8 << c
        } else {
            0
        }
    })
}

/// WUBRG mask (bits 0..5) of intrinsic basic-land mana abilities granted by a
/// layer-4 subtype change on `e` (CR 305.6, 305.7).
pub fn basic_mana_mask(prog: &dyn Program, e: &ChEntry, face: Option<(u16, u8)>) -> u8 {
    if e.flags & ch_flag::SUBTYPES == 0
        || e.flags & ch_flag::LOST_LAYER6 != 0
        || chars::types(e) & ty::LAND == 0
    {
        return 0;
    }
    let basics = prog.basic_land_subtypes();
    if basics == [0; 5] {
        return 0;
    }
    let mut mask = subtype_basic_mask(basics, &e.subtypes);
    if mask != 0
        && e.flags & ch_flag::LOST_ALL == 0
        && let Some((card, f)) = face
        && prog.face(card, f).types & ty::LAND != 0
    {
        mask &= !subtype_basic_mask(basics, &prog.subtypes(card, f));
    }
    mask
}
