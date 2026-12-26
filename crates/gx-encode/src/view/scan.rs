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

/// Lightweight summary of a listed object for target ranking: skips counters,
/// attachments, owner, `zone_seat`, and non-battlefield `chars` decodes while
/// preserving exact list positions `at` and hidden-information fences.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TargetObj {
    /// Battlefield creature (fields read by target ranking).
    Creature {
        at: u16,
        controller: u8,
        status: u16,
        power: i16,
        toughness: i16,
        damage: u16,
        keywords: u64,
        commander: bool,
        by_toughness: bool,
    },
    /// Known stack object with its visible card id (`> 0`).
    StackCard { at: u16, own: bool, card: u16 },
    /// Any other listed object controlled by the deciding seat (`controller == 0`).
    OwnOther { at: u16 },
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

    /// Visits listed objects for target ranking without decoding counters,
    /// attachments, or non-battlefield `chars` (bit-exact with [`Self::objects`]).
    pub fn for_each_target_obj(&self, mut f: impl FnMut(TargetObj)) {
        let mut at = 0u16;
        for &l in self.zones() {
            for &slot in self.b.zone(l.zone) {
                if let Some(obj) = self.target_obj_for(l.place, at, usize::from(slot)) {
                    f(obj);
                }
                at = at.saturating_add(1);
            }
        }
    }

    #[inline(always)]
    fn target_obj_for(&self, place: Place, at: u16, si: usize) -> Option<TargetObj> {
        let s = self.b.slots.get(si).unwrap_or(&Slot::ZERO);
        let controller = self.rel(s.controller());
        match place {
            Place::Battlefield => self.target_battlefield_obj(at, si, s, controller),
            Place::Stack => {
                let known = seat_view::sees(s, self.seat, self.b.n);
                let card = if known { s.card } else { 0 };
                if card != 0 {
                    Some(TargetObj::StackCard {
                        at,
                        own: controller == 0,
                        card,
                    })
                } else {
                    (controller == 0).then_some(TargetObj::OwnOther { at })
                }
            }
            _ => (controller == 0).then_some(TargetObj::OwnOther { at }),
        }
    }

    #[inline(always)]
    fn target_battlefield_obj(
        &self,
        at: u16,
        si: usize,
        s: &Slot,
        controller: u8,
    ) -> Option<TargetObj> {
        let known = seat_view::sees(s, self.seat, self.b.n);
        let ch = (known || seat_view::public_chars(s, self.b.n))
            .then(|| self.b.view_fields(si))
            .flatten();
        if let Some(e) = ch
            && e.types & gx_prog::subtype_kinds::ty::CREATURE != 0
        {
            let picked = if self.picked_in_round(si) {
                seat_view::PICKED_ROUND
            } else {
                0
            };
            return Some(TargetObj::Creature {
                at,
                controller,
                status: s.status & seat_view::PUBLIC_STATUS | picked,
                power: e.power,
                toughness: e.toughness,
                damage: s.damage,
                keywords: e.keywords,
                commander: known && s.cmdr & 3 != 0,
                by_toughness: e.by_toughness,
            });
        }
        (controller == 0).then_some(TargetObj::OwnOther { at })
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

#[cfg(test)]
mod target_scan_tests {
    use super::*;
    use crate::view::Board;
    use gx_state::event::{Event, emit};
    use gx_state::journal::NoJournal;
    use gx_state::scratch::n4::Scratch;
    use gx_state::store::n4::{Derived, N, Store};
    use gx_state::zone::{self, Cause, Pos, pack_dest};
    use gx_view::ce::part::{Face, Program};
    use gx_view::derive::{self, Buffer, ViewId};

    struct TestProg;
    impl Program for TestProg {
        fn face(&self, card: u16, _face: u8) -> Face {
            let is_cre = card % 2 == 1;
            Face {
                types: if is_cre {
                    gx_prog::subtype_kinds::ty::CREATURE
                } else {
                    0
                },
                power: card as i16,
                toughness: (card as i16) + 2,
                name: u32::from(card),
                ..Face::default()
            }
        }
    }

    #[test]
    fn for_each_target_obj_matches_full_objects_scan() {
        let (mut g, mut d) = (Box::new(Store::EMPTY), Box::new(Derived::ZERO));
        for (slot, (z, card, owner)) in [
            (zone::battlefield(N), 1u32, 0u32), // own creature
            (zone::battlefield(N), 2, 0),       // own non-creature
            (zone::battlefield(N), 3, 1),       // opp creature
            (zone::battlefield(N), 4, 1),       // opp non-creature
            (zone::stack(N), 5, 0),             // own stack spell
            (zone::stack(N), 0, 0),             // own cardless stack ability
            (zone::stack(N), 6, 1),             // opp stack spell
            (zone::hand(0), 7, 0),              // own hand
            (zone::hand(1), 8, 1),              // opp hand (unlisted)
            (zone::graveyard(0), 9, 0),         // own graveyard
            (zone::graveyard(1), 10, 1),        // opp graveyard
            (zone::exile(N), 11, 0),            // own exile
        ]
        .into_iter()
        .enumerate()
        {
            let ev = Event::zone_move(0, slot as u32, pack_dest(z, Pos::Bottom), Cause::Create)
                .with_b(card | (owner << 24));
            emit::<NoJournal, (), Store>(&mut g, &mut d, &mut (), &ev, &[]).unwrap();
        }
        // Mark damage and commander marker on the two creatures.
        g.slots[0].damage = 1;
        g.slots[0].cmdr = 1;
        g.slots[2].damage = 2;
        let mut scratch = Box::new(Scratch::ZERO);
        derive::pull(&*g, &mut *d, &TestProg, &mut *scratch, ViewId::Chars).unwrap();

        for seat in 0..N as u8 {
            let v = SeatView::new(Board::new(&mut *g, Some(d.view())), seat);
            let mut got = Vec::new();
            v.for_each_target_obj(|o| got.push(o));

            let mut want = Vec::new();
            for o in v.objects() {
                match o.place {
                    Place::Battlefield if o.types & gx_prog::subtype_kinds::ty::CREATURE != 0 => {
                        want.push(TargetObj::Creature {
                            at: o.at,
                            controller: o.controller,
                            status: o.status,
                            power: o.power,
                            toughness: o.toughness,
                            damage: o.damage,
                            keywords: o.keywords,
                            commander: o.commander,
                            by_toughness: o.by_toughness,
                        });
                    }
                    Place::Stack if o.known && o.card != 0 => {
                        want.push(TargetObj::StackCard {
                            at: o.at,
                            own: o.controller == 0,
                            card: o.card,
                        });
                    }
                    _ if o.controller == 0 => {
                        want.push(TargetObj::OwnOther { at: o.at });
                    }
                    _ => {}
                }
            }
            assert_eq!(got, want, "for_each_target_obj mismatch for seat {seat}");
        }
    }
}
