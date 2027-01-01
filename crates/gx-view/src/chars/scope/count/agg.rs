//! `gx-view::chars::scope::count::agg`: distinct names, greatest mana value,
//! and mana-symbol counts for characteristic-defining counted sizes (CR 201.2,
//! 202.3, 604.3, 613.4a, 700.5).
//!
//! Design: [06-layers.md](../../../../../../docs/hld/06-layers.md) ("Algorithms", counted parts).

use super::extra::Extra;
use super::{counts_phased_point, distinct_counts_objects, has_subtype};
use crate::ce::part::{COUNT_YARD, COUNT_YARDS, zone_bit};
use crate::chars::scope::board::Board;
use crate::chars::{ChEntry, Walk, field, sig, sig_of};
use gx_prog::table::name::{shares, stays};
use gx_state::store::d06_layers::CeEntry;
use gx_state::zone::{self, status};

/// Stack buffer capacity for O(n) distinct-name tracking without allocation;
/// boards with more than 64 distinct matching names fall back to an earlier-slot scan.
const SEEN_CAP: usize = 64;

impl Walk<'_, '_> {
    /// Number of different names (CR 201.2) among matching phased-in battlefield
    /// permanents; nameless objects (`name == 0`) do not count.
    #[cold]
    #[inline(never)]
    pub(super) fn field_distinct_names(
        &self,
        arg: u64,
        (ext, subtype): (u16, u16),
        (rel, ctl): (u8, u8),
        e: &CeEntry,
    ) -> i32 {
        let extra = Extra::of(arg, ext, self.f, e);
        let types_any = arg as u16;
        let bf = zone::segment(
            self.f.order,
            self.f.zones,
            self.f.index,
            zone::battlefield(self.f.n),
        );
        let matches = |si: usize| -> Option<ChEntry> {
            if self
                .f
                .slots
                .get(si)
                .is_none_or(|s| s.status & status::PHASED_OUT != 0 && !counts_phased_point())
            {
                return None;
            }
            let w = self.entry(si)?;
            let s = sig_of(&w);
            if field(s, sig::ZONE, 8) as u8 != zone_bit::BATTLEFIELD {
                return None;
            }
            if types_any != 0 && field(s, sig::TYPES, 16) as u16 & types_any == 0 {
                return None;
            }
            let ok = match rel {
                1 => w.controller() == ctl,
                2 => w.controller() != ctl,
                _ => true,
            };
            if !ok
                || extra.as_ref().is_some_and(|x| !x.passes(self, &w, si))
                || !(subtype == 0 || has_subtype(self.prog, &w, subtype))
            {
                return None;
            }
            Some(w)
        };
        if distinct_counts_objects() {
            let all = bf
                .iter()
                .filter(|&&raw| matches(usize::from(raw)).is_some());
            return all.count() as i32;
        }
        let mut seen = [0u32; SEEN_CAP];
        let mut len = 0usize;
        let mut count = 0i32;
        for (pos, &raw) in bf.iter().enumerate() {
            let Some(w) = matches(usize::from(raw)).filter(|w| w.name != 0) else {
                continue;
            };
            if let Some(s) = seen.iter_mut().take(len).find(|s| shares(**s, w.name)) {
                if !stays(*s, w.name, true) {
                    *s = w.name;
                }
                continue;
            }
            if let Some(dst) = seen.get_mut(len) {
                *dst = w.name;
                len += 1;
                count += 1;
                continue;
            }
            // Past the buffer: no other object of the group is asked in its place.
            let other = |(at, &raw): (usize, &u16)| {
                at != pos
                    && matches(usize::from(raw))
                        .is_some_and(|p| shares(p.name, w.name) && stays(p.name, w.name, at < pos))
            };
            if !bf.iter().enumerate().any(other) {
                count += 1;
            }
        }
        count
    }

    /// Greatest mana value (CR 202.3, 604.3), or greatest power (CR 208.1), among matching battlefield
    /// permanents, graveyard cards, or both; 0 when the set is empty.
    #[cold]
    #[inline(never)]
    pub(super) fn agg_max(
        &self,
        power: bool,
        arg: u64,
        (ext, subtype): (u16, u16),
        (rel, ctl): (u8, u8),
        e: &CeEntry,
    ) -> i32 {
        let extra = Extra::of(arg, ext, self.f, e);
        let types_any = arg as u16;
        let prog = self.prog;
        // Engine point (CR 202.3, 604.3): wrong, sums mana values instead of
        // taking the greatest.
        let sum_mode = gx_state::mutant::on("cda-max-mv-is-sum");
        let acc = core::cell::Cell::new(0i32);
        let visit = |w: &ChEntry, o: usize| {
            if extra.as_ref().is_some_and(|x| !x.passes(self, w, o))
                || !(subtype == 0 || has_subtype(prog, w, subtype))
            {
                return false;
            }
            let mv = if power {
                i32::from(w.power)
            } else {
                i32::from(w.mana_value)
            };
            if sum_mode {
                acc.set(acc.get().saturating_add(mv));
            } else {
                acc.set(acc.get().max(mv));
            }
            false
        };
        if arg & COUNT_YARD == 0 {
            self.count_if(types_any, rel, ctl, visit);
        }
        if arg & COUNT_YARDS != 0 {
            self.count_yards_if(types_any, rel, ctl, visit);
        }
        acc.get()
    }

    /// Total mana symbols of the colours in `mask` (WUBRG bits 0..5, CR 700.5)
    /// across matching battlefield permanents or graveyard cards.
    #[cold]
    #[inline(never)]
    pub(super) fn agg_mana_symbols(
        &self,
        mask: u8,
        arg: u64,
        (ext, subtype): (u16, u16),
        (rel, ctl): (u8, u8),
        e: &CeEntry,
    ) -> i32 {
        let extra = Extra::of(arg, ext, self.f, e);
        let types_any = arg as u16;
        let prog = self.prog;
        // Engine point (CR 700.5, 604.3): wrong, counts matching permanents/cards
        // that have at least one symbol of the colour rather than the symbols.
        let as_perms = gx_state::mutant::on("cda-symbols-count-permanents");
        let total = core::cell::Cell::new(0i32);
        let visit = |w: &ChEntry, o: usize| {
            if extra.as_ref().is_some_and(|x| !x.passes(self, w, o))
                || !(subtype == 0 || has_subtype(prog, w, subtype))
            {
                return false;
            }
            let syms = crate::chars::devotion::symbols(prog, self.f, w, o, mask) as i32;
            let add = if as_perms { i32::from(syms > 0) } else { syms };
            total.set(total.get().saturating_add(add));
            false
        };
        if arg & COUNT_YARD == 0 {
            self.count_if(types_any, rel, ctl, visit);
        }
        if arg & COUNT_YARDS != 0 {
            self.count_yards_if(types_any, rel, ctl, visit);
        }
        total.get()
    }
}
