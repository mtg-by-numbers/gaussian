//! `gx-core::control::activate::potential::each`: a mana ability that adds
//! several units, each of any colour its controller picks, as flexible units
//! (CR 106.1, 605.3a, 601.2g).
//!
//! Design: [05-cast-resolve.md](../../../../../../docs/hld/05-cast-resolve.md), "Mana potential".
//!
//! `gx-compile::routine::mana` compiles "add N mana in any combination of
//! colours" as N repetitions of one `CHOOSE_VALUE` followed by a chain of
//! tests and jumps with one `ADD_MANA` of one unit per colour. That is no
//! single constant word and no one `if / else` ([`super::branch`]), so the
//! potential read nothing from it. [`shape`] reads that layout back; the
//! source then adds N flexible units of one restriction key, each paying as any
//! of the five colours, which is what the ability can always deliver.

use gx_prog::op::Opcode;
use gx_prog::spell::Ability;
use gx_state::event::mana as unit;

use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;

use super::alts::REST;
use super::{Ctx, GameStore, has_legged_free, yield_chosen};

/// The units an each-unit ability adds: `n` units of the restriction key
/// `key` (type nibble clear), each paying as any type in `mask`.
pub(in crate::control::activate) struct Each {
    pub(in crate::control::activate) key: u16,
    pub(in crate::control::activate) mask: u8,
    pub(in crate::control::activate) n: u8,
}

/// Reads `ab` as `n >= 1` independent choices of one unit among several types
/// under one restriction key, or `None` for any other layout (CR 106.1).
///
/// Every op is one of the layout's own (`CHOOSE_VALUE`, `EQ`, the two jumps,
/// `RET`, `ADD_MANA` of a constant one-unit word) and every choice has the same
/// number of `ADD_MANA` arms, one per type of the mask.
pub(in crate::control::activate) fn shape(ab: &Ability<'_>, snow: bool) -> Option<Each> {
    shape_of(ab.effect.ops, ab.effect.consts, snow)
}

/// [`shape`] of a routine's `ops` and `consts`: a "tapped for mana" row's
/// choice of the type of its mana reads the same way (CR 106.1b, 106.12a).
pub(super) fn shape_of(
    ops: &[gx_prog::op::d02_ir_program_filters::Op],
    consts: &[u32],
    snow: bool,
) -> Option<Each> {
    if !ops.iter().any(|o| o.is(Opcode::ChooseValue)) {
        return None;
    }
    let (mut choices, mut adds, mut mask, mut key) = (0usize, 0usize, 0u8, None);
    for &op in ops {
        if op.is(Opcode::ChooseValue) {
            choices += 1;
        } else if op.is(Opcode::AddMana) {
            let w = yield_chosen(op, consts, (u16::from(unit::NO_TYPE), snow))?;
            let k = unit::key_of(w);
            let ty = unit::ty(k);
            let rest = k & REST;
            if (w >> 16) & 0xff != 1
                || usize::from(ty) >= unit::TYPES
                || *key.get_or_insert(rest) != rest
            {
                return None;
            }
            mask |= 1 << ty;
            adds += 1;
        } else if !(op.is(Opcode::Eq)
            || op.is(Opcode::JumpIfNot)
            || op.is(Opcode::Jump)
            || op.is(Opcode::Ret))
        {
            return None;
        }
    }
    let arms = usize::try_from(mask.count_ones()).ok()?;
    if choices == 0 || arms < 2 || adds != choices * arms {
        return None;
    }
    let n = u8::try_from(choices).ok()?;
    let n = if gx_state::mutant::on("potential-each-unit-counts-one") {
        1
    } else {
        n
    };
    Some(Each { key: key?, mask, n })
}

/// Whether `ab`, the ability of `slot` read among the abilities `want` still
/// names, is one the potential merges as constant words: it has no cost leg,
/// no later ability carries one, and it is no each-unit ability ([`shape`]).
pub(super) fn fixed<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    slot: u16,
    want: u64,
    ab: &Ability<'_>,
) -> bool {
    ab.costs.is_empty()
        && (want == 0 || !has_legged_free(cx, slot, want))
        && shape(ab, false).is_none()
}
