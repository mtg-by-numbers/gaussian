//! Canonical mana payment for `CanonSession` (D-XPAR1; CR 601.2g, 601.2h, 605.3a).
//!
//! Runs with `game::Options { autopay: false }`: at the first mana window of a
//! cast or activation, computes the canonical paying subset over the offered
//! `Action::Mana` sources via
//! `gx_core::control::cast::autopay::plan::best`, keyed by canonical object ref
//! (`self.refs.ref_of`) with `creature` from the object's current layer-derived
//! types, storing the chosen refs in a fixed `[u16; MAX_CANDS]` array on
//! `CanonSession` (zero heap allocations).
//!
//! A source is a candidate when its ability costs only `{T}` and either its
//! effect is unbranched `ADD_MANA` ops (constant, chosen-colour, or
//! board-counted, with or without riders; `canon_mana_yield.rs`) or it
//! guarantees one unit of one type through a single forward `if / else`, the
//! shape `gx-compile::routine::flow` emits for a conditional amount (CR 605.3a).
//! A source whose offered abilities each prove one yield on this board and one
//! proves two units or more is read at the proved amounts (`canon_mana_multi.rs`,
//! CR 605.3a); any other branched source counts the unit both arms guarantee
//! (`branch_unit_of`), or, where they guarantee no one unit, what it adds now. A source whose ability sacrifices itself (with or without
//! `{T}`) is a candidate only in a second pass, tried when the first
//! finds no set (CR 605.1a, 601.2g); so is one that sacrifices other permanents.
//! Abilities that take other objects are in `canon_mana_objects.rs`.

use std::mem::offset_of;

use gx_compile::layout::types;
use gx_core::control::cast::autopay::plan::{self, Cand as PlanCand, MAX_CANDS};
use gx_core::control::{Decision, FrameKind, Outcome, StepError, frame_at};
use gx_core::legal::operand::{Action, decode};
use gx_oracle::trace::ExceptionClass;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::op::{Arg, Instr, Opcode};
use gx_prog::spell::{Ability, leg};
use gx_state::event::{EmitStore, mana as unit};
use gx_state::store::d05_cast_resolve::CastFrame;
use gx_state::store::d10_combat::{FrameAttackers, FrameBlockers};
use gx_view::ce::part::Program;
use gx_view::chars;
use gx_view::derive::Buffer;

use super::CanonSession;
pub(in crate::canon_adapter) use life::never_paid;
use life::{LifeBudget, leaves_self, life_cost};
use multi::{Multi, SlotYield, best_over};
use objects::object_cost;
use slot::SlotMech;
use yield_::LinearYield;

/// The identity of one priority decision: its seat, the hash of its canonical
/// options and the store's projection hash at the pose. A rolled-back answer
/// poses exactly this again, so the driver stops instead of spinning to the
/// decision cap (D-XPAR1; CR 601.2h, 732.1).
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct Answered {
    pub(crate) seat: u8,
    pub(crate) opts: u64,
    pub(crate) state: u64,
}

/// Fixed-capacity, allocation-free payment plan for one cast/activation's mana
/// window (`refs` holds up to [`MAX_CANDS`] = 24 chosen canonical object refs).
#[derive(Clone, Copy)]
pub(super) struct ManaPlan {
    pub(super) frame: u16,
    pub(super) fallback: bool,
    /// Chosen steps, sorted by ref: the follower's `pay_policy_diff` compares
    /// these refs with the leader's.
    pub(super) len: u8,
    pub(super) refs: [u16; MAX_CANDS],
    pub(super) abils: [u8; MAX_CANDS],
    pub(super) used: u32,
    /// The payment window whose last step may still take objects as its cost,
    /// and the ref of the step's source (`canon_mana_objects.rs`).
    pub(super) taking: Option<(u16, u16)>,
    /// The units the pool holds after the step just taken, as planned.
    pub(super) expect: u32,
    /// The payment whose plan counts the extra mana of a tap (`canon_mana_extra.rs`).
    pub(super) trial: Option<Decision>,
    /// The payment window being planned, to try a source in (`canon_mana_extra.rs`).
    pub(super) window: Option<Decision>,
    /// The payment window the plan is made for (`canon_mana_objects.rs`).
    pub(super) pays_for: Option<Decision>,
    /// The types of the units its sources choose (`canon_mana_each.rs`).
    pub(super) each: each::Choosing,
}

