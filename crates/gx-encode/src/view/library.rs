//! A card of a library or another hand as a seat knows it (CR 701.23a, 401.2), and a seat named by
//! its number.

use super::{Named, SeatView};
use gx_state::zone;
use gx_view::seat_view;

impl SeatView<'_> {
    /// The card in `slot` that an action names, as the viewer knows it: a listed object by its
    /// position; one of a library or another hand that the viewer may see (CR 401.2, 402.3,
    /// 701.23a) by its card; else `Unlisted`.
    pub(super) fn known_card(&self, slot: u16) -> Named {
        let listed = self.named_slot(slot);
        if listed != Named::Unlisted {
            return listed;
        }
        let n = self.b.n;
        let Some(s) = self.b.slots.get(usize::from(slot)) else {
            return Named::Unlisted;
        };
        if !matches!(
            zone::kind(s.zone, n),
            zone::ZoneKind::Library | zone::ZoneKind::Hand
        ) {
            return Named::Unlisted;
        }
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

    /// The seat numbered `n` as the viewer names it, else `Unlisted`.
    pub(super) fn seat_named(&self, n: u32) -> Named {
        match u8::try_from(n) {
            Ok(s) if usize::from(s) < self.seats() => Named::Seat(self.rel(s)),
            _ => Named::Unlisted,
        }
    }
}
