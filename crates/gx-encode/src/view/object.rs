//! One listed object as a seat, or a clairvoyant view, reads it.

use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::store::d04_control_stack::FrameChoose;
use gx_state::store::{ObjRef, resolve};
use gx_view::seat_view;

use super::{LISTED, MAX_SLOTS, Object, Pending, Place, SeatView};
use crate::facts::FaceFacts;

/// Thread-local generation-stamped `slot -> pos` cache shared across
/// [`SeatView`] instances on one thread without per-view 16 KiB stack zeroing.
struct SlotPosCache {
    epoch: u32,
    epochs: [u32; MAX_SLOTS],
    pos: [u16; MAX_SLOTS],
}

thread_local! {
    static SLOT_POS_CACHE: core::cell::RefCell<SlotPosCache> = const {
        core::cell::RefCell::new(SlotPosCache {
            epoch: 0,
            epochs: [0; MAX_SLOTS],
            pos: [0; MAX_SLOTS],
        })
    };
}

/// Unpacks the three inline counter cells of `s` into `(kind, count)` pairs.
#[inline(always)]
pub(super) fn decode_counters(s: &Slot) -> [(u8, u32); 3] {
    let mut counters = [(0u8, 0u32); 3];
    if (s.counters_0 | s.counters_1 | s.counters_2) >> 8 != 0 {
        if s.counters_0 >> 8 != 0 {
            counters[0] = ((s.counters_0 & 0xff) as u8, s.counters_0 >> 8);
        }
        if s.counters_1 >> 8 != 0 {
            counters[1] = ((s.counters_1 & 0xff) as u8, s.counters_1 >> 8);
        }
        if s.counters_2 >> 8 != 0 {
            counters[2] = ((s.counters_2 & 0xff) as u8, s.counters_2 >> 8);
        }
    }
    counters
}

