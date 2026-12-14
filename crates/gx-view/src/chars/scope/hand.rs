//! `gx-view::chars::scope::hand`: the cards in a hand, as a hand-size count reads them
//! (CR 402.1, 716.2c; [`super::count`]; design: 06-layers.md).

use super::Walk;
use gx_state::zone;

impl Walk<'_, '_> {
    /// The cards in the hand zone `hand` (CR 402.1), as the hand-size count
    /// reads them: one for each card, an Adventurer's two sets included (CR
    /// 716.2c). The wrong engine `adventurer-counts-as-two-cards` counts a
    /// card with an Adventure once for each set (docs/hld/16-scenarios.md).
    pub(super) fn hand_cards(&self, hand: u8) -> i32 {
        let n = zone::header_of(self.f.index, hand)
            .and_then(|h| self.f.zones.get(h))
            .map_or(0, |z| i32::from(z.len));
        if !gx_state::mutant::on("adventurer-counts-as-two-cards") {
            return n;
        }
        let held = zone::segment(self.f.order, self.f.zones, self.f.index, hand);
        let two = held.iter().filter(|&&si| {
            self.f
                .slots
                .get(usize::from(si))
                .is_some_and(|s| self.prog.layout(s.card) == crate::ce::part::layout::ADVENTURE)
        });
        n + two.count() as i32
    }
}
