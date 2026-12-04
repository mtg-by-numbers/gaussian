//! A static's scope in the layer walk (CR 611.3a): whom an entry's part
//! reaches, decided each refresh as the layers stand (CR 613.6).
//!
//! The five tests of `ce::part::Filter` (the source only, the attached
//! object, card types, the controller relation, "other") come first. A part
//! whose scope needs more (a subtype, a colour, a keyword, a supertype, a
//! negation, a second type) also carries a program filter, tested against
//! the same `chars` entry the walk holds (06 "Static scopes").
//!
//! Cost: with no filtered static `members` never asks the program for a
//! filter and `scoped` gets `None`, so a slot costs what it did. With one: a
//! program lookup per entry per walk, then one filter test per slot in R (at
//! most four clause compares; a subtype atom adds one program lookup).

use super::dep::trial;
use super::{ChEntry, ID, Walk, ch_flag, effect_controller, field, has_subtype, sig, sig_of};
use crate::ce::part::{
    COUNT_CMDR_MV, COUNT_CMDR_MV_SUM, COUNT_HAND, COUNT_YARD, COUNT_YARDS, Op, Part, Rel, zone_bit,
};
use crate::ce::{self, NO_RECORD};
use crate::derive::{self, DeriveError, Facts, Program};
use gx_prog::filter::{self as pf, FilterCx};
use gx_state::event::emit::ce_scope;
use gx_state::store::ObjRef;
use gx_state::store::d06_layers::CeEntry;
use gx_state::zone;
use gx_state::zone::status;

/// What a scope test reads beside the entry and the candidate: the facts,
/// the program, the slot-set geometry and the per-walk chosen-marks memo.
/// [`Walk`] holds these fields; `seed` builds one over the committed entries
/// so it can test a counted size's scope before the walk runs (a slot outside
/// R has no changed input, so its committed entry is what a fresh walk gives
/// it).
pub(super) struct Cx<'a, 'f> {
    pub f: &'a Facts<'f>,
    pub prog: &'a dyn Program,
    pub words: usize,
    pub stride: usize,
    pub chosen: &'a core::cell::Cell<Option<(u32, super::chosen::Marks)>>,
}

impl Cx<'_, '_> {
    /// Whether slot `o`, with working characteristics `entry`, passes `e`'s
    /// scope (611.2c locked, 611.3a filter); `you` is the effect's controller,
    /// taken before the entry applies (F3). `pf` is the part's program filter,
    /// tested after the five tests.
    pub(super) fn scope_ok(
        &self,
        e: &CeEntry,
        p: &Part,
        pf: Option<&pf::Filter>,
        you: u8,
        entry: &ChEntry,
        o: usize,
    ) -> bool {
        let (f, words, stride) = (self.f, self.words, self.stride);
        if let Some(set) = ce_scope::set(e.scope) {
            return derive::has(
                f.locked
                    .get(set * stride..set * stride + words)
                    .unwrap_or(&[]),
                o,
            );
        }
        if e.scope != ce_scope::NONE {
            return f.resolve(e.scope) == Some(o);
        }
        let src = e.src as u16 as usize;
        let fl = &p.filter;
        // "Enchanted" or "equipped": the object the source is attached to
        // now (CR 301.5f, 303.4m); the link is read each walk, so a move of
        // the attachment re-walks both hosts (emit dirties them). An open
        // host filter stops here (phased-out hosts still skipped, 702.26b);
        // any host type, controller or program filter falls through to the
        // walked host tests below (CR 613.6).
        if fl.attached {
            let linked = f.resolve(e.src).is_some()
                && f.slots.get(src).and_then(|x| f.resolve(x.attached)) == Some(o);
            if !linked {
                return false;
            }
            if fl.types_any == 0 && fl.ctl == Rel::Any && pf.is_none() {
                return f
                    .slots
                    .get(o)
                    .is_some_and(|x| x.status & status::PHASED_OUT == 0);
            }
        } else if fl.self_only || p.cda {
            return o == src && f.resolve(e.src).is_some();
        }
        let s = sig_of(entry);
        let phased = f
            .slots
            .get(o)
            .is_some_and(|x| x.status & status::PHASED_OUT != 0);
        if field(s, sig::ZONE, 8) as u8 != zone_bit::BATTLEFIELD
            || phased
            || (fl.other && f.resolve(e.src) == Some(o))
        {
            return false;
        }
        if fl.types_any != 0 && field(s, sig::TYPES, 16) as u16 & fl.types_any == 0 {
            return false;
        }
        let ctl = match fl.ctl {
            Rel::Any => true,
            Rel::You => entry.controller() == you,
            Rel::Opponent => entry.controller() != you,
        };
        ctl && pf.is_none_or(|filter| self.program_filter(filter, e, entry, you, o))
    }

