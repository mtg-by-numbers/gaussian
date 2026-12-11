//! `gx-scenario::run::engine::payment::ordered`: the order of the mana
//! abilities an automatic payment activates (CR 601.2g, 605.3a, 605.3b).
//!
//! `gx-core`'s automatic payment sacrifices a source at the lowest slot once
//! the free sources cannot pay alone. A free source whose ability reads the
//! board (a count of artifacts, say) may need the very permanent that the
//! sacrifice removes, so the adapter taps such a source first and leaves the
//! sacrifice to the window's next opening.

use super::super::{Game, Layout};
use super::{Pips, unit};
use crate::run::Refusal;
use gx_core::control::activate;
use gx_core::control::cast::autopay;
use gx_core::legal::{arg_of, class, class_of};
use gx_prog::spell::{Ability, Leg, leg};

/// Whether a cost leg removes a permanent from the battlefield (CR 701.21a).
fn sacrifices(costs: &[Leg]) -> bool {
    costs.iter().any(|l| {
        matches!(
            l.kind,
            leg::SACRIFICE_SELF | leg::SACRIFICE | leg::SACRIFICE_OTHER
        )
    })
}

/// A mana ability that costs `{T}` and nothing else but a condition on the
/// board (CR 605.1a, 602.5a).
fn free_tap(ab: &Ability<'_>) -> bool {
    ab.mana
        && ab.tap
        && ab.cost == [0; 8]
        && ab.costs.iter().all(|l| l.kind == leg::REQUIRES_CONTROL)
}

/// The types the plan still lacks in `pool`: a bit per coloured or colourless
/// type whose pips outnumber its units; 0 when only generic pips remain.
fn short_types(plan: &Pips, pool: &[u32; unit::TYPES]) -> u8 {
    (0..unit::TYPES).fold(0u8, |m, t| {
        let need = plan.get(t).copied().map_or(0, u32::from);
        m | (u8::from(need > pool[t]) << t)
    })
}

impl<G: Layout> Game<G> {
    /// The window code to send in place of `pick` (the engine's step): a
    /// ready free `{T}` mana ability of another permanent that adds a type
    /// the cost lacks, when `pick` is a sacrifice ability; else `pick`.
    pub(super) fn free_before_sacrifice(
        &mut self,
        seat: u8,
        plan: &Pips,
        legal: &[u32],
        pick: u32,
    ) -> Result<u32, Refusal> {
        let (slot, i) = activate::split(arg_of(pick));
        let Some(ab) = self.mana_ability(slot, i) else {
            return Ok(pick);
        };
        if !ab.1 {
            return Ok(pick);
        }
        let short = short_types(plan, &self.pool_by_colour(seat));
        for &c in legal.iter().filter(|&&c| class_of(c) == class::MANA) {
            let (s, j) = activate::split(arg_of(c));
            let Some((mask, _)) = (s != slot).then(|| self.mana_ability(s, j)).flatten() else {
                continue;
            };
            if mask != 0 && (short == 0 || short & mask != 0) {
                return Ok(c);
            }
        }
        Ok(pick)
    }

    /// For ability `i` of the permanent in `slot`: the type mask a free `{T}`
    /// mana ability adds (0 when it is not one), and whether it sacrifices.
    fn mana_ability(&mut self, slot: u16, i: u8) -> Option<(u8, bool)> {
        let at = self.ability_face(usize::from(slot))?;
        let v = gx_view::derive::Buffer::view(&*self.d);
        let ab = gx_view::act_sets::ability_at(&self.prog, &v, Some(at), usize::from(slot), i)?;
        let mask = if free_tap(&ab) {
            autopay::pure_ops(&ab)
        } else {
            0
        };
        Some((mask, sacrifices(ab.costs)))
    }
}
