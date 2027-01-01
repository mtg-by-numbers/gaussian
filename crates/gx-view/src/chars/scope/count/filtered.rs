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
use gx_prog::count::{
    COUNT_EXILE, COUNT_EXILE_PLUS_YARD, COUNT_FACE_DOWN, COUNT_SUBTYPES_SUM,
    COUNT_YARD_PLUS_EXILE_FLASHBACK,
};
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
            COUNT_YARD_PLUS_EXILE_FLASHBACK => {
                self.yard_plus_flashback(arg, (ext, subtype), (rel, ctl), e)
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
        let mut n = self.count_exile_if(rel, ctl, |w, o| {
            (types_any == 0 || field(sig_of(w), sig::TYPES, 16) as u16 & types_any != 0)
                && extra.as_ref().is_none_or(|x| x.passes(self, w, o))
                && (subtype == 0 || has_subtype(prog, w, subtype))
        });
        if plus_yard {
            n += self.count_yards_if(types_any, rel, ctl, |w, o| {
                extra.as_ref().is_none_or(|x| x.passes(self, w, o))
                    && (subtype == 0 || has_subtype(prog, w, subtype))
            });
        }
        n
    }

    /// The cards in exile of the owners `rel` names that pass `test` (CR 406.1, 800.4a).
    fn count_exile_if(&self, rel: u8, ctl: u8, test: impl Fn(&ChEntry, usize) -> bool) -> i32 {
        // Engine point (CR 406.1, 604.3): wrong, counts every owner's exiled cards.
        let rel = if gx_state::mutant::on("cda-exile-ignores-owner") {
            0
        } else {
            rel
        };
        let exile = zone::exile(self.f.n);
        let cards = zone::segment(self.f.order, self.f.zones, self.f.index, exile);
        let passes = |si: usize| {
            // CR 108.2, 707.12: a copy that waits in exile to be cast is no card.
            let slot = self.f.slots.get(si).filter(|s| !zone::no_card(s, self.f.n));
            let Some(owner) = slot.map(|s| s.owner()) else {
                return false;
            };
            let ok = match rel {
                1 => owner == ctl,
                2 => owner != ctl,
                _ => true,
            };
            ok && self.f.left & derive::seat_bit(usize::from(owner)) == 0
                && self.entry(si).is_some_and(|w| test(&w, si))
        };
        cards.iter().filter(|&&si| passes(usize::from(si))).count() as i32
    }

    /// Graveyard cards matching `(types_any, owner rel, subtype, extra)`, plus the cards with flashback in
    /// exile of the same owners (CR 107.1a, 404.1, 406.1, 702.34a).
    fn yard_plus_flashback(
        &self,
        arg: u64,
        (ext, subtype): (u16, u16),
        (rel, ctl): (u8, u8),
        e: &CeEntry,
    ) -> i32 {
        let extra = Extra::of(arg, ext, self.f, e);
        let prog = self.prog;
        let yard = self.count_yards_if(arg as u16, rel, ctl, |w, o| {
            extra.as_ref().is_none_or(|x| x.passes(self, w, o))
                && (subtype == 0 || has_subtype(prog, w, subtype))
        });
        yard + self.count_exile_if(rel, ctl, |w, _| {
            crate::chars::subtype::prints_flashback(prog, w)
        })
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
