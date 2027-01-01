//! `gx-core::exec::counters`: the counter reader `COUNT_COUNTERS` and
//! `MOVE_COUNTERS` share over one slot (CR 122; [01](../../../../docs/hld/01-store-identity-zones.md)
//! "counter cells").
//!
//! Design: [02 "Op catalogue"](../../../../docs/hld/02-ir-program-filters.md#op-catalogue);
//! CR 107.2, 122.1. Counters of one kind live in one of three inline cells
//! (kind 8 bits, count 24) or in the counter spill pool, so a read walks the
//! cells this slot holds and stops at the first one of the kind. An ability
//! has no counters (122.1): `stack_source` marks a stack ability (a spell's
//! is 0), and a triggered ability keeps its event's amount in `counters_1`
//! (`08-triggers.md` "Event words"), so its cells are never counters.
//!
//! Cost: up to three cell compares, then the slot's spill chain.

use gx_prog::filter as pf;
use gx_prog::op::{Arg, Instr, Opcode};
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::zone;
use gx_view::derive::{Buffer, Source};

use super::{Exec, ExecError, Routine, live_existing};
use crate::replace::ReplError;

/// Counters of kind `id` on slot `si`: the inline cells, then the spill chain (01).
pub(crate) fn counters_on<G: EmitStore + ?Sized>(g: &mut G, si: usize, id: u8) -> u32 {
    let r = g.regions();
    let Some(s) = r.slots.get(si) else {
        return 0;
    };
    // CR 122.1: a counter is put on a permanent, a player or a card, never on
    // an ability.
    if s.stack_source != 0 {
        return 0;
    }
    // CR 122.1: kind 0 is no kind, the operand "of every kind": the total of
    // every cell the slot holds (each kind sits in one cell).
    let all = id == 0;
    let mut total = 0u32;
    for c in [s.counters_0, s.counters_1, s.counters_2] {
        if c != 0 && (all || c & 0xff == id as u32) {
            if !all {
                return c >> 8;
            }
            total = total.saturating_add(c >> 8);
            // Mutant: the total stops at the first kind (CR 122.1 broken).
            if gx_state::mutant::on("count-all-kinds-first-only") {
                return total;
            }
        }
    }
    let (mut cell, mut steps) = (s.spill, 0);
    while cell != zone::END && steps < r.counter_spill.len() {
        let Some(&c) = r.counter_spill.get(cell as usize) else {
            break;
        };
        if c.cell != 0 && (all || c.cell & 0xff == id as u32) {
            if !all {
                return c.cell >> 8;
            }
            total = total.saturating_add(c.cell >> 8);
        }
        cell = c.next;
        steps += 1;
    }
    total
}

/// The kinds of counter slot `si` holds (CR 122.1, 701.34a), each once, into
/// `out`; returns how many. An ability holds none.
pub(crate) fn kinds_on<G: EmitStore + ?Sized>(g: &mut G, si: usize, out: &mut [u8; 256]) -> usize {
    let r = g.regions();
    let Some(s) = r.slots.get(si) else {
        return 0;
    };
    if s.stack_source != 0 {
        return 0;
    }
    let mut n = 0;
    let mut put = |c: u32| {
        let k = (c & 0xff) as u8;
        if c != 0
            && k != 0
            && !out.get(..n).unwrap_or(&[]).contains(&k)
            && let Some(o) = out.get_mut(n)
        {
            *o = k;
            n += 1;
        }
    };
    for c in [s.counters_0, s.counters_1, s.counters_2] {
        put(c);
    }
    let (mut cell, mut steps) = (s.spill, 0);
    while cell != zone::END && steps < r.counter_spill.len() {
        let Some(&c) = r.counter_spill.get(cell as usize) else {
            break;
        };
        put(c.cell);
        cell = c.next;
        steps += 1;
    }
    n
}

/// How many counters of kind `id` (`gx_state::event::counter`) seat `s` has (CR 122.1).
pub(crate) fn seat_counter<G: EmitStore + ?Sized>(g: &mut G, s: usize, id: u8) -> u32 {
    let r = g.regions();
    u32::from(gx_state::event::counter::of_seat(
        r.seats,
        r.seat_facts,
        s,
        id,
    ))
}

