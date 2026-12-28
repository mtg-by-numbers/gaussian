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

mod compound;
pub(super) mod count;
pub(super) mod entries;
mod filtered;
mod hand;
mod host;
mod locked;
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
            if !linked || self.attached_needs_kind(src) {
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
        // A scope whose program filter names a zone (the stack, a graveyard;
        // CR 611.3a) leaves the zone to it; every other scope is the battlefield's.
        let off_field = pf.is_some_and(|f| f.reads_zone());
        if (!off_field && field(s, sig::ZONE, 8) as u8 != zone_bit::BATTLEFIELD)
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
        ctl && self.live_rule_ok(e, p, entry, o)
            && pf.is_none_or(|filter| self.program_filter(filter, e, entry, you, o))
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
            .fill(&mut c, f, (facts, self.prog), (slot, o, w, you));
        if f.reads_defender() {
            if !gx_state::mutant::on("static-attacked-seat-unseen") {
                c.defender = u16::from(super::attacked::code(facts, o, you));
            }
            c.blocked_by = super::attacked::blocked_by_source(facts, f, o, e.src);
            let w = facts.slot_facts.get(o).copied().unwrap_or(0);
            super::fill_facts(&mut c, w, super::paid_options(slot));
        }
        if f.reads_counters_put() {
            c.seat_history = self.counters_put(obj, you);
        }
        // CR 702.95b, 611.3a.
        if f.reads_pair() {
            let cells = (facts.slots, facts.links, facts.links_free, facts.n);
            c.worn |= super::pairs::bits(cells, obj, e.src);
        }
        let mut cx = FilterCx {
            controller: you,
            source: e.src,
            attached: if f.reads_attached() {
                host_of(facts, e.src)
            } else {
                0
            },
            source_card: 0,
            // CR 201.5, 611.3a: "creatures named this", the source's own name.
            source_name: if f.reads_source_name()
                && !gx_state::mutant::on("static-source-name-unread")
            {
                self.entries.source_name((facts, self.prog), e.src)
            } else {
                0
            },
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
            super::chosen::set_cx(&mut cx, m);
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

    /// The [`gx_prog::filter::atom::seat_history`] bits of the counters put on the object `obj`
    /// this turn, said of `you` (CR 122.6, 611.3a). The mark moves the walk by
    /// `derive::dynamic`'s `link_moved`.
    #[cold]
    fn counters_put(&self, obj: u32, you: u8) -> u8 {
        use crate::repl_index::unearth::live_links;
        use gx_prog::spell::tally::{COUNTERS_PUT, counters_put_bits};
        live_links(self.f.links_free, self.f.links.len())
            .filter_map(|i| self.f.links.get(i))
            .find(|r| r.link == COUNTERS_PUT && r.owner == obj)
            .map_or(0, |r| counters_put_bits(r.value, you))
    }

    /// Engine point `attached-needs-attach-kind` (CR 301.5f): wrong, "equipped"
    /// or "enchanted" reaches a host only from an Aura's or Equipment's source.
    #[inline(always)]
    fn attached_needs_kind(&self, src: usize) -> bool {
        (gx_state::mutant::LIVE && gx_state::mutant::on("attached-needs-attach-kind"))
            && self.f.slots.get(src).is_some_and(|x| {
                self.prog.face(x.card, x.face).attach == crate::ce::part::attach::NONE
            })
    }
}

/// Whether a part's program filter names a zone, so its members may be off the
/// battlefield (CR 611.3a); the engine point `static-zone-scope-battlefield-only`
/// (wrong) makes the walk look at the battlefield alone.
pub(super) fn reaches_zones(pf: Option<&pf::Filter>) -> bool {
    pf.is_some_and(|f| f.reads_zone())
        && !gx_state::mutant::on("static-zone-scope-battlefield-only")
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
            entries: self.entries(),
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
    pub(super) fn members(
        &self,
        e: &CeEntry,
        p: &Part,
        fixed: Option<super::Fixed>,
        out: &mut [u32],
    ) {
        let w = self.words;
        let stride = self.stride;
        let you = effect_controller(self.f, self.walk, e);
        // One lookup per entry, and only when some static has a filter.
        let pf = self.pfs.then(|| ce::scope_filter(self.prog, e)).flatten();
        let r = self.sets.get(..w).unwrap_or(&[]);
        // A fixed set (613.6) or a locked set (611.2c): its members in R, a
        // word at a time.
        let set = match fixed {
            Some(super::Fixed::Object(o)) => return derive::put(out, o, derive::has(r, o)),
            Some(super::Fixed::Set(k)) => self.fixed_words(k),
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
        fixed: Option<super::Fixed>,
        win: (usize, usize),
        out: &mut [u32],
    ) {
        let w = self.words;
        let stride = self.stride;
        let you = effect_controller(self.f, self.walk, e);
        let pf = self.pfs.then(|| ce::scope_filter(self.prog, e)).flatten();
        let r = self.sets.get(..w).unwrap_or(&[]);
        let set = match fixed {
            Some(super::Fixed::Object(o)) => {
                return derive::put(out, o, o >= win.0 && o < win.1 && derive::has(r, o));
            }
            Some(super::Fixed::Set(k)) => self.fixed_words(k),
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
                // Engine point `second-commander-ignored` (wrong, CR 702.124e):
                // only the first designated commander is "your commander".
                || (gx_state::mutant::on("second-commander-ignored")
                    && gx_state::event::emit::commander::index_of(slot.cmdr) != Some(0))
            {
                continue;
            }
            if self.entry(si).is_some_and(|w| w.controller() == ctl) {
                return true;
            }
        }
        false
    }

    /// Whether `e` exists in this walk (CR 613.6): a record always, a static
    /// once started, a granted static while not dormant and still in the grant
    /// table (CR 113.10b, 113.10c), or a printed static while its source still
    /// has its abilities.
    pub(super) fn present(&self, e: &CeEntry) -> bool {
        // Engine points (CR 613.7, 702.136a, 702.109a): wrong, the haste of riot is an ability of the
        // permanent; wrong, that of dash is none.
        let own = ce::builtin::from_ability(e)
            && !(e.routine == ce::BUILTIN_RIOT_HASTE_ROUTINE
                && gx_state::mutant::on("dash-haste-is-no-ability"))
            || e.record == NO_RECORD && gx_state::mutant::on("riot-haste-is-an-ability");
        if !own || derive::has(self.started, e.effect as usize) {
            return true;
        }
        let src = e.src as u16 as usize;
        if e.flags & ce::flag::GRANTED != 0 {
            return e.flags & ce::flag::DORMANT == 0
                && (e.flags & ce::flag::WALK_MADE == 0
                    || super::granted::has_routine(self.grants, src, e.routine));
        }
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
    /// against the walk as it stands (CR 611.3a, 613.1b, 613.1d), or with a
    /// slot's trial entry replacing its walk entry where `over` holds one
    /// (CR 613.8a). Low byte is the condition code; when `gate(code).arg`, the
    /// high byte is the static's printed index on the source's printed face.
    #[cold]
    #[inline(never)]
    pub(super) fn cond_holds_plain(&self, e: &CeEntry, over: Option<&[trial::Copy]>) -> bool {
        use crate::ce::part::static_cond;
        let ctl = effect_controller(self.f, self.walk, e);
        let code = e.reserve as u8;
        if code == static_cond::COMPOUND {
            return self.compound_holds(e, ctl);
        }
        if let Some(over) = over.filter(|_| code == static_cond::CONTROLS_AT_LEAST) {
            return self
                .controls_over(e, over, trial::ALL)
                .is_some_and(|(have, need)| need == 0 || have >= need);
        }
        let (mut arg, mut filter) = ((0, 0), None);
        // Two codes keep an argument for the flag of a negation alone (`turned` reads it).
        let bare = matches!(
            code,
            static_cond::DURING_YOUR_TURN | static_cond::CITYS_BLESSING
        );
        if !bare && static_cond::gate(code).arg {
            // A source slot that is gone holds nothing.
            let Some(slot) = self.f.slots.get(e.src as u16 as usize) else {
                return false;
            };
            arg = crate::ce::cond::entry_arg(self.f, self.prog, slot, e);
            if matches!(
                code,
                static_cond::CONTROLS_AT_LEAST
                    | static_cond::HOST_MATCHES
                    | static_cond::SOURCE_MATCHES
            ) {
                filter = crate::ce::cond::entry_filter(self.f, self.prog, slot, e);
            }
        }
        let ask = compound::Ask {
            e,
            code,
            arg,
            filter,
        };
        self.asked(&ask, ctl)
    }

    /// Whether condition `q` holds with `ctl` as its "you" (CR 109.5).
    fn asked(&self, q: &compound::Ask<'_>, ctl: u8) -> bool {
        use crate::ce::part::static_cond;
        let (mask, n) = q.arg;
        match q.code {
            static_cond::CITYS_BLESSING => crate::ce::seat_blessed(self.f, ctl),
            static_cond::HAS_DESIGNATION => crate::ce::seat_designated(self.f, ctl, mask),
            static_cond::MAX_SPEED => crate::ce::seat_max_speed(self.f, ctl),
            static_cond::CONTROLS_AT_LEAST => {
                n == 0 || self.count_gate(q.e, mask, ctl, q.filter) >= i32::from(n)
            }
            static_cond::CONTROLS_COMMANDER => self.controls_commander(ctl),
            static_cond::HOST_CONTROLLER_MONARCH => self.host_monarch(q.e) == Some(true),
            static_cond::HOST_CONTROLLER_NOT_MONARCH => self.host_monarch(q.e) == Some(false),
            static_cond::HOST_MATCHES | static_cond::SOURCE_MATCHES => self.host_matches(q, ctl),
            // CR 102.1, 500.1: the controller is the active player.
            static_cond::DURING_YOUR_TURN => ctl == self.f.active,
            static_cond::LIFE_AT_LEAST => self
                .f
                .seats
                .get(usize::from(ctl))
                .is_some_and(|s| s.life >= i32::from(n)),
            c if crate::ce::cond::is_yard(c) => self.yard_holds(q, ctl),
            static_cond::DEVOTION_AT_LEAST => self.devotion_holds(q, ctl),
            static_cond::TURN_HISTORY => self.history_holds(q.arg, ctl, q.e.src),
            static_cond::OPPONENT_SEAT_COUNTERS => self.opponent_seat_counters_holds(q.arg, ctl),
            static_cond::LINKED_CREATURE_CARD => {
                crate::ce::linked::entry_holds(self.f, self.prog, q.e.src, n)
            }
            // The seat's life total over the one it started at (CR 119.1,
            // 103.4): `i32`, so a total below the start is negative and
            // fails every `n` of one or more, never a wrapped positive.
            static_cond::LIFE_OVER_START => self
                .f
                .seats
                .get(usize::from(ctl))
                .zip(derive::start_life(self.f.seat_facts, usize::from(ctl)))
                .is_some_and(|(s, start)| {
                    if q.arg.0 == static_cond::AT_MOST_HALF {
                        s.life <= start / 2
                    } else {
                        s.life - start >= i32::from(n)
                    }
                }),
            _ => true,
        }
    }

    /// Whether tally `id` of `ctl` holds the entry of `src` itself, for a static that asks for
    /// another's (CR 400.7): the source's `gx_prog::spell::tally::OWN_ENTRY` mark tells.
    fn own_entry(&self, id: u16, ctl: u8, src: u32) -> bool {
        use crate::repl_index::unearth::{has_live_links, live_links};
        use gx_prog::spell::tally::{OWN_ENTRY, own_entry};
        let (f, watches) = (self.f, self.prog.history_watches());
        // The value with every flag: whether the watch asks for another at all.
        own_entry(watches, id, ctl, !7 | u16::from(ctl))
            && has_live_links(f.links_free, f.links.len())
            && live_links(f.links_free, f.links.len())
                .filter_map(|i| f.links.get(i))
                .any(|r| {
                    r.link == OWN_ENTRY && r.owner == src && own_entry(watches, id, ctl, r.value)
                })
    }

    /// Whether `ctl`'s own this-turn tally `id` (CR 500.4) is at least `n` (CR 611.3a).
    #[cold]
    #[inline(never)]
    fn history_holds(&self, (id, n): (u16, u8), ctl: u8, src: u32) -> bool {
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
            tally(usize::from(ctl)) - i32::from(self.own_entry(id, ctl, src))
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
    fn opponent_seat_counters_holds(&self, (id, n): (u16, u8), ctl: u8) -> bool {
        let need = u16::from(n);
        let kind = id as u8;
        (0..self.f.n_seats.min(8)).any(|s| {
            s != usize::from(ctl)
                && (self.f.left & (1u8 << s)) == 0
                && s < self.f.seats.len()
                && gx_state::event::counter::of_seat(self.f.seats, self.f.seat_facts, s, kind)
                    >= need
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
        let ctl = self.entry(host)?.controller();
        let bit = 1u8 << gx_state::event::designation::MONARCH;
        Some(self.f.seats.get(usize::from(ctl))?.designations & bit != 0)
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
        let (mask, n) = crate::ce::cond::entry_arg(self.f, self.prog, slot, e);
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

/// What the object `src` is attached to, 0 for nothing. A player host has no slot to resolve; the
/// enchanted-player atom reads it as it is (CR 303.4, 701.3a).
fn host_of(facts: &Facts<'_>, src: u32) -> u32 {
    let host = facts.resolve(src).and_then(|si| facts.slots.get(si));
    host.map(|x| x.attached)
        .filter(|&a| {
            a != 0
                && (facts.resolve(a).is_some()
                    || (gx_state::event::emit::host_seat(a).is_some()
                        && !gx_state::mutant::on("curse-static-host-unread")))
        })
        .unwrap_or(0)
}
