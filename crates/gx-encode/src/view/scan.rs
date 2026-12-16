//! Fast zone-filtered and lightweight object visitors over [`SeatView`]:
//! [`BoardObj`] for leaf evaluators, [`PriorityObj`] for `hbot` priority board
//! fills, and [`SeatView::for_each_in`] for single-zone scans, preserving the
//! hidden-information fence bit for bit.

use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::store::{ObjRef, resolve};
use gx_view::seat_view;

use super::{Object, Place, SeatView};

/// Lightweight public summary of a listed object for `mlp` live view encoding
/// (`gx-infer::mlp::view`): skips `owner`, `zone_seat`, `by_toughness`,
/// `picked_in_round`, counter-kind unpacking, and stack-index re-scans while
/// preserving the hidden-information fence bit for bit.
#[derive(Clone, Copy, Debug)]
pub struct NetObj {
    pub place: Place,
    pub known: bool,
    pub card: u16,
    pub controller: u8,
    pub commander: bool,
    pub attached: Option<u16>,
    pub types: u16,
    pub status: u16,
    pub power: i16,
    pub toughness: i16,
    pub damage: u16,
    pub mana_value: u8,
    pub counters_sum: i64,
    pub more_counters: bool,
    pub colours: u8,
    pub keywords_lo: u16,
    /// Zero-based index on the stack when `place == Place::Stack`, else `u16::MAX`.
    pub stack_pos: u16,
}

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

    /// Visits every listed object in list order with a compact [`NetObj`]
    /// summary for live `mlp` inference (bit-exact with [`Self::objects`]).
    #[inline]
    pub fn for_each_net_obj(&self, mut f: impl FnMut(NetObj)) {
        let rel_tbl: [u8; 8] = core::array::from_fn(|s| self.rel(s as u8));
        for &l in self.zones() {
            for (k, &slot) in self.b.zone(l.zone).iter().enumerate() {
                f(self.net_obj_for(l.place, k, usize::from(slot), &rel_tbl));
            }
        }
    }

    #[inline(always)]
    fn net_obj_for(&self, place: Place, k: usize, si: usize, rel_tbl: &[u8; 8]) -> NetObj {
        let (n, seat, slots) = (self.b.n, self.seat, self.b.slots);
        let s = slots.get(si).unwrap_or(&Slot::ZERO);
        let known = seat_view::sees(s, seat, n);
        let ch = (known || seat_view::public_chars(s, n))
            .then(|| self.b.view_fields(si))
            .flatten();
        let attached = (s.attached != 0)
            .then(|| resolve(slots, ObjRef::from_u32(s.attached)).and_then(|h| self.position(h)))
            .flatten();
        let counters_sum = if (s.counters_0 | s.counters_1 | s.counters_2) >> 8 != 0 {
            i64::from((s.counters_0 >> 8) as i32)
                + i64::from((s.counters_1 >> 8) as i32)
                + i64::from((s.counters_2 >> 8) as i32)
        } else {
            0
        };
        let on_bf = place == Place::Battlefield;
        let (types, keywords_lo, colours, power, toughness, mana_value) = match ch {
            Some(e) => (
                e.types,
                e.keywords as u16,
                e.colours,
                if on_bf { e.power } else { 0 },
                if on_bf { e.toughness } else { 0 },
                e.mana_value,
            ),
            None => (0, 0, 0, 0, 0, 0),
        };
        let ctrl_raw = s.controller();
        let controller = rel_tbl
            .get(usize::from(ctrl_raw))
            .copied()
            .unwrap_or_else(|| self.rel(ctrl_raw));
        NetObj {
            place,
            known,
            card: if known {
                s.card
            } else {
                seat_view::UNKNOWN_CARD
            },
            controller,
            commander: known && s.cmdr & 3 != 0,
            attached,
            types,
            status: s.status & seat_view::PUBLIC_STATUS,
            power,
            toughness,
            damage: s.damage,
            mana_value,
            counters_sum,
            more_counters: s.spill != gx_state::zone::END,
            colours,
            keywords_lo,
            stack_pos: if place == Place::Stack {
                k as u16
            } else {
                u16::MAX
            },
        }
    }
}
