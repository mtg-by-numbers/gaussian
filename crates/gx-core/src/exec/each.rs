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
use gx_prog::spell::FlexKind;
use gx_state::event::EmitStore;
use gx_state::store::ObjRef;
use gx_state::zone::{self, status};
use gx_view::ce::part::{copy_val, zone_bit};
use gx_view::derive::{Buffer, Source, ViewId};

use super::{Exec, ExecError, LEFT_AT, Routine, SEAT_LIMIT, derive_err, live, seats};
use crate::control::combat::defended;

use prop::PIPS;

/// The `GET` of `prop::ATTACKED` (M1Z-10, CR 120.3, 506.3).
#[path = "attacked_by.rs"]
pub mod attacked_by;

/// The `GET` of `prop::COLOR_COUNT` (CR 105.2).
#[path = "colour_count.rs"]
mod colour_count;

/// The wrong-engine switches of the loop and query ops (CR 608.2j, 608.2k).
#[path = "each_mutants.rs"]
mod mutants;
use mutants::{group_recheck, lost_creature, related_colour_fails};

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
    fn filter_at(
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

    /// The first slot from `from` whose object passes `f` for the
    /// ability's controller, as an ObjRef. Caller pulled `ViewId::Chars`.
    fn first_match<G: EmitStore + Source + ?Sized>(
        &self,
        g: &mut G,
        d: &G::Derived,
        f: &pf::Filter,
        from: usize,
    ) -> Option<u32>
    where
        G::Derived: Buffer,
    {
        let source = self.ctx_of(Ctx::Source);
        let mut cx = FilterCx {
            controller: self.ctx_of(Ctx::Controller) as u8,
            source,
            attached: if f.reads_attached() {
                crate::trigger::attached_of(g.regions().slots, source)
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
        // CR 607.2, 608.2d: the choice made as it resolves, else the ability's
        // source's own, read only for an atom that asks for it.
        crate::chosen::fill_resolving(g, f, &mut cx, self.stack_obj);
        // CR 608.2h: the values the routine computed before this op.
        crate::filter_cx::regs::fill(&mut cx, f, &self.regs.r, self.regs.dead);
        // CR 608.2b, 115.3: the targets the resolving object holds.
        crate::filter_cx::targets::fill_resolving(g, f, &mut cx, self.stack_obj);
        let prog = self.work.derive.prog;
        let v = d.view();
        let r = g.regions();
        let named = f.only_zone(zone_bit::BATTLEFIELD);
        for (si, s) in r.slots.iter().enumerate().skip(from) {
            if s.zone == zone::NONE || s.status & status::PHASED_OUT != 0 {
                continue;
            }
            let Some(e) = gx_view::chars::get_named(&v, named, si) else {
                continue;
            };
            let o = ObjRef {
                slot: si as u16,
                incarnation: s.incarnation,
            }
            .to_u32();
            let mut c = gx_view::chars::candidate(prog, &e, o, f, Some(s));
            // CR 122.1: the count of counters on the object.
            gx_view::chars::fill_counters(&mut c, f, r.counter_spill, Some(s));
            gx_view::chars::fill_worn(&mut c, f, (&v, prog), (r.slots, r.counter_spill), si);
            gx_view::chars::fill_face(&mut c, f, prog, Some(s), &e); // CR 702.29b, 702.51a
            // CR 508.1b: whom the creature attacks, from the combat table.
            if f.reads_defender() {
                c.defender = crate::control::combat::defender_code(&r, si, cx.controller, f);
                c.turn_history = crate::facts::turn_history_of(&r, si);
            }
            if pf::test(f, &c, &cx) && !related_colour_fails(f, &c) {
                return Some(o);
            }
        }
        None
    }

    /// The first seat at or after turn-order position `k` from the active
    /// seat in seat set `set` (`gx_prog::filter::seats`).
    fn first_seat<G: EmitStore + ?Sized>(&self, g: &mut G, set: u16, k: usize) -> Option<u32> {
        let n = seats(g);
        let left = u32::from(
            g.regions()
                .header
                .seat_fields
                .get(LEFT_AT)
                .copied()
                .unwrap_or(0),
        );
        let active = self.ctx_of(Ctx::Active) as usize;
        let me = self.ctx_of(Ctx::Controller) as usize;
        (k..n)
            .map(|i| (active + i) % n.max(1))
            .find(|&s| left & (1 << s) == 0 && (set == seat_set::ALL || s != me))
            .map(|s| s as u32)
    }

    /// Targets-pool slice `(first, count)` of the resolving batch trigger's
    /// event group, if any (CR 603.2c).
    pub(super) fn group_run<G: EmitStore + ?Sized>(&self, g: &mut G) -> Option<(usize, usize)> {
        let at = self.group?;
        let (first, count) = gx_state::event::stack_word::run(at)?;
        let end = first.checked_add(count)?;
        (end <= g.regions().targets.len()).then_some((first, count))
    }

    /// Whether event-group member `o` passes `f`: a live phased-out member is
    /// skipped (CR 702.26b); pure `EVENT_GROUP` passes any other live or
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
        let si = live(g, raw);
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
                crate::trigger::attached_of(g.regions().slots, source)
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
        // CR 607.2, 608.2d: the choice made as it resolves, else the ability's
        // source's own, read only for an atom that asks for it.
        crate::chosen::fill_resolving(g, f, &mut cx, self.stack_obj);
        // CR 608.2h: the values the routine computed before this op.
        crate::filter_cx::regs::fill(&mut cx, f, &self.regs.r, self.regs.dead);
        // CR 608.2b, 115.3: the targets the resolving object holds.
        crate::filter_cx::targets::fill_resolving(g, f, &mut cx, self.stack_obj);
        let prog = self.work.derive.prog;
        if let Some(si) = si {
            let v = d.view();
            let Some(e) = gx_view::chars::get(&v, si) else {
                return false;
            };
            let mut c = gx_view::chars::candidate(prog, &e, raw, f, g.regions().slots.get(si));
            // CR 122.1: the count of counters on the live object.
            let r = g.regions();
            gx_view::chars::fill_counters(&mut c, f, r.counter_spill, r.slots.get(si));
            gx_view::chars::fill_worn(&mut c, f, (&v, prog), (r.slots, r.counter_spill), si);
            gx_view::chars::fill_face(&mut c, f, prog, r.slots.get(si), &e); // CR 702.29b, 702.51a
            // CR 508.1b: whom the creature attacks, from the combat table.
            if f.reads_defender() {
                c.defender = crate::control::combat::defender_code(&r, si, cx.controller, f);
                c.turn_history = crate::facts::turn_history_of(&r, si);
            }
            return pf::test(f, &c, &cx);
        }
        let Some(e) = crate::act::held_lki(g, self.group, raw) else {
            return false;
        };
        // CR 903.3: a departed member that is a physical card still answers the
        // marker its slot keeps; a token or copy names no slot (903.3a, 707.2).
        let slot = crate::act::lki_card_slot(g.regions().slots, &e, raw);
        let mut c = gx_view::chars::candidate(prog, &e, raw, f, slot);
        crate::facts::fill_turn_history_obj(&mut c, f, g, self.group, raw);
        gx_view::chars::fill_family(&mut c, f, prog, &e); // CR 702.51a: the face it had
        pf::test(f, &c, &cx)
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

    /// Count of event-group members passing `f` (live phased-out members are
    /// skipped, CR 702.26b; departed members still count).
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
            return Ok(n);
        }
        self.work
            .derive
            .pull(&*g, d, ViewId::Chars)
            .map_err(derive_err(pc))?;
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
                    self.first_match(g, d, &f, 0)
                };
                match first {
                    Some(o) => self.set(a, o),
                    None => self.pc = Self::imm(c),
                }
            }
            Opcode::ForEachSeat => match self.first_seat(g, Self::imm(b), 0) {
                Some(s) => self.set(a, s),
                None => self.pc = Self::imm(c),
            },
            Opcode::Count => {
                let f = Self::filter_at(routine, b, pc, op)?;
                let n = if f.is_event_group() {
                    self.count_group(g, d, &f, pc)?
                } else {
                    self.work
                        .derive
                        .pull(&*g, d, ViewId::Chars)
                        .map_err(derive_err(pc))?;
                    let (mut n, mut from) = (0u32, 0usize);
                    while let Some(o) = self.first_match(g, d, &f, from) {
                        n += 1;
                        from = usize::from(ObjRef::from_u32(o).slot) + 1;
                    }
                    n
                };
                self.set(a, n);
            }
            Opcode::Get => {
                let Some(v) = self.val(routine, b, pc, op)? else {
                    if let Arg::Reg(r) = a {
                        self.regs.dead |= 1 << r;
                    }
                    return Ok(());
                };
                let prop = Self::imm(c);
                match self.get(g, d, v, prop as u8, (prop >> 8) as u8, pc)? {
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

    /// `GET` of `MONARCH` (CR 726.2, 726.3): 1 when seat `v` holds the monarch
    /// designation, 0 when it does not or nobody does; no value for a non-seat.
    fn monarch_of<G: EmitStore + ?Sized>(g: &mut G, v: u32) -> Option<u32> {
        let s = usize::try_from(v).ok().filter(|&s| s < seats(g))?;
        let bit = 1u8 << gx_state::event::designation::MONARCH;
        let rows = g.regions().seats;
        // Engine points: the read sees the crown on any seat; never sees it;
        // takes "no monarch" for the crown (CR 726.3).
        let held = if gx_state::mutant::on("monarch-read-any-seat") {
            rows.iter().any(|x| x.designations & bit != 0)
        } else {
            rows.get(s).is_some_and(|x| x.designations & bit != 0)
        };
        let none = gx_state::mutant::on("monarch-read-true-with-none")
            && !rows.iter().any(|x| x.designations & bit != 0);
        Some(u32::from(
            (held || none) && !gx_state::mutant::on("monarch-read-zero"),
        ))
    }

    /// Seat-valued `GET` properties (`LIFE`, `MONARCH`, `ATTACKED_THIS_TURN`,
    /// `SPEED`, `MAX_SPEED`): `Some(val)` for a seat property, `None` otherwise.
    fn seat_prop<G: EmitStore + ?Sized>(g: &mut G, v: u32, p: u8) -> Option<Option<u32>> {
        if !matches!(
            p,
            prop::LIFE | prop::MONARCH | prop::ATTACKED_THIS_TURN | prop::SPEED | prop::MAX_SPEED
        ) {
            return None;
        }
        let s = usize::try_from(v).ok().filter(|&s| s < seats(g));
        Some(match p {
            prop::LIFE => s.and_then(|i| g.regions().seats.get(i).map(|x| x.life as u32)),
            prop::MONARCH => Self::monarch_of(g, v),
            prop::ATTACKED_THIS_TURN => {
                s.map(|i| u32::from(crate::trigger::cond::attacked_this_turn(g, i as u8)))
            }
            prop::SPEED => s.and_then(|i| g.regions().seats.get(i).map(|x| u32::from(x.speed))),
            _ => s.and_then(|i| g.regions().seats.get(i).map(|x| u32::from(x.speed >= 4))),
        })
    }

    /// Decodes a `KICKS`, `KICK_0` or `KICK_1` property from masked kick bits
    /// `f` (`cast_flags & kick::MASK`, CR 702.33d-f).
    #[inline]
    fn decode_kick(f: u16, p: u8) -> u32 {
        match p {
            prop::KICKS => u32::from(gx_prog::casting::kick::total(f)),
            prop::KICK_0 => u32::from(f & 1),
            prop::KICK_1 => u32::from((f >> 1) & 1),
            _ => 0,
        }
    }

    /// `GET` of `PIPS` (CR 700.5): the mana symbols of the colours in `mask`
    /// (WUBRG bits 0 to 4) in the mana cost of the permanent `v` names, as its
    /// copiable values give it (CR 707.2): a hybrid or Phyrexian symbol counts
    /// once for each of its colours in the mask (CR 700.5a), a generic or
    /// colourless symbol never, and a face-down permanent, a token with no cost
    /// or a departed object counts none (CR 708.2).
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
        let Some(si) = live(g, v) else {
            return Ok(None);
        };
        self.work
            .derive
            .pull(&*g, d, ViewId::Chars)
            .map_err(derive_err(pc))?;
        let Some(e) = gx_view::chars::get(&d.view(), si) else {
            return Ok(None);
        };
        let (card, face) = (copy_val::card(e.copy), copy_val::face(e.copy));
        let prog = self.work.derive.prog;
        let has = |colour: u8| u32::from(mask >> colour & 1);
        let Some(spell) = prog
            .spell(card, face)
            .filter(|_| face & copy_val::PROFILE == 0)
        else {
            return Ok(Some(0));
        };
        let mut n: u32 = (0..5u8)
            .map(|k| has(k) * spell.cost.get(usize::from(k)).map_or(0, |&n| u32::from(n)))
            .sum();
        for f in prog.flex_pips(card, face) {
            n += match f.kind {
                FlexKind::Hybrid | FlexKind::HybridPhyrexian => has(f.a) + has(f.b),
                FlexKind::TwoGeneric | FlexKind::Phyrexian => has(f.a),
            };
        }
        Ok(Some(n))
    }

    /// `GET`: property `p` of the object `v` names; `arg` is the operand's
    /// high byte, the colour mask of [`PIPS`].
    fn get<G: EmitStore + Source + ?Sized>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        v: u32,
        p: u8,
        arg: u8,
        pc: u16,
    ) -> Result<Option<u32>, ExecError>
    where
        G::Derived: Buffer,
    {
        if let Some(ans) = Self::seat_prop(g, v, p) {
            return Ok(ans);
        }
        if p == PIPS {
            return self.pips_of(g, d, v, arg, pc);
        }
        if p == prop::MANA_SPENT {
            return Ok(Some(crate::mana::spent::read(g, self.group, v, arg)));
        }
        if p == prop::DEFENDING {
            return defended::get(g, d, &mut self.work.derive, v, self.stack_obj)
                .map_err(derive_err(pc));
        }
        if matches!(
            p,
            prop::GIFT_PROMISED | prop::GIFTED | prop::ALT_PAID | prop::RENOWNED | prop::CAST_FROM
        ) {
            let group = self.group;
            let w = crate::facts::of(g, group, v);
            return Ok(Some(match p {
                prop::GIFT_PROMISED | prop::ALT_PAID | prop::RENOWNED | prop::CAST_FROM => {
                    crate::facts::flag_prop(w, p)
                }
                _ => match gx_state::facts::get(w, gx_state::facts::REF_SEAT) {
                    0 => u32::from(gx_state::event::SEAT_NONE),
                    s => (s - 1) as u32,
                },
            }));
        }
        let Some(si) = live(g, v) else {
            // CR 113.7a, 603.10a, 608.2h: a departed ability source or
            // event-group member reads its held LKI.
            if p == prop::OWNER {
                return Ok(crate::act::held_lki_owner(g, self.group, v));
            }
            if p == prop::ATTACHED {
                return Ok(crate::act::lki::held_lki_host(g, self.group, v));
            }
            if matches!(p, prop::KICKS | prop::KICK_0 | prop::KICK_1) {
                return Ok(crate::act::lki::held_lki_kicks(g, self.group, v)
                    .map(|f| Self::decode_kick(f, p)));
            }
            let Some(e) = crate::act::held_lki(g, self.group, v) else {
                return Ok(None);
            };
            return Ok(match p {
                // Engine point: a departed object's controller is not read (CR 701.44c).
                prop::CONTROLLER if gx_state::mutant::on("lki-controller-unread") => None,
                prop::CONTROLLER => Some(u32::from(e.controller())),
                prop::POWER => Some(e.power as i32 as u32),
                prop::TOUGHNESS => Some(e.toughness as i32 as u32),
                prop::MANA_VALUE => Some(u32::from(e.mana_value)),
                prop::COLOR_COUNT => Some(colour_count::of(&e)),
                _ => None,
            });
        };
        if p == prop::OWNER {
            return Ok(g.regions().slots.get(si).map(|s| u32::from(s.owner())));
        }
        // CR 301.5, 303.4, 603.10c, 702.26b: a resolving live `Unattach`/re-`Attach`
        // trigger reads its captured pre-batch host LKI; otherwise live, phased-in link.
        if p == prop::ATTACHED {
            if let Some(host) = crate::act::lki::held_live_lki_host(g, self.group, v) {
                return Ok(host);
            }
            let host = crate::trigger::attached_of(g.regions().slots, v);
            return Ok((host != 0).then_some(host));
        }
        if matches!(p, prop::KICKS | prop::KICK_0 | prop::KICK_1) {
            return Ok(g
                .regions()
                .slots
                .get(si)
                .map(|sl| Self::decode_kick(crate::act::lki::slot_kicks(sl), p)));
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
            prop::POWER => e.map(|e| e.power as i32 as u32),
            prop::TOUGHNESS => e.map(|e| e.toughness as i32 as u32),
            prop::MANA_VALUE => e.map(|e| u32::from(e.mana_value)),
            // CR 105.2, 202.2: how many colours it is now.
            prop::COLOR_COUNT => e.map(|e| colour_count::of(&e)),
            // CR 120.3, 506.3, 508.1b: whom the attacker attacks now.
            prop::ATTACKED => attacked_by::of(g, &d.view(), si),
            _ => None,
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
                self.first_match(g, d, &f, from)
            }
        } else {
            let n = seats(g).max(1);
            let active = self.ctx_of(Ctx::Active) as usize;
            let k = match cur {
                Some(s) if (s as usize) < n => (s as usize + n - active % n) % n + 1,
                _ => n,
            };
            self.first_seat(g, Self::imm(b), k)
        };
        if let Some(x) = next {
            self.set(dst, x);
            self.pc = head.wrapping_add(1);
        }
        Ok(())
    }
}
