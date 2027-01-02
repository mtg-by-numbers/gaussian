//! The loop and query ops of exec over objects and seats: `FOR_EACH_OBJ`,
//! `FOR_EACH_SEAT` (with their `NEXT`), `COUNT` and `GET`.
//!
//! Design: [02 "Op catalogue"](../../../../docs/hld/02-ir-program-filters.md#op-catalogue)
//! and "Filters in routines". A `filter` operand is the index of the
//! filter's first word in the routine's constant pool
//! (`gx_prog::filter::Filter::encode`, D14: constants in the program). No
//! list is built (D14): `FOR_EACH_OBJ` loads the first object in slot order
//! that passes the filter and `NEXT` the first after the loop register's
//! slot, so a loop over S slots reads each slot once, and a member that
//! left its zone mid-loop does not lose its place. `FOR_EACH_SEAT` walks
//! seats in turn order from the active seat (CR 101.4). Every object test
//! reads the `chars` entry, and event-group iteration, counting and
//! attached-to reads skip live phased-out permanents (CR 702.26b).
//!
//! Cost: only routines that hold these ops reach this module; a loop costs
//! one zone compare per slot and a filter test per slot in its zones.

use gx_prog::filter::{self as pf, FilterCx, prop, seats as seat_set};
use gx_prog::op::{Arg, Ctx, Instr, Opcode};
use gx_state::event::EmitStore;
use gx_state::event::push_ability::PROGRAM;
use gx_state::store::ObjRef;
use gx_state::zone::status;
use gx_view::chars;
use gx_view::derive::{Buffer, Source, ViewId};

use super::each_enchanted as enchanted;
use super::{Exec, ExecError, LEFT_AT, Routine, SEAT_LIMIT, derive_err, live, seats};
use crate::control::combat::defended;
use crate::control::combat::require::ring_bearer_of;

use prop::PIPS;

/// The `GET` of `prop::ATTACKED` (M1Z-10, CR 120.3, 506.3).
#[path = "attacked_by.rs"]
pub mod attacked_by;

/// The `GET` of `prop::COLOR_COUNT` (CR 105.2).
#[path = "colour_count.rs"]
pub(super) mod colour_count;

/// The `GET` of `prop::MONARCH` (CR 726.2, 726.3).
#[path = "each_monarch.rs"]
mod monarch;

/// The scan for the first object that passes a filter, and the objects a
/// departed source had attached (CR 113.7a, 608.2h).
#[path = "each_match.rs"]
mod matching;

/// The wrong-engine switches of the loop and query ops (CR 608.2j, 608.2k).
#[path = "each_mutants.rs"]
mod mutants;
pub(super) use mutants::reaches_phased_out;
use mutants::{group_recheck, lost_creature};

/// Whether seat `s` has left the game (CR 800.4a, 800.4i; `13-seat-header.toml`).
#[inline]
pub(crate) fn left<G: EmitStore + ?Sized>(g: &mut G, s: u8) -> bool {
    let mask = g
        .regions()
        .header
        .seat_fields
        .get(LEFT_AT)
        .copied()
        .unwrap_or(0);
    s < 8 && mask & (1u8 << s) != 0
}

/// The first seat at or after turn-order position `k` from seat `from` in seat set `set`
/// (`gx_prog::filter::seats`), `me` being "you" (CR 101.4, 800.4a).
pub(crate) fn seat_from<G: EmitStore + ?Sized>(
    g: &mut G,
    (from, me): (usize, usize),
    set: u16,
    k: usize,
) -> Option<u32> {
    let n = seats(g);
    let left = u32::from(
        g.regions()
            .header
            .seat_fields
            .get(LEFT_AT)
            .copied()
            .unwrap_or(0),
    );
    let seat0 = gx_state::mutant::on("each-seat-from-seat-zero"); // CR 701.38a
    let from = from * usize::from(!seat0);
    // CR 702.125b: those who left aren't counted, but what they did is found (CR 800.4i).
    let counts_left = gx_state::mutant::on("undaunted-counts-departed")
        || set == seat_set::EVERY_OPPONENT && !forgets_who_left();
    (k..n)
        .map(|i| (from + i) % n.max(1))
        .find(|&s| {
            (left & (1 << s) == 0 || counts_left)
                && (matches!(set, seat_set::ALL | seat_set::FROM_YOU) || s != me)
        })
        .map(|s| s as u32)
}

/// Engine point (CR 800.4i): what a player who left did is not found any more.
pub(super) fn forgets_who_left() -> bool {
    gx_state::mutant::on("watch-forgets-a-player-who-left")
}

/// Engine point (CR 800.4g): nobody chooses for a player who left after the choices began and before
/// their own.
fn forgets_who_was_asked() -> bool {
    gx_state::mutant::on("round-forgets-who-left-before-their-turn")
}

/// The turn-order position after seat `cur`'s, from seat `from`: past the last for no seat.
pub(crate) fn place_after<G: EmitStore + ?Sized>(
    g: &mut G,
    from: usize,
    cur: Option<u32>,
) -> usize {
    let n = seats(g).max(1);
    match cur {
        Some(s) if (s as usize) < n => (s as usize + n - from % n) % n + 1,
        _ => n,
    }
}

/// The mana value of the object in slot `si` with entry `e`, the X of a spell counted whole (CR 202.3e).
pub(crate) fn spell_value<G: EmitStore + Source + ?Sized>(
    g: &G,
    prog: &dyn gx_view::derive::Program,
    si: usize,
    e: &gx_state::store::d06_layers::ChEntry,
) -> u32 {
    let f = g.facts();
    let spell = (f.slots.get(si))
        .filter(|s| s.zone == gx_state::zone::stack(f.n) && s.stack_source == 0)
        .map(|s| u32::from(s.cast_x));
    chars::whole_mana_value(prog, f.patches, e, spell)
}

