//! `gx-scenario::run::engine::mutant::effects`: mutations for the
//! card-table word `effect` (w7-effect; CR 611.2). Each is a wrong engine
//! for continuous effects from a resolution: one that never ends, one
//! whose set is read again after every action instead of being fixed when
//! it is made, and one whose pump does nothing. A fixture, never a game.

use super::super::{Game, Layout};
use super::Mutation;
use gx_state::event::emit::{ce_flag, ce_scope};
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

/// The `gx_state::mutant::on` name each variant turns on: a card's own duration is no word of the
/// scenario, so the engine does not end it.
pub const POINTS: &[(M, &str)] = &[(M::EffectNeverEnds, "until-cast-never-ends")];

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[
    (M::EffectNeverEnds, &["611.2a", "500.5b"]),
    (M::EffectSetNotLocked, &["611.2c"]),
    (M::PumpIgnored, &["611.2"]),
    (M::ReturnsEvenIfSourceGone, &["610.3b"]),
];

/// Widens one live continuous-effect record `k` so it reaches every battlefield permanent of its
/// controller, recording any dirtied slots (`usize::MAX` marks a `CeRecord` write).
fn widen_record<B: ?Sized>(
    r: &mut gx_state::event::Regions<'_, B>,
    n: usize,
    words: usize,
    k: usize,
    dirty: &mut Vec<usize>,
) {
    let rec = r.ce[k];
    let bf = zone::battlefield(n);
    if let Some(s) = ce_scope::set(rec.scope) {
        for (si, slot) in r.slots.iter().enumerate() {
            if slot.zone == bf
                && slot.controller() == rec.controller()
                && let Some(w) = r.locked.get_mut(s * words + si / 32)
                && *w & (1 << (si % 32)) == 0
            {
                *w |= 1 << (si % 32);
                dirty.push(si);
            }
        }
    } else if rec.scope >= ce_scope::SET + ce_scope::SETS
        && rec.flags() & ce_flag::LOCKED != 0
        && rec.flags() & ce_flag::COPY == 0
    {
        r.ce[k].scope = ce_scope::NONE;
        r.ce[k].set_flags(rec.flags() & !ce_flag::LOCKED);
        dirty.push(usize::MAX);
        for (si, slot) in r.slots.iter().enumerate() {
            if slot.zone == bf && slot.controller() == rec.controller() {
                dirty.push(si);
            }
        }
    }
}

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
            let mut r = self.g.regions();
            let words = r.locked.len() / ce_scope::SETS as usize;
            for k in 0..r.ce.len() {
                let free = r
                    .ce_free
                    .get(k / 32)
                    .is_some_and(|w| w & (1 << (k % 32)) != 0);
                if !free {
                    widen_record(&mut r, n, words, k, &mut dirty);
                }
            }
        }
        if dirty.contains(&usize::MAX) {
            gx_state::event::EmitDerived::regions(&mut *self.d).bump_ce_records();
        }
        for si in dirty {
            self.touched((si != usize::MAX).then_some(si), None, facet::CE);
        }
    }
}
