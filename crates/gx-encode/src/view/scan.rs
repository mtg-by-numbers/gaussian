//! Fast zone-filtered and lightweight object visitors over [`SeatView`]:
//! [`BoardObj`] for leaf evaluators, [`PriorityObj`] for `hbot` priority board
//! fills, and [`SeatView::for_each_in`] for single-zone scans, preserving the
//! hidden-information fence bit for bit.

use gx_state::store::d01_store_identity_zones::Slot;
use gx_view::seat_view;

use super::{Object, Place, SeatView};

/// Lightweight public summary of a battlefield or stack object for leaf
/// evaluators (`gx-search::eval::signals`): skips counters, attachments,
/// keywords, colours, owner, zone seat and round-pick state while preserving
/// the hidden-information fence bit for bit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BoardObj {
    /// Battlefield or stack.
    pub place: Place,
    /// Controller, relative to the viewer.
    pub controller: u8,
    /// The card id, 0 when the seat does not know the object.
    pub card: u16,
    /// Status bits every seat sees (`seat_view::PUBLIC_STATUS`).
    pub status: u16,
    /// Card types after layer 4, when readable and current.
    pub types: u16,
    /// Power after layer 7, when readable, on the battlefield and current.
    pub power: i16,
    /// Toughness after layer 7, likewise.
    pub toughness: i16,
}

/// Lightweight public summary of a listed object for a seat's priority board
/// scan (`gx-policy::hbot::Board::priority`): skips counters, attachments,
/// keywords, colours, power/toughness, damage and round-pick state while
/// preserving exact list positions `at` and the hidden-information fence.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PriorityObj {
    /// Its position in the seat's object list.
    pub at: u16,
    /// The zone it sits in.
    pub place: Place,
    /// The card id, 0 when the seat does not know the object.
    pub card: u16,
    /// Whether the seat knows the object (CR 400.2, 708.5).
    pub known: bool,
    /// Controller, relative to the viewer.
    pub controller: u8,
    /// Status bits every seat sees (`seat_view::PUBLIC_STATUS`).
    pub status: u16,
    /// Card types after layer 4, when readable and current.
    pub types: u16,
    /// Mana value, when readable and current.
    pub mana_value: u8,
}

impl<'a> SeatView<'a> {
    /// Visits every battlefield and stack object in list order with a
    /// lightweight [`BoardObj`] summary (bit-exact with [`Self::objects`],
    /// skipping counters, attachments, keywords, colours and round-pick state).
    pub fn for_each_board_obj(&self, mut f: impl FnMut(BoardObj)) {
        let n = self.b.n;
        for l in self.zones() {
            if !matches!(l.place, Place::Battlefield | Place::Stack) {
                break;
            }
            let on_bf = l.place == Place::Battlefield;
            for &slot in self.b.zone(l.zone) {
                let si = usize::from(slot);
                let s = self.b.slots.get(si).unwrap_or(&Slot::ZERO);
                let known = seat_view::sees(s, self.seat, n);
                let ch = if known || seat_view::public_chars(s, n) {
                    self.b.view_fields(si)
                } else {
                    None
                };
                f(BoardObj {
                    place: l.place,
                    controller: self.rel(s.controller()),
                    card: if known {
                        s.card
                    } else {
                        seat_view::UNKNOWN_CARD
                    },
                    status: s.status & seat_view::PUBLIC_STATUS,
                    types: ch.map_or(0, |e| e.types),
                    power: if on_bf { ch.map_or(0, |e| e.power) } else { 0 },
                    toughness: if on_bf {
                        ch.map_or(0, |e| e.toughness)
                    } else {
                        0
                    },
                });
            }
        }
    }

    /// Visits every listed object in `place` with its exact list position `at`,
    /// skipping all other zones without materialising their [`Object`]s.
    pub fn for_each_in(&self, place: Place, mut f: impl FnMut(Object)) {
        let offs = self.offs();
        for (zi, &l) in self.zones().enumerate() {
            if l.place != place {
                continue;
            }
            let base = offs[zi];
            for (k, &slot) in self.b.zone(l.zone).iter().enumerate() {
                f(self.object(base + k as u16, l.place, l.zone_seat, slot, false));
            }
        }
    }

    /// Visits every listed object relevant to a seat's priority board scan with
    /// a lightweight [`PriorityObj`] summary: skips opponents' graveyards and
    /// opponents' exile/command cards, and avoids materialising counters,
    /// attachments, keywords, colours and round-pick state. Exact `at`
    /// positions match [`Self::objects`].
    pub fn for_each_priority_obj(&self, mut f: impl FnMut(PriorityObj)) {
        let n = self.b.n;
        let seat = self.seat;
        let offs = self.offs();
        for (zi, &l) in self.zones().enumerate() {
            if l.place == Place::Graveyard && l.zone_seat != Some(0) {
                continue;
            }
            let base = offs[zi];
            let own_only = matches!(l.place, Place::Exile | Place::Command);
            for (k, &slot) in self.b.zone(l.zone).iter().enumerate() {
                let si = usize::from(slot);
                let s = self.b.slots.get(si).unwrap_or(&Slot::ZERO);
                if own_only && s.owner() != seat {
                    continue;
                }
                let known = seat_view::sees(s, seat, n);
                let ch = if known || seat_view::public_chars(s, n) {
                    self.b.view_fields(si)
                } else {
                    None
                };
                f(PriorityObj {
                    at: base + k as u16,
                    place: l.place,
                    card: if known {
                        s.card
                    } else {
                        seat_view::UNKNOWN_CARD
                    },
                    known,
                    controller: self.rel(s.controller()),
                    status: s.status & seat_view::PUBLIC_STATUS,
                    types: ch.map_or(0, |e| e.types),
                    mana_value: ch.map_or(0, |e| e.mana_value),
                });
            }
        }
    }
}