    /// Whether slot `o`'s entry `w` passes `e`'s program filter `f`, as
    /// the layers stand (CR 613.6): its signature and its subtypes through
    /// the copy value or a layer-4 change.
    fn program_filter(&self, f: &pf::Filter, e: &CeEntry, w: &ChEntry, you: u8, o: usize) -> bool {
        let facts = self.f;
        let Some(slot) = facts.slots.get(o) else {
            return false;
        };
        let obj = ObjRef {
            slot: o as u16,
            incarnation: slot.incarnation,
        }
        .to_u32();
        let c = super::candidate(self.prog, w, obj, f, Some(slot));
        let mut cx = FilterCx {
            controller: you,
            source: e.src,
            attached: if f.reads_attached() {
                facts
                    .resolve(e.src)
                    .and_then(|si| facts.slots.get(si))
                    .map(|x| x.attached)
                    .filter(|&a| a != 0 && facts.resolve(a).is_some())
                    .unwrap_or(0)
            } else {
                0
            },
            source_card: 0,
            // CR 310.9e: the player who protects the static's source, read
            // only by a filter that asks.
            protector: if f.reads_protector() {
                facts
                    .resolve(e.src)
                    .and_then(|si| facts.slots.get(si))
                    .and_then(|x| gx_state::event::emit::protector_of(x.cmdr))
                    .unwrap_or(pf::NO_PROTECTOR)
            } else {
                pf::NO_PROTECTOR
            },
            ..FilterCx::default()
        };
        // CR 607.2: the source's own choice, which only a chosen-type or
        // chosen-colour atom reads.
        if f.reads_chosen() {
            let m = match self.chosen.get() {
                Some((src, m)) if src == e.src => m,
                _ => {
                    let m = super::chosen::marks(facts, e.src);
                    self.chosen.set(Some((e.src, m)));
                    m
                }
            };
            cx.chosen_type = m.ty;
            cx.chosen_colour = m.col.unwrap_or(pf::NO_CHOSEN_COLOUR);
        }
        pf::test(f, &c, &cx)
    }
}

impl Walk<'_, '_> {
    /// Whether slot `o`, with working characteristics `entry`, passes `e`'s
    /// scope (611.2c locked, 611.3a filter); `you` is the effect's controller,
    /// taken before the entry applies (F3). A phased-out permanent is not on
    /// the battlefield for a battlefield effect (702.26b). `pf` is the part's
    /// program filter, tested after the five tests.
    #[inline]
    pub(super) fn scope_ok(
        &self,
        e: &CeEntry,
        p: &Part,
        pf: Option<&pf::Filter>,
        you: u8,
        entry: &ChEntry,
        o: usize,
    ) -> bool {
        Cx {
            f: self.f,
            prog: self.prog,
            words: self.words,
            stride: self.stride,
            chosen: &self.chosen_memo,
        }
        .scope_ok(e, p, pf, you, entry, o)
    }

