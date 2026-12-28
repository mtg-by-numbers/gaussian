//! `gx-view::chars::scope::count`: readers of counted P/T parts (`Op::ModPtCount`,
//! `Op::SetPtCount`; CR 604.3, 613.4a, 613.4c) over battlefield/graveyard segments
//! plus [`Extra`] predicates (611.3a, 109.2, 110.5, 702, 205.2, 301.5f).
//!
//! Design: [06-layers.md](../../../../../docs/hld/06-layers.md); module map row
//! in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

mod agg;
mod amount;
mod extra;
mod filtered;
mod yard_subtype;

use extra::Extra;

use super::trial;
use crate::ce::part::{
    COUNT_CMDR_CASTS, COUNT_CMDR_MV, COUNT_CMDR_MV_SUM, COUNT_HAND, COUNT_YARD, COUNT_YARDS, Op,
    Part, layer, zone_bit,
};
use crate::chars::{ChEntry, Walk, field, has_subtype, sig, sig_of};
use crate::derive;
use crate::sba_cand::counter;
use gx_prog::count::{
    AGG_MANA_SYMBOLS_BIT, AGG_MAX_MV, COUNT_DISTINCT_SHIFT, COUNT_TYPES_NOT_SHIFT,
    DISTINCT_COLOURS, DISTINCT_LAND_TYPES, DISTINCT_NAMES, EXT_COUNTERS, EXT_DISTINCT_TYPES,
    EXT_FLAGS, EXT_FORM, REL_YOU, amount_each, amount_of,
};
use gx_prog::filter as pf;
use gx_state::store::d06_layers::CeEntry;
use gx_state::zone::{self, status};

#[cfg(debug_assertions)]
static PASSES: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(0);

/// Passes over the battlefield for a plain counted P/T part since process
/// start; compiled only under `cfg(debug_assertions)` for tests.
#[cfg(debug_assertions)]
pub fn count_passes() -> usize {
    PASSES.load(core::sync::atomic::Ordering::Relaxed)
}

/// How many permanents of the card types `types` each seat controls, and all.
#[derive(Clone, Copy)]
pub(in crate::chars) struct BySeat {
    types: u16,
    seats: [i32; 8],
    all: i32,
}

/// One count with a subtype: the card types, the relation and the subtype it was
/// asked with, for the seat whose place holds it, and the answer.
pub(in crate::chars) type OfSubtype = Option<((u16, u8, u16), i32)>;

impl Walk<'_, '_> {
    /// [`Self::count`] for a counted P/T part. Such a part applies in layer 7
    /// (CR 613.4), when control, types and subtypes are final for the walk
    /// (613.1b, 613.1d), so an answer holds for every later source that counts
    /// the same objects. Without a subtype one pass over the battlefield answers
    /// for every seat. With one, a pass reads the subtypes of each candidate, so
    /// it looks only at what is asked for and each seat keeps its last answer.
    fn count_plain(&self, types: u16, rel: u8, ctl: u8, subtype: u16) -> i32 {
        if subtype != 0 {
            return self.count_subtype(types, rel, ctl, subtype);
        }
        let n = match self.count_memo.get().filter(|n| n.types == types) {
            Some(n) => n,
            None => {
                #[cfg(debug_assertions)]
                PASSES.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
                let seats = [const { core::cell::Cell::new(0) }; 8];
                let all = self.count_if(types, 0, 0, |w, _| {
                    if let Some(n) = seats.get(usize::from(w.controller())) {
                        n.set(n.get() + 1);
                    }
                    true
                });
                let seats = seats.map(core::cell::Cell::into_inner);
                let n = BySeat { types, seats, all };
                self.count_memo.set(Some(n));
                n
            }
        };
        let own = n.seats.get(usize::from(ctl)).copied().unwrap_or(0);
        match rel {
            1 => own,
            2 => n.all - own,
            _ => n.all,
        }
    }

    /// [`Self::count_plain`] with a subtype.
    fn count_subtype(&self, types: u16, rel: u8, ctl: u8, subtype: u16) -> i32 {
        let of = (types, rel, subtype);
        let memo = self.subtype_memo.get(usize::from(ctl));
        if let Some((k, n)) = memo.and_then(core::cell::Cell::get)
            && k == of
        {
            return n;
        }
        #[cfg(debug_assertions)]
        PASSES.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
        let n = self.count(types, rel, ctl, subtype);
        if let Some(m) = memo {
            m.set(Some((of, n)));
        }
        n
    }

