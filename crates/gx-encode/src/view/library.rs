//! A library card as a seat knows it (CR 701.23a, 401.2).

use super::{Named, SeatView};
use gx_state::zone;
use gx_view::seat_view;

impl SeatView<'_> {
    /// The library card in `slot` as the viewer knows it, else `Unlisted`.
    pub(super) fn library_card(&self, slot: u16) -> Named {
        let n = self.b.n;
        let s = self.b.slots.get(usize::from(slot));
        let Some(s) = s.filter(|s| zone::kind(s.zone, n) == zone::ZoneKind::Library) else {
            return Named::Unlisted;
        };
        if !seat_view::sees(s, self.seat, n) {
            return Named::Unlisted;
        }
        let nth = self
            .b
            .zone(s.zone)
            .iter()
            .filter(|&&o| o < slot)
            .filter_map(|&o| self.b.slots.get(usize::from(o)))
            .filter(|x| x.card == s.card && seat_view::sees(x, self.seat, n))
            .count();
        Named::Card {
            card: s.card,
            nth: nth.min(255) as u8,
        }
    }
}