impl ManaPlan {
    pub(super) const fn empty() -> Self {
        Self {
            frame: u16::MAX,
            fallback: false,
            len: 0,
            refs: [0; MAX_CANDS],
            abils: [u8::MAX; MAX_CANDS],
            used: 0,
            taking: None,
            expect: u32::MAX,
            trial: None,
            window: None,
            pays_for: None,
            each: each::Choosing::NONE,
        }
    }

    pub(super) fn clear(&mut self) {
        self.frame = u16::MAX;
        self.fallback = false;
        self.len = 0;
        self.used = 0;
        self.taking = None;
        self.expect = u32::MAX;
        self.each = each::Choosing::NONE;
    }
}

/// Decodes a constant or immediate `ADD_MANA` op's mana word.
pub(super) fn yield_of(op: Op, consts: &[u32]) -> Option<u32> {
    if !op.is(Opcode::AddMana) {
        return None;
    }
    let ins = Instr::decode(op).ok()?;
    match ins.args.get(1)? {
        Arg::Const(k) => consts.get(usize::from(*k)).copied(),
        Arg::Imm(v) => Some(u32::from(*v)),
        _ => None,
    }
}

/// Whether the plan can read `ab` as one unit of one type through a branch (CR
/// 605.3a). A mana ability has no target (CR 605.1a), so a targeted one is left
/// out rather than planned as a step the window cannot answer.
fn branch_unit_only(ab: &Ability<'_>) -> Option<u16> {
    if !ab.effect.targets.is_empty() || !ab.effect.ops.iter().any(|&op| is_flow(op)) {
        return None;
    }
    branch_unit_of(ab)
}

/// Which abilities that sacrifice a permanent a pass of the plan counts.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Sacrifice {
    No,
    Yes,
    /// And a source tapped by one ability, then sacrificed by another.
    AfterTap,
}

/// Whether the ability costs nothing past `{T}` except conditions or
/// fixed life payments (CR 118.3, 119.4, 605.1a); one that sacrifices itself
/// (with or without `{T}`; CR 701.21a) is admitted only when `sacrifice` is set
/// (the second pass, CR 601.2g).
fn tap_only(ab: &Ability<'_>, sacrifice: bool) -> bool {
    ab.mana
        && (ab.tap
            || life_cost(ab) > 0
            || (sacrifice && ab.costs.iter().any(|l| leaves_self(l.kind))))
        && ab.cost == [0; 8]
        && ab.costs.iter().all(|l| {
            l.kind == leg::LIFE || never_paid(l.kind) || (sacrifice && leaves_self(l.kind))
        })
}

/// Whether the cost of `ab` gives up its source.
fn gives_up_self(ab: &Ability<'_>) -> bool {
    ab.costs.iter().any(|l| leaves_self(l.kind))
}

/// Whether `ab` is a mana ability whose only cost is to give up its source.
fn sacrifices_alone(ab: &Ability<'_>) -> bool {
    !ab.tap && tap_only(ab, true) && gives_up_self(ab)
}

/// Whether `op` is control flow: a jump, or a loop (which may run zero times).
pub(super) fn is_flow(op: Op) -> bool {
    op.is(Opcode::Jump)
        || op.is(Opcode::JumpIf)
        || op.is(Opcode::JumpIfNot)
        || op.is(Opcode::ForEachObj)
        || op.is(Opcode::ForEachSeat)
        || op.is(Opcode::ForEachIn)
        || op.is(Opcode::Next)
}