    /// Counts the phased-in battlefield permanents in the current layer walk
    /// matching `types_any` (0 any), controller relation `rel` (0 any, 1 `ctl`,
    /// 2 opponent of `ctl`), and `subtype` (0 none) (CR 604.3, 611.3a,
    /// 613.1d, 702.26b). Only the battlefield segment is walked, not every
    /// used slot (06 "Incremental behaviour").
    pub(super) fn count(&self, types_any: u16, rel: u8, ctl: u8, subtype: u16) -> i32 {
        let prog = self.prog;
        self.count_if(types_any, rel, ctl, |w, _| {
            subtype == 0 || has_subtype(prog, w, subtype)
        })
    }

    /// The `CONTROLS_AT_LEAST` count of entry `e`: the permanents `ctl`
    /// controls of `types_any` that also pass the static's gate filter `gate`
    /// when it has one ("as long as you control a [filter]", CR 611.3a,
    /// 109.4), tested against the walk as it stands. `gx-compile` serves a
    /// gate only on a static whose parts apply in layer 6 or later, and only
    /// one that reads characteristics final by then (CR 613.1, 613.8).
    pub(super) fn count_gate(
        &self,
        e: &CeEntry,
        types_any: u16,
        ctl: u8,
        gate: Option<&pf::Filter>,
    ) -> i32 {
        self.gated(e, types_any, ctl, gate, |_, _| true)
    }

    /// [`Self::count_gate`] with `last` asked of each permanent that passes, slot and all.
    #[inline]
    fn gated(
        &self,
        e: &CeEntry,
        types_any: u16,
        ctl: u8,
        gate: Option<&pf::Filter>,
        last: impl Fn(&ChEntry, usize) -> bool,
    ) -> i32 {
        let Some(g) = gate.filter(|_| !gx_state::mutant::on("static-gate-filter-ignored")) else {
            return self.count_if(types_any, 1, ctl, last);
        };
        let cx = super::Cx {
            f: self.f,
            entries: self.entries(),
            prog: self.prog,
            words: self.words,
            stride: self.stride,
            chosen: &self.chosen_memo,
        };
        // The gate filter names the controller (`gx-compile::statics::gate`).
        let rel = if gx_state::mutant::on("static-gate-counts-only-yours") {
            1
        } else if gx_state::mutant::on("static-gate-counts-only-opponents") {
            2
        } else {
            0
        };
        self.count_if(types_any, rel, ctl, |w, si| {
            cx.program_filter(g, e, w, ctl, si) && last(w, si)
        })
    }

    /// [`Self::count`] with `pass` deciding each typed candidate (the tests a
    /// count makes past its type mask, [`Extra`], CR 611.3a). Every call site
    /// instantiates one closure, so a plain count pays no test for them.
    fn count_if(
        &self,
        types_any: u16,
        rel: u8,
        ctl: u8,
        pass: impl Fn(&ChEntry, usize) -> bool,
    ) -> i32 {
        let mut n = 0i32;
        let bf = zone::segment(
            self.f.order,
            self.f.zones,
            self.f.index,
            zone::battlefield(self.f.n),
        );
        for &si in bf {
            let si = usize::from(si);
            // Engine point (CR 702.26b): wrong, a phased-out permanent counts.
            if self
                .f
                .slots
                .get(si)
                .is_none_or(|s| s.status & status::PHASED_OUT != 0 && !counts_phased_point())
            {
                continue;
            }
            let Some(w) = self.entry(si) else {
                continue;
            };
            let s = sig_of(&w);
            if field(s, sig::ZONE, 8) as u8 != zone_bit::BATTLEFIELD {
                continue;
            }
            if types_any != 0 && field(s, sig::TYPES, 16) as u16 & types_any == 0 {
                continue;
            }
            let ok = match rel {
                1 => w.controller() == ctl,
                2 => w.controller() != ctl,
                _ => true,
            };
            if ok && pass(&w, si) {
                n += 1;
            }
        }
        n
    }

    /// Counts the cards in graveyards matching `types_any` (0 any, any of its
    /// bits, CR 205.2a), owner relation `rel` (0 any, 1 `ctl`'s, 2 another
    /// seat's) and `subtype` (0 none) (CR 604.3, 613.4a). Only the graveyard
    /// segments are walked. A card its owner no longer has in the game is not
    /// counted, whatever the segment still holds (CR 800.4a).
    pub(super) fn count_yards(&self, types_any: u16, rel: u8, ctl: u8, subtype: u16) -> i32 {
        let prog = self.prog;
        self.count_yards_if(types_any, rel, ctl, |w, _| {
            subtype == 0 || has_subtype(prog, w, subtype)
        })
    }

