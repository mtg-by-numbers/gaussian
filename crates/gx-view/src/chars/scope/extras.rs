//! `gx-view::chars::scope::extras`: what a static's filter reads past the entry of
//! the object it tests, filled only for a filter that reads it.

use super::{Cx, FilterCx, pf};
use crate::chars::{ChEntry, attacked, chosen};
use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::store::d06_layers::CeEntry;

/// The needs of a static's filter that [`Cx::extras`] fills: counters and
/// attachments (one shared bit), combat and this-turn history, the source's
/// host, its protector and its choice.
pub(super) const EXTRAS: u16 = pf::needs::COUNTERS
    | pf::needs::DEFENDER
    | pf::needs::ATTACHED
    | pf::needs::PROTECTOR
    | pf::needs::CHOSEN;

impl Cx<'_, '_> {
    /// Fills what `f` reads past `w`, the entry of the member in slot `o`, and
    /// the source's controller ([`EXTRAS`]).
    #[inline(never)]
    pub(super) fn extras(
        &self,
        f: &pf::Filter,
        e: &CeEntry,
        (slot, w, o): (&Slot, &ChEntry, usize),
        (c, cx): (&mut pf::Candidate, &mut FilterCx),
    ) {
        let facts = self.f;
        self.entries.fill(c, f, (facts, self.prog), (slot, o, w));
        if f.reads_defender() {
            if !gx_state::mutant::on("static-attacked-seat-unseen") {
                // CR 508.1b: the seat the combat table says it attacks.
                c.defender = attacked::code(facts, o, cx.controller);
            }
            c.turn_history = facts.slot_facts.get(o).map_or(0, |&w| {
                gx_state::facts::get(w, gx_state::facts::TURN_HISTORY) as u8
            });
        }
        if f.reads_attached() {
            cx.attached = facts
                .resolve(e.src)
                .and_then(|si| facts.slots.get(si))
                .map(|x| x.attached)
                .filter(|&a| a != 0 && facts.resolve(a).is_some())
                .unwrap_or(0);
        }
        // CR 310.9e: the player who protects the static's source.
        if f.reads_protector() {
            cx.protector = facts
                .resolve(e.src)
                .and_then(|si| facts.slots.get(si))
                .and_then(|x| gx_state::event::emit::protector_of(x.cmdr))
                .unwrap_or(pf::NO_PROTECTOR);
        }
        // CR 607.2: the source's own choice, which only a chosen-type or
        // chosen-colour atom reads.
        if f.reads_chosen() {
            let m = match self.chosen.get() {
                Some((src, m)) if src == e.src => m,
                _ => {
                    let m = chosen::marks(facts, e.src);
                    self.chosen.set(Some((e.src, m)));
                    m
                }
            };
            cx.chosen_type = m.ty;
            cx.chosen_colour = m.col.unwrap_or(pf::NO_CHOSEN_COLOUR);
            // CR 205.3m, 613.1d: `filter_subtypes` marks an object with every
            // creature type via `ALL_CREATURE_SUBTYPE`. Clear that marker when
            // the chosen id is not a creature subtype (or under the engine
            // mutant that hides all-creature-types from static chosen-type
            // scopes).
            if (cx.chosen_type != 0 && !self.prog.is_creature_subtype(cx.chosen_type))
                || gx_state::mutant::on("static-chosen-type-all-types-unseen")
            {
                for cell in &mut c.subtypes {
                    if *cell == pf::ALL_CREATURE_SUBTYPE {
                        *cell = 0;
                    }
                }
            }
        }
    }
}