/// Adds `n` units of `key` to `cells`, merging with a cell that holds the same
/// key (the pool rule of `mana::merge`, for the branch analyzer's counts).
fn merge_units(cells: &mut [u32; unit::CELLS], key: u16, n: u16) {
    if n == 0 || usize::from(unit::ty(key)) >= unit::TYPES {
        return;
    }
    let at = cells
        .iter()
        .position(|&c| unit::count(c) > 0 && unit::key_of(c) == key)
        .or_else(|| cells.iter().position(|&c| unit::count(c) == 0));
    if let Some(c) = at.and_then(|i| cells.get_mut(i)) {
        let total = u32::from(unit::count(*c))
            .saturating_add(u32::from(n))
            .min(0xffff);
        *c = u32::from(key) | total << 16;
    }
}

/// Sums the constant `ADD_MANA` words of one linear slice of `ab`'s ops. A jump
/// or loop rejects the slice, and so does an early `RET` unless `allow_ret` (the
/// suffix after the join), because either could skip a word this is counting.
fn sum_linear(ops: &[Op], consts: &[u32], allow_ret: bool) -> Option<[u32; unit::CELLS]> {
    let mut out = [0u32; unit::CELLS];
    for &op in ops {
        if op.is(Opcode::Ret) || op.is(Opcode::Return) {
            if allow_ret {
                break;
            }
            return None;
        }
        if is_flow(op) {
            return None;
        }
        if let Some(w) = yield_of(op, consts) {
            merge_units(&mut out, unit::key_of(w), ((w >> 16) & 0xff) as u16);
        }
    }
    Some(out)
}

/// The one unit of one type a branched ability is guaranteed to add.
///
/// `gx-compile::routine::flow` emits a conditional amount as a forward
/// `if / else`: the predicate, a conditional jump to the `else` arm, that arm
/// closed by a jump to the join, and a tail. The arm the board takes is not
/// known here, so the plan takes the per-key minimum of both arms: what both
/// arms add is added whatever the predicate decides (CR 605.3a, 601.2g). A
/// backward, out-of-bounds or nested branch, a loop, or arms of different types
/// guarantees nothing this model can name, so it refuses.
fn branch_unit_of(ab: &Ability<'_>) -> Option<u16> {
    let ops = ab.effect.ops;
    let consts = ab.effect.consts;
    let jump_pc = ops.iter().position(|&op| is_flow(op))?;
    let ins = Instr::decode(*ops.get(jump_pc)?).ok()?;
    let else_pc = match (ins.op, ins.args.get(1)) {
        (Opcode::JumpIf | Opcode::JumpIfNot, Some(Arg::Imm(pc))) => usize::from(*pc),
        _ => return None,
    };
    if else_pc <= jump_pc || else_pc > ops.len() {
        return None;
    }
    // The `then` arm ends at the jump to the join sitting just before `else_pc`.
    let (then_end, end_pc) = if else_pc > jump_pc + 1 {
        if !ops.get(else_pc - 1)?.is(Opcode::Jump) {
            return None;
        }
        let join = Instr::decode(*ops.get(else_pc - 1)?).ok()?;
        let Arg::Imm(pc) = join.args.first().copied()? else {
            return None;
        };
        let end_pc = usize::from(pc);
        if end_pc < else_pc || end_pc > ops.len() {
            return None;
        }
        (else_pc - 1, end_pc)
    } else {
        (else_pc, else_pc)
    };
    // Anything after the join runs on both arms, so its words are guaranteed.
    let mut base = sum_linear(ops.get(..jump_pc)?, consts, false)?;
    for c in sum_linear(ops.get(end_pc..)?, consts, true)? {
        merge_units(&mut base, unit::key_of(c), unit::count(c));
    }
    let then = sum_linear(ops.get(jump_pc + 1..then_end)?, consts, false)?;
    let other = sum_linear(ops.get(else_pc..end_pc)?, consts, false)?;
    for ca in then {
        let na = unit::count(ca);
        if na == 0 {
            continue;
        }
        let key = unit::key_of(ca);
        if let Some(&cb) = other
            .iter()
            .find(|&&c| unit::count(c) > 0 && unit::key_of(c) == key)
        {
            merge_units(&mut base, key, na.min(unit::count(cb)));
        }
    }
    single_unit(&base)
}

