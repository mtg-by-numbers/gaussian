//! A mana source whose one `{T}` ability adds one mana of the colour it chose
//! as it entered (CR 607.2, 106.1): a candidate of the canonical payment
//! (grain rule 2) in that colour.
//!
//! Its `ADD_MANA` word carries the `CHOSEN` type, which `ADD_MANA` resolves to
//! the permanent's mark when the op runs; the plan's constant-yield test
//! (`pure_ops`) refuses any type outside W, U, B, R, G and C, so without this
//! reading such a source (a land or a rock that names a colour) was never a
//! candidate and the plan paid with a higher-keyed source the follower's rule 2
//! does not pick (CR 601.2g, 605.3a).

use gx_core::chosen::chosen_colour;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::op::{Instr, Opcode};
use gx_prog::spell::Ability;
use gx_state::event::mana as unit;
use gx_view::ce::part::Program;

use super::{CanonSession, tap_only, yield_of};

/// The unit key of the one mana `ops` add when their whole effect is one
/// `ADD_MANA` of one `CHOSEN` unit (then `RET`), with the chosen `colour`
/// written into the key's type; `None` for any other shape or a colour that is
/// not a mana type.
pub(super) fn chosen_key(ops: &[Op], consts: &[u32], colour: u8) -> Option<u16> {
    if usize::from(colour) >= unit::TYPES {
        return None;
    }
    let mut out = None;
    for &op in ops {
        if let Some(w) = yield_of(op, consts) {
            let k = unit::key_of(w);
            if out.is_some() || (w >> 16) & 0xff != 1 || unit::ty(k) != unit::CHOSEN {
                return None;
            }
            out = Some((k & 0xf0ff) | (u16::from(colour) << 8));
        } else if !Instr::decode(op).is_ok_and(|i| i.op == Opcode::Ret) {
            return None;
        }
    }
    out
}

impl<P: Program> CanonSession<'_, P> {
    /// The unit key `ab`, an ability of the permanent in `slot`, adds when it
    /// is a `{T}`-only, untargeted chosen-colour ability and the permanent has
    /// chosen a colour (a source with no mark adds nothing, CR 106.5).
    pub(super) fn chosen_unit(
        &mut self,
        slot: u16,
        ab: &Ability<'_>,
        sacrifice: bool,
    ) -> Option<u16> {
        if !tap_only(ab, sacrifice) || !ab.effect.targets.is_empty() {
            return None;
        }
        let colour = chosen_colour(&mut *self.g, usize::from(slot))?;
        let key = chosen_key(ab.effect.ops, ab.effect.consts, colour)?;
        Some(self.resolve_type_key(slot, key)? | self.snow_bit(slot))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ops(text: &str) -> Vec<Op> {
        let mut v = vec![Op::ZERO; 4];
        let n = gx_prog::op::assemble(text, &mut v).expect("assemble");
        v.truncate(n);
        v
    }

    const CHOSEN_1: u32 = unit::word(unit::key(0, unit::CHOSEN, unit::GENERIC), 1);

    #[test]
    fn chosen_colour_unit_reads_as_that_colour() {
        let add = ops("ADD_MANA ctx.controller, k0\nRET");
        let want = unit::key(0, 1, unit::GENERIC);
        assert_eq!(chosen_key(&add, &[CHOSEN_1], 1), Some(want));
    }

    #[test]
    fn other_shapes_are_not_read() {
        let add = ops("ADD_MANA ctx.controller, k0\nRET");
        let two = unit::word(unit::key(0, unit::CHOSEN, unit::GENERIC), 2);
        let green = unit::word(unit::key(0, 4, unit::GENERIC), 1);
        assert_eq!(chosen_key(&add, &[two], 1), None, "two units");
        assert_eq!(
            chosen_key(&add, &[green], 1),
            None,
            "a fixed colour is pure_ops' case"
        );
        assert_eq!(
            chosen_key(&add, &[CHOSEN_1], unit::CHOSEN),
            None,
            "no colour"
        );
        let both = ops("ADD_MANA ctx.controller, k0\nADD_MANA ctx.controller, k0\nRET");
        assert_eq!(chosen_key(&both, &[CHOSEN_1], 1), None, "two words");
    }
}