    /// Whether `o` passes `e`'s scope in the walk as it stands (611.2c
    /// locked, 611.3a filter); `you` is the effect's controller, taken before
    /// the entry applies (F3).
    #[inline]
    pub(super) fn scoped(
        &self,
        e: &CeEntry,
        p: &Part,
        pf: Option<&pf::Filter>,
        you: u8,
        o: usize,
    ) -> bool {
        let Some(entry) = self.walk.get(o) else {
            return false;
        };
        self.scope_ok(e, p, pf, you, entry, o)
    }

    /// `e`'s members in R, decided for every slot before any slot changes
    /// (613.6, F3): its fixed set once started, else its scope now.
    pub(super) fn members(&self, e: &CeEntry, p: &Part, fixed: Option<usize>, out: &mut [u32]) {
        let w = self.words;
        let stride = self.stride;
        let you = effect_controller(self.f, self.walk, e);
        // One lookup per entry, and only when some static has a filter.
        let pf = (self.pfs && e.record == crate::ce::NO_RECORD)
            .then(|| self.prog.part_filter(e.routine, e.part))
            .flatten();
        let r = self.sets.get(..w).unwrap_or(&[]);
        // A fixed set (613.6) or a locked set (611.2c): its members in R, a
        // word at a time.
        let set = match fixed {
            Some(k) => self.sets.get(k * stride..k * stride + w),
            None => ce_scope::set(e.scope)
                .map(|k| self.f.locked.get(k * stride..k * stride + w).unwrap_or(&[])),
        };
        if let Some(set) = set {
            for ((o, &a), &b) in out.iter_mut().zip(set).zip(r) {
                *o = a & b;
            }
            return;
        }
        if let Some(one) = self.one_object(e, p) {
            if let Some(o) = one.filter(|&o| derive::has(r, o))
                && self.scoped(e, p, pf, you, o)
            {
                derive::put(out, o, true);
            }
            return;
        }
        self.filtered(e, p, (pf, you), r, out);
    }

    /// The one object a scope can reach, when it names one: an ObjRef scope,
    /// the host of an "enchanted" or "equipped" part (CR 301.5f, 303.4m), or
    /// the source of a self-only part or a CDA. `Some(None)` when that object
    /// is gone; `None` for a filtered scope.
    fn one_object(&self, e: &CeEntry, p: &Part) -> Option<Option<usize>> {
        if e.scope != ce_scope::NONE {
            return Some(self.f.resolve(e.scope));
        }
        let fl = &p.filter;
        let src = self.f.resolve(e.src);
        if fl.attached {
            return Some(
                src.and_then(|s| self.f.slots.get(s))
                    .and_then(|x| self.f.resolve(x.attached)),
            );
        }
        (fl.self_only || p.cda).then_some(src)
    }

    /// A filtered scope (CR 611.3a) passes only battlefield objects: the
    /// walked zone is the slot's (layer 0) and no layer moves it, so only R's
    /// battlefield members are tested, a word at a time. Debug builds check
    /// that no slot of R off the battlefield segment would have passed.
    fn filtered(
        &self,
        e: &CeEntry,
        p: &Part,
        (pf, you): (Option<&pf::Filter>, u8),
        r: &[u32],
        out: &mut [u32],
    ) {
        #[cfg(debug_assertions)]
        for o in derive::members(r).filter(|&o| !derive::has(&self.bf, o)) {
            debug_assert!(
                !self.scoped(e, p, pf, you, o),
                "slot {o} passes a filtered scope off the battlefield segment"
            );
        }
        for (k, (&rw, &bw)) in r.iter().zip(self.bf.iter()).enumerate() {
            let mut m = rw & bw;
            while m != 0 {
                let o = 32 * k + m.trailing_zeros() as usize;
                m &= m - 1;
                if self.scoped(e, p, pf, you, o) {
                    derive::put(out, o, true);
                }
            }
        }
    }