    /// Whether the `YARD_AT_LEAST` condition (or the types or hand gate that
    /// shares it, below) holds for its controller `ctl`: at least `n` cards of
    /// the condition's type mask (`0`: any card) in `ctl`'s own graveyard ("your graveyard", CR 611.3a,
    /// 404.1), counted over the graveyard segments as the walk stands.
    #[cold]
    #[inline(never)]
    pub(super) fn yard_holds(&self, q: &super::compound::Ask<'_>, ctl: u8) -> bool {
        use crate::ce::part::static_cond;
        let (mask, n) = q.arg;
        match q.code {
            static_cond::YARD_TYPES_AT_LEAST => return self.yard_types_holds(n, ctl),
            static_cond::HAND_AT_LEAST => return self.hand_holds(n, ctl),
            static_cond::YARD_SUBTYPE_AT_LEAST => return self.yard_subtype_holds(q.arg, ctl),
            _ => {}
        }
        // Engine points: every seat's graveyard counts, not only the
        // controller's own (CR 404.1); a card of any type counts (CR 205.2a).
        let rel = if gx_state::mutant::on("static-yard-count-any-owner") {
            0
        } else {
            1
        };
        let mask = if gx_state::mutant::on("static-yard-count-any-type") {
            0
        } else {
            mask
        };
        self.count_yards(mask, rel, ctl, 0) >= i32::from(n)
    }

    /// Whether the `YARD_TYPES_AT_LEAST` condition holds for its
    /// controller `ctl`: the cards in `ctl`'s own graveyard have at least `n`
    /// different card types among them (CR 611.3a, 205.2a, 404.1, 709.4), the
    /// types folded as a resolving `COUNT_DISTINCT` folds them
    /// ([`sig::type_bits`]).
    #[cold]
    #[inline(never)]
    fn yard_types_holds(&self, n: u8, ctl: u8) -> bool {
        // Engine point: counts the cards, not the types among them.
        if gx_state::mutant::on("card-types-counts-cards") {
            return self.count_yards(0, 1, ctl, 0) >= i32::from(n);
        }
        self.yard_card_types(0, 1, ctl) >= i32::from(n)
    }

    /// The number of different card types among the graveyard cards matching
    /// `types_any` and owner relation `rel` (CR 205.2a, 404.1, 604.3), the types
    /// folded as a resolving `COUNT_DISTINCT` folds them ([`sig::type_bits`]).
    fn yard_card_types(&self, types_any: u16, rel: u8, ctl: u8) -> i32 {
        // Engine point: counts the cards, not the types among them.
        if gx_state::mutant::on("cda-distinct-types-counts-cards") {
            return self.count_yards(types_any, rel, ctl, 0);
        }
        let types = core::cell::Cell::new(0u32);
        self.count_yards_if(types_any, rel, ctl, |w, _| {
            types.set(types.get() | sig::type_bits(sig_of(w)));
            false
        });
        types.get().count_ones() as i32
    }

    /// Whether the `HAND_AT_LEAST` condition holds for its
    /// controller `ctl`: at least `n` cards in `ctl`'s hand (CR 611.3a, 402.1).
    #[cold]
    #[inline(never)]
    fn hand_holds(&self, n: u8, ctl: u8) -> bool {
        let have = zone::header_of(self.f.index, zone::hand(usize::from(ctl)))
            .and_then(|h| self.f.zones.get(h))
            .map_or(0, |z| i32::from(z.len));
        have >= i32::from(n)
    }

