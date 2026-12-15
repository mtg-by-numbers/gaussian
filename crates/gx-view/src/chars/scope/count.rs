//! `gx-view::chars::scope::count`: the readers of a counted P/T part
//! (`Op::ModPtCount`, `Op::SetPtCount`; CR 604.3, 613.4a, 613.4c).
//!
//! The count is `arg`'s type mask, relation and subtype over the battlefield
//! segment or the graveyard segments, plus the tests past them ([`Extra`]: a
//! skipped "other" object, untapped objects, one keyword, the card types a
//! counted object must have none of, and the hand of its host's controller;
//! 611.3a, 109.2, 110.5, 702, 205.2, 301.5f). The plain count's loop carries
//! no test for them: `count_if` and `count_yards_if` take the test as a
//! closure, so a count with none of those bits instantiates the four tests it
//! had.
//!
//! Design: [06-layers.md](../../../../../docs/hld/06-layers.md); module map row
//! in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use super::trial;
use crate::ce::part::{
    COUNT_CMDR_CASTS, COUNT_CMDR_MV, COUNT_CMDR_MV_SUM, COUNT_HAND, COUNT_HAND_HOST,
    COUNT_KEYWORD_SHIFT, COUNT_OTHER_ATTACHED, COUNT_OTHER_SOURCE, COUNT_TYPES_NOT_SHIFT,
    COUNT_UNTAPPED, COUNT_YARD, COUNT_YARDS, Op, Part, layer, zone_bit,
};
use crate::chars::{ChEntry, Walk, field, has_subtype, keyword, sig, sig_of};
use crate::derive;
use crate::derive::Facts;
use crate::sba_cand::counter;
use gx_prog::count::{
    EXT_ATTACHED_SOURCE, EXT_COLOURS, EXT_COLOURS_SHIFT, EXT_COUNTERS, EXT_DISTINCT_TYPES,
    EXT_FLAGS, EXT_SUPERTYPES, EXT_TOKEN,
};
use gx_prog::filter as pf;
use gx_state::store::d06_layers::CeEntry;
use gx_state::zone;
use gx_state::zone::status;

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
        let Some(g) = gate.filter(|_| !gx_state::mutant::on("static-gate-filter-ignored")) else {
            return self.count(types_any, 1, ctl, 0);
        };
        let cx = super::Cx {
            f: self.f,
            entries: super::entries::Entries::Walk(self.walk),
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
            cx.program_filter(g, e, w, ctl, si)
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
            let Some(slot) = self.f.slots.get(si) else {
                continue;
            };
            if slot.status & status::PHASED_OUT != 0 {
                continue;
            }
            let Some(w) = self.walk.get(si) else {
                continue;
            };
            let s = sig_of(w);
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
            if ok && pass(w, si) {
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
    /// shares it, below) of entry `e` holds for its controller `ctl`: at least `n` cards of the condition's type mask (`0`:
    /// any card) in `ctl`'s own graveyard ("your graveyard", CR 611.3a,
    /// 404.1), counted over the graveyard segments as the walk stands. A
    /// source slot that is gone holds nothing.
    #[cold]
    #[inline(never)]
    pub(super) fn yard_holds(&self, e: &CeEntry, ctl: u8) -> bool {
        use crate::ce::part::static_cond;
        match e.reserve as u8 {
            static_cond::YARD_TYPES_AT_LEAST => return self.yard_types_holds(e, ctl),
            static_cond::HAND_AT_LEAST => return self.hand_holds(e, ctl),
            _ => {}
        }
        let Some(slot) = self.f.slots.get(e.src as u16 as usize) else {
            return false;
        };
        let (card, face) = crate::ce::statics::entry_face(self.f, self.prog, slot, e);
        let (mask, n) = crate::ce::cond::arg(self.prog, card, face, (e.reserve >> 8) as u8);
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

    /// Whether the `YARD_TYPES_AT_LEAST` condition of entry `e` holds for its
    /// controller `ctl`: the cards in `ctl`'s own graveyard have at least `n`
    /// different card types among them (CR 611.3a, 205.2a, 404.1, 709.4), the
    /// types folded as a resolving `COUNT_DISTINCT` folds them
    /// ([`sig::type_bits`]). A source slot that is gone holds nothing.
    #[cold]
    #[inline(never)]
    fn yard_types_holds(&self, e: &CeEntry, ctl: u8) -> bool {
        let Some(slot) = self.f.slots.get(e.src as u16 as usize) else {
            return false;
        };
        let (card, face) = crate::ce::statics::entry_face(self.f, self.prog, slot, e);
        let (_, n) = crate::ce::cond::arg(self.prog, card, face, (e.reserve >> 8) as u8);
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

    /// Whether the `HAND_AT_LEAST` condition of entry `e` holds for its
    /// controller `ctl`: at least `n` cards in `ctl`'s hand (CR 611.3a, 402.1).
    /// A source slot that is gone holds nothing.
    #[cold]
    #[inline(never)]
    fn hand_holds(&self, e: &CeEntry, ctl: u8) -> bool {
        let Some(slot) = self.f.slots.get(e.src as u16 as usize) else {
            return false;
        };
        let (card, face) = crate::ce::statics::entry_face(self.f, self.prog, slot, e);
        let (_, n) = crate::ce::cond::arg(self.prog, card, face, (e.reserve >> 8) as u8);
        let have = zone::header_of(self.f.index, zone::hand(usize::from(ctl)))
            .and_then(|h| self.f.zones.get(h))
            .map_or(0, |z| i32::from(z.len));
        have >= i32::from(n)
    }

    /// [`Self::count_yards`] with `pass` deciding each typed candidate.
    fn count_yards_if(
        &self,
        types_any: u16,
        rel: u8,
        ctl: u8,
        pass: impl Fn(&ChEntry, usize) -> bool,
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
                let Some(w) = self.walk.get(si) else {
                    continue;
                };
                let s = sig_of(w);
                if types_any != 0 && field(s, sig::TYPES, 16) as u16 & types_any == 0 {
                    continue;
                }
                if pass(w, si) {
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
            let Some(slot) = self.f.slots.get(si) else {
                continue;
            };
            if slot.status & status::PHASED_OUT != 0 {
                continue;
            }
            let w = match over.iter().find(|c| usize::from(c.slot) == si) {
                Some(c) => &c.entry,
                None => match self.walk.get(si) {
                    Some(w) => w,
                    None => continue,
                },
            };
            let s = sig_of(w);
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
            if ok && (subtype == 0 || has_subtype(self.prog, w, subtype)) {
                n += 1;
            }
        }
        n
    }

    /// [`Self::cond_holds`] against the walk a provider's trial application
    /// would leave (CR 613.8a): only the card-type count changes.
    #[cold]
    fn pt_count(&self, p: &Part, ctl: u8, e: &CeEntry) -> i32 {
        if p.arg & COUNT_CMDR_MV != 0 {
            return self.commander_count(ctl, p.arg);
        }
        if p.arg & COUNT_HAND != 0 {
            // CR 301.5f, 303.4m: an Aura counts its host's controller's hand.
            let ctl = if p.arg & COUNT_HAND_HOST == 0 {
                Some(ctl)
            } else {
                self.host_controller(e)
            };
            let Some(ctl) = ctl else {
                return 0;
            };
            let hand = zone::hand(usize::from(ctl));
            return self.hand_cards(hand);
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
        // CR 205.2a, 604.3: "the number of card types among cards in graveyards".
        if distinct_yard_types(p) {
            return self.yard_card_types(types_any, rel, ctl);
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
                    x.passes(self.f, w, o) && (!check_sub || has_subtype(prog, w, subtype))
                }),
            }
        };
        if p.arg & COUNT_YARDS != 0 {
            n += match &extra {
                None => self.count_yards(types_any, rel, ctl, subtype),
                Some(x) => self.count_yards_if(types_any, rel, ctl, |w, o| {
                    x.passes(self.f, w, o) && (!check_sub || has_subtype(prog, w, subtype))
                }),
            };
        }
        n
    }

    /// The counters of kind `id` on `e`'s source (CR 122.1, 604.3), 0 when it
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
        src.and_then(|s| self.f.slots.get(s))
            .map_or(0, |s| counter::counters_of(self.f, s, id) as i32)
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
        self.walk.get(host).map(ChEntry::controller)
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
        let n = if p.ext & EXT_FLAGS != 0 && p.ext & EXT_COUNTERS != 0 {
            self.source_counters(p.arg as u8, e)
        } else {
            self.pt_count(p, ctl, e)
        };
        let (sp, st) = if p.op == Op::ModPtCount {
            gx_prog::count::unpack_scale(p.ext, p.p, p.t)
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
        for o in derive::members(mem) {
            if let Some(x) = self.walk.get_mut(o) {
                if set {
                    x.power = dp;
                    x.toughness = dt;
                } else {
                    x.power = x.power.saturating_add(dp);
                    x.toughness = x.toughness.saturating_add(dt);
                }
            }
        }
    }
}

/// Whether a counted part reads the different card types among graveyard cards
/// ([`EXT_DISTINCT_TYPES`] under [`COUNT_YARD`]; CR 205.2a, 604.3).
fn distinct_yard_types(p: &Part) -> bool {
    p.arg & COUNT_YARD != 0 && p.ext & (EXT_FLAGS | EXT_DISTINCT_TYPES) == EXT_DISTINCT_TYPES
}

/// The tests a counted P/T part makes past its type mask, relation and subtype
/// (`Op::SetPtCount`'s bits 23..32 and 48..64; CR 110.5, 611.3a, 301.5f,
/// 702, 205.2): a count of "each untapped permanent your opponents control",
/// "each other creature you control with flying" or "each noncreature,
/// nonland card in your graveyard".
#[derive(Clone, Copy, Default)]
struct Extra {
    /// Card types the counted object must have none of (0 none).
    not_types: u16,
    /// The supertypes the counted object must have all of (0 none).
    supers: u8,
    /// Whether the counted object must be untapped (CR 110.5).
    untapped: bool,
    /// A keyword bit index + 1 the counted object must have (0 none).
    keyword: u8,
    /// The one slot the count skips: the effect's source or its host
    /// ([`COUNT_OTHER_SOURCE`], [`COUNT_OTHER_ATTACHED`]).
    skip: Option<usize>,
    /// The colour bits the counted object has any of (0 none; `ext` under
    /// `EXT_FLAGS`, CR 105.2).
    colours: u8,
    /// The counted object must be a token (CR 111.1).
    token: bool,
    /// The counted object must be attached to the effect's source (CR 301.5);
    /// the source's slot, `None` when it is gone.
    attached: Option<Option<usize>>,
}

impl Extra {
    /// The tests `arg` names, or `None` when it names none (the count is the
    /// type mask, the relation and the subtype alone). `e` is the counted
    /// part's own entry, whose source and host the "other" bits name.
    fn of(arg: u64, ext: u16, f: &Facts<'_>, e: &CeEntry) -> Option<Self> {
        let not_types = (arg >> COUNT_TYPES_NOT_SHIFT) as u16;
        let keyword = ((arg >> COUNT_KEYWORD_SHIFT) & 0x3F) as u8;
        let supers = (ext & EXT_SUPERTYPES) as u8;
        let untapped = arg & COUNT_UNTAPPED != 0;
        // CR 611.3a, 109.2: "other" skips the source itself; on an Aura or
        // Equipment (CR 301.5f, 303.4m) it skips the object it is attached to.
        let skip = if arg & COUNT_OTHER_SOURCE != 0 {
            f.resolve(e.src)
        } else if arg & COUNT_OTHER_ATTACHED != 0 {
            f.slots
                .get(e.src as u16 as usize)
                .and_then(|x| f.resolve(x.attached))
        } else {
            None
        };
        let (colours, token, attached) = if ext & EXT_FLAGS != 0 {
            (
                if gx_state::mutant::on("count-colour-test-ignored") {
                    0
                } else {
                    ((ext & EXT_COLOURS) >> EXT_COLOURS_SHIFT) as u8
                },
                ext & EXT_TOKEN != 0,
                (ext & EXT_ATTACHED_SOURCE != 0
                    && !gx_state::mutant::on("count-attached-test-ignored"))
                .then(|| f.resolve(e.src)),
            )
        } else {
            (0, false, None)
        };
        let any = not_types != 0
            || supers != 0
            || keyword != 0
            || untapped
            || skip.is_some()
            || colours != 0
            || token
            || attached.is_some();
        any.then_some(Self {
            not_types,
            supers,
            untapped,
            keyword,
            skip,
            colours,
            token,
            attached,
        })
    }

    /// Whether slot `o`'s walked entry `w` passes these tests (CR 611.3a).
    fn passes(&self, f: &Facts<'_>, w: &ChEntry, o: usize) -> bool {
        if self.skip == Some(o) {
            return false;
        }
        let s = sig_of(w);
        // The walked colours: layer 5 is done when a layer-7 count reads them
        // (CR 613.1e), and a face-down permanent has none (CR 708.2).
        if self.colours != 0 && field(s, sig::COLOURS, 8) as u8 & self.colours == 0 {
            return false;
        }
        if self.token && field(s, sig::STATUS, 16) & (1 << pf::status::TOKEN) == 0 {
            return false;
        }
        if let Some(src) = self.attached
            && (src.is_none() || f.slots.get(o).and_then(|x| f.resolve(x.attached)) != src)
        {
            return false;
        }
        if self.not_types != 0 && field(s, sig::TYPES, 16) as u16 & self.not_types != 0 {
            return false;
        }
        if self.supers != 0 && field(s, sig::SUPER, 8) as u8 & self.supers != self.supers {
            return false;
        }
        // CR 110.5: the signature's status field, bit 0 a tapped permanent.
        if self.untapped && field(s, sig::STATUS, 16) & (1 << pf::status::TAPPED) != 0 {
            return false;
        }
        self.keyword == 0 || keyword::has(w, 1u64 << (self.keyword - 1))
    }
}
