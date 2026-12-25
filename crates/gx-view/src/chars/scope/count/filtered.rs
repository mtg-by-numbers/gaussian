//! `gx-view::chars::scope::count::filtered`: extended filtered counts for
//! characteristic-defining sizes (CR 105.3, 107.1a, 201.2, 205.2a, 205.3m,
//! 205.4, 402.1, 404.1, 406.1, 604.3, 607.2d, 800.4a).
//!
//! Design: [06-layers.md](../../../../../../docs/hld/06-layers.md) ("Algorithms", counted parts).

use super::extra::Extra;
use super::has_subtype;
use crate::ce::part::{COUNT_HAND_ALL, COUNT_HAND_HOST};
use crate::chars::{ChEntry, Walk, field, sig, sig_of};
use crate::derive;
use gx_prog::count::{
    COUNT_ALL_TYPES, COUNT_CHOSEN_COLOUR, COUNT_EXILE, COUNT_EXILE_PLUS_YARD, COUNT_FACE_DOWN,
    COUNT_NAMED, COUNT_NOT_SUBTYPE, COUNT_NOT_SUPERTYPES, COUNT_SUBTYPES_ANY, COUNT_SUBTYPES_SUM,
    EXT_SUPERTYPES,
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

    /// Dispatches extended filtered count modes (`COUNT_EXILE..=COUNT_SUBTYPES_SUM`).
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
            COUNT_ALL_TYPES => self.count_all_types(arg, (ext, subtype), (rel, ctl), e),
            COUNT_NOT_SUPERTYPES => self.count_not_supertypes(arg, (ext, subtype), (rel, ctl), e),
            COUNT_NOT_SUBTYPE => self.count_not_subtype(arg, (ext, subtype), (rel, ctl), e),
            COUNT_NAMED => self.count_named(arg, ext, (rel, ctl), e),
            COUNT_CHOSEN_COLOUR => self.count_chosen_colour(arg, (ext, subtype), (rel, ctl), e),
            COUNT_SUBTYPES_ANY => self.count_subtypes_list(arg, ext, (rel, ctl), e, false),
            COUNT_SUBTYPES_SUM => self.count_subtypes_list(arg, ext, (rel, ctl), e, true),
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

    /// Battlefield permanents that have **all** card types in `types_any` (CR 205.2a).
    fn count_all_types(
        &self,
        arg: u64,
        (ext, subtype): (u16, u16),
        (rel, ctl): (u8, u8),
        e: &CeEntry,
    ) -> i32 {
        let extra = Extra::of(arg, ext, self.f, e);
        let need = arg as u16;
        let prog = self.prog;
        // Engine point (CR 205.2a, 604.3): wrong, matches any listed type instead of all.
        let any_mode = gx_state::mutant::on("cda-all-types-uses-any");
        self.count_if(0, rel, ctl, |w, o| {
            let have = field(sig_of(w), sig::TYPES, 16) as u16;
            let type_ok = if any_mode {
                have & need != 0
            } else {
                have & need == need
            };
            type_ok
                && extra.as_ref().is_none_or(|x| x.passes(self, w, o))
                && (subtype == 0 || has_subtype(prog, w, subtype))
        })
    }

    /// Battlefield permanents with none of the supertypes in `ext & EXT_SUPERTYPES`
    /// (CR 205.4: "nonbasic lands").
    fn count_not_supertypes(
        &self,
        arg: u64,
        (ext, subtype): (u16, u16),
        (rel, ctl): (u8, u8),
        e: &CeEntry,
    ) -> i32 {
        let banned = (ext & EXT_SUPERTYPES) as u8;
        let extra = Extra::of(arg, ext & !EXT_SUPERTYPES, self.f, e);
        let prog = self.prog;
        // Engine point (CR 205.4, 604.3): wrong, ignores the excluded supertype.
        let ignore = gx_state::mutant::on("cda-nonbasic-counts-basic");
        self.count_if(arg as u16, rel, ctl, |w, o| {
            let have = field(sig_of(w), sig::SUPER, 8) as u8;
            (ignore || have & banned == 0)
                && extra.as_ref().is_none_or(|x| x.passes(self, w, o))
                && (subtype == 0 || has_subtype(prog, w, subtype))
        })
    }

    /// Battlefield permanents that do not have `subtype` (CR 205.3m: "non-Wall creatures").
    fn count_not_subtype(
        &self,
        arg: u64,
        (ext, subtype): (u16, u16),
        (rel, ctl): (u8, u8),
        e: &CeEntry,
    ) -> i32 {
        let extra = Extra::of(arg, ext, self.f, e);
        let prog = self.prog;
        // Engine point (CR 205.3m, 604.3): wrong, counts objects with the excluded subtype.
        let ignore = gx_state::mutant::on("cda-not-subtype-ignored");
        self.count_if(arg as u16, rel, ctl, |w, o| {
            (ignore || subtype == 0 || !has_subtype(prog, w, subtype))
                && extra.as_ref().is_none_or(|x| x.passes(self, w, o))
        })
    }

    /// Battlefield permanents whose name equals `(arg >> 32) as u16`, or when
    /// 0, the effect source's own name (CR 201.2, 201.5, 604.3).
    fn count_named(&self, arg: u64, ext: u16, (rel, ctl): (u8, u8), e: &CeEntry) -> i32 {
        let want = match (arg >> 32) as u16 {
            0 => self
                .f
                .resolve(e.src)
                .and_then(|si| self.entry(si))
                .map_or(0, |s| s.name),
            id => u32::from(id),
        };
        let extra = Extra::of(arg, ext, self.f, e);
        // Engine point (CR 201.2, 604.3): wrong, ignores the name filter.
        let ignore = gx_state::mutant::on("cda-named-counts-all");
        self.count_if(arg as u16, rel, ctl, |w, o| {
            (ignore || (want != 0 && w.name == want))
                && extra.as_ref().is_none_or(|x| x.passes(self, w, o))
        })
    }

    /// Battlefield permanents of the colour `e.src` chose as it entered (CR 105.3,
    /// 607.2d, 604.3); 0 when no colour was chosen.
    fn count_chosen_colour(
        &self,
        arg: u64,
        (ext, subtype): (u16, u16),
        (rel, ctl): (u8, u8),
        e: &CeEntry,
    ) -> i32 {
        let Some(col) = crate::chars::chosen::colour_of(self.f, e.src) else {
            return 0;
        };
        let bit = 1u8 << col;
        let extra = Extra::of(arg, ext, self.f, e);
        let prog = self.prog;
        // Engine point (CR 105.3, 607.2d, 604.3): wrong, ignores the chosen colour.
        let ignore = gx_state::mutant::on("cda-chosen-colour-ignored");
        self.count_if(arg as u16, rel, ctl, |w, o| {
            (ignore || field(sig_of(w), sig::COLOURS, 8) as u8 & bit != 0)
                && extra.as_ref().is_none_or(|x| x.passes(self, w, o))
                && (subtype == 0 || has_subtype(prog, w, subtype))
        })
    }

    /// Battlefield permanents matching up to 3 subtypes packed in `arg`:
    /// disjunction (`sum == false`, CR 205.3m) or sum of 2 subtype counts
    /// (`sum == true`, where a permanent with both subtypes counts twice, CR 107.1a).
    fn count_subtypes_list(
        &self,
        arg: u64,
        ext: u16,
        (rel, ctl): (u8, u8),
        e: &CeEntry,
        sum: bool,
    ) -> i32 {
        let s1 = arg as u16;
        let s2 = (arg >> 32) as u16;
        let s3 = (arg >> 48) as u16;
        let extra = Extra::of(arg & 0x0000_FFFF_FFFF_FFFF, ext, self.f, e);
        let prog = self.prog;
        // Engine point (CR 107.1a, 604.3): wrong, deduplicates a dual-subtype permanent.
        let dedup = sum && gx_state::mutant::on("cda-subtypes-sum-dedups");
        let total = core::cell::Cell::new(0i32);
        self.count_if(0, rel, ctl, |w: &ChEntry, o| {
            if extra.as_ref().is_some_and(|x| !x.passes(self, w, o)) {
                return false;
            }
            let h1 = s1 != 0 && has_subtype(prog, w, s1);
            let h2 = s2 != 0 && has_subtype(prog, w, s2);
            let add = if sum && !dedup {
                i32::from(h1) + i32::from(h2)
            } else {
                let h3 = !sum && s3 != 0 && has_subtype(prog, w, s3);
                i32::from(h1 || h2 || h3)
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
