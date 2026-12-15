//! The `where power<=lands`, `power<=source` and `power>source` words: a power
//! compared with a value the game computes (CR 107.1a, 113.7a), stored as the
//! filter's operand and read through the filter context each time the filter
//! is prepared (CR 601.2c, 608.2b).

use super::{Mutation, WordsM, push_atom};
use crate::dsl::Read;
use gx_prog::filter::operand::kind;
use gx_prog::filter::{Filter, Operand, atom, cmp};
use gx_prog::subtype_kinds::ty;

/// The packed count of the lands its controller controls: the land type mask
/// and the "you" relation (`gx_compile::count`, bits 0..16 and 16..18).
const LANDS_YOU_CONTROL: u64 = ty::LAND as u64 | 1 << 16;

/// A filter-operand word: power compared with a read, or "another target"
/// (CR 115.3: not the earlier target `i`).
pub(super) fn word(w: &crate::dsl::Where, f: &mut Filter, m: Mutation) -> Result<(), String> {
    match w {
        crate::dsl::Where::PowerRead(c, r) => power(*c, *r, f, m),
        crate::dsl::Where::AnotherTarget(i) => {
            push_atom(f, atom::TARGET_REF, cmp::NE, i16::from(*i)).map(|_| ())
        }
        // CR 508.7a: attacked the ability's controller this combat as declared.
        crate::dsl::Where::AttackedYou => {
            push_atom(f, atom::ATTACKED_CONTROLLER_THIS_COMBAT, cmp::EQ, 1).map(|_| ())
        }
        // CR 700.10: an ability of it was activated this turn.
        crate::dsl::Where::ActivatedThisTurn => {
            push_atom(f, atom::ACTIVATED_THIS_TURN, cmp::EQ, 1).map(|_| ())
        }
        _ => Err("not a filter-operand word".into()),
    }
}

/// Power compared (`c`) with a value read from the game (`ReadOperandAsZero` stores
/// no operand, so the atom reads the announced X, which is 0).
fn power(c: u8, r: Read, f: &mut Filter, m: Mutation) -> Result<(), String> {
    let operand = match r {
        Read::Lands => Operand {
            kind: kind::COUNT,
            arg: LANDS_YOU_CONTROL,
            ..Operand::NONE
        },
        Read::SourcePower => Operand {
            kind: kind::PROP_OF,
            prop: atom::POWER,
            ..Operand::NONE
        },
        // CR 608.2h: a routine register, filled by the op that tests the filter.
        Read::Reg(reg) => Operand {
            kind: kind::REG,
            reg,
            ..Operand::NONE
        },
    };
    if m != Mutation::Words(WordsM::ReadOperandAsZero) {
        f.ops[0] = operand;
        f.ops_n = 1;
    }
    push_atom(f, atom::POWER, c | cmp::OPND0, 0)
}