    /// Whether the `DEVOTION_AT_LEAST` condition holds for its
    /// controller `ctl`: the mana symbols of the colours of the condition's mask
    /// among the mana costs of the permanents `ctl` controls, phased in, are at
    /// least `n` (CR 611.3a, 700.5). The copy and control layers have been
    /// applied, and no later layer moves a mana cost (CR 700.5a, 707.2).
    #[cold]
    #[inline(never)]
    pub(super) fn devotion_holds(&self, q: &super::compound::Ask<'_>, ctl: u8) -> bool {
        let (mask, n) = q.arg;
        // Engine point: the source's own mana cost does not count.
        let but_own = gx_state::mutant::on("static-devotion-skips-its-source");
        let mut have = 0u32;
        for &si in zone::segment(
            self.f.order,
            self.f.zones,
            self.f.index,
            zone::battlefield(self.f.n),
        ) {
            let si = usize::from(si);
            if self
                .f
                .slots
                .get(si)
                .is_none_or(|s| s.status & status::PHASED_OUT != 0)
                || but_own && si == q.e.src as u16 as usize
            {
                continue;
            }
            if let Some(w) = self.entry(si)
                && w.controller() == ctl
            {
                have += crate::chars::devotion::symbols(self.prog, self.f, &w, si, mask as u8);
            }
        }
        have >= u32::from(n)
    }