/// The one unit of one type `cells` holds, when it holds exactly one such unit.
fn single_unit(cells: &[u32; unit::CELLS]) -> Option<u16> {
    let mut out = None;
    for &c in cells {
        let n = unit::count(c);
        if n == 0 {
            continue;
        }
        let k = unit::key_of(c);
        if out.is_some() || n != 1 || usize::from(unit::ty(k)) >= unit::TYPES {
            return None;
        }
        out = Some(k);
    }
    out
}

/// The mana types `ab` may add, as a type bitmask: every constant `ADD_MANA`
/// word in its ops, plus every type for a word whose type the source chose as
/// it entered (CR 607.2).
///
/// [`pure_ops`](gx_core::control::cast::autopay::pure_ops) answers only for a
/// mechanical source: one cost-free ability whose whole effect is one fixed
/// yield. A source the planner refuses for that reason (a branched amount, or
/// one of several abilities on one permanent) is still offered in the window,
/// and the greedy pick must name it in the colour the locked total needs or it
/// taps the wrong one and the payment rolls back (D-XPAR1).
pub(super) fn may_add(ab: &Ability<'_>) -> u8 {
    let mut types = 0u8;
    for &op in ab.effect.ops {
        let Some(w) = yield_of(op, ab.effect.consts) else {
            continue;
        };
        match unit::ty(unit::key_of(w)) {
            t if usize::from(t) < unit::TYPES => types |= 1 << t,
            unit::CHOSEN => types |= (1 << unit::TYPES) - 1,
            _ => {}
        }
    }
    types
}

