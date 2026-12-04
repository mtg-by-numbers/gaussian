//! `gx-scenario::run::engine::mutant::effects`: mutations for the
//! card-table word `effect` (w7-effect; CR 611.2). Each is a wrong engine
//! for continuous effects from a resolution: one that never ends, one
//! whose set is read again after every action instead of being fixed when
//! it is made, and one whose pump does nothing. A fixture, never a game.

use super::super::{Game, Layout};
use super::Mutation;
use gx_state::event::emit::ce_scope;
use gx_state::event::facet;
use gx_state::zone;

group! {
    Effects;
    /// The effect is made with no duration: it never ends (CR 611.2a).
    EffectNeverEnds,
    /// The effect's set is not locked: after every action each permanent
    /// its controller controls joins it (CR 611.2c broken).
    EffectSetNotLocked,
    /// A pump from an effect changes nothing (CR 611.2, 613.4c).
    PumpIgnored,
    /// An "until this leaves" exile made by a triggered ability moves its
    /// object even when the source left after the ability triggered
    /// (CR 610.3b).
    ReturnsEvenIfSourceGone,
}

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[
    (M::EffectNeverEnds, &["611.2a", "500.5b"]),
    (M::EffectSetNotLocked, &["611.2c"]),
    (M::PumpIgnored, &["611.2"]),
    (M::ReturnsEvenIfSourceGone, &["610.3b"]),
];

impl<G: Layout> Game<G> {
    /// `EffectSetNotLocked`: widens every live locked set to the
    /// permanents its record's controller controls now, outside `emit`.
    pub(super) fn effects_after(&mut self) {
        if self.mutation != Mutation::EffectSetNotLocked {
            return;
        }
        let n = self.n();
        let mut dirty = Vec::new();
        {
            let r = self.g.regions();
            let words = r.locked.len() / ce_scope::SETS as usize;
            for k in 0..r.ce.len() {
                let free = r
                    .ce_free
                    .get(k / 32)
                    .is_some_and(|w| w & (1 << (k % 32)) != 0);
                let rec = r.ce[k];
                let Some(s) = ce_scope::set(rec.scope).filter(|_| !free) else {
                    continue;
                };
                for (si, slot) in r.slots.iter().enumerate() {
                    if slot.zone != zone::battlefield(n) || slot.controller() != rec.controller() {
                        continue;
                    }
                    if let Some(w) = r.locked.get_mut(s * words + si / 32)
                        && *w & (1 << (si % 32)) == 0
                    {
                        *w |= 1 << (si % 32);
                        dirty.push(si);
                    }
                }
            }
        }
        for si in dirty {
            self.touched(Some(si), None, facet::CE);
        }
    }
}
