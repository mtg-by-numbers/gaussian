//! `gx-prog::spell::idle`: whether an effect only does something to the objects of its event, so that nothing asks
//! what one of them was once it has left (CR 400.7, 608.2b). Each op says it of its operands in its own row
//! ([`OpInfo::idle`](crate::op::OpInfo)); what none of them says counts as asked.

use super::Spell;
use crate::filter::Filter;
use crate::op::{Arg, Instr, Opcode as O};

/// Whether effect `s` is nothing but a walk through all the objects of its event with ops that do nothing to one
/// that has left.
#[must_use]
pub fn only_acts(s: &Spell<'_>) -> bool {
    if !s.targets.is_empty() || s.divide != 0 || s.modes != 0 {
        return false;
    }
    let mut member = None;
    s.ops.iter().all(|op| {
        let Ok(i) = Instr::decode(*op) else {
            return false;
        };
        match i.op {
            O::ForEachObj => {
                let whole = matches!(i.args[1], Arg::Imm(k) if (s.consts.get(usize::from(k)..))
                    .and_then(Filter::decode)
                    .is_some_and(|f| f.is_event_group() && f.n == 0 && f.atoms_n == 1));
                whole && member.replace(i.args[0]).is_none()
            }
            O::Next | O::Ret | O::BatchOpen | O::BatchClose => true,
            op => {
                let idle = op.info().idle;
                let of_member = |(k, a): (usize, &Arg)| Some(*a) != member || idle >> k & 1 != 0;
                idle != 0 && i.args.iter().enumerate().all(of_member)
            }
        }
    }) && member.is_some()
}
