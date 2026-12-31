//! Intrinsic basic-land mana abilities granted in layer 4 (CR 305.6, 305.7).

use crate::chars::{self, ch_flag};
use crate::derive::{Program, View};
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
const RETURN: Op = Op::new(Opcode::Ret, 0, 0, 0, 0);
const BASIC_OPS: [Op; 2] = [
    Op::new(
        Opcode::AddMana,
        ADD_MANA_MODES,
        Ctx::Controller as u16,
        0,
        0,
    ),
    RETURN,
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

/// The ability of a granted routine: a built-in basic-land one, which the program does not hold, or its own. A
/// permanent is granted a built-in one by an effect that gives it what another permanent has (CR 305.6, 113.10).
pub fn given_ability(prog: &dyn Program, routine: u16) -> Option<Ability<'_>> {
    basic_ability_by_routine(routine).or_else(|| prog.ability_by_routine(routine))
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

/// The printed abilities of `face`, one bit an index, that the permanent of entry `e` does not have now: all
/// of them once it lost its abilities (CR 613.1f), else the intrinsic mana ability of each basic land type it
/// no longer has, or has as no land (305.6, 205.1a, 707.9): a copy that is only an artifact makes no {G}.
#[inline]
pub fn printed_lost(prog: &dyn Program, e: &ChEntry, face: Option<(u16, u8)>) -> u16 {
    if e.flags & ch_flag::LOST_ALL != 0 {
        u16::MAX
    } else if e.flags & ch_flag::SUBTYPES == 0 {
        0
    } else {
        type_lost(prog, e, face)
    }
}

/// [`printed_lost`] of slot `si`, which reads the entry only of a slot whose subtypes changed.
#[inline]
pub fn printed_lost_at(
    prog: &dyn Program,
    v: &View<'_>,
    face: Option<(u16, u8)>,
    si: usize,
) -> u16 {
    let flags = chars::flags_at(v.chars, si);
    if flags & (ch_flag::LOST_ALL | ch_flag::SUBTYPES) == 0 {
        0
    } else if flags & ch_flag::LOST_ALL != 0 {
        u16::MAX
    } else {
        chars::get(v, si).map_or(0, |e| type_lost(prog, &e, face))
    }
}

#[cold]
#[inline(never)]
fn type_lost(prog: &dyn Program, e: &ChEntry, face: Option<(u16, u8)>) -> u16 {
    let Some((card, f)) = face.filter(|&(c, f)| prog.face(c, f).types & ty::LAND != 0) else {
        return 0;
    };
    // Engine point `land-type-mana-outlives-the-type` (CR 305.6): wrong, a printed one stays.
    if gx_state::mutant::on("land-type-mana-outlives-the-type") {
        return 0;
    }
    let basics = prog.basic_land_subtypes();
    let now = if chars::types(e) & ty::LAND != 0 {
        subtype_basic_mask(basics, &e.subtypes)
    } else {
        0
    };
    let gone = subtype_basic_mask(basics, &prog.subtypes(card, f)) & !now;
    if gone == 0 {
        return 0;
    }
    let mut lost = 0;
    for i in 0..super::MAX_ABILITIES {
        let Some(ab) = prog.ability(card, f, i) else {
            break;
        };
        if basic_abilities(gone).any(|b| same_mana(&ab, &b)) {
            lost |= 1 << i;
        }
    }
    lost
}

/// Whether `ab` is `{T}` for what the intrinsic ability `basic` adds, and nothing else. A face that prints such an
/// ability of its own beside the type is refused by the compiler (`gx-compile::layout::identity::prints_type_mana`).
fn same_mana(ab: &Ability<'_>, basic: &Ability<'_>) -> bool {
    ab.mana
        && ab.tap
        && ab.cost == basic.cost
        && ab.costs.is_empty()
        && ab.identity == 0
        && ab.zone == 0
        && ab.effect.ops.first() == basic.effect.ops.first()
        // A compiled routine may be padded with returns.
        && ab.effect.ops.iter().skip(1).all(|o| *o == RETURN)
        && ab.effect.consts.first() == basic.effect.consts.first()
}