/// Property `p` of an object with entry `e`, one the entry holds as a number (CR 109.3).
#[inline]
pub(crate) fn number(e: &gx_state::store::d06_layers::ChEntry, p: u8) -> Option<u32> {
    Some(match p {
        prop::CONTROLLER => u32::from(e.controller()),
        prop::POWER => chars::size_of(e, false) as i32 as u32,
        prop::TOUGHNESS => chars::size_of(e, true) as i32 as u32,
        prop::MANA_VALUE => u32::from(e.mana_value),
        prop::COLOR_COUNT => colour_count::of(e),
        prop::NAMES => e.name,
        _ => return None,
    })
}

impl Exec<'_> {
    /// Context slot `c`.
    pub(super) fn ctx_of(&self, c: Ctx) -> u32 {
        self.ctx.slots.get(c as usize).copied().unwrap_or(0)
    }

    /// Whether slot `si` has indestructible after layer 6 (02 "Keyword bits").
    pub(super) fn indestructible<G: EmitStore + Source + ?Sized>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        si: usize,
        pc: u16,
    ) -> Result<bool, ExecError>
    where
        G::Derived: Buffer,
    {
        self.work
            .derive
            .pull(&*g, d, ViewId::Chars)
            .map_err(derive_err(pc))?;
        Ok(gx_view::chars::get(&d.view(), si)
            .is_some_and(|e| gx_view::chars::has(&e, gx_view::chars::kw::INDESTRUCTIBLE)))
    }

    /// The filter a `filter` operand names in the routine's constant pool.
    pub(super) fn filter_at(
        routine: &Routine<'_>,
        a: Arg,
        pc: u16,
        op: Opcode,
    ) -> Result<pf::Filter, ExecError> {
        let k = usize::from(Self::imm(a));
        routine
            .consts
            .get(k..)
            .and_then(pf::Filter::decode)
            .ok_or(ExecError::Operand { pc, op })
    }

    /// The seat a walk over seat set `set` begins at: the ability's controller for
    /// [`seat_set::FROM_YOU`] (CR 701.38a) and [`seat_set::OPPONENTS_FROM_YOU`] (CR 101.4), else the
    /// active player (CR 101.4).
    fn first_asked(&self, set: u16) -> usize {
        let you = matches!(set, seat_set::FROM_YOU | seat_set::OPPONENTS_FROM_YOU)
            && !gx_state::mutant::on("from-you-from-active");
        self.ctx_of(if you { Ctx::Controller } else { Ctx::Active }) as usize
    }

    /// The first seat at or after turn-order position `k` from [`Self::first_asked`]'s
    /// seat in seat set `set` (`gx_prog::filter::seats`).
    pub(super) fn first_seat<G: EmitStore + ?Sized>(
        &self,
        g: &mut G,
        set: u16,
        k: usize,
    ) -> Option<u32> {
        let me = self.ctx_of(Ctx::Controller) as usize;
        let from = self.first_asked(set);
        if set & 0xff != seat_set::PICKED {
            return seat_from(g, (from, me), set, k);
        }
        let picked = self.seats_picked(g, usize::from(set >> 8));
        let mut k = k;
        while let Some(s) = seat_from(g, (from, me), seat_set::ALL, k) {
            if picked >> s & 1 != 0 {
                return Some(s);
            }
            k = place_after(g, from, Some(s));
        }
        None
    }

    /// The seat a `FOR_EACH_SEAT` over `b` visits first, or after seat `cur`. `b` is a seat set, or the
    /// register that keeps who was in one ([`seat_set::KEPT`]): who left since is visited too, so that
    /// another player makes their choice (CR 800.4g).
    fn visited<G: EmitStore + ?Sized>(
        &self,
        g: &mut G,
        routine: &Routine<'_>,
        b: Arg,
        cur: Option<Option<u32>>,
        pc: u16,
    ) -> Result<Option<u32>, ExecError> {
        let kept = match b {
            Arg::Reg(_) => self.val(routine, b, pc, Opcode::ForEachSeat)?,
            _ => None,
        };
        let set = kept.map_or_else(|| Self::imm(b), |w| (w >> seat_set::KEPT) as u16);
        let from = self.first_asked(set);
        let k = cur.map_or(0, |cur| place_after(g, from, cur));
        let Some(kept) = kept.filter(|_| !forgets_who_was_asked()) else {
            return Ok(self.first_seat(g, set, k));
        };
        let n = seats(g);
        let mut order = (k..n).map(|i| (from + i) % n.max(1));
        Ok(order.find(|&s| kept & (1 << s) != 0).map(|s| s as u32))
    }

    /// Targets-pool slice `(first, count)` of the resolving batch trigger's
    /// event group, if any (CR 603.2c).
    pub(super) fn group_run<G: EmitStore + ?Sized>(&self, g: &mut G) -> Option<(usize, usize)> {
        crate::trigger::held::group_run(g.regions().targets, self.group?)
    }

    /// Fills the triggering event's seat and object into `cx`, for a filter that
    /// reads them (CR 603.2, 608.2h): the object is the event group's first member.
    pub(super) fn fill_event<G: EmitStore + ?Sized>(
        &self,
        g: &mut G,
        f: &pf::Filter,
        cx: &mut FilterCx,
    ) {
        if !f.reads_event_player() {
            return;
        }
        cx.event_player = crate::trigger::player::event_seat(g, self.stack_obj);
        // Scoped wrong engine (CR 603.2, 608.2h): no object, so every candidate is "other".
        if gx_state::mutant::on("event-object-unread") {
            return;
        }
        let departed = f.combat_history().is_some();
        cx.event_object = self
            .group
            .and_then(|at| crate::trigger::held::group_object(g.regions().targets, at, departed))
            .and_then(|first| Self::group_member_at(g, first))
            .map_or(0, ObjRef::to_u32);
    }

    /// The slot in which object `v` is read as it is now ([`here`](crate::act::lki::here) with the resolving
    /// ability's event group); no object below [`SEAT_LIMIT`].
    #[inline]
    pub(super) fn here<G: EmitStore + ?Sized>(&self, g: &mut G, v: u32) -> Option<usize> {
        if v < SEAT_LIMIT {
            return None;
        }
        crate::act::lki::here(g, self.group, v)
    }

    /// Whether event-group member `o` passes `f`: one that phased out is read as it last was (CR 702.26b,
    /// 608.2h), and skipped when that is not known; pure `EVENT_GROUP` passes any other live or
    /// departed member directly, while extra clauses/atoms test live `chars`
    /// or held LKI. Caller pulled `ViewId::Chars` when `f` has extra clauses/atoms.
    fn group_member_passes<G: EmitStore + Source + ?Sized>(
        &self,
        g: &mut G,
        d: &G::Derived,
        f: &pf::Filter,
        o: ObjRef,
    ) -> bool
    where
        G::Derived: Buffer,
    {
        let raw = o.to_u32();
        let si = self.here(g, raw);
        if si.is_some_and(|si| {
            g.regions()
                .slots
                .get(si)
                .is_none_or(|s| s.status & status::PHASED_OUT != 0)
        }) {
            return false;
        }
        if f.n == 0 && f.atoms_n == 1 {
            return !si.is_some_and(|si| lost_creature(d, si));
        }
        let source = self.ctx_of(Ctx::Source);
        let mut cx = FilterCx {
            controller: self.ctx_of(Ctx::Controller) as u8,
            source,
            attached: if f.reads_attached() {
                crate::act::lki::attached_for_filter(g, self.group, source)
            } else {
                0
            },
            source_card: if f.reads_source_card() {
                crate::act::lki::source_card_for_resolving(g, source)
            } else {
                0
            },
            // CR 107.3a: the X the spell or ability announced.
            x: gx_prog::filter::x_i16(self.ctx_of(Ctx::X)),
            protector: crate::chosen::protector_cx(g, f, source),
            // CR 510.2: the source's damage seats, read only for the history atom.
            mark: crate::target::mark_of(g, f, source),
            ..FilterCx::default()
        };
        self.fill_names(g, d, f, &mut cx);
        // CR 607.2, 608.2d: resolving or source entry choice.
        crate::chosen::fill_resolving(g, f, &mut cx, self.stack_obj);
        self.fill_event(g, f, &mut cx); // CR 603.2
        crate::filter_cx::regs::fill(&mut cx, f, &self.regs.r, self.regs.dead); // CR 608.2h
        crate::filter_cx::targets::fill_resolving(g, d, f, &mut cx, self.stack_obj); // CR 608.2b, 115.3
        let prog = self.work.derive.prog;
        if let Some(si) = si {
            let v = d.view();
            let Some(e) = chars::get(&v, si) else {
                return false;
            };
            let mut c = chars::candidate(prog, &e, raw, f, g.regions().slots.get(si));
            let r = g.regions();
            let st = (&*r.slots, &*r.counter_spill);
            chars::fill_counters(&mut c, f, st.1, st.0.get(si)); // CR 122.1
            chars::fill_worn(&mut c, f, (&v, prog), st, (si, cx.controller));
            chars::fill_face(
                &mut c,
                f,
                ((v.chars_spill, &*r.patches), prog),
                r.slots.get(si),
                &e,
            ); // CR 702.29b, 702.51a
            crate::trigger::suspend::fill_given(&mut c, f, &r, si); // CR 702.62a
            if f.reads_defender() {
                c.defender = crate::control::combat::defender_code(&r, &v, si, cx.controller, f);
                c.blocked_by =
                    crate::control::combat::blocked_by_bits(&r, f, raw, &cx, self.stack_obj);
                crate::facts::fill_object_facts(&mut c, &r, si);
            }
            crate::facts::fill_damage_pair(&mut c, f, &r, &cx, raw);
            crate::filter_cx::shared::fill(&mut c, f, g, (&v, prog), (si, &cx)); // CR 109.3
            return pf::test(f, &c, &cx);
        }
        let Some(e) = crate::act::held_lki(g, self.group, raw) else {
            return false;
        };
        // CR 903.3, 707.2: departed physical card keeps its slot marker; token or copy has none.
        let slot = crate::act::lki_card_slot(g.regions().slots, &e, raw);
        let mut c = gx_view::chars::candidate(prog, &e, raw, f, slot);
        self.fill_departed_attack(g, (&mut c, f), (raw, cx.controller));
        crate::facts::fill_turn_history_obj(&mut c, f, g, self.group, raw);
        crate::facts::fill_damage_pair(&mut c, f, &g.regions(), &cx, raw);
        gx_view::chars::fill_family(&mut c, f, (&[][..], &*g.regions().patches), prog, &e); // CR 702.51a: the face it had
        crate::filter_cx::shared::fill_departed(&mut c, f, g, (&d.view(), prog), (&e, &cx)); // CR 109.3
        pf::test(f, &c, &cx)
    }

    /// Whom the departed object `o` was attacking as it left, as `you` reads it, for a filter that asks
    /// (CR 608.2h, 508.1b).
    #[inline]
    pub(super) fn fill_departed_attack<G: EmitStore + ?Sized>(
        &self,
        g: &mut G,
        (c, f): (&mut pf::Candidate, &pf::Filter),
        (o, you): (u32, u8),
    ) {
        if f.reads_defender() {
            c.defender = crate::control::combat::departed_code(g, (self.group, o), you, f);
        }
    }

    /// Resolves one `targets`-pool event-group entry to its member `ObjRef`:
    /// `incarnation != 0` is a live `ObjRef`; `incarnation == 0` names a stored
    /// LKI row index whose `old` is the departed member's `ObjRef`.
    pub(crate) fn group_member_at<G: EmitStore + ?Sized>(g: &mut G, pos: usize) -> Option<ObjRef> {
        let r = g.regions();
        let t = *r.targets.get(pos)?;
        if t.incarnation != 0 {
            return Some(t);
        }
        let row = usize::from(t.slot);
        let free = r
            .lki_free
            .get(row / 32)
            .is_none_or(|w| w & (1 << (row % 32)) != 0);
        (!free)
            .then(|| r.lki.get(row).map(|l| ObjRef::from_u32(l.old)))
            .flatten()
    }

    /// First event-group member at or after `idx` passing `f`.
    fn first_group_match<G: EmitStore + Source + ?Sized>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        f: &pf::Filter,
        idx: usize,
        pc: u16,
    ) -> Result<Option<u32>, ExecError>
    where
        G::Derived: Buffer,
    {
        let Some((first, count)) = self.group_run(g) else {
            return Ok(None);
        };
        if idx < count && (!(f.n == 0 && f.atoms_n == 1) || group_recheck()) {
            self.work
                .derive
                .pull(&*g, d, ViewId::Chars)
                .map_err(derive_err(pc))?;
        }
        self.blocked_known(g, f, pc)?; // CR 608.2h
        for i in idx..count {
            let Some(o) = Self::group_member_at(g, first + i) else {
                continue;
            };
            if self.group_member_passes(g, d, f, o) {
                return Ok(Some(o.to_u32()));
            }
        }
        Ok(None)
    }

    /// Index of `raw` inside the resolving event group, if present. Falls back
    /// to slot equality when the loop body moved/exiled/destroyed the member
    /// (`exec::moved` rewrites the register to the slot's new incarnation).
    fn group_pos<G: EmitStore + ?Sized>(&self, g: &mut G, raw: u32) -> Option<usize> {
        if raw < SEAT_LIMIT {
            return None;
        }
        let (first, count) = self.group_run(g)?;
        let mut by_slot = None;
        let slot = ObjRef::from_u32(raw).slot;
        for i in 0..count {
            let Some(o) = Self::group_member_at(g, first + i) else {
                continue;
            };
            if o.to_u32() == raw {
                return Some(i);
            }
            if by_slot.is_none() && o.slot == slot {
                by_slot = Some(i);
            }
        }
        by_slot
    }

    /// The cards of the trigger's event that its group had no room for ([`counts_all`](crate::trigger::counts_all)).
    fn counted_apart<G: EmitStore + ?Sized>(&self, g: &mut G) -> u32 {
        let r = g.regions();
        gx_state::store::resolve(r.slots, ObjRef::from_u32(self.stack_obj))
            .and_then(|si| r.slots.get(usize::from(si)))
            .filter(|s| s.cast_flags & PROGRAM != 0)
            .filter(|s| crate::trigger::counts_all(self.work.derive.prog, s.stack_ability))
            .map_or(0, |s| s.counters_1 & 0xFFFF)
    }

    /// Count of event-group members passing `f` (departed members and those that phased out still count, by
    /// what was last known of them; CR 608.2h, 702.26b).
    fn count_group<G: EmitStore + Source + ?Sized>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        f: &pf::Filter,
        pc: u16,
    ) -> Result<u32, ExecError>
    where
        G::Derived: Buffer,
    {
        let Some((first, count)) = self.group_run(g) else {
            return Ok(0);
        };
        if f.n == 0 && f.atoms_n == 1 {
            let r = g.regions();
            let Some(members) = r.targets.get(first..first + count) else {
                return Ok(0);
            };
            let mut n = 0u32;
            for &t in members {
                let phased_out = t.incarnation != 0
                    && gx_state::store::resolve(r.slots, t).is_some_and(|si| {
                        r.slots
                            .get(usize::from(si))
                            .is_some_and(|s| s.status & status::PHASED_OUT != 0)
                    });
                if !phased_out {
                    n += 1;
                }
            }
            return Ok(n + self.counted_apart(g));
        }
        self.work
            .derive
            .pull(&*g, d, ViewId::Chars)
            .map_err(derive_err(pc))?;
        self.blocked_known(g, f, pc)?; // CR 608.2h
        let mut n = 0u32;
        for i in 0..count {
            let Some(o) = Self::group_member_at(g, first + i) else {
                continue;
            };
            if self.group_member_passes(g, d, f, o) {
                n += 1;
            }
        }
        Ok(n)
    }

    /// Whether the resolving stack object has a target filter reading an earlier target's
    /// controller (same-controller pair, CR 608.2b).
    fn shares_target_controller<G: EmitStore + ?Sized>(&self, g: &mut G) -> bool {
        let Some(si) =
            gx_state::store::resolve(g.regions().slots, ObjRef::from_u32(self.stack_obj))
        else {
            return false;
        };
        let Some(s) = g.regions().slots.get(usize::from(si)) else {
            return false;
        };
        crate::control::resolve::effect_of(self.work.derive.prog, s).is_some_and(|sp| {
            sp.targets
                .iter()
                .any(|t| t.filter.reads_target_controller())
        })
    }

    /// Handles `Opcode::Get` on a dead register: on a same-controller pair, reads the controller
    /// of the illegal target from the live/phased-out permanent (CR 608.2b) or LKI (`0x7E9C`,
    /// CR 608.2h); any other dead register stays dead so unrelated effects cannot read an illegal
    /// target (CR 608.2b).
    fn get_dead<G: EmitStore + Source + ?Sized>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        a: Arg,
        b: Arg,
        prop: u16,
        pc: u16,
    ) -> Result<(), ExecError>
    where
        G::Derived: Buffer,
    {
        if prop as u8 == prop::CONTROLLER
            && let Arg::Reg(r) = b
            && let Some(&t) = self.regs.r.get(usize::from(r))
            && t >= SEAT_LIMIT
            && t != crate::exec::UNCHOSEN
            && self.shares_target_controller(g)
        {
            if !gx_state::mutant::on("dead-live-target-controller-unread")
                && let Some(si) = gx_state::store::resolve(g.regions().slots, ObjRef::from_u32(t))
            {
                self.work
                    .derive
                    .pull(&*g, d, ViewId::Chars)
                    .map_err(derive_err(pc))?;
                let ctl = gx_view::chars::get(&d.view(), usize::from(si))
                    .map(|e| e.controller())
                    .or_else(|| {
                        g.regions()
                            .slots
                            .get(usize::from(si))
                            .map(|s| s.controller())
                    });
                if let Some(ctl) = ctl {
                    self.set(a, u32::from(ctl));
                    return Ok(());
                }
            }
            if let Some(ctl) = crate::act::held_lki(g, self.group, t)
                .map(|e| e.controller())
                .or_else(|| crate::act::left_types::controller_of(g, t))
            {
                self.set(a, u32::from(ctl));
                return Ok(());
            }
        }
        if let Arg::Reg(r) = a {
            self.regs.dead |= 1 << r;
        }
        Ok(())
    }

    /// Runs `FOR_EACH_OBJ`, `FOR_EACH_SEAT`, `COUNT` or `GET`.
    pub(super) fn each_step<G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        routine: &Routine<'_>,
        ins: &Instr,
        pc: u16,
    ) -> Result<(), ExecError>
    where
        G::Derived: Buffer,
    {
        let op = ins.op;
        let [a, b, c] = ins.args;
        match op {
            Opcode::ForEachObj => {
                let f = Self::filter_at(routine, b, pc, op)?;
                let first = if f.is_event_group() {
                    self.first_group_match(g, d, &f, 0, pc)?
                } else {
                    self.work
                        .derive
                        .pull(&*g, d, ViewId::Chars)
                        .map_err(derive_err(pc))?;
                    self.first_match(g, d, &f, 0, pc)?
                };
                match first {
                    Some(o) => self.set(a, o),
                    None => self.pc = Self::imm(c),
                }
            }
            Opcode::ForEachSeat => match self.visited(g, routine, b, None, pc)? {
                Some(s) => self.set(a, s),
                None => self.pc = Self::imm(c),
            },
            Opcode::Count => {
                let f = Self::filter_at(routine, b, pc, op)?;
                let n = if f.is_event_group() {
                    self.count_group(g, d, &f, pc)?
                } else if let Some(n) = self.attached_then(g, &f) {
                    n
                } else {
                    self.work
                        .derive
                        .pull(&*g, d, ViewId::Chars)
                        .map_err(derive_err(pc))?;
                    let (mut n, mut from) = (0u32, 0usize);
                    while let Some(o) = self.first_match(g, d, &f, from, pc)? {
                        n += 1;
                        from = usize::from(ObjRef::from_u32(o).slot) + 1;
                    }
                    n
                };
                self.set(a, n);
            }
            Opcode::Get => {
                let prop = Self::imm(c);
                let Some(v) = self.val(routine, b, pc, op)? else {
                    self.get_dead(g, d, a, b, prop, pc)?;
                    return Ok(());
                };
                match self.get_or_lki(g, d, v, prop, pc)? {
                    Some(x) => self.set(a, x),
                    // CR 608.2b: an object that is gone leaves the register dead.
                    None => {
                        if let Arg::Reg(r) = a {
                            self.regs.dead |= 1 << r;
                        }
                    }
                }
            }
            other => return Err(ExecError::Unsupported(other)),
        }
        Ok(())
    }

    /// Seat-valued `GET` properties (`LIFE` to `MAX_SPEED`): `Some(val)`, else `None`.
    pub(crate) fn seat_prop<G: EmitStore + ?Sized>(
        g: &mut G,
        v: u32,
        p: &mut u8,
        arg: u8,
    ) -> Option<Option<u32>> {
        // CR 115.4, 608.2h: seat (< SEAT_LIMIT) returns itself; object falls through to CONTROLLER.
        if *p == prop::PLAYER_OR_CONTROLLER {
            if v < SEAT_LIMIT {
                return Some(((v as usize) < seats(g) && !left(g, v as u8)).then_some(v));
            }
            *p = prop::CONTROLLER;
            return None;
        }
        if *p == prop::EXCESS {
            return Some(Some(crate::replace::excess::read(g, v)));
        }
        if !prop::SEAT_PROPS.contains(p) {
            return None;
        }
        // CR 903.8, 601.2i: the object's own slot keeps how often that commander was cast.
        if *p == prop::CMDR_CASTS && v >= SEAT_LIMIT {
            // Engine point (CR 903.8, 601.2i): wrong, the card has never been cast.
            if gx_state::mutant::on("commander-casts-of-unread") {
                return Some(Some(0));
            }
            let slot = ObjRef::from_u32(v).slot;
            return Some(Some(u32::from(crate::control::commander::casts_of(
                g, slot,
            ))));
        }
        let s = usize::try_from(v).ok().filter(|&s| s < seats(g));
        Some(match *p {
            // CR 800.4g: who is in the set now, for a loop that visits them all.
            prop::SEAT_BIT if arg != 0 => s.map(|me| {
                let set = u16::from(arg - 1);
                let all =
                    (0..seats(g)).filter(|&k| seat_from(g, (k, me), set, 0) == Some(k as u32));
                all.fold(u32::from(set) << seat_set::KEPT, |w, k| w | 1 << k)
            }),
            prop::SEAT_BIT => s.map(|i| 1 << i),
            prop::LIFE => s.and_then(|i| g.regions().seats.get(i).map(|x| x.life as u32)),
            prop::MONARCH => Self::monarch_of(g, v, arg),
            prop::CITYS_BLESSING => {
                s.map(|i| u32::from(crate::trigger::cond::blessed_row(g, i as u8)))
            }
            prop::ENDURING_STORY => {
                s.map(|i| u32::from(crate::trigger::cond::story_row(g, i as u8)))
            }
            prop::ATTACKED_THIS_TURN => {
                s.map(|i| u32::from(crate::trigger::cond::attacked_this_turn(g, i as u8)))
            }
            prop::SPEED => s.and_then(|i| g.regions().seats.get(i).map(|x| u32::from(x.speed))),
            // CR 500.1, 102.1: whether the seat is in the timing window the high byte names.
            prop::STEP if arg != 0 => s.map(|i| {
                u32::from(crate::control::cast::turn_bound::combat_window_ok(
                    g, i as u8, arg,
                ))
            }),
            prop::STEP => s.map(|_| u32::from(g.regions().turn_plan.cursor)), // CR 500.1
            prop::CMDR_CASTS => s.map(|i| crate::control::commander::casts(g, i as u8)),
            // Engine point (CR 309.7; wrong): the completed count reads 0.
            prop::DUNGEONS_DONE if gx_state::mutant::on("dungeons-done-reads-zero") => s.map(|_| 0),
            // CR 309.7, 701.49c: the dungeons the seat has completed.
            prop::DUNGEONS_DONE => s.and_then(|i| {
                g.regions()
                    .seat_facts
                    .get(i)
                    .map(|f| u32::from(f.dungeons_done))
            }),
            // CR 103.4, 119.1: the life total it started with.
            prop::START_LIFE => s
                .and_then(|i| gx_view::derive::start_life(g.regions().seat_facts, i))
                .map(|n| n as u32),
            prop::DAY_NIGHT => s.map(|_| u32::from(g.regions().header.day_night)), // CR 732.1
            prop::SPELLS_PREV_MAX => s.map(|_| u32::from(g.regions().header.spells_prev_max)), // CR 603.4
            _ => s.and_then(|i| g.regions().seats.get(i).map(|x| u32::from(x.speed >= 4))),
        })
    }

    /// Decodes a `KICKS`, `KICK_0` or `KICK_1` property from masked kick bits
    /// `f` (`cast_flags & kick::MASK`, CR 702.33d-f).
    #[inline]
    fn decode_kick(f: u16, p: u8) -> u32 {
        match p {
            prop::KICKS => mutants::kicks(gx_prog::casting::kick::total(f)),
            prop::KICK_0 => u32::from(f & 1),
            prop::KICK_1 => u32::from((f >> 1) & 1),
            _ => 0,
        }
    }

    /// `GET` of `PIPS` (CR 700.5): the mana symbols of the colours in `mask`
    /// (WUBRG bits 0 to 4) in the mana cost of the permanent `v` names, as its
    /// copiable values give it (CR 707.2): a symbol counts once when it is
    /// of any colour in the mask, hybrid or not, a generic or colourless
    /// symbol never, and a face-down permanent or a token with no cost
    /// counts none (CR 708.2). A departed object has the cost it last had (CR 608.2h).
    fn pips_of<G: EmitStore + Source + ?Sized>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        v: u32,
        mask: u8,
        pc: u16,
    ) -> Result<Option<u32>, ExecError>
    where
        G::Derived: Buffer,
    {
        self.work
            .derive
            .pull(&*g, d, ViewId::Chars)
            .map_err(derive_err(pc))?;
        let si = live(g, v);
        let e = match si {
            Some(si) => gx_view::chars::get(&d.view(), si),
            // Engine point (CR 608.2h): wrong, an object that left has no mana cost.
            None if gx_state::mutant::on("mana-symbols-held-cost-lost") => None,
            None => crate::act::held_lki(g, self.group, v),
        };
        let Some(e) = e else {
            return Ok(None);
        };
        // The count is `gx-view`'s, shared with the cast path (a cost reduction
        // by devotion, `control::cast::affinity`).
        let (f, prog) = (g.facts(), self.work.derive.prog);
        // No slot holds a departed object.
        let si = si.unwrap_or(usize::MAX);
        Ok(Some(gx_view::chars::devotion::symbols(
            prog, &f, &e, si, mask,
        )))
    }

    /// `GET #CONTROL_ENDS` of slot `si`: 1 when a layer-2 control effect that
    /// can end reaches it, else 0 (`gx_view::ce::ending`).
    fn control_ends<G: EmitStore + Source + ?Sized>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        si: usize,
        pc: u16,
    ) -> Result<Option<u32>, ExecError>
    where
        G::Derived: Buffer,
    {
        self.work
            .derive
            .pull(&*g, d, ViewId::Chars)
            .map_err(derive_err(pc))?;
        let (f, prog) = (g.facts(), self.work.derive.prog);
        let ends = gx_view::ce::ending::control_ends_on(&f, &d.view(), prog, si);
        Ok(Some(u32::from(ends)))
    }

    /// How often the permanent in slot `si` has mutated (CR 702.140c).
    fn mutated<G: EmitStore + Source + ?Sized>(g: &mut G, si: usize) -> u32 {
        let (r, (piles, _)) = g.regions_piles();
        let times = gx_state::event::emit::pile::times_mutated;
        r.slots.get(si).map_or(0, |s| times(piles, s))
    }

    /// `GET` of [`gx_prog::filter::prop::STATION_POWER`] for the live slot `si` (CR 702.184c).
    fn station_power<G: EmitStore + Source + ?Sized>(&self, g: &G, d: &G::Derived, si: usize) -> u32
    where
        G::Derived: Buffer,
    {
        let n =
            crate::control::player_rules::station_power(self.work.derive.prog, g, &d.view(), si);
        i32::from(n) as u32
    }

    /// `GET` of `DAMAGE` (CR 120.3e): the damage marked on slot `si` now.
    fn marked<G: EmitStore + ?Sized>(g: &mut G, si: usize) -> Option<u32> {
        g.regions().slots.get(si).map(|s| u32::from(s.damage))
    }

    /// [`Exec::get`] of an object that is gone: a departed ability source or event-group
    /// member reads its held LKI (CR 113.7a, 603.10a, 608.2h).
    fn get_departed<G: EmitStore + Source + ?Sized>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        v: u32,
        p: u8,
        pc: u16,
    ) -> Result<Option<u32>, ExecError>
    where
        G::Derived: Buffer,
    {
        if p == prop::OWNER {
            return Ok(crate::act::held_lki_owner(g, self.group, v));
        }
        if matches!(p, prop::ATTACHED | prop::HOST_LKI) {
            return Ok(crate::act::lki::held_lki_host_for(g, self.group, v, p));
        }
        if matches!(p, prop::KICKS | prop::KICK_0 | prop::KICK_1) {
            return Ok(
                crate::act::lki::held_lki_kicks(g, self.group, v).map(|f| Self::decode_kick(f, p))
            );
        }
        if p == prop::ATTACKED {
            self.work
                .derive
                .pull(&*g, d, ViewId::Chars)
                .map_err(derive_err(pc))?;
            return Ok(attacked_by::departed(g, &d.view(), self.group, v));
        }
        let Some(e) = crate::act::held_lki(g, self.group, v) else {
            return Ok((p == prop::CONTROLLER)
                .then(|| crate::act::left_types::controller_of(g, v).map(u32::from))
                .flatten());
        };
        Ok(match p {
            // Engine point: a departed object's controller is not read (CR 701.44c).
            prop::CONTROLLER if gx_state::mutant::on("lki-controller-unread") => None,
            // CR 608.2h: as often as it had when it left.
            prop::TIMES_MUTATED => Some(crate::act::lki::kept_mutated(&e)),
            // CR 702.184c, 608.2h: a gone station creature's last-known size, under the rule now.
            prop::STATION_POWER if gx_state::mutant::on("station-lki-reads-power") => {
                number(&e, prop::POWER)
            }
            prop::STATION_POWER => {
                self.work
                    .derive
                    .pull(&*g, d, ViewId::Chars)
                    .map_err(derive_err(pc))?;
                let n = crate::control::player_rules::station_power_lki(
                    self.work.derive.prog,
                    &*g,
                    &d.view(),
                    v,
                    &e,
                );
                Some(i32::from(n) as u32)
            }
            _ => number(&e, p),
        })
    }

    /// The Ring-bearer of seat `v` (CR 701.54e).
    fn bearer_of<G: EmitStore + Source + ?Sized>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        v: u32,
        pc: u16,
    ) -> Result<Option<u32>, ExecError>
    where
        G::Derived: Buffer,
    {
        let derive = &mut self.work.derive;
        derive.pull(&*g, d, ViewId::Chars).map_err(derive_err(pc))?;
        let prog = derive.prog;
        Ok(ring_bearer_of(g, &d.view(), prog, v))
    }

    /// The properties the resolving ability or its frame holds; `None` for every other `p`.
    #[inline]
    fn of_ability<G: EmitStore + Source + ?Sized>(
        &self,
        g: &mut G,
        v: u32,
        p: u8,
        arg: u8,
    ) -> Option<Option<u32>> {
        Some(match p {
            prop::MANA_SPENT => Some(crate::mana::spent::read(g, self.group, v, arg)),
            prop::CHOSEN | prop::SECRET => self.choice_of(g, p, v, arg),
            _ if crate::trigger::BESIDE.contains(&p) => {
                crate::trigger::beside(g, self.stack_obj, p)
            }
            prop::DEALT => Some(self.dealt(g, v, arg)),
            prop::MODES_CHOSEN => {
                let (prog, o) = (self.work.derive.prog, ObjRef::from_u32(v));
                crate::control::cast::modes::chooser::chosen_by_controller(g, prog, o)
            }
            // CR 508.5; arg != 0 keeps a defending player who left the game for LKI reads (CR 800.4i).
            prop::DEFENDING => {
                let s = if arg != 0 {
                    defended::defending_player_lki(g, v, self.stack_obj)
                } else {
                    defended::defending_player(g, v, self.stack_obj)
                };
                (s != gx_prog::filter::NO_DEFENDING).then(|| u32::from(s))
            }
            _ => return None,
        })
    }

    /// `GET`: property `p` of `v`; `arg` is the colour mask of [`PIPS`].
    pub(super) fn get<G: EmitStore + Source + ?Sized>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        v: u32,
        mut p: u8,
        arg: u8,
        pc: u16,
    ) -> Result<Option<u32>, ExecError>
    where
        G::Derived: Buffer,
    {
        if let Some(ans) = Self::seat_prop(g, v, &mut p, arg) {
            return Ok(ans);
        }
        if p == PIPS {
            return self.pips_of(g, d, v, arg, pc);
        }
        let own = (v, p, self.stack_obj);
        if let Some(a) = enchanted::get(g, d, &mut self.work.derive, own).map_err(derive_err(pc))? {
            return Ok(a);
        }
        if let Some(a) = self.of_ability(g, v, p, arg) {
            return Ok(a);
        }
        if p == prop::PARTY {
            return self.party_of(g, d, v, pc);
        }
        if p == prop::MORE_VOTES {
            return self.more_votes(g, d, (v, arg != 0), pc);
        }
        if p == prop::RING_BEARER {
            return self.bearer_of(g, d, v, pc);
        }
        // CR 108.3, 608.2h: the host as it is now, else as it was when it left.
        if p == prop::HOST_OWNER {
            return Ok(match self.get(g, d, v, prop::ATTACHED, 0, pc)? {
                Some(host) => self.get(g, d, host, prop::OWNER, 0, pc)?,
                None => crate::act::lki::departed_host_owner(g),
            });
        }
        let me = self.ctx_of(Ctx::Controller) as u8;
        if let Some(w) = crate::facts::get_prop(g, self.group, v, (p, arg), me) {
            return Ok(Some(w));
        }
        let Some(si) = self.here(g, v) else {
            return self.get_departed(g, d, v, p, pc);
        };
        if p == prop::OWNER {
            return Ok(g.regions().slots.get(si).map(|s| u32::from(s.owner())));
        }
        if p == prop::DAMAGE {
            return Ok(Self::marked(g, si));
        }
        if p == prop::TIMES_MUTATED {
            return Ok(Some(Self::mutated(g, si)));
        }
        // CR 613.1b, 611.2a: whether a control effect that can end reaches it.
        if p == prop::CONTROL_ENDS {
            return self.control_ends(g, d, si, pc);
        }
        // CR 301.5, 303.4, 603.10c, 702.26b: a resolving live `Unattach`/re-`Attach`
        // trigger reads its captured pre-batch host LKI; otherwise live, phased-in link.
        if matches!(p, prop::ATTACHED | prop::HOST_LKI) {
            if let Some(host) = crate::act::lki::held_live_lki_host(g, self.group, v) {
                return Ok(host);
            }
            let host = crate::trigger::attached_of(g.regions().slots, v);
            return Ok((host != 0).then_some(host));
        }
        if matches!(p, prop::KICKS | prop::KICK_0 | prop::KICK_1) {
            let kicks = g.regions().slots.get(si).map(crate::act::lki::slot_kicks);
            return Ok(kicks.map(|f| Self::decode_kick(f, p)));
        }
        self.work
            .derive
            .pull(&*g, d, ViewId::Chars)
            .map_err(derive_err(pc))?;
        let e = gx_view::chars::get(&d.view(), si);
        Ok(match p {
            prop::CONTROLLER => match e {
                Some(e) => Some(u32::from(e.controller())),
                None => g.regions().slots.get(si).map(|s| u32::from(s.controller())),
            },
            // CR 120.3, 506.3, 508.1b: whom the attacker attacks now.
            prop::ATTACKED => attacked_by::of(g, &d.view(), si),
            // CR 113.7a: an ability on the stack, whose source may be gone.
            prop::SOURCE_OF => (g.regions().slots.get(si).map(|s| s.stack_source))
                .filter(|&s| s != 0 && s != gx_state::event::emit::SOURCELESS),
            prop::MANA_VALUE => e.map(|e| spell_value(g, self.work.derive.prog, si, &e)),
            // CR 702.184c: a station cost's number, through any rule that makes it use toughness.
            prop::STATION_POWER => e.map(|_| self.station_power(g, d, si)),
            _ => e.and_then(|e| number(&e, p)),
        })
    }

    /// `NEXT` over a `FOR_EACH_OBJ` or `FOR_EACH_SEAT` head `h` at `head`:
    /// the next member after the loop register's, back to the op after the
    /// head; past the last it falls through.
    pub(super) fn next_each<G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        routine: &Routine<'_>,
        h: &Instr,
        head: u16,
        pc: u16,
    ) -> Result<(), ExecError>
    where
        G::Derived: Buffer,
    {
        let [dst, b, _] = h.args;
        let cur = self.val(routine, dst, pc, Opcode::Next)?;
        let next = if h.op == Opcode::ForEachObj {
            let f = Self::filter_at(routine, b, pc, Opcode::Next)?;
            if f.is_event_group() {
                if let Some(pos) = cur.and_then(|v| self.group_pos(g, v)) {
                    self.first_group_match(g, d, &f, pos + 1, pc)?
                } else {
                    None
                }
            } else {
                self.work
                    .derive
                    .pull(&*g, d, ViewId::Chars)
                    .map_err(derive_err(pc))?;
                let from = match cur {
                    Some(v) if v >= SEAT_LIMIT => usize::from(ObjRef::from_u32(v).slot) + 1,
                    _ => usize::MAX,
                };
                self.first_match(g, d, &f, from, pc)?
            }
        } else {
            self.visited(g, routine, b, Some(cur), pc)?
        };
        let stop = mutants::first_card_only() && h.op == Opcode::ForEachObj;
        if let Some(x) = next.filter(|_| !stop) {
            self.set(dst, x);
            self.pc = head.wrapping_add(1);
        }
        Ok(())
    }
}