impl<P: Program> CanonSession<'_, P> {
    pub(super) fn handle_mana_window(&mut self, d: Decision) -> Result<Outcome, StepError> {
        // XPAY2b: a following run pays what the leader paid, with no greedy
        // fallback and no canonical plan (design §4.3).
        if self.follow.on() {
            return self.handle_mana_window_follow(d);
        }
        self.mana_plan.taking = None;
        let mut buf = [0u32; 1024];
        let n = self.list_codes(&d, &mut buf);
        let codes = &buf[..n];
        // 601.2g, 601.2h: the window offers `DONE` with the abandon operand
        // (`Action::Abandon`) only when neither the pool nor the abilities the
        // payer could still activate pay the locked total, so the payment can
        // only fail and roll the frame back (732.1). Say so once and stop the
        // game rather than answer the same window to the decision cap.
        // The engine's count is a lower bound (it can miss a source that taps
        // another object too), so a payment this driver plans is made.
        let abandon = |&c: &u32| matches!(decode(c), Action::Abandon);
        if codes.iter().any(abandon) && !self.plans(&d, codes) {
            // XPAY2a: a window that rolls back pays nothing and writes no `M`.
            self.pay_discard();
            if let Some(out) = self.give_up(&d, codes)? {
                return Ok(out);
            }
            self.stop_with(ExceptionClass::Unencodable, "mana plan unpayable");
            return Ok(Outcome::Decision(d));
        }
        // XPAY2a: one `M` record per window, opened here so every path below
        // (planned, greedy fallback, or paid from the pool with no step) is
        // recorded the same way. XPAY5: the window's offered-source set is
        // read at this first pose, while every source is still offered.
        self.pay_open(&d, codes);
        self.gave.pays();
        if let Some(i) = codes
            .iter()
            .position(|&c| matches!(decode(c), Action::Done))
        {
            self.mana_plan.clear();
            let out = self.apply_native(&d, i as u16)?;
            // The cost is spent by now: the pool the store holds is the one
            // this payment left.
            self.pay_left(&d, &out);
            return Ok(out);
        }
        if self.mana_plan.frame != d.frame
            && let Err(stage) = self.plan_window(&d, codes)
        {
            self.note_mana_fallback(d.frame, stage);
        }
        if !self.mana_plan.fallback {
            if let Some(idx) = self.next_step(&d, codes) {
                return self.planned_step(&d, idx, codes);
            }
            self.note_mana_fallback(d.frame, "next");
        }
        let want = self
            .locked_pips(&d)
            .and_then(|p| self.short_mana_type(d.seat, &p));
        if let Some((idx, code)) = self.pick_canonical_mana(codes, want) {
            self.used_mana.push(code);
            return self.pay_step(&d, idx, codes);
        }
        self.mana_plan.clear();
        let fallback = codes
            .iter()
            .position(|&c| matches!(decode(c), Action::Abandon))
            .unwrap_or(0) as u16;
        self.pay_step(&d, fallback, codes)
    }

    /// Plans payment window `d` anew.
    fn plan_window(&mut self, d: &Decision, codes: &[u32]) -> Result<(), &'static str> {
        self.mana_plan.clear();
        self.mana_plan.window = Some(*d);
        let planned = self.compute_mana_plan(d, codes);
        self.mana_plan.window = None;
        planned
    }

    /// Whether window `d` has a plan, made now where it has none yet.
    fn plans(&mut self, d: &Decision, codes: &[u32]) -> bool {
        if self.mana_plan.frame == d.frame {
            return !self.mana_plan.fallback;
        }
        self.plan_window(d, codes).is_ok()
    }

    /// `stage` names the planning step that refused (`pips`, `cands`, `best`,
    /// `empty`, `assign`, `store`) or `next` when a planned source is not
    /// offered; the exception detail is `mana plan fallback: <stage>`.
    pub(super) fn note_mana_fallback(&mut self, frame: u16, stage: &str) {
        self.mana_plan.frame = frame;
        self.mana_plan.fallback = true;
        // The greedy payment is in charge of this window from here. If the
        // engine rolls the answer back, the identical decision comes round
        // again, and its next canonical pose stops the game
        // (`CanonSession::pose_cands`'s caller).
        self.fallback_answer = self.last_answer;
        let detail = format!("mana plan fallback: {stage}");
        self.out
            .exception(self.k, ExceptionClass::Unencodable, &detail);
    }

    pub(super) fn slot_ability_face(&mut self, slot: u16) -> Option<(u16, u8, bool)> {
        let sl = *EmitStore::regions(self.g).slots.get(usize::from(slot))?;
        let ch = self.d.view();
        let copies = chars::copies(ch.ce_orders);
        let (card, face) =
            chars::ability_face(self.book, copies, &sl, ch.chars, usize::from(slot))?;
        let creature = chars::get(&ch, usize::from(slot))
            .is_some_and(|e| chars::types(&e) & types::CREATURE != 0);
        Some((card, face, creature))
    }

    fn push_slot_cand(
        &mut self,
        (m, mut y, pips): (&SlotMech, SlotYield, Option<&[u8; 8]>),
        out: &mut [PlanCand; MAX_CANDS],
        n: &mut usize,
        multi: &mut Multi,
    ) -> Option<()> {
        y.prune(pips);
        if m.first.is_none() || y.no_help() {
            return Some(());
        }
        // A source whose abilities each prove one yield but differ in
        // restriction class has no one `rest` for a flex candidate: read each
        // ability as an alternative, as a multi source does (CR 106.6, 605.3a).
        if y.proved() || (m.multi && !m.units && y.all_proved()) {
            return self.push_proved(m.slot, &y, out, n, multi);
        }
        let obj_ref = self.refs.ref_of(self.g, m.slot)?;
        let creature = self.slot_is_creature(m.slot);
        let cand = if m.units && m.mask.count_ones() >= 2 {
            PlanCand::flex(
                u32::from(obj_ref),
                creature,
                m.rest.unwrap_or(0),
                m.mask,
                m.abil,
            )
        } else if m.multi && !m.units {
            return None;
        } else if m.units {
            // Every ability guarantees one unit of one type: the plan may
            // count that one unit and no more, whatever a branch's larger arm
            // would add (CR 605.3a). Summing the ability's words would
            // over-state a branched one.
            let t = usize::from(m.mask.trailing_zeros() as u8);
            let key = *m.keys.get(t)?;
            PlanCand::fixed(
                u32::from(obj_ref),
                creature,
                &[unit::word(key, 1)],
                *m.abil.get(t)?,
            )?
        } else if y.all_proved() {
            return self.push_proved(m.slot, &y, out, n, multi);
        } else {
            return None;
        };
        *out.get_mut(*n)? = cand;
        multi.note_taps(*n, &y);
        *n += 1;
        Some(())
    }

    /// What `ab` of `slot`, action `code` of the window, adds for this plan: its one unit, if it names one, and the
    /// yield. `None` when nothing it adds may pay.
    fn adds_now(
        &mut self,
        (code, slot, ab): (u32, u16, &Ability<'_>),
        (seat, sacrifice, admit): (u8, bool, u128),
    ) -> Option<(Option<u16>, Option<LinearYield>)> {
        if let Some(k) = self.chosen_unit(slot, ab, sacrifice) {
            return gx_core::mana::admits(admit, k)
                .then(|| (Some(k), Some(LinearYield::single(k, 1))));
        }
        // No one unit both arms add ("add {G}{G}; if ..., six {G} instead"): what it adds now.
        let branch = branch_unit_only(ab);
        if branch.is_none() {
            let read = self
                .read_yield(seat, slot, ab, admit)
                .or_else(|| self.tried_yield(code, ab, admit));
            return read
                .filter(|y| y.len > 0)
                .map(|ly| (ly.single_unit(), Some(ly)));
        }
        let k = branch
            .and_then(|k| self.resolve_type_key(slot, k))
            .map(|k| k | self.snow_bit(slot))
            .filter(|&k| gx_core::mana::admits(admit, k))?;
        let y = self
            .proved(seat, slot, ab)
            .filter(|&(pk, amt)| amt >= 2 && gx_core::mana::admits(admit, pk))
            .map(|(pk, amt)| LinearYield::single(pk, amt))
            .or_else(|| self.tried_yield(code, ab, admit))
            .or_else(|| Some(LinearYield::single(k, 1)));
        Some((Some(k), y))
    }

    fn note_window_ability(
        &mut self,
        (c, slot, ability, ab): (u32, u16, u8, &Ability<'_>),
        (seat, sacrifice, admit, pips): (u8, bool, u128, &[u8; 8]),
        (cur, cy): (&mut Option<SlotMech>, &mut SlotYield),
    ) -> bool {
        if let Some(e) = self.each_unit(slot, ab, admit) {
            cur.get_or_insert_with(|| SlotMech::new(slot))
                .note(ability, None);
            cy.tap |= ab.tap;
            each::ways(e, pips, |y| cy.note(ability, Some(y)));
            return true;
        }
        let Some((unit_key, y)) = self.adds_now((c, slot, ab), (seat, sacrifice, admit)) else {
            return false;
        };
        let (own, y) = (y, self.with_extra(c, y, admit));
        let unit_key = match (own, y) {
            (Some(a), Some(b)) if b.total > a.total => None,
            _ => unit_key,
        };
        cur.get_or_insert_with(|| SlotMech::new(slot))
            .note(ability, unit_key);
        cy.note(ability, y);
        cy.tap |= ab.tap;
        true
    }

    fn collect_window_cands(
        &mut self,
        (seat, sacrifice, admit): (u8, Sacrifice, u128),
        (again, pips): (Option<&[u8; 8]>, &[u8; 8]),
        codes: &[u32],
        out: &mut [PlanCand; MAX_CANDS],
        multi: &mut Multi,
        budget: &mut LifeBudget,
    ) -> Option<usize> {
        chars::pull(&*self.g, &mut *self.d, self.book, &mut *self.x).ok()?;
        let both = sacrifice == Sacrifice::AfterTap;
        let sacrifice = sacrifice != Sacrifice::No;
        let admit = self.widest(seat, admit, again.is_none());
        let mut cur: Option<SlotMech> = None;
        let (mut n, mut cy) = (0usize, SlotYield::new());
        let mut slot_life = 0u32;
        let spare = self.spare_sources(codes, pips);
        for &c in codes {
            let Action::Mana { slot, ability } = decode(c) else {
                continue;
            };
            if spare.has(slot) {
                continue;
            }
            if let Some(cm) = cur.as_ref()
                && cm.slot != slot
            {
                budget.charge(slot_life);
                cy.repeat(again);
                if both {
                    self.after_tap((seat, cm.slot, admit), codes, &mut cy);
                }
                self.push_slot_cand((cm, cy, again), out, &mut n, multi)?;
                cy.copies(again, out, &mut n);
                (cur, cy, slot_life) = (None, SlotYield::new(), 0);
            }
            let Some(ab) = self.slot_ability(slot, ability) else {
                continue;
            };
            let objects = object_cost(&ab, sacrifice);
            if !(objects || tap_only(&ab, sacrifice))
                || !ab.effect.targets.is_empty()
                || !self.forages(seat, slot, &ab)
            {
                continue;
            }
            let life = life_cost(&ab);
            if !budget.fits(self, seat, life) {
                continue;
            }
            let noted = self.note_window_ability(
                (c, slot, ability, &ab),
                (seat, sacrifice, admit, pips),
                (&mut cur, &mut cy),
            );
            if !noted {
                continue;
            }
            if objects {
                let reps = self.object_reps(seat, slot, &ab, &mut cy.taken);
                cy.uses(ability, reps, tap_once::taken_by(&ab));
            }
            slot_life = slot_life.max(life);
        }
        if let Some(cm) = cur.as_ref() {
            budget.charge(slot_life);
            cy.repeat(again);
            if both {
                self.after_tap((seat, cm.slot, admit), codes, &mut cy);
            }
            self.push_slot_cand((cm, cy, again), out, &mut n, multi)?;
            cy.copies(again, out, &mut n);
        }
        Some(n)
    }

    pub(super) fn plan_with(
        &mut self,
        d: &Decision,
        codes: &[u32],
        budgeted: bool,
    ) -> Result<(), &'static str> {
        let pips = self.locked_pips(d).ok_or("pips")?;
        let mut cands = [PlanCand::EMPTY; MAX_CANDS];
        let pool = gx_core::mana::pool(self.g, d.seat);
        let admit = self.cast_admit(d);
        let mut chosen = [false; MAX_CANDS];
        let mut found = None;
        let mut n = 0;
        let mut budget = LifeBudget::default();
        for (pass, costed) in [
            (Sacrifice::No, false),
            (Sacrifice::Yes, false),
            (Sacrifice::AfterTap, false),
            (Sacrifice::No, true),
            (Sacrifice::Yes, true),
        ] {
            let sacrifice = pass != Sacrifice::No;
            let mut multi = Multi::new();
            budget = LifeBudget::default();
            budget.budgeted = budgeted;
            n = self
                .collect_window_cands(
                    (d.seat, pass, admit),
                    ((!costed).then_some(&pips), &pips),
                    codes,
                    &mut cands,
                    &mut multi,
                    &mut budget,
                )
                .ok_or("cands")?;
            if costed {
                let cx = (d, codes, &pips, &pool, admit, sacrifice);
                let pair = (&cands[..n], &multi);
                if !multi.over
                    && let Some(r) = self.try_plan_costed(cx, pair, (&budget, budgeted))
                {
                    return r;
                }
                continue;
            }
            n = self.add_altpay((d, codes, &pips), (&mut cands, &mut multi), n, &[]);
            if multi.over {
                if pass == Sacrifice::AfterTap {
                    continue;
                }
                return Err("multi");
            }
            chosen = [false; MAX_CANDS];
            found = best_over(
                &pool,
                &pips,
                &mut cands[..n],
                &mut chosen[..n],
                &multi,
                admit,
            );
            if found.is_some() {
                break;
            }
        }
        match found {
            None => return Err("best"),
            Some(0) => return Err("empty"),
            Some(_) => {}
        }
        let mut assigned = [unit::NO_TYPE; MAX_CANDS];
        if !plan::assign_admit(
            &pool,
            &pips,
            &cands[..n],
            &chosen[..n],
            admit,
            &mut assigned[..n],
        ) {
            return Err("assign");
        }
        let pay = (&pool, &pips, admit);
        self.least_life(codes, pay, (&cands[..n], &chosen[..n]), &mut assigned[..n]);
        let mut steps = [(0u16, u8::MAX); MAX_CANDS];
        let k = self
            .repeat_steps(
                (d.seat, admit),
                codes,
                &cands[..n],
                &mut chosen[..n],
                &mut steps,
            )
            .ok_or("store")?;
        let (c, ch, a) = (&cands[..n], &chosen[..n], &assigned[..n]);
        if !self.store_mana_plan(d.frame, (c, ch, a), &steps[..k]) {
            return Err("store");
        }
        self.mana_plan.each = each::Choosing::of(c, ch);
        if budget.saw_life && self.plan_life_cost(codes) > budget.limit {
            self.mana_plan.clear();
            return Err(if budgeted { "best" } else { "life" });
        }
        Ok(())
    }

    fn store_mana_plan(
        &mut self,
        frame: u16,
        (cands, chosen, assigned): (&[PlanCand], &[bool], &[u8]),
        payers: &[(u16, u8)],
    ) -> bool {
        let mut pairs = [(0u16, u8::MAX); MAX_CANDS];
        let mut k = payers.len();
        let Some(dst) = pairs.get_mut(..k) else {
            return false;
        };
        dst.copy_from_slice(payers);
        for i in 0..cands.len() {
            if !chosen[i] {
                continue;
            }
            let Some(ab) = cands[i].ability_for(assigned[i]) else {
                return false;
            };
            let Ok(r) = u16::try_from(cands[i].key) else {
                return false;
            };
            pairs[k] = (r, ab);
            k += 1;
        }
        if k == 0 {
            return false;
        }
        // Stable: of one source `repeat_steps` puts the tap before the sacrifice.
        pairs[..k].sort_by_key(|&(r, _)| r);
        self.mana_plan.frame = frame;
        self.mana_plan.fallback = false;
        self.mana_plan.len = k as u8;
        self.mana_plan.used = 0;
        for (i, &(r, ab)) in pairs[..k].iter().enumerate() {
            self.mana_plan.refs[i] = r;
            self.mana_plan.abils[i] = ab;
        }
        true
    }

    pub(super) fn locked_pips(&mut self, d: &Decision) -> Option<[u8; 8]> {
        let r = EmitStore::regions(self.g);
        let f = frame_at(r.frames, r.control.used, d.frame)?;
        let off = usize::from(f.at) + plan_offset(f.kind)?;
        let mut pips = [0u8; 8];
        pips.copy_from_slice(r.frames.get(off..off + 8)?);
        Some(pips)
    }
}