/// The kinds of counter seat `s` holds (CR 122.1, 122.1f, 122.1g, 122.1i), into
/// `out`; returns how many.
pub(crate) fn seat_kinds_on<G: EmitStore + ?Sized>(
    g: &mut G,
    s: usize,
    out: &mut [u8; 256],
) -> usize {
    let mut n = 0;
    for id in gx_state::event::counter::SEAT_KINDS {
        if seat_counter(g, s, id) != 0
            && let Some(o) = out.get_mut(n)
        {
            *o = id;
            n += 1;
        }
    }
    n
}

/// The kinds of counter on `o`, an object or a player (`exec`'s value rule), in the order of
/// their ids, so that the list is the same however the counters came (CR 122.1); returns how
/// many. None on an object that is gone, phased out or an ability, or on a player who left
/// (CR 800.4a).
pub(crate) fn kinds_of<G: EmitStore + ?Sized>(g: &mut G, o: u32, out: &mut [u8; 256]) -> usize {
    let n = if o < super::SEAT_LIMIT {
        let s = o as u8;
        if o as usize >= g.regions().n || super::each::left(g, s) {
            return 0;
        }
        seat_kinds_on(g, usize::from(s), out)
    } else {
        match live_existing(g, o) {
            Some(si) => kinds_on(g, si, out),
            None => return 0,
        }
    };
    if let Some(k) = out.get_mut(..n) {
        k.sort_unstable();
    }
    n
}

/// Counters of kind `id` (capped by `cap`, `0` = all) that can legally move
/// from `from` to `to` right now (CR 122.5, 122.1): `0` when either object is
/// gone, phased out, an ability, the same object, the destination is off the
/// battlefield, or `from` holds none of `id`.
pub(super) fn movable_counters<G: EmitStore + ?Sized>(
    g: &mut G,
    from: u32,
    to: u32,
    id: u8,
    cap: u32,
) -> u32 {
    let (Some(fs), Some(ts)) = (live_existing(g, from), live_existing(g, to)) else {
        return 0;
    };
    // CR 122.5, 122.1: counters cannot move onto the same object, to/from
    // an ability, or onto an object that is not on the battlefield.
    // Engine point (`gx-scenario` `mutant::rules_scn_vz_a`): skips the
    // destination zone check.
    let r = g.regions();
    let bf = zone::battlefield(r.n);
    if fs == ts
        || r.slots.get(fs).is_none_or(|s| s.stack_source != 0)
        || r.slots.get(ts).is_none_or(|s| {
            s.stack_source != 0
                || (s.zone != bf && !gx_state::mutant::on("move-counters-ignores-dest-zone"))
        })
    {
        return 0;
    }
    let have = counters_on(g, fs, id).min(0xFFFF);
    if cap == 0 { have } else { have.min(cap) }
}

/// Decodes instruction `at` of `routine`, if in bounds and valid.
fn decode_at(routine: &Routine<'_>, at: u16) -> Option<Instr> {
    routine
        .ops
        .get(usize::from(at))
        .and_then(|&w| Instr::decode(w).ok())
}

/// Unpacks `(counter_id, cap)` from a `MOVE_COUNTERS` operand `c`, or `None`
/// for kind 0 ("every kind") with a cap: which kinds would then be a choice.
fn counter_word(c: Arg) -> Option<(u8, u32)> {
    let word = Exec::imm(c);
    let id = (word & 0xff) as u8;
    (id != 0 || word == 0).then_some((id, u32::from(word >> 8)))
}

/// The register the cap of a [`counter_word`] names (`gx_prog::op::COUNT_IN`); `None` for a number itself.
fn count_in(cap: u32) -> Option<u8> {
    let r = cap.checked_sub(u32::from(gx_prog::op::COUNT_IN))?;
    (r < u32::from(gx_prog::op::REGS)).then_some(r as u8)
}

/// The flag of a staged `RemoveCounters` that goes only if another event can happen (CR 614.17c): the put in the
/// row after it, when the counters move (CR 122.5), else the untap it is made instead of (CR 122.1d). The flag is
/// taken off before the batch is emitted.
const TIED: u8 = 1;

