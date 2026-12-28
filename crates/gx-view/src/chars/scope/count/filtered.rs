//! `gx-view::chars::scope::count::filtered`: extended filtered counts for
//! characteristic-defining sizes (CR 105.3, 107.1a, 201.2, 205.2a, 205.3m,
//! 205.4, 402.1, 404.1, 406.1, 604.3, 607.2d, 800.4a).
//!
//! Design: [06-layers.md](../../../../../../docs/hld/06-layers.md) ("Algorithms", counted parts).

use super::extra::Extra;
use super::has_subtype;
use crate::ce::part::{COUNT_HAND_ALL, COUNT_HAND_HOST};
use crate::chars::scope::board::Board;
use crate::chars::{ChEntry, Walk, field, sig, sig_of};
use crate::derive;
use gx_prog::count::{COUNT_EXILE, COUNT_EXILE_PLUS_YARD, COUNT_FACE_DOWN, COUNT_SUBTYPES_SUM};
use gx_prog::filter as pf;
use gx_state::store::d06_layers::CeEntry;
use gx_state::zone;

impl Walk<'_, '_> {
    /// Cards in the controller's hand, the attached host's controller's hand
    /// (`COUNT_HAND_HOST`, CR 301.5f, 303.4m), or all living players' hands
    /// combined (`COUNT_HAND_ALL`, CR 402.1, 604.3, 800.4a).
    #[cold]
    #[inline(never)]
    pub(super) fn hand_count(&self, arg: u64, ctl: u8, e: &CeEntry) -> i32 {
        if arg & (COUNT_HAND_HOST | COUNT_HAND_ALL) == COUNT_HAND_ALL {
            return self.hand_all_cards(ctl);
        }
        let ctl = if arg & COUNT_HAND_HOST == 0 {
            Some(ctl)
        } else {
            self.host_controller(e)
        };
        ctl.map_or(0, |s| self.hand_cards(zone::hand(usize::from(s))))
    }

    /// Total cards in all living players' hands combined (CR 402.1, 604.3, 800.4a).
    fn hand_all_cards(&self, ctl: u8) -> i32 {
        // Engine point (CR 402.1, 604.3): wrong, counts only the controller's hand.
        if gx_state::mutant::on("cda-all-hands-reads-controller-only") {
            return self.hand_cards(zone::hand(usize::from(ctl)));
        }
        let mut total = 0i32;
        for seat in 0..self.f.n {
            if self.f.left & derive::seat_bit(seat) != 0 {
                continue;
            }
            total += self.hand_cards(zone::hand(seat));
        }
        total
    }

    /// Dispatches extended filtered count modes (exile, two subtypes added up, face down).
    #[cold]
    #[inline(never)]
    pub(super) fn filtered_count(
        &self,
        mode: u64,
        arg: u64,
        (ext, subtype): (u16, u16),
        (rel, ctl): (u8, u8),
        e: &CeEntry,
    ) -> Option<i32> {
        Some(match mode {
            COUNT_EXILE => self.count_exile_zone(arg, (ext, subtype), (rel, ctl), e, false),
            COUNT_EXILE_PLUS_YARD => {
                self.count_exile_zone(arg, (ext, subtype), (rel, ctl), e, true)
            }
            COUNT_SUBTYPES_SUM => self.count_subtypes_sum(arg, ext, (rel, ctl), e),
            COUNT_FACE_DOWN => self.count_face_down(arg, (ext, subtype), (rel, ctl), e),
            _ => return None,
        })
    }