impl SeatView<'_> {
    /// The zone offset table, built on first use: `offs[i]` is the list
    /// position of listed zone `i`'s first object, `offs[nz]` the object
    /// count. One zone header read per listed zone.
    pub(super) fn offs(&self) -> &[u16; LISTED + 1] {
        self.offs.get_or_init(|| {
            let mut offs = [0u16; LISTED + 1];
            let mut total = 0u16;
            for (off, l) in offs.iter_mut().zip(self.zones()) {
                *off = total;
                total = total.saturating_add(self.b.zone(l.zone).len() as u16);
            }
            if let Some(o) = offs.get_mut(self.nz) {
                *o = total;
            }
            offs
        })
    }

    /// Linear fallback for [`SeatView::position`]: locates `slot` inside its
    /// single listed zone segment.
    #[inline]
    pub(super) fn position_linear(&self, slot: u16) -> Option<u16> {
        let z = self.b.slots.get(usize::from(slot))?.zone;
        let i = match self.zone_idx.get(usize::from(z)).copied() {
            Some(u8::MAX) => return None,
            Some(i) => usize::from(i),
            None => self.zones().position(|l| l.zone == z)?,
        };
        let k = self.b.zone(z).iter().position(|&s| s == slot)?;
        Some(self.offs().get(i)?.saturating_add(k as u16))
    }

    /// Generation-stamped thread-local O(1) `slot -> pos` lookup shared across
    /// `SeatView`s on one thread (zero heap allocations, O(listed_objects) fill).
    #[inline]
    pub(super) fn position_cached(&self, slot: u16, ep: u32) -> Option<u16> {
        let si = usize::from(slot);
        if si >= MAX_SLOTS {
            return self.position_linear(slot);
        }
        SLOT_POS_CACHE.with(|cell| {
            let Ok(cache) = cell.try_borrow() else {
                return self.position_linear(slot);
            };
            if cache.epoch == ep {
                return cache
                    .epochs
                    .get(si)
                    .is_some_and(|&e| e == ep)
                    .then(|| cache.pos.get(si).copied())
                    .flatten();
            }
            drop(cache);
            self.build_slot_pos_and_lookup(slot)
        })
    }

    /// Populates the generation-stamped thread-local O(1) `slot -> pos` table
    /// in O(listed_objects) writes and returns `slot`'s position.
    #[cold]
    pub(super) fn build_slot_pos_and_lookup(&self, slot: u16) -> Option<u16> {
        let si = usize::from(slot);
        SLOT_POS_CACHE.with(|cell| {
            let Ok(mut cache) = cell.try_borrow_mut() else {
                return self.position_linear(slot);
            };
            let next = cache.epoch.wrapping_add(1);
            let ep = if next == 0 {
                cache.epochs.fill(0);
                1
            } else {
                next
            };
            cache.epoch = ep;
            let mut pos = 0u16;
            for &l in self.zones() {
                for &s in self.b.zone(l.zone) {
                    let idx = usize::from(s);
                    if let Some(ep_cell) = cache.epochs.get_mut(idx)
                        && *ep_cell != ep
                    {
                        *ep_cell = ep;
                        if let Some(pos_cell) = cache.pos.get_mut(idx) {
                            *pos_cell = pos;
                        }
                    }
                    pos = pos.saturating_add(1);
                }
            }
            self.slot_pos_epoch.set(ep);
            if si < MAX_SLOTS {
                cache
                    .epochs
                    .get(si)
                    .is_some_and(|&e| e == ep)
                    .then(|| cache.pos.get(si).copied())
                    .flatten()
            } else {
                self.position_linear(slot)
            }
        })
    }

    /// The visible card id of the listed object at position `at`, matching
    /// `self.object_at(at).map(|o| o.card)` without materializing an [`Object`]
    /// or decoding `chars` (`0` when hidden / face-down, `None` when `at` is
    /// out of range).
    #[inline]
    pub fn card_of(&self, at: u16) -> Option<u16> {
        let (_, slot) = self.listed_at(at)?;
        let s = self.b.slots.get(usize::from(slot)).unwrap_or(&Slot::ZERO);
        Some(if seat_view::sees(s, self.seat, self.b.n) {
            s.card
        } else {
            seat_view::UNKNOWN_CARD
        })
    }

    /// The object at list position `at`, exactly as [`super::SeatView::objects`]
    /// yields it there, and `None` when `at` is not a listed position. The
    /// zone offset table names the one listed zone that holds the position
    /// (an empty zone's equal offsets are skipped by the strict upper bound),
    /// so one zone header read replaces walking the list: the caller reads one
    /// object of `n` in `O(LISTED)` rather than in `O(n)`.
    pub fn object_at(&self, at: u16) -> Option<Object> {
        let offs = self.offs();
        let (i, l) = self
            .zones()
            .enumerate()
            .find(|&(i, _)| offs[i] <= at && at < offs[i + 1])?;
        let l = *l;
        let slot = *self.b.zone(l.zone).get(usize::from(at - offs[i]))?;
        Some(self.object(at, l.place, l.zone_seat, slot, false))
    }

    /// Whether `slot` is one an open APNAP round has picked (CR 101.4b): its
    /// bit in the top `Choose` frame's pick set. The set is located once per
    /// view; each object then costs one byte test.
    #[inline(always)]
    pub(super) fn picked_in_round(&self, slot: usize) -> bool {
        let Some(top) = self.b.top else {
            return false;
        };
        let r = self.picks.get_or_init(|| {
            let at = usize::from(top);
            let set =
                seat_view::round_pick_set(self.b.frames.get(..usize::from(self.b.used))?, at)?;
            let start = at + FrameChoose::SIZE;
            Some((start, start + set.len()))
        });
        let Some((a, z)) = *r else {
            return false;
        };
        self.b
            .frames
            .get(a..z)
            .and_then(|set| set.get(slot / 8))
            .is_some_and(|b| b & (1 << (slot % 8)) != 0)
    }

    /// The object in `slot`, listed at position `at`. `reveal` is the
    /// [`super::FullView`]'s one difference: the object counts as known to
    /// the viewer whatever `seat_view::sees` says.
    #[inline]
    pub(super) fn object(
        &self,
        at: u16,
        place: Place,
        zone_seat: Option<u8>,
        slot: u16,
        reveal: bool,
    ) -> Object {
        let n = self.b.n;
        let si = usize::from(slot);
        let s = self.b.slots.get(si).unwrap_or(&Slot::ZERO);
        let known = reveal || seat_view::sees(s, self.seat, n);
        let counters = decode_counters(s);
        let attached = if s.attached != 0 {
            resolve(self.b.slots, ObjRef::from_u32(s.attached)).and_then(|h| self.position(h))
        } else {
            None
        };
        // A face-down permanent or spell shows its face-down characteristics
        // to every seat (CR 708.2, 708.4); only its identity is hidden (708.5).
        let ch = if known || seat_view::public_chars(s, n) {
            self.b.view_fields(si)
        } else {
            None
        };
        let on_bf = place == Place::Battlefield;
        Object {
            at,
            place,
            zone_seat,
            card: if known {
                s.card
            } else {
                seat_view::UNKNOWN_CARD
            },
            known,
            owner: self.rel(s.owner()),
            controller: self.rel(s.controller()),
            status: s.status & seat_view::PUBLIC_STATUS
                | if self.picked_in_round(si) {
                    seat_view::PICKED_ROUND
                } else {
                    0
                },
            damage: s.damage,
            counters,
            more_counters: s.spill != gx_state::zone::END,
            attached,
            commander: known && s.cmdr & 3 != 0,
            types: ch.map_or(0, |e| e.types),
            keywords: ch.map_or(0, |e| e.keywords),
            colours: ch.map_or(0, |e| e.colours),
            power: ch.filter(|_| on_bf).map_or(0, |e| e.power),
            toughness: ch.filter(|_| on_bf).map_or(0, |e| e.toughness),
            mana_value: ch.map_or(0, |e| e.mana_value),
            by_toughness: on_bf && ch.is_some_and(|e| e.by_toughness),
        }
    }

    /// The printed facts of `o`'s card ([`CardFacts`](crate::facts::CardFacts)) as the viewer may read
    /// them: `None` for an object the viewer does not know (`o.known` false,
    /// `o.card` 0 — the fence: a hidden card's facts are unreachable through
    /// this API), when `p` carries no table ([`Pending::with_facts`]), and for
    /// a card or face the table does not hold.
    ///
    /// A listed object carries no face, so the printed face (face 0) is the
    /// one read: an action names its face in [`super::Act::face`].
    pub fn facts_of<'t>(&self, o: &Object, p: &Pending<'t>) -> Option<&'t FaceFacts> {
        self.facts_of_face(o, 0, p)
    }

    /// The printed facts of face `face` of `o`'s card
    /// ([`CardFacts`](crate::facts::CardFacts)) as the viewer may read them:
    /// `None` when the viewer does not know `o` (`!o.known || o.card == 0`),
    /// when `p` carries no table, or when the table does not hold that face.
    pub fn facts_of_face<'t>(
        &self,
        o: &Object,
        face: u8,
        p: &Pending<'t>,
    ) -> Option<&'t FaceFacts> {
        if !o.known || o.card == 0 {
            return None;
        }
        p.facts?.get(o.card, face)
    }
}