#[path = "canon_mana_multi.rs"]
mod multi;

#[path = "canon_mana_objects.rs"]
mod objects;

#[path = "canon_mana_tap_once.rs"]
mod tap_once;

#[path = "canon_mana_again.rs"]
mod again;
#[path = "canon_mana_each.rs"]
mod each;
#[path = "canon_mana_extra.rs"]
mod extra;

#[path = "canon_mana_slot.rs"]
mod slot;

#[path = "canon_mana_spare.rs"]
mod spare;

#[path = "canon_mana_chosen.rs"]
mod chosen;

#[path = "canon_mana_pick.rs"]
mod pick;

#[path = "canon_mana_costed.rs"]
mod costed;

#[path = "canon_mana_admit.rs"]
mod admitted;

#[path = "canon_mana_altpay.rs"]
pub(super) mod altpay;
#[path = "canon_mana_life.rs"]
mod life;
#[path = "canon_mana_yield.rs"]
mod yield_;

#[cfg(test)]
#[path = "canon_mana_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "canon_mana_plan_tests.rs"]
mod plan_tests;

/// Where a frame kind keeps its locked mana total (8 bytes, the `Pips`
/// layout): the cast and activate plan, or the reserve bytes of an attack or
/// block declaration whose cost window is open (CR 508.1i, 509.1e).
fn plan_offset(kind: FrameKind) -> Option<usize> {
    match kind {
        FrameKind::Cast | FrameKind::Activate => Some(offset_of!(CastFrame, plan)),
        FrameKind::DeclareAttackers => Some(offset_of!(FrameAttackers, reserve)),
        FrameKind::DeclareBlockers => Some(offset_of!(FrameBlockers, reserve)),
        _ => None,
    }
}