    /// [`Self::count_yards`] with `pass` deciding each typed candidate.
    pub(in crate::chars) fn count_yards_if(
        &self,
        types_any: u16,
        rel: u8,
        ctl: u8,
        mut pass: impl FnMut(&ChEntry, usize) -> bool,
    ) -> i32 {
        let mut n = 0i32;
        for seat in 0..self.f.n {
            let gy = zone::graveyard(seat);
            for &si in zone::segment(self.f.order, self.f.zones, self.f.index, gy) {
                let si = usize::from(si);
                let Some(slot) = self.f.slots.get(si) else {
                    continue;
                };
                let owner = slot.owner();
                let ok = match rel {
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
                if pass(&w, si) {
                    n += 1;
                }
            }
        }
        n
    }

    /// Whether seat `ctl` controls a commander it owns in the current layer
    /// walk (CR 611.3a, 613.1b, 903.3, 702.26b): a phased-in battlefield slot
    /// whose walked controller and owner are `ctl`, with a commander marker
    /// and neither a token nor a copy.
    #[cold]
    #[inline(never)]
    pub(super) fn count_over(
        &self,
        types_any: u16,
        rel: u8,
        ctl: u8,
        subtype: u16,
        over: &[trial::Copy],
        win: (usize, usize),
    ) -> i32 {
        let mut n = 0i32;
        let bf = zone::segment(
            self.f.order,
            self.f.zones,
            self.f.index,
            zone::battlefield(self.f.n),
        );
        for &si in bf {
            let si = usize::from(si);
            // A windowed trial counts only its window's slots (#1994).
            if si < win.0 || si >= win.1 {
                continue;
            }
            if self
                .f
                .slots
                .get(si)
                .is_none_or(|s| s.status & status::PHASED_OUT != 0)
            {
                continue;
            }
            let Some(w) = over
                .iter()
                .find(|c| usize::from(c.slot) == si)
                .map(|c| c.entry)
                .or_else(|| self.entry(si))
            else {
                continue;
            };
            let s = sig_of(&w);
            if field(s, sig::ZONE, 8) as u8 != zone_bit::BATTLEFIELD {
                continue;
            }
            if types_any != 0 && field(s, sig::TYPES, 16) as u16 & types_any == 0 {
                continue;
            }
            let ok = match rel {
                1 => w.controller() == ctl,
                2 => w.controller() != ctl,
                _ => true,
            };
            if ok && (subtype == 0 || has_subtype(self.prog, &w, subtype)) {
                n += 1;
            }
        }
        n
    }

    /// [`Self::cond_holds`] against the walk a provider's trial application
    /// would leave (CR 613.8a): only the card-type count changes.
    #[cold]
    fn pt_count(&self, p: &Part, ctl: u8, e: &CeEntry) -> i32 {
        if gx_prog::count::of_chosen_player(p.arg, p.ext) {
            return self.chosen_players_count(p, ctl, e);
        }
        if p.arg & COUNT_CMDR_MV != 0 {
            if amount_of(p.arg) != 0 {
                return self.amount(p.arg, ctl, e);
            }
            return self.commander_count(ctl, p.arg);
        }
        if p.arg & COUNT_HAND != 0 {
            return self.hand_count(p.arg, ctl, e);
        }
        let types_any = p.arg as u16;
        let rel = ((p.arg >> 16) & 3) as u8;
        let (rel, ctl) = if rel == 3 {
            let Some(h) = self.host_controller(e) else {
                return 0;
            };
            (1, h)
        } else {
            (rel, ctl)
        };
        if let Some(n) = self.distinct_values(p, types_any, (rel, ctl), e) {
            return n;
        }
        let subtype = (p.arg >> 32) as u16;
        let extra = Extra::of(p.arg, p.ext, self.f, e);
        let prog = self.prog;
        // Engine point: a counted P/T part with extra tests (other, untapped,
        // supertype, keyword, negated types) drops its subtype filter
        // (CR 205.3m, 611.3a, 613.4).
        let check_sub = subtype != 0 && !gx_state::mutant::on("pt-count-extra-drops-subtype");
        let mut n = if p.arg & COUNT_YARD != 0 {
            0
        } else {
            match &extra {
                None if e.layer >= layer::L7A => self.count_plain(types_any, rel, ctl, subtype),
                None => self.count(types_any, rel, ctl, subtype),
                Some(x) => self.count_if(types_any, rel, ctl, |w, o| {
                    x.passes(self, w, o) && (!check_sub || has_subtype(prog, w, subtype))
                }),
            }
        };
        if p.arg & COUNT_YARDS != 0 {
            n += match &extra {
                None => self.count_yards(types_any, rel, ctl, subtype),
                Some(x) => self.count_yards_if(types_any, rel, ctl, |w, o| {
                    x.passes(self, w, o) && (!check_sub || has_subtype(prog, w, subtype))
                }),
            };
        }
        n
    }

    /// The count of [`COUNT_CHOSEN_PLAYER`]: the rest of the word as the chosen player would count
    /// it (CR 607.2d, 604.3). No player chosen, or one who left, has nothing (CR 800.4a).
    #[cold]
    #[inline(never)]
    fn chosen_players_count(&self, p: &Part, ctl: u8, e: &CeEntry) -> i32 {
        let seat = if crate::chars::chosen::wrong_seat() {
            Some(ctl)
        } else {
            crate::chars::chosen::seat_of(self.f, e.src)
        };
        let Some(seat) = seat.filter(|&s| self.f.left & derive::seat_bit(usize::from(s)) == 0)
        else {
            return 0;
        };
        let theirs = if p.arg & COUNT_HAND == 0 { REL_YOU } else { 0 };
        let rest = Part {
            arg: p.arg & !(0x3F << COUNT_DISTINCT_SHIFT) | theirs,
            ext: p.ext & !EXT_DISTINCT_TYPES,
            ..*p
        };
        self.pt_count(&rest, seat, e)
    }

    /// The count of a part that counts different values, mana symbols or a
    /// greatest mana value rather than objects, or `None` for any other part
    /// (CR 201.2, 202.3, 205.2a, 305.6, 604.3, 700.5).
    fn distinct_values(
        &self,
        p: &Part,
        types_any: u16,
        (rel, ctl): (u8, u8),
        e: &CeEntry,
    ) -> Option<i32> {
        if p.ext & EXT_DISTINCT_TYPES == 0 || p.arg & (COUNT_HAND | COUNT_CMDR_MV) != 0 {
            return None;
        }
        if distinct_yard_types(p) {
            return Some(self.yard_card_types(types_any, rel, ctl));
        }
        let mode = (p.arg >> COUNT_DISTINCT_SHIFT) & 0x3F;
        let arg = p.arg & !(0x3F << COUNT_DISTINCT_SHIFT);
        let subtype = (p.arg >> 32) as u16;
        match mode {
            DISTINCT_LAND_TYPES | DISTINCT_COLOURS if p.arg & COUNT_YARDS == 0 => {
                Some(self.field_distinct(mode, arg, (p.ext, subtype), (rel, ctl), e))
            }
            DISTINCT_NAMES if p.arg & COUNT_YARDS == 0 => {
                Some(self.field_distinct_names(arg, (p.ext, subtype), (rel, ctl), e))
            }
            AGG_MAX_MV => Some(self.agg_max_mv(arg, (p.ext, subtype), (rel, ctl), e)),
            m if m & AGG_MANA_SYMBOLS_BIT != 0 => {
                Some(self.agg_mana_symbols((m & 0x1F) as u8, arg, (p.ext, subtype), (rel, ctl), e))
            }
            mode => self.filtered_count(mode, arg, (p.ext, subtype), (rel, ctl), e),
        }
    }

    /// The number of different basic land types (`what` [`DISTINCT_LAND_TYPES`],
    /// CR 305.6: one land has several) or colours ([`DISTINCT_COLOURS`], CR
    /// 105.2: colourless is none) among the battlefield permanents the count
    /// word `arg` and `ext` pick out, as the walk stands (layers 4 and 5 are
    /// done in layer 7, CR 613.1d, 613.1e).
    #[cold]
    #[inline(never)]
    fn field_distinct(
        &self,
        what: u64,
        arg: u64,
        (ext, subtype): (u16, u16),
        (rel, ctl): (u8, u8),
        e: &CeEntry,
    ) -> i32 {
        let extra = Extra::of(arg, ext, self.f, e);
        let prog = self.prog;
        let basics = prog.basic_land_subtypes();
        let mask = core::cell::Cell::new(0u32);
        let every =
            gx_state::mutant::on("static-distinct-counts-permanents") || distinct_counts_objects();
        // Engine point: counts every player's permanents (CR 613.4c).
        let rel = if gx_state::mutant::on("static-distinct-ignores-controller") {
            0
        } else {
            rel
        };
        // Engine point: one basic land type per land (CR 305.6).
        let first = gx_state::mutant::on("static-distinct-one-type-per-land");
        let n = self.count_if(arg as u16, rel, ctl, |w, o| {
            if extra.as_ref().is_some_and(|x| !x.passes(self, w, o))
                || !(subtype == 0 || has_subtype(prog, w, subtype))
            {
                return false;
            }
            let bits = if what == DISTINCT_LAND_TYPES {
                basics
                    .iter()
                    .enumerate()
                    .filter(|&(_, &id)| has_subtype(prog, w, id))
                    .take(if first { 1 } else { 5 })
                    .fold(0u32, |m, (k, _)| m | 1 << k)
            } else {
                field(sig_of(w), sig::COLOURS, 8) as u32 & 0x1F
            };
            mask.set(mask.get() | bits);
            every
        });
        if every {
            n
        } else {
            mask.get().count_ones() as i32
        }
    }

    /// The counters of kind `id`, or of every kind, on `e`'s source (CR 122.1, 604.3), 0 when it
    /// is gone: "for each charge counter on it". The slot's counters change
    /// through `facet::COUNTERS`, which re-walks a counted entry.
    #[cold]
    fn source_counters(&self, id: u8, e: &CeEntry) -> i32 {
        let mut src = self.f.resolve(e.src);
        // Mutant: the counters of the object the source is attached to.
        if gx_state::mutant::on("count-counters-of-host") {
            src = src
                .and_then(|s| self.f.slots.get(s))
                .and_then(|x| self.f.resolve(x.attached));
        }
        src.map_or(0, |s| self.counters_on(id, s))
    }

    /// The counters of kind `id`, or of every kind, on slot `si` (CR 122.1).
    fn counters_on(&self, id: u8, si: usize) -> i32 {
        self.f.slots.get(si).map_or(0, |s| match id {
                gx_prog::filter::atom::ANY_COUNTER
                    // Engine point (CR 122.1): wrong, "each counter" is each +1/+1 counter.
                    if gx_state::mutant::on("count-every-counter-plus-one-only") =>
                {
                    counter::counters_of(self.f, s, counter::PLUS_ONE) as i32
                }
                gx_prog::filter::atom::ANY_COUNTER => {
                    counter::counters_total(self.f.counter_spill, s) as i32
                }
                _ => counter::counters_of(self.f, s, id) as i32,
            })
    }

    /// The walked controller of the object `e`'s source is attached to
    /// (CR 301.5f, 303.4m), or `None` while there is none: the "you" of a
    /// counted hand on an Aura is its host's controller's (CR 613.1b).
    fn host_controller(&self, e: &CeEntry) -> Option<u8> {
        let src = e.src as u16 as usize;
        let host = self
            .f
            .slots
            .get(src)
            .and_then(|x| self.f.resolve(x.attached))?;
        self.entry(host).map(|w| w.controller())
    }

    /// The commander amount `arg` names: the casts ([`COUNT_CMDR_CASTS`]) or
    /// the mana value ([`COUNT_CMDR_MV_SUM`] adds them).
    fn commander_count(&self, ctl: u8, arg: u64) -> i32 {
        if arg & COUNT_CMDR_CASTS != 0 {
            return self.casts_or_tally(ctl, arg);
        }
        self.commander_mv(ctl, arg & COUNT_CMDR_MV_SUM != 0)
    }

    /// The times `ctl` cast a commander from the command zone this game (CR
    /// 903.8, 601.2i, 613.4c): the seat record's count, both commanders added,
    /// so a cast counts from the moment it is committed. A seat that is not
    /// there reads 0.
    pub(super) fn commander_casts(&self, ctl: u8) -> i32 {
        let casts = self.f.seats.get(usize::from(ctl));
        casts.map_or(0, |s| {
            // Engine point `commander-casts-first-only` (wrong, CR 702.124): a
            // player with two commanders counts the first one's casts alone.
            if gx_state::mutant::on("commander-casts-first-only") {
                return i32::from(gx_state::event::emit::commander::casts(s, 0));
            }
            gx_state::event::emit::commander::total_casts(s) as i32
        })
    }

    /// The greatest mana value among `ctl`'s commanders, wherever they are
    /// (CR 202.3, 613.4c, 903.3, 903.3e: an effect that reads a characteristic
    /// of "your commander" finds the card in every zone, the stack, hand and
    /// library included), or the total under `sum` (the [`COUNT_CMDR_MV_SUM`]
    /// mutation only). The seat record's `cmd_card` ids name the cards, and
    /// each is matched to its slot by owner, commander marker and card id, so
    /// the walk reads no battlefield slot's committed entry. The value is the
    /// face's printed one: an announced X of a commander spell on the stack
    /// (CR 202.3e) is not added.
    ///
    /// The zone is not read on purpose. A commander being cast is on the
    /// stack when its cost is fixed (CR 601.2a, 601.2f); were it uncounted
    /// there, a pump of this amount would shrink for the length of the cast
    /// and a cost that reads the pumped creature would rise between the
    /// priority list and the payment.
    fn commander_mv(&self, ctl: u8, sum: bool) -> i32 {
        use core::mem::offset_of;
        use gx_state::store::d13_multiplayer::SeatCmdr;
        const CARD: usize = offset_of!(SeatCmdr, cmd_card_0);
        let Some(seat) = self.f.seats.get(usize::from(ctl)) else {
            return 0;
        };
        let mut total = 0i32;
        for k in 0..2 {
            let at = CARD + 2 * k;
            let Some(b) = seat.commander.get(at..at + 2) else {
                continue;
            };
            let Ok(bytes) = <[u8; 2]>::try_from(b) else {
                continue;
            };
            let id = u16::from_le_bytes(bytes);
            if id == 0 {
                continue;
            }
            let found = self.f.slots.iter().find(|s| {
                s.owner() == ctl
                    && s.card == id
                    && gx_state::event::emit::commander::index_of(s.cmdr) == Some(k)
                    && s.status & (status::PHASED_OUT | status::TOKEN | status::COPY) == 0
            });
            let Some(slot) = found else {
                continue;
            };
            if gx_state::mutant::on("commander-mv-hidden-zones-unread")
                && (slot.zone == zone::hand(usize::from(ctl))
                    || slot.zone == zone::library(usize::from(ctl)))
            {
                continue;
            }
            let mv = i32::from(self.prog.face(slot.card, slot.face).mana_value);
            if sum {
                total += mv;
            } else {
                total = total.max(mv);
            }
        }
        total
    }

    /// Computed `(dp, dt)` for a counted P/T part (`Op::ModPtCount` or
    /// `Op::SetPtCount`).
    pub(in crate::chars) fn pt_count_delta(&self, p: &Part, ctl: u8, e: &CeEntry) -> (i16, i16) {
        Self::pt_scaled(p, self.pt_number(p, ctl, e))
    }

    /// [`Self::pt_count_delta`] for the changed object `it`, `shared` the one for them all: its own
    /// where the part's amount is one for each object ([`amount_each`], CR 613.4c).
    pub(in crate::chars) fn pt_count_delta_of(
        &self,
        p: &Part,
        it: usize,
        shared: Option<(i16, i16)>,
    ) -> Option<(i16, i16)> {
        if shared.is_some() && amount_each(p.arg) {
            // Engine point (wrong): each object's own number is not worked out.
            if !gx_state::mutant::on("size-of-each-read-once") {
                return Some(Self::pt_scaled(p, self.amount_of_it(p.arg, it)));
            }
        }
        shared
    }

    /// The number a counted P/T part multiplies.
    fn pt_number(&self, p: &Part, ctl: u8, e: &CeEntry) -> i32 {
        if p.ext & EXT_FLAGS != 0 && p.ext & EXT_COUNTERS != 0 {
            self.source_counters(p.arg as u8, e)
        } else if p.ext & EXT_FORM != 0 {
            let arg = p.arg & !(u64::MAX << COUNT_TYPES_NOT_SHIFT);
            let ext = p.ext & !EXT_FORM;
            // Engine point (wrong): the count is not divided.
            let n = self.pt_count(&Part { arg, ext, ..*p }, ctl, e);
            if gx_state::mutant::on("size-count-not-divided") {
                n
            } else {
                gx_prog::count::formed(p.arg, n)
            }
        } else {
            self.pt_count(p, ctl, e)
        }
    }

    /// `n` times the multipliers of a counted P/T part.
    fn pt_scaled(p: &Part, n: i32) -> (i16, i16) {
        // CR 107.1b: a bonus by a number below 0 is by 0 ("-X/-X, where X is your life total"); a
        // size set to one is that number. Engine point (wrong): such a bonus is applied as it is.
        let n = if p.op == Op::SetPtCount || gx_state::mutant::on("negative-bonus-not-zero") {
            n
        } else {
            n.max(0)
        };
        let (sp, st) = if matches!(p.op, Op::ModPtCount | Op::SetPtCount) {
            gx_prog::count::unpack_scale(gx_prog::count::scale_word(p.arg, p.ext), p.p, p.t)
        } else {
            (p.p, p.t)
        };
        let clamp = |v: i32| v.clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16;
        (
            clamp(i32::from(sp).saturating_mul(n)),
            clamp(i32::from(st).saturating_mul(n)),
        )
    }

    /// Dynamic counted P/T (`Op::ModPtCount` in 7c, `Op::SetPtCount` in 7a):
    /// multiplies `(p.p, p.t)` by [`Self::pt_count`] and adds to (7c) or sets
    /// (7a) every member in `mem`.
    #[cold]
    #[inline(never)]
    pub(in crate::chars) fn apply_mod_pt_count(
        &mut self,
        p: &Part,
        mem: &[u32],
        ctl: u8,
        e: &CeEntry,
    ) {
        let (dp, dt) = self.pt_count_delta(p, ctl, e);
        let set = p.op == Op::SetPtCount;
        let (sp, st) =
            gx_prog::count::unpack_scale(gx_prog::count::scale_word(p.arg, p.ext), p.p, p.t);
        // Engine point (CR 604.3): wrong, a counted-size CDA applies only on
        // the battlefield, leaving the card's printed `*` as 0 elsewhere.
        let bf_only = e.flags & crate::ce::flag::CDA != 0
            && gx_state::mutant::on("cda-count-battlefield-only-zone");
        let each = amount_each(p.arg);
        for o in derive::members(mem) {
            // No later object reads the size an earlier one got here (CR 613.4c).
            let (dp, dt) = if each {
                self.pt_count_delta_of(p, o, Some((dp, dt)))
                    .unwrap_or((dp, dt))
            } else {
                (dp, dt)
            };
            if let Some(x) = self.walk.get_mut(o) {
                if bf_only && field(sig_of(x), sig::ZONE, 8) as u8 != zone_bit::BATTLEFIELD {
                    continue;
                }
                if set {
                    if sp != 0 {
                        x.power = dp;
                    }
                    if st != 0 {
                        x.toughness = dt;
                    }
                } else {
                    x.power = x.power.saturating_add(dp);
                    x.toughness = x.toughness.saturating_add(dt);
                }
            }
        }
    }
}

/// Whether a counted part reads the different card types among graveyard cards
/// ([`EXT_DISTINCT_TYPES`] under [`COUNT_YARD`] with mode 0; CR 205.2a, 604.3).
fn distinct_yard_types(p: &Part) -> bool {
    p.arg & COUNT_YARD != 0
        && (p.arg >> COUNT_DISTINCT_SHIFT) & 0x3F == 0
        && p.ext & (EXT_FLAGS | EXT_DISTINCT_TYPES) == EXT_DISTINCT_TYPES
}

/// Engine point (CR 702.26b): wrong, a static's count of the permanents a
/// seat controls counts a phased-out one. Debug builds only.
#[cold]
fn counts_phased_point() -> bool {
    gx_state::mutant::on("static-count-sees-phased-out")
}

/// Engine point (CR 201.2, 305.6, 604.3): wrong, distinct-value CDA counts
/// count every matching object instead of distinct values.
#[cold]
pub(super) fn distinct_counts_objects() -> bool {
    gx_state::mutant::on("cda-distinct-counts-objects")
}