    /// Counts the phased-in battlefield permanents in the current layer walk
    /// matching `types_any` (0 any), controller relation `rel` (0 any, 1 `ctl`,
    /// 2 opponent of `ctl`), and `subtype` (0 none) (CR 604.3, 611.3a,
    /// 613.1d, 702.26b). Only the battlefield segment is walked, not every
    /// used slot (06 "Incremental behaviour").
    pub(super) fn count(&self, types_any: u16, rel: u8, ctl: u8, subtype: u16) -> i32 {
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
            if ok && (subtype == 0 || has_subtype(self.prog, w, subtype)) {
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
                if subtype == 0 || has_subtype(self.prog, w, subtype) {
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
    fn controls_commander(&self, ctl: u8) -> bool {
        let bf = zone::segment(
            self.f.order,
            self.f.zones,
            self.f.index,
            zone::battlefield(self.f.n),
        );
        let made = status::PHASED_OUT | status::TOKEN | status::COPY;
        for &si in bf {
            let si = usize::from(si);
            let Some(slot) = self.f.slots.get(si) else {
                continue;
            };
            if slot.status & made != 0
                || slot.owner() != ctl
                || gx_state::event::emit::commander::index_of(slot.cmdr).is_none()
            {
                continue;
            }
            if self.walk.get(si).is_some_and(|w| w.controller() == ctl) {
                return true;
            }
        }
        false
    }

    /// Whether `e` exists in this walk (CR 613.6): a record always, a static
    /// once started, or while its source still has its abilities.
    pub(super) fn present(&self, e: &CeEntry) -> bool {
        if e.record != NO_RECORD || derive::has(self.started, e.effect as usize) {
            return true;
        }
        let src = e.src as u16 as usize;
        self.walk
            .get(src)
            .is_some_and(|w| w.flags & ch_flag::LOST_ALL == 0)
    }

    /// Whether `e` applies in this walk: it exists, and any walk-time
    /// condition in `reserve` holds against the walk as it stands (CR 611.3a,
    /// 613.6). A started effect keeps applying whatever its condition says.
    pub(super) fn live(&self, e: &CeEntry) -> bool {
        if !self.present(e) {
            return false;
        }
        if e.record != NO_RECORD || e.reserve == 0 {
            return true;
        }
        if derive::has(self.started, e.effect as usize) {
            return true;
        }
        !self.declined_effect(e.effect) && self.cond_holds(e)
    }

    /// Records that a present multi-part effect's condition failed at its
    /// first layer, so no later part applies (CR 611.3a, 613.6). A seventeenth
    /// is a counted capacity stall, like the 63-set cap.
    pub(super) fn note_declined(&mut self, e: &CeEntry) -> Result<(), DeriveError> {
        if e.flags & ce::flag::MULTI == 0 || e.reserve == 0 || !self.present(e) {
            return Ok(());
        }
        if self.declined_effect(e.effect) {
            return Ok(());
        }
        let Some(slot) = self.declined.get_mut(self.ndeclined) else {
            return Err(DeriveError::Capacity(ID));
        };
        *slot = e.effect;
        self.ndeclined += 1;
        Ok(())
    }

    fn declined_effect(&self, effect: u16) -> bool {
        self.declined
            .get(..self.ndeclined)
            .is_some_and(|d| d.contains(&effect))
    }

    /// Whether a walk-time static condition recorded in `e.reserve` holds
    /// against the walk as it stands (CR 611.3a, 613.1b, 613.1d, 702.131c,
    /// 903.3, 119.1, 103.4). Low byte is the condition code; for
    /// `CONTROLS_AT_LEAST`, `LIFE_AT_LEAST` and `LIFE_OVER_START`, the high
    /// byte is the static's printed index on the source's printed face.
    #[cold]
    #[inline(never)]
    pub(super) fn cond_holds(&self, e: &CeEntry) -> bool {
        use crate::ce::part::static_cond;
        let ctl = effect_controller(self.f, self.walk, e);
        match e.reserve as u8 {
            static_cond::CITYS_BLESSING => crate::ce::seat_blessed(self.f, ctl),
            static_cond::CONTROLS_AT_LEAST => {
                let src = e.src as u16 as usize;
                let Some(slot) = self.f.slots.get(src) else {
                    return false;
                };
                let face = super::printed_face(self.prog, slot.card, slot.face);
                let idx = (e.reserve >> 8) as u8;
                let (mask, n) = self.prog.static_cond_arg(slot.card, face, idx);
                n == 0 || self.count(mask, 1, ctl, 0) >= i32::from(n)
            }
            static_cond::CONTROLS_COMMANDER => self.controls_commander(ctl),
            // CR 102.1, 500.1: the controller is the active player.
            static_cond::DURING_YOUR_TURN => ctl == self.f.active,
            static_cond::LIFE_AT_LEAST => {
                let src = e.src as u16 as usize;
                let Some(slot) = self.f.slots.get(src) else {
                    return false;
                };
                let face = super::printed_face(self.prog, slot.card, slot.face);
                let idx = (e.reserve >> 8) as u8;
                let (_, n) = self.prog.static_cond_arg(slot.card, face, idx);
                self.f
                    .seats
                    .get(usize::from(ctl))
                    .is_some_and(|s| s.life >= i32::from(n))
            }
            static_cond::LIFE_OVER_START => {
                let src = e.src as u16 as usize;
                let Some(slot) = self.f.slots.get(src) else {
                    return false;
                };
                let face = super::printed_face(self.prog, slot.card, slot.face);
                let idx = (e.reserve >> 8) as u8;
                let (_, n) = self.prog.static_cond_arg(slot.card, face, idx);
                // The seat's life total over the one it started at (CR 119.1,
                // 103.4): `i32`, so a total below the start is negative and
                // fails every `n` of one or more, never a wrapped positive.
                self.f
                    .seats
                    .get(usize::from(ctl))
                    .zip(self.f.seat_facts.get(usize::from(ctl)))
                    .is_some_and(|(s, f)| s.life - i32::from(f.start_life) >= i32::from(n))
            }
            _ => true,
        }
    }

    /// [`Self::count`] with a slot's trial entry replacing its walk entry
    /// where `over` holds one (CR 613.8a): the count a layer-4 provider's
    /// trial application would leave. Kept out of the hot `count`.
    #[cold]
    #[inline(never)]
    pub(super) fn count_over(
        &self,
        types_any: u16,
        rel: u8,
        ctl: u8,
        subtype: u16,
        over: &[trial::Copy],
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
    #[inline(never)]
    pub(super) fn cond_holds_over(&self, e: &CeEntry, over: &[trial::Copy]) -> bool {
        use crate::ce::part::static_cond;
        let ctl = effect_controller(self.f, self.walk, e);
        match e.reserve as u8 {
            static_cond::CITYS_BLESSING => crate::ce::seat_blessed(self.f, ctl),
            static_cond::CONTROLS_AT_LEAST => {
                let src = e.src as u16 as usize;
                let Some(slot) = self.f.slots.get(src) else {
                    return false;
                };
                let face = super::printed_face(self.prog, slot.card, slot.face);
                let idx = (e.reserve >> 8) as u8;
                let (mask, n) = self.prog.static_cond_arg(slot.card, face, idx);
                n == 0 || self.count_over(mask, 1, ctl, 0, over) >= i32::from(n)
            }
            static_cond::CONTROLS_COMMANDER => self.controls_commander(ctl),
            // CR 102.1, 500.1: the controller is the active player.
            static_cond::DURING_YOUR_TURN => ctl == self.f.active,
            static_cond::LIFE_AT_LEAST => {
                let src = e.src as u16 as usize;
                let Some(slot) = self.f.slots.get(src) else {
                    return false;
                };
                let face = super::printed_face(self.prog, slot.card, slot.face);
                let idx = (e.reserve >> 8) as u8;
                let (_, n) = self.prog.static_cond_arg(slot.card, face, idx);
                self.f
                    .seats
                    .get(usize::from(ctl))
                    .is_some_and(|s| s.life >= i32::from(n))
            }
            static_cond::LIFE_OVER_START => {
                let src = e.src as u16 as usize;
                let Some(slot) = self.f.slots.get(src) else {
                    return false;
                };
                let face = super::printed_face(self.prog, slot.card, slot.face);
                let idx = (e.reserve >> 8) as u8;
                let (_, n) = self.prog.static_cond_arg(slot.card, face, idx);
                self.f
                    .seats
                    .get(usize::from(ctl))
                    .zip(self.f.seat_facts.get(usize::from(ctl)))
                    .is_some_and(|(s, f)| s.life - i32::from(f.start_life) >= i32::from(n))
            }
            _ => true,
        }
    }

    /// Counts the objects a counted P/T part (`Op::ModPtCount` or
    /// `Op::SetPtCount`) reads: with [`COUNT_HAND`], the cards in `ctl`'s hand
    /// (its zone segment's length); with [`COUNT_CMDR_MV`], the greatest mana
    /// value among `ctl`'s commanders ([`Self::commander_mv`]); else the
    /// objects `p.arg` names — the non-phased battlefield permanents of the
    /// battlefield segment, the cards of the graveyard segments, or both
    /// ([`COUNT_YARD`], [`COUNT_PLUS_YARD`]) — matching `p.arg`'s low-16-bit
    /// card types (0 any), bits 16..18 relation (0 any, 1 you, 2 opponent; the
    /// controller's for a permanent, the owner's for a card), and bits 32..48
    /// subtype id (0 none). Only the counted zones are walked, not every used
    /// slot (06 "Incremental behaviour").
    fn pt_count(&self, p: &Part, ctl: u8) -> i32 {
        if p.arg & COUNT_CMDR_MV != 0 {
            return self.commander_mv(ctl, p.arg & COUNT_CMDR_MV_SUM != 0);
        }
        if p.arg & COUNT_HAND != 0 {
            let hand = zone::hand(usize::from(ctl));
            return zone::header_of(self.f.index, hand)
                .and_then(|h| self.f.zones.get(h))
                .map_or(0, |z| i32::from(z.len));
        }
        let types_any = p.arg as u16;
        let rel = ((p.arg >> 16) & 3) as u8;
        let subtype = (p.arg >> 32) as u16;
        let mut n = if p.arg & COUNT_YARD != 0 {
            0
        } else {
            self.count(types_any, rel, ctl, subtype)
        };
        if p.arg & COUNT_YARDS != 0 {
            n += self.count_yards(types_any, rel, ctl, subtype);
        }
        n
    }

    /// The greatest mana value among `ctl`'s commanders in the command zone
    /// or on the battlefield (CR 202.3, 613.4c, 903.3), or the total under
    /// `sum` (the [`COUNT_CMDR_MV_SUM`] mutation only). The seat record's
    /// `cmd_card` ids name the cards, and each is matched to its slot by
    /// owner, commander marker and card id, so the walk reads no battlefield
    /// slot's committed entry (CR 903.3e).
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
                    && (s.zone == zone::command(self.f.n) || s.zone == zone::battlefield(self.f.n))
                    && s.status & (status::PHASED_OUT | status::TOKEN | status::COPY) == 0
            });
            let Some(slot) = found else {
                continue;
            };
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
    pub(super) fn pt_count_delta(&self, p: &Part, ctl: u8) -> (i16, i16) {
        let n = self.pt_count(p, ctl);
        let clamp = |v: i32| v.clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16;
        (
            clamp(i32::from(p.p).saturating_mul(n)),
            clamp(i32::from(p.t).saturating_mul(n)),
        )
    }

    /// Dynamic counted P/T (`Op::ModPtCount` in 7c, `Op::SetPtCount` in 7a):
    /// multiplies `(p.p, p.t)` by [`Self::pt_count`] and adds to (7c) or sets
    /// (7a) every member in `mem`.
    #[cold]
    #[inline(never)]
    pub(super) fn apply_mod_pt_count(&mut self, p: &Part, mem: &[u32], ctl: u8) {
        let (dp, dt) = self.pt_count_delta(p, ctl);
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