impl Exec<'_> {
    /// `ev` with [`TIED`], if it is a removal of counters.
    pub(super) fn tie(&mut self, ev: Event) -> Event {
        if ev.kind != K::RemoveCounters as u8 {
            return ev;
        }
        self.tied = true;
        ev.with_flags(TIED)
    }

    /// Takes the removals out of the first `n` staged rows whose other event ([`TIED`]) can't happen, with the put
    /// of a move, and says how many rows are left.
    #[cold]
    #[inline(never)]
    pub(super) fn drop_tied<G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        n: usize,
    ) -> Result<usize, ReplError>
    where
        G::Derived: Buffer,
    {
        let (mut at, mut left) = (0, 0);
        while let Some(&row) = self.work.staged.get(..n).and_then(|r| r.get(at)) {
            at += 1;
            let mut ev = row;
            if ev.kind == K::RemoveCounters as u8 && ev.flags() == TIED {
                ev = ev.with_flags(0);
                let put = self.work.staged.get(..n).and_then(|r| r.get(at)).copied();
                let put =
                    put.filter(|p| ev.b != 0 && p.kind == K::AddCounters as u8 && p.c() == ev.c());
                let pcx = &mut self.work.derive;
                let gone = match &put {
                    Some(p) => {
                        // Engine point (CR 122.5): wrong, a counter that can't be put is taken all the same.
                        !gx_state::mutant::on("moved-counter-goes-for-a-barred-put")
                            && crate::replace::barred(g, d, pcx, (p, &[]))?
                    }
                    None => crate::stun::barred(g, d, pcx, ev.a)?,
                };
                if gone {
                    at += usize::from(put.is_some());
                    continue;
                }
            }
            if let Some(x) = self.work.staged.get_mut(left) {
                *x = ev;
            }
            left += 1;
        }
        Ok(left)
    }

    /// Whether a counter of kind `id` (0: of any kind) can move from `from` onto `to` now (CR 122.5, 614.17c).
    fn movable<G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        (from, to): (u32, u32),
        (id, cap): (u8, u32),
    ) -> bool
    where
        G::Derived: Buffer,
    {
        if movable_counters(g, from, to, id, cap) == 0 {
            return false;
        }
        if !self.work.derive.prog.has_cant_move() {
            return true;
        }
        let (mut kinds, mut held) = ([id; 256], 1);
        if id == 0
            && let Some(si) = live_existing(g, from)
        {
            held = kinds_on(g, si, &mut kinds);
        }
        (kinds.iter().take(held)).any(|&k| self.may_be_put(g, d, to, k))
    }

    /// Whether no rule keeps a counter of kind `k` off `to` (CR 614.17c).
    pub(super) fn may_be_put<G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        to: u32,
        k: u8,
    ) -> bool
    where
        G::Derived: Buffer,
    {
        let ev = self.put_event(to, u32::from(k) | 1 << 8);
        !self.barred(g, d, &ev)
    }

    /// Whether a counter of kind `k` can be put on the permanent `o` now (CR 122.1, 608.2d, 614.17c).
    pub(super) fn takes<G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        o: u32,
        k: u8,
    ) -> bool
    where
        G::Derived: Buffer,
    {
        let Some(si) = live_existing(g, o) else {
            return false;
        };
        let r = g.regions();
        let bf = zone::battlefield(r.n);
        r.slots.get(si).is_some_and(|s| s.zone == bf)
            && (!self.work.derive.prog.has_cant_move() || self.may_be_put(g, d, o, k))
    }

    /// Whether a counter can move by the instruction at `at`, when it moves as many as register `reg` holds; any
    /// other instruction does not depend on it (CR 122.5, 608.2d).
    pub(super) fn moves_the_number<G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        routine: &Routine<'_>,
        (at, reg): (u16, u8),
    ) -> bool
    where
        G::Derived: Buffer,
    {
        let Some(mv) = decode_at(routine, at).filter(|i| i.op == Opcode::MoveCounters) else {
            return true;
        };
        let Some((id, cap)) = counter_word(mv.args[2]) else {
            return true;
        };
        // Engine point (CR 608.2d): wrong, a number is asked for though none can move.
        if count_in(cap) != Some(reg) || gx_state::mutant::on("number-asked-though-none-moves") {
            return true;
        }
        let at_reg = |a: Arg| self.val(routine, a, at, mv.op).ok().flatten();
        let ends = at_reg(mv.args[0]).zip(at_reg(mv.args[1]));
        let id = self.counter_named(routine, u16::from(id), (at, mv.op));
        let (Some(ends), Ok(Some(id))) = (ends, id) else {
            return false;
        };
        self.movable(g, d, ends, (id as u8, 1))
    }

    /// `MOVE_COUNTERS`: CR 122.5 moves counters of kind `c & 0xff` from `a` to
    /// `b` in one batch. High byte `c >> 8` caps how many move (`0` = every
    /// counter of that kind, `COUNT_IN + r` = as many as register `r` holds, any other = up to that many). `c` 0 moves every counter of
    /// every kind.
    pub(super) fn move_counters<G: EmitStore + ?Sized>(
        &mut self,
        g: &mut G,
        routine: &Routine<'_>,
        ins: &Instr,
        pc: u16,
    ) -> Result<(), ExecError> {
        let op = ins.op;
        let [a, b, c] = ins.args;
        let (Some(from), Some(to)) = (self.val(routine, a, pc, op)?, self.val(routine, b, pc, op)?)
        else {
            return Ok(());
        };
        let Some((id, cap)) = counter_word(c) else {
            return Err(ExecError::Operand { pc, op });
        };
        // CR 122.5, 608.2d: the kind the player picked; none was there, nothing moves.
        let Some(id) = self.counter_named(routine, u16::from(id), (pc, op))? else {
            return Ok(());
        };
        let id = id as u8;
        let cap = match count_in(cap) {
            Some(r) => match self.val(routine, Arg::Reg(r), pc, op)? {
                // CR 107.1: none is not every one.
                None => return Ok(()),
                Some(n) if n as i32 <= 0 => return Ok(()),
                Some(n) => n,
            },
            None => cap,
        };
        if id != 0 {
            let n = movable_counters(g, from, to, id, cap);
            return self.move_kind(from, to, (id, n), pc);
        }
        let (mut kinds, mut held) = ([0u8; 256], 0);
        if let Some(si) = live_existing(g, from) {
            held = kinds_on(g, si, &mut kinds);
        }
        // Mutant: only the first kind moves (CR 122.5 broken).
        if gx_state::mutant::on("moved-counters-first-kind-only") {
            held = held.min(1);
        }
        for &id in kinds.get(..held).unwrap_or(&[]) {
            let n = movable_counters(g, from, to, id, 0);
            self.move_kind(from, to, (id, n), pc)?;
        }
        Ok(())
    }

    /// Stages the move of `n` counters of kind `id` from `from` onto `to`.
    fn move_kind(
        &mut self,
        from: u32,
        to: u32,
        (id, n): (u8, u32),
        pc: u16,
    ) -> Result<(), ExecError> {
        if n == 0 {
            return Ok(());
        }
        let cw = u32::from(id) | n << 8;
        // CR 122.5, 122.6: the ability's controller removes them, then puts them.
        let off = Event::new(K::RemoveCounters, 0).with_a(from).with_c(cw);
        // Engine point (CR 122.5): wrong, the first object keeps its own.
        if !gx_state::mutant::on("moved-counters-are-copied") {
            let off = self.by_controller(off);
            let off = self.tie(off);
            self.stage(off, pc)?;
        }
        self.stage(self.put_event(to, cw), pc)
    }

    /// `ADD_COUNTERS` with [`super::KINDS_OF_COUNTER`]: as many counters of each kind on `to` as
    /// `from` has, or had as it left (CR 122.8, 608.2h). Nothing goes on an object that is not
    /// on the battlefield, or that is an ability.
    pub(super) fn put_counters_of<G: EmitStore + ?Sized>(
        &mut self,
        g: &mut G,
        (to, from): (u32, u32),
        putter: u8,
        pc: u16,
    ) -> Result<(), ExecError> {
        let Some(ts) = live_existing(g, to) else {
            return Ok(());
        };
        let r = g.regions();
        let bf = zone::battlefield(r.n);
        let there = |s: &Slot| s.stack_source == 0 && s.zone == bf;
        if !r.slots.get(ts).is_some_and(there) {
            return Ok(());
        }
        let (mut kinds, mut held) = ([0u8; 256], 0);
        if let Some(si) = super::live(g, from) {
            held = kinds_on(g, si, &mut kinds);
            for &id in kinds.get(..held).unwrap_or(&[]) {
                let n = counters_on(g, si, id);
                self.put_kind(to, (id, n), putter, pc)?;
            }
            return Ok(());
        }
        let Some(cells) = crate::act::held_lki_cells(g, self.group, from) else {
            return Ok(());
        };
        for c in cells {
            self.put_kind(to, (c as u8, c >> 8), putter, pc)?;
            held += 1;
            // Mutant: only the first kind it had is put on (CR 122.8 broken).
            if held == 1 && gx_state::mutant::on("put-its-counters-first-kind-only") {
                break;
            }
        }
        Ok(())
    }

    /// Stages `n` counters of kind `id` put on `to`.
    fn put_kind(
        &mut self,
        to: u32,
        (id, n): (u8, u32),
        putter: u8,
        pc: u16,
    ) -> Result<(), ExecError> {
        let n = n.min(0xFFFF);
        if n == 0 {
            return Ok(());
        }
        let on = Event::new(K::AddCounters, 0)
            .with_a(to)
            .with_c(u32::from(id) | n << 8);
        self.stage(self.by_seat(on, putter), pc)
    }

    /// Whether `CHOOSE_MAY reg, seat` at `pc` guards solely an impossible
    /// `MOVE_COUNTERS` (direct, after the pick of its kind, or over an event-group loop,
    /// CR 122.5, 608.2d, 702.58a) or solely the removal of a counter that is not there, so no choice
    /// should be posed.
    pub(super) fn skip_impossible_move_counters<G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        routine: &Routine<'_>,
        reg: Arg,
        pc: u16,
    ) -> bool
    where
        G::Derived: Buffer,
    {
        if gx_state::mutant::on("may-move-counters-always-asks") {
            return false;
        }
        let Some(jump) = decode_at(routine, pc.wrapping_add(1)) else {
            return false;
        };
        if jump.op != Opcode::JumpIfNot || jump.args[0] != reg {
            return false;
        }
        let Arg::Imm(end) = jump.args[1] else {
            return false;
        };
        let body = pc.wrapping_add(2);
        if self.removes_none(g, routine, (body, end)) {
            return true;
        }
        if end == body.wrapping_add(1) {
            return self.direct_move_impossible(g, d, routine, body);
        }
        if end == body.wrapping_add(2) {
            return self.picked_move_impossible(g, d, routine, body);
        }
        if end == body.wrapping_add(3) {
            return self.group_move_impossible(g, d, routine, body, end);
        }
        false
    }

    /// Whether the guarded ops at `at..end` only remove a counter, of a fixed kind or of one picked first, from an
    /// object or player that has none of it (CR 122.1, 608.2d).
    fn removes_none<G: EmitStore + ?Sized>(
        &mut self,
        g: &mut G,
        routine: &Routine<'_>,
        (at, end): (u16, u16),
    ) -> bool {
        let last = end.wrapping_sub(1);
        let Some(off) = decode_at(routine, last).filter(|i| i.op == Opcode::RemoveCounters) else {
            return false;
        };
        let kind = match (end.wrapping_sub(at), decode_at(routine, at), off.args[1]) {
            (1, _, Arg::Imm(k)) if gx_prog::op::counter_in(k).is_none() && k != 0 => Some(k),
            (2, Some(p), Arg::Imm(k))
                if p.op == Opcode::ChooseValue
                    && gx_prog::op::counter_in(k).map(Arg::Reg) == Some(p.args[0]) =>
            {
                None
            }
            _ => return false,
        };
        // Engine point (CR 608.2d): wrong, a counter that is not there may be removed.
        if off.args[2] == Arg::Imm(0) || gx_state::mutant::on("may-remove-no-counter-asks") {
            return false;
        }
        let Ok(on) = self.val(routine, off.args[0], last, off.op) else {
            return false;
        };
        let mut kinds = [0u8; 256];
        let n = on.map_or(0, |o| kinds_of(g, o, &mut kinds));
        let held = kinds.get(..n).unwrap_or_default();
        !held.iter().any(|&h| kind.is_none_or(|k| u16::from(h) == k))
    }

    /// Whether a single guarded `MOVE_COUNTERS` at `at` cannot move any counter.
    fn direct_move_impossible<G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        routine: &Routine<'_>,
        at: u16,
    ) -> bool
    where
        G::Derived: Buffer,
    {
        let Some(mv) = decode_at(routine, at).filter(|i| i.op == Opcode::MoveCounters) else {
            return false;
        };
        let Some((id, cap)) = counter_word(mv.args[2]) else {
            return false;
        };
        let Ok(from) = self.val(routine, mv.args[0], at, mv.op) else {
            return false;
        };
        let Ok(to) = self.val(routine, mv.args[1], at, mv.op) else {
            return false;
        };
        !from
            .zip(to)
            .is_some_and(|(fr, to)| self.movable(g, d, (fr, to), (id, cap)))
    }

    /// Whether the guarded pick of a kind of counter at `at` and the `MOVE_COUNTERS` after it, which moves one of
    /// that kind, can move none of any kind (CR 122.5).
    fn picked_move_impossible<G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        routine: &Routine<'_>,
        at: u16,
    ) -> bool
    where
        G::Derived: Buffer,
    {
        let on = at.wrapping_add(1);
        let (Some(pick), Some(mv)) = (decode_at(routine, at), decode_at(routine, on)) else {
            return false;
        };
        let from = match pick.args[1] {
            Arg::Imm(i) if pick.op == Opcode::ChooseValue => {
                super::choice::counter_kind::register(i)
            }
            _ => None,
        };
        let picked = counter_word(mv.args[2]).filter(|&(id, _)| {
            mv.op == Opcode::MoveCounters
                && gx_prog::op::counter_in(u16::from(id)).map(Arg::Reg) == Some(pick.args[0])
        });
        // Engine point (CR 608.2d): wrong, the pick of the kind hides that nothing can move.
        let (Some(_), Some((_, cap)), false) = (
            from.filter(|&r| mv.args[0] == Arg::Reg(r)),
            picked,
            gx_state::mutant::on("may-move-a-picked-counter-always-asks"),
        ) else {
            return false;
        };
        let (Ok(from), Ok(to)) = (
            self.val(routine, mv.args[0], on, mv.op),
            self.val(routine, mv.args[1], on, mv.op),
        ) else {
            return false;
        };
        !from
            .zip(to)
            .is_some_and(|(fr, to)| self.movable(g, d, (fr, to), (0, cap)))
    }

    /// Whether a guarded `FOR_EACH_OBJ #group` + `MOVE_COUNTERS` + `NEXT`
    /// loop at `head_pc..end` cannot move any counter for any group member.
    fn group_move_impossible<G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        routine: &Routine<'_>,
        head_pc: u16,
        end: u16,
    ) -> bool
    where
        G::Derived: Buffer,
    {
        let (Some(head), Some(mv), Some(next)) = (
            decode_at(routine, head_pc),
            decode_at(routine, head_pc.wrapping_add(1)),
            decode_at(routine, head_pc.wrapping_add(2)),
        ) else {
            return false;
        };
        if head.op != Opcode::ForEachObj
            || mv.op != Opcode::MoveCounters
            || next.op != Opcode::Next
            || head.args[2] != Arg::Imm(end)
            || next.args[0] != Arg::Imm(head_pc)
            || !matches!(head.args[0], Arg::Reg(_))
        {
            return false;
        }
        let k = usize::from(Self::imm(head.args[1]));
        let Some(f) = routine.consts.get(k..).and_then(pf::Filter::decode) else {
            return false;
        };
        let Some((id, cap)) = counter_word(mv.args[2]) else {
            return false;
        };
        if !f.is_event_group() || f.n != 0 || f.atoms_n != 1 {
            return false;
        }
        let Some((first, count)) = self.group_run(g) else {
            return true;
        };
        let (loop_reg, mv_pc) = (head.args[0], head_pc.wrapping_add(1));
        for i in 0..count {
            let Some(member) = Self::group_member_at(g, first + i) else {
                continue;
            };
            let Some(can) = self.group_pair_movable(
                g,
                d,
                routine,
                (mv, mv_pc),
                (loop_reg, member.to_u32()),
                (id, cap),
            ) else {
                return false;
            };
            if can {
                return false;
            }
        }
        true
    }

    /// Whether one event-group member `raw` can move a counter under `mv`;
    /// `None` if an operand is malformed so the caller poses normally.
    fn group_pair_movable<G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        routine: &Routine<'_>,
        (mv, mv_pc): (Instr, u16),
        (loop_reg, raw): (Arg, u32),
        (id, cap): (u8, u32),
    ) -> Option<bool>
    where
        G::Derived: Buffer,
    {
        let resolve = |arg: Arg| -> Option<Option<u32>> {
            if arg == loop_reg {
                Some(Some(raw))
            } else {
                self.val(routine, arg, mv_pc, mv.op).ok()
            }
        };
        let from = resolve(mv.args[0])?;
        let to = resolve(mv.args[1])?;
        Some(
            from.zip(to)
                .is_some_and(|(fr, to)| self.movable(g, d, (fr, to), (id, cap))),
        )
    }
}