    /// Cards in exile (and optionally graveyards) matching `(types_any, owner rel,
    /// subtype, extra)` (CR 404.1, 406.1, 406.3, 604.3, 800.4a).
    fn count_exile_zone(
        &self,
        arg: u64,
        (ext, subtype): (u16, u16),
        (rel, ctl): (u8, u8),
        e: &CeEntry,
        plus_yard: bool,
    ) -> i32 {
        let extra = Extra::of(arg, ext, self.f, e);
        let types_any = arg as u16;
        let prog = self.prog;
        // Engine point (CR 406.1, 604.3): wrong, counts every owner's exiled cards.
        let rel_exile = if gx_state::mutant::on("cda-exile-ignores-owner") {
            0
        } else {
            rel
        };
        let mut n = 0i32;
        for &si in zone::segment(
            self.f.order,
            self.f.zones,
            self.f.index,
            zone::exile(self.f.n),
        ) {
            let si = usize::from(si);
            let Some(slot) = self.f.slots.get(si) else {
                continue;
            };
            // CR 108.2, 707.12: a copy that waits in exile to be cast is no card.
            if zone::no_card(slot, self.f.n) {
                continue;
            }
            let owner = slot.owner();
            let ok = match rel_exile {
                1 => owner == ctl,
                2 => owner != ctl,
                _ => true,
            };
            if !ok || self.f.left & derive::seat_bit(usize::from(owner)) != 0 {
                continue;
            }
            let Some(w) = self.entry(si) else {
                continue;
            };
            let s = sig_of(&w);
            if types_any != 0 && field(s, sig::TYPES, 16) as u16 & types_any == 0 {
                continue;
            }
            if extra.as_ref().is_none_or(|x| x.passes(self, &w, si))
                && (subtype == 0 || has_subtype(prog, &w, subtype))
            {
                n += 1;
            }
        }
        if plus_yard {
            n += self.count_yards_if(types_any, rel, ctl, |w, o| {
                extra.as_ref().is_none_or(|x| x.passes(self, w, o))
                    && (subtype == 0 || has_subtype(prog, w, subtype))
            });
        }
        n
    }

    /// The battlefield permanents of the subtype in `arg` bits 0..16 and those of the one in bits
    /// 32..48, added up: a permanent with both counts twice (CR 107.1a, 205.3m).
    fn count_subtypes_sum(&self, arg: u64, ext: u16, (rel, ctl): (u8, u8), e: &CeEntry) -> i32 {
        let (s1, s2) = (arg as u16, (arg >> 32) as u16);
        let extra = Extra::of(arg & 0x0000_FFFF_FFFF_FFFF, ext, self.f, e);
        let prog = self.prog;
        // Engine point (CR 107.1a, 604.3): wrong, deduplicates a dual-subtype permanent.
        let dedup = gx_state::mutant::on("cda-subtypes-sum-dedups");
        let total = core::cell::Cell::new(0i32);
        self.count_if(0, rel, ctl, |w: &ChEntry, o| {
            if extra.as_ref().is_some_and(|x| !x.passes(self, w, o)) {
                return false;
            }
            let h1 = s1 != 0 && has_subtype(prog, w, s1);
            let h2 = s2 != 0 && has_subtype(prog, w, s2);
            let add = if dedup {
                i32::from(h1 || h2)
            } else {
                i32::from(h1) + i32::from(h2)
            };
            total.set(total.get() + add);
            false
        });
        total.get()
    }

    /// Battlefield permanents that are face down (CR 708.2, 604.3).
    fn count_face_down(
        &self,
        arg: u64,
        (ext, subtype): (u16, u16),
        (rel, ctl): (u8, u8),
        e: &CeEntry,
    ) -> i32 {
        let extra = Extra::of(arg, ext, self.f, e);
        let prog = self.prog;
        // Engine point (CR 708.2, 604.3): wrong, counts face-up permanents too.
        let ignore = gx_state::mutant::on("count-face-down-ignored");
        self.count_if(arg as u16, rel, ctl, |w, o| {
            (ignore || field(sig_of(w), sig::STATUS, 16) & (1 << pf::status::FACE_DOWN) != 0)
                && extra.as_ref().is_none_or(|x| x.passes(self, w, o))
                && (subtype == 0 || has_subtype(prog, w, subtype))
        })
    }
}
