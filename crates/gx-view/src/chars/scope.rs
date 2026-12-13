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

pub(super) mod count;
pub(super) mod entries;
mod host;
mod negate;

use super::dep::trial;
use super::{ChEntry, ID, Walk, ch_flag, effect_controller, field, sig, sig_of};
use crate::ce::part::{Part, Rel, zone_bit};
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
    pub entries: entries::Entries<'a>,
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
        // CR 405.6b wrong engine: a static ability's effect waits while any
        // object is on the stack, as if the ability were put there.
        if gx_state::mutant::on("static-waits-for-stack")
            && !zone::segment(f.order, f.zones, f.index, zone::stack(f.n)).is_empty()
        {
            return false;
        }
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
        // CR 611.2c wrong engine: a live effect (a record with no scope: a
        // rules-only effect read at each walk) is locked as it is made, so an
        // object that came later is outside it.
        if self.locked_out(e, o) {
            return false;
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

    /// Engine points (debug builds only), both wrong: `live-effect-locked`
    /// (CR 611.2c) locks a live effect as it is made, and
    /// `static-locked-at-entry` (CR 611.3b) fixes a static ability's effect
    /// to the objects on the battlefield before its source; an object that
    /// came later is outside it.
    fn locked_out(&self, e: &CeEntry, o: usize) -> bool {
        let wrong = if e.record != NO_RECORD {
            gx_state::mutant::on("live-effect-locked")
        } else {
            gx_state::mutant::on("static-locked-at-entry")
        };
        wrong && self.f.slots.get(o).is_some_and(|x| x.timestamp > e.ts)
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
        let mut c = super::candidate(self.prog, w, obj, f, Some(slot));
        self.entries
            .fill(&mut c, f, (facts, self.prog), (slot, o, w));
        if f.reads_defender() {
            if !gx_state::mutant::on("static-attacked-seat-unseen") {
                // CR 508.1b: the seat the combat table says it attacks.
                c.defender = super::attacked::code(facts, o, you);
            }
            c.turn_history = facts.slot_facts.get(o).map_or(0, |&w| {
                gx_state::facts::get(w, gx_state::facts::TURN_HISTORY) as u8
            });
        }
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
            // CR 205.3m, 613.1d: `filter_subtypes` marks an object with every
            // creature type via `ALL_CREATURE_SUBTYPE`. Clear that marker when
            // the chosen id is not a creature subtype (or under the engine
            // mutant that hides all-creature-types from static chosen-type
            // scopes).
            if (cx.chosen_type != 0 && !self.prog.is_creature_subtype(cx.chosen_type))
                || gx_state::mutant::on("static-chosen-type-all-types-unseen")
            {
                for cell in &mut c.subtypes {
                    if *cell == pf::ALL_CREATURE_SUBTYPE {
                        *cell = 0;
                    }
                }
            }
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
            entries: entries::Entries::Walk(self.walk),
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

    /// `e`'s members in R within slot window `win`, decided for every slot
    /// before any slot changes (613.6, F3): its fixed set once started, else
    /// its scope now. Tests only slots in `win` so windowed trials stay O(N)
    /// across all windows rather than re-scanning R on every window.
    pub(super) fn members_in(
        &self,
        e: &CeEntry,
        p: &Part,
        fixed: Option<usize>,
        win: (usize, usize),
        out: &mut [u32],
    ) {
        let w = self.words;
        let stride = self.stride;
        let you = effect_controller(self.f, self.walk, e);
        let pf = (self.pfs && e.record == crate::ce::NO_RECORD)
            .then(|| self.prog.part_filter(e.routine, e.part))
            .flatten();
        let r = self.sets.get(..w).unwrap_or(&[]);
        let set = match fixed {
            Some(k) => self.sets.get(k * stride..k * stride + w),
            None => ce_scope::set(e.scope)
                .map(|k| self.f.locked.get(k * stride..k * stride + w).unwrap_or(&[])),
        };
        if let Some(set) = set {
            let (lo_w, hi_w) = word_range(win, w);
            for k in lo_w..hi_w {
                if let (Some(o), Some(&a), Some(&b)) = (out.get_mut(k), set.get(k), r.get(k)) {
                    *o = a & b & word_mask(k, win);
                }
            }
            return;
        }
        if let Some(one) = self.one_object(e, p) {
            if let Some(o) = one.filter(|&o| o >= win.0 && o < win.1 && derive::has(r, o))
                && self.scoped(e, p, pf, you, o)
            {
                derive::put(out, o, true);
            }
            return;
        }
        self.filtered_in(e, p, (pf, you), r, win, out);
    }

    /// The one object a scope can reach, when it names one: an ObjRef scope,
    /// the host of an "enchanted" or "equipped" part (CR 301.5f, 303.4m), or
    /// the source of a self-only part or a CDA. `Some(None)` when that object
    /// is gone; `None` for a filtered scope.
    pub(super) fn one_object(&self, e: &CeEntry, p: &Part) -> Option<Option<usize>> {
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

    /// Windowed form of [`Self::filtered`]: tests only R's battlefield members
    /// inside slot window `win`.
    fn filtered_in(
        &self,
        e: &CeEntry,
        p: &Part,
        (pf, you): (Option<&pf::Filter>, u8),
        r: &[u32],
        win: (usize, usize),
        out: &mut [u32],
    ) {
        let (lo_w, hi_w) = word_range(win, self.words);
        for k in lo_w..hi_w {
            let (Some(&rw), Some(&bw)) = (r.get(k), self.bf.get(k)) else {
                break;
            };
            let mut m = rw & bw & word_mask(k, win);
            while m != 0 {
                let o = 32 * k + m.trailing_zeros() as usize;
                m &= m - 1;
                if self.scoped(e, p, pf, you, o) {
                    derive::put(out, o, true);
                }
            }
        }
    }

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
    /// `CONTROLS_AT_LEAST`, `LIFE_AT_LEAST`, `LIFE_OVER_START` and
    /// `YARD_AT_LEAST`, the high byte is the static's printed index on the
    /// source's printed face.
    #[cold]
    #[inline(never)]
    pub(super) fn cond_holds_plain(&self, e: &CeEntry) -> bool {
        use crate::ce::part::static_cond;
        let ctl = effect_controller(self.f, self.walk, e);
        match e.reserve as u8 {
            static_cond::CITYS_BLESSING => crate::ce::seat_blessed(self.f, ctl),
            static_cond::MAX_SPEED => crate::ce::seat_max_speed(self.f, ctl),
            static_cond::CONTROLS_AT_LEAST => {
                let src = e.src as u16 as usize;
                let Some(slot) = self.f.slots.get(src) else {
                    return false;
                };
                let face = super::printed_face(self.prog, slot.card, slot.face);
                let idx = (e.reserve >> 8) as u8;
                let (mask, n) = crate::ce::cond::arg(self.prog, slot.card, face, idx);
                let gate = self.prog.static_cond_filter(slot.card, face, idx);
                n == 0 || self.count_gate(e, mask, ctl, gate) >= i32::from(n)
            }
            static_cond::CONTROLS_COMMANDER => self.controls_commander(ctl),
            static_cond::HOST_CONTROLLER_MONARCH => self.host_monarch(e) == Some(true),
            static_cond::HOST_CONTROLLER_NOT_MONARCH => self.host_monarch(e) == Some(false),
            static_cond::HOST_MATCHES | static_cond::SOURCE_MATCHES => self.host_matches(e, ctl),
            // CR 102.1, 500.1: the controller is the active player.
            static_cond::DURING_YOUR_TURN => ctl == self.f.active,
            static_cond::LIFE_AT_LEAST => {
                let src = e.src as u16 as usize;
                let Some(slot) = self.f.slots.get(src) else {
                    return false;
                };
                let face = super::printed_face(self.prog, slot.card, slot.face);
                let idx = (e.reserve >> 8) as u8;
                let (_, n) = crate::ce::cond::arg(self.prog, slot.card, face, idx);
                self.f
                    .seats
                    .get(usize::from(ctl))
                    .is_some_and(|s| s.life >= i32::from(n))
            }
            c if crate::ce::cond::is_yard(c) => self.yard_holds(e, ctl),
            static_cond::TURN_HISTORY => self.history_holds(e, ctl),
            static_cond::OPPONENT_SEAT_COUNTERS => self.opponent_seat_counters_holds(e, ctl),
            static_cond::LINKED_CREATURE_CARD => {
                crate::ce::linked::entry_holds(self.f, self.prog, e.src, (e.reserve >> 8) as u8)
            }
            static_cond::LIFE_OVER_START => {
                let src = e.src as u16 as usize;
                let Some(slot) = self.f.slots.get(src) else {
                    return false;
                };
                let face = super::printed_face(self.prog, slot.card, slot.face);
                let idx = (e.reserve >> 8) as u8;
                let (_, n) = crate::ce::cond::arg(self.prog, slot.card, face, idx);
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

    /// Whether the `TURN_HISTORY` condition of entry `e` holds for its
    /// controller `ctl`: the controller's own this-turn tally (the id the
    /// condition names, CR 500.4) is at least `n` (CR 611.3a). A source slot
    /// that is gone holds nothing.
    #[cold]
    #[inline(never)]
    fn history_holds(&self, e: &CeEntry, ctl: u8) -> bool {
        let Some(slot) = self.f.slots.get(e.src as u16 as usize) else {
            return false;
        };
        let face = super::printed_face(self.prog, slot.card, slot.face);
        let (id, n) = crate::ce::cond::arg(self.prog, slot.card, face, (e.reserve >> 8) as u8);
        gx_prog::spell::tally::assert_read(self.prog.tally_reads(), id);
        let tally = |s: usize| {
            self.f
                .history
                .get(s)
                .and_then(|h| h.get(usize::from(id)))
                .map_or(0, |&t| i32::from(t))
        };
        // Engine point: every seat's tally counts, not only the
        // controller's own (CR 611.3a, "under your control").
        let have = if gx_state::mutant::on("static-turn-history-any-seat") {
            (0..self.f.n_seats).map(tally).sum()
        } else {
            tally(usize::from(ctl))
        };
        // Engine point: "two or more" reads as "more than two" (CR 611.3a).
        if gx_state::mutant::on("static-turn-history-strict") {
            have > i32::from(n)
        } else {
            have >= i32::from(n)
        }
    }

    /// Whether some living opponent of `ctl` has at least `n` seat counters of
    /// kind `id` (CR 122.1f, 611.3a, 102.2, 800.4a).
    #[cold]
    #[inline(never)]
    fn opponent_seat_counters_holds(&self, e: &CeEntry, ctl: u8) -> bool {
        let Some(slot) = self.f.slots.get(e.src as u16 as usize) else {
            return false;
        };
        let face = super::printed_face(self.prog, slot.card, slot.face);
        let (id, n) = crate::ce::cond::arg(self.prog, slot.card, face, (e.reserve >> 8) as u8);
        let need = u16::from(n);
        let kind = id as u8;
        (0..self.f.n_seats.min(8)).any(|s| {
            s != usize::from(ctl)
                && (self.f.left & (1u8 << s)) == 0
                && self.f.seats.get(s).is_some_and(|st| {
                    let have = match kind {
                        gx_state::event::counter::POISON => st.poison,
                        gx_state::event::counter::RAD => st.rad,
                        gx_state::event::counter::ENERGY => st.energy,
                        _ => 0,
                    };
                    have >= need
                })
        })
    }

    /// Whether the controller of the host of `e`'s source holds the monarch
    /// designation, with the host's controller as the walk has it (CR 726.2,
    /// 611.3a, 613.1b): `None` with no host (unattached or gone, CR 400.7) or
    /// no such seat. A layer-2 control change of the host made earlier in this
    /// walk counts, whatever the store controller still says.
    fn host_monarch(&self, e: &CeEntry) -> Option<bool> {
        let slot = self.f.slots.get(e.src as u16 as usize)?;
        let host = self.f.resolve(slot.attached)?;
        let ctl = self.walk.get(host)?.controller();
        let bit = 1u8 << gx_state::event::designation::MONARCH;
        Some(self.f.seats.get(usize::from(ctl))?.designations & bit != 0)
    }

    /// [`Self::count`] with a slot's trial entry replacing its walk entry
    /// where `over` holds one (CR 613.8a): the count a layer-4 provider's
    /// trial application would leave. Kept out of the hot `count`.
    #[inline(never)]
    pub(super) fn cond_holds_over_plain(&self, e: &CeEntry, over: &[trial::Copy]) -> bool {
        use crate::ce::part::static_cond;
        let ctl = effect_controller(self.f, self.walk, e);
        match e.reserve as u8 {
            static_cond::CITYS_BLESSING => crate::ce::seat_blessed(self.f, ctl),
            static_cond::MAX_SPEED => crate::ce::seat_max_speed(self.f, ctl),
            static_cond::CONTROLS_AT_LEAST => self
                .controls_over(e, over, trial::ALL)
                .is_some_and(|(have, need)| need == 0 || have >= need),
            static_cond::CONTROLS_COMMANDER => self.controls_commander(ctl),
            static_cond::HOST_CONTROLLER_MONARCH => self.host_monarch(e) == Some(true),
            static_cond::HOST_CONTROLLER_NOT_MONARCH => self.host_monarch(e) == Some(false),
            static_cond::HOST_MATCHES | static_cond::SOURCE_MATCHES => self.host_matches(e, ctl),
            // CR 102.1, 500.1: the controller is the active player.
            static_cond::DURING_YOUR_TURN => ctl == self.f.active,
            static_cond::LIFE_AT_LEAST => {
                let src = e.src as u16 as usize;
                let Some(slot) = self.f.slots.get(src) else {
                    return false;
                };
                let face = super::printed_face(self.prog, slot.card, slot.face);
                let idx = (e.reserve >> 8) as u8;
                let (_, n) = crate::ce::cond::arg(self.prog, slot.card, face, idx);
                self.f
                    .seats
                    .get(usize::from(ctl))
                    .is_some_and(|s| s.life >= i32::from(n))
            }
            c if crate::ce::cond::is_yard(c) => self.yard_holds(e, ctl),
            static_cond::TURN_HISTORY => self.history_holds(e, ctl),
            static_cond::OPPONENT_SEAT_COUNTERS => self.opponent_seat_counters_holds(e, ctl),
            static_cond::LINKED_CREATURE_CARD => {
                crate::ce::linked::entry_holds(self.f, self.prog, e.src, (e.reserve >> 8) as u8)
            }
            static_cond::LIFE_OVER_START => {
                let src = e.src as u16 as usize;
                let Some(slot) = self.f.slots.get(src) else {
                    return false;
                };
                let face = super::printed_face(self.prog, slot.card, slot.face);
                let idx = (e.reserve >> 8) as u8;
                let (_, n) = crate::ce::cond::arg(self.prog, slot.card, face, idx);
                self.f
                    .seats
                    .get(usize::from(ctl))
                    .zip(self.f.seat_facts.get(usize::from(ctl)))
                    .is_some_and(|(s, f)| s.life - i32::from(f.start_life) >= i32::from(n))
            }
            _ => true,
        }
    }

    /// A `CONTROLS_AT_LEAST` entry `e`'s count over the trial copies `over`,
    /// of the battlefield slots in window `win` only, and the count it needs
    /// (CR 613.8a); `None` for any other condition, or a source slot that is
    /// gone. A windowed trial sums the counts ([`trial::holds_over_windowed`]).
    pub(super) fn controls_over(
        &self,
        e: &CeEntry,
        over: &[trial::Copy],
        win: (usize, usize),
    ) -> Option<(i32, i32)> {
        use crate::ce::part::static_cond;
        if e.reserve as u8 != static_cond::CONTROLS_AT_LEAST {
            return None;
        }
        let slot = self.f.slots.get(e.src as u16 as usize)?;
        let ctl = effect_controller(self.f, self.walk, e);
        let face = super::printed_face(self.prog, slot.card, slot.face);
        let idx = (e.reserve >> 8) as u8;
        let (mask, n) = crate::ce::cond::arg(self.prog, slot.card, face, idx);
        let have = if n == 0 {
            0
        } else {
            self.count_over(mask, 1, ctl, 0, over, win)
        };
        Some((have, i32::from(n)))
    }
}

/// Inclusive-exclusive bitset word range covering slot window `win` within
/// `words` words.
#[inline]
fn word_range((lo, hi): (usize, usize), words: usize) -> (usize, usize) {
    if lo >= hi {
        return (0, 0);
    }
    ((lo / 32).min(words), hi.div_ceil(32).min(words))
}

/// Bitmask of slots in word `k` (`k*32..k*32+32`) that fall in `win`.
#[inline]
fn word_mask(k: usize, (lo, hi): (usize, usize)) -> u32 {
    let base = k * 32;
    if hi <= base || lo >= base + 32 {
        return 0;
    }
    let start = lo.saturating_sub(base);
    let end = (hi - base).min(32);
    (u32::MAX << start) & (u32::MAX >> (32 - end))
}
