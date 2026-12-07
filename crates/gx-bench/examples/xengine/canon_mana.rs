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
//! effect is constant `ADD_MANA` ops (the engine's mechanical test) or it
//! guarantees one unit of one type through a single forward `if / else`, the
//! shape `gx-compile::routine::flow` emits for a conditional amount (CR 605.3a).
//! A source whose offered abilities each prove one yield on this board and one
//! proves two units or more is read at the proved amounts (`canon_mana_multi.rs`,
//! CR 605.3a); any other branched source counts the unit both arms guarantee
//! (`branch_unit_of`). A source whose ability also
//! sacrifices itself is a candidate only in a second pass, tried when the first
//! finds no set (CR 605.1a, 601.2g).

use std::mem::offset_of;

use gx_compile::layout::types;
use gx_core::control::cast::autopay::plan::{self, Cand as PlanCand, MAX_CANDS};
use gx_core::control::cast::autopay::pure_ops_admit;
use gx_core::control::{Decision, FrameKind, Outcome, StepError, frame_at};
use gx_core::legal::operand::{Action, decode};
use gx_oracle::canon::REF_NONE;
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
use multi::{Multi, SlotYield, best_over, fixed_cand_of};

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
pub(super) struct ManaPlan {
    frame: u16,
    fallback: bool,
    /// Chosen steps, sorted by ref: the follower's `pay_policy_diff` compares
    /// these refs with the leader's.
    pub(super) len: u8,
    pub(super) refs: [u16; MAX_CANDS],
    abils: [u8; MAX_CANDS],
    used: u32,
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
        }
    }

    pub(super) fn clear(&mut self) {
        self.frame = u16::MAX;
        self.fallback = false;
        self.len = 0;
        self.used = 0;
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

/// Returns the mana key of `ab` when it adds exactly one unit of one valid type,
/// or the unit both arms of a single forward branch guarantee (CR 605.3a).
fn one_unit_of(ab: &Ability<'_>) -> Option<u16> {
    let mut out = None;
    for &op in ab.effect.ops {
        if is_flow(op) {
            return branch_unit_only(ab);
        }
        if let Some(w) = yield_of(op, ab.effect.consts) {
            let k = unit::key_of(w);
            if out.is_some() || ((w >> 16) & 0xff) != 1 || usize::from(unit::ty(k)) >= unit::TYPES {
                return None;
            }
            out = Some(k);
        }
    }
    out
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

/// Whether the ability costs nothing but `{T}`: the engine's rule 1 reads a
/// mana ability this way. A source with a mana, life or other sacrifice part is
/// never part of the plan; one that also sacrifices itself (CR 605.1a, 701.21a)
/// is, but only when `sacrifice` is set, the plan's second pass (CR 601.2g).
fn tap_only(ab: &Ability<'_>, sacrifice: bool) -> bool {
    ab.mana
        && ab.tap
        && ab.cost == [0; 8]
        && ab.costs.iter().all(|l| {
            l.kind == leg::REQUIRES_CONTROL || (sacrifice && l.kind == leg::SACRIFICE_SELF)
        })
}

/// Whether `op` is control flow: a jump, or a loop (which may run zero times).
fn is_flow(op: Op) -> bool {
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

/// Per-slot accumulator for mechanical abilities offered in the mana window.
struct SlotMech {
    slot: u16,
    first: Option<u8>,
    multi: bool,
    units: bool,
    rest: Option<u16>,
    mask: u8,
    abil: [u8; unit::TYPES],
    keys: [u16; unit::TYPES],
}

impl SlotMech {
    const fn new(slot: u16) -> Self {
        Self {
            slot,
            first: None,
            multi: false,
            units: true,
            rest: None,
            mask: 0,
            abil: [u8::MAX; unit::TYPES],
            keys: [0; unit::TYPES],
        }
    }

    /// `chosen` is the unit a chosen-colour ability adds (`canon_mana_chosen.rs`).
    fn note(&mut self, ab_idx: u8, ab: &Ability<'_>, chosen: Option<u16>) {
        if self.first.is_some() {
            self.multi = true;
        } else {
            self.first = Some(ab_idx);
        }
        match one_unit_of(ab).or(chosen) {
            Some(k) if self.units && self.rest.is_none_or(|r| r == k & 0xf0ff) => {
                self.rest = Some(k & 0xf0ff);
                let t = unit::ty(k);
                if let Some(a) = self.abil.get_mut(usize::from(t)).filter(|a| **a == u8::MAX) {
                    *a = ab_idx;
                }
                if let Some(key) = self.keys.get_mut(usize::from(t)) {
                    *key = k;
                }
                self.mask |= 1 << t;
            }
            _ => self.units = false,
        }
    }
}

impl<P: Program> CanonSession<'_, P> {
    pub(super) fn handle_mana_window(&mut self, d: Decision) -> Result<Outcome, StepError> {
        // XPAY2b: a following run pays what the leader paid, with no greedy
        // fallback and no canonical plan (design §4.3).
        if self.follow.on() {
            return self.handle_mana_window_follow(d);
        }
        let mut buf = [0u32; 1024];
        let n = self.list_codes(&d, &mut buf);
        let codes = &buf[..n];
        // 601.2g, 601.2h: the window offers `DONE` with the abandon operand
        // (`Action::Abandon`) only when neither the pool nor the abilities the
        // payer could still activate pay the locked total, so the payment can
        // only fail and roll the frame back (732.1). Say so once and stop the
        // game rather than answer the same window to the decision cap.
        if codes.iter().any(|&c| matches!(decode(c), Action::Abandon)) {
            // XPAY2a: a window that rolls back pays nothing and writes no `M`.
            self.pay_discard();
            self.stop_with(ExceptionClass::Unencodable, "mana plan unpayable");
            return Ok(Outcome::Decision(d));
        }
        // XPAY2a: one `M` record per window, opened here so every path below
        // (planned, greedy fallback, or paid from the pool with no step) is
        // recorded the same way. XPAY5: the window's offered-source set is
        // read at this first pose, while every source is still offered.
        self.pay_open(&d, codes);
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
        if self.mana_plan.frame != d.frame {
            self.mana_plan.clear();
            if let Err(stage) = self.compute_mana_plan(&d, codes) {
                self.note_mana_fallback(d.frame, stage);
            }
        }
        if !self.mana_plan.fallback {
            if let Some(idx) = self.next_planned_mana(codes) {
                return self.pay_step(&d, idx, codes);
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

    /// `stage` names the planning step that refused (`pips`, `cands`, `best`,
    /// `empty`, `assign`, `store`) or `next` when a planned source is not
    /// offered; the exception detail is `mana plan fallback: <stage>`.
    fn note_mana_fallback(&mut self, frame: u16, stage: &str) {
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
        m: &SlotMech,
        y: &SlotYield,
        out: &mut [PlanCand; MAX_CANDS],
        n: &mut usize,
        multi: &mut Multi,
    ) -> Option<()> {
        let Some(first) = m.first else {
            return Some(());
        };
        // A source whose abilities each prove one yield but differ in
        // restriction class has no one `rest` for a flex candidate: read each
        // ability as an alternative, as a multi source does (CR 106.6, 605.3a).
        if y.proved() || (m.multi && !m.units && y.all_proved()) {
            return self.push_proved(m.slot, y, out, n, multi);
        }
        let obj_ref = self.refs.ref_of(self.g, m.slot)?;
        let (card, face, creature) = self.slot_ability_face(m.slot)?;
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
        } else {
            let ab = self.book.ability(card, face, first)?;
            fixed_cand_of(u32::from(obj_ref), creature, &ab, first)?
        };
        *out.get_mut(*n)? = cand;
        *n += 1;
        Some(())
    }

    fn collect_window_cands(
        &mut self,
        seat: u8,
        codes: &[u32],
        out: &mut [PlanCand; MAX_CANDS],
        multi: &mut Multi,
        sacrifice: bool,
        admit: u128,
    ) -> Option<usize> {
        chars::pull(&*self.g, &mut *self.d, self.book, &mut *self.x).ok()?;
        let mut n = 0usize;
        let mut cur: Option<SlotMech> = None;
        let mut cy = SlotYield::new();
        for &c in codes {
            let Action::Mana { slot, ability } = decode(c) else {
                continue;
            };
            let Some((card, face, _)) = self.slot_ability_face(slot) else {
                continue;
            };
            let Some(ab) = self.book.ability(card, face, ability) else {
                continue;
            };
            // A source the plan cannot read is not a candidate: it costs more
            // than `{T}`, or its effect neither is constant `ADD_MANA`, nor
            // guarantees one unit of one type, nor adds one unit of the colour
            // it chose (CR 605.1a, 605.3a, 607.2).
            let chosen = self.chosen_unit(slot, &ab, sacrifice);
            if chosen.is_none()
                && (!tap_only(&ab, sacrifice)
                    || (pure_ops_admit(&ab, admit) == 0 && branch_unit_only(&ab).is_none()))
            {
                continue;
            }
            let y = self.proved(seat, slot, &ab);
            if let Some(cm) = cur.as_mut() {
                if cm.slot == slot {
                    cm.note(ability, &ab, chosen);
                    cy.note(ability, y);
                    continue;
                }
                self.push_slot_cand(cm, &cy, out, &mut n, multi)?;
            }
            let mut next = SlotMech::new(slot);
            next.note(ability, &ab, chosen);
            cur = Some(next);
            cy = SlotYield::new();
            cy.note(ability, y);
        }
        if let Some(cm) = cur.as_ref() {
            self.push_slot_cand(cm, &cy, out, &mut n, multi)?;
        }
        Some(n)
    }

    pub(super) fn compute_mana_plan(
        &mut self,
        d: &Decision,
        codes: &[u32],
    ) -> Result<(), &'static str> {
        let pips = self.locked_pips(d).ok_or("pips")?;
        let mut cands = [PlanCand::EMPTY; MAX_CANDS];
        let pool = gx_core::mana::pool(self.g, d.seat);
        let admit = self.cast_admit(d);
        let mut chosen = [false; MAX_CANDS];
        // The second pass admits a `{T}`, sacrifice-this source, and runs only
        // when the first finds no set, so a window that plans today is unchanged.
        let mut found = None;
        let mut n = 0;
        for sacrifice in [false, true] {
            let mut multi = Multi::new();
            n = self
                .collect_window_cands(d.seat, codes, &mut cands, &mut multi, sacrifice, admit)
                .ok_or("cands")?;
            if multi.over {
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
        if self.store_mana_plan(d.frame, &cands[..n], &chosen[..n], &assigned[..n]) {
            Ok(())
        } else {
            Err("store")
        }
    }

    fn store_mana_plan(
        &mut self,
        frame: u16,
        cands: &[PlanCand],
        chosen: &[bool],
        assigned: &[u8],
    ) -> bool {
        let mut pairs = [(0u16, u8::MAX); MAX_CANDS];
        let mut k = 0usize;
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
        pairs[..k].sort_unstable_by_key(|&(r, _)| r);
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

    fn next_planned_mana(&mut self, codes: &[u32]) -> Option<u16> {
        let len = usize::from(self.mana_plan.len);
        for pi in 0..len {
            if self.mana_plan.used & (1u32 << pi) != 0 {
                continue;
            }
            let want_ref = self.mana_plan.refs[pi];
            let want_ab = self.mana_plan.abils[pi];
            for (ci, &c) in codes.iter().enumerate() {
                let Action::Mana { slot, ability } = decode(c) else {
                    continue;
                };
                if ability == want_ab && self.refs.ref_of(self.g, slot) == Some(want_ref) {
                    self.mana_plan.used |= 1u32 << pi;
                    return Some(ci as u16);
                }
            }
        }
        None
    }

    fn pick_canonical_mana(&mut self, codes: &[u32], want: Option<u8>) -> Option<(u16, u32)> {
        let mut best_match: Option<(bool, u16, u8, u16, u32)> = None;
        let mut best_any: Option<(bool, u16, u8, u16, u32)> = None;
        for (i, &c) in codes.iter().enumerate() {
            if self.used_mana.contains(&c) {
                continue;
            }
            let Action::Mana { slot, ability } = decode(c) else {
                continue;
            };
            // The ability's face comes from the slot's ability source, so a
            // copied or cloned mana source picks its own ability; the raw
            // slot face is the last resort.
            let (card, face) = self.slot_ability_face(slot).map_or_else(
                || {
                    EmitStore::regions(self.g)
                        .slots
                        .get(usize::from(slot))
                        .map_or((0, 0), |s| (s.card, s.face))
                },
                |(c, f, _)| (c, f),
            );
            let Some(ab) = self.book.ability(card, face, ability) else {
                continue;
            };
            let key = (
                ab.cost != [0; 8],
                self.refs.ref_of(self.g, slot).unwrap_or(REF_NONE),
                ability,
                i as u16,
                c,
            );
            if best_any.is_none_or(|b| (key.0, key.1, key.2) < (b.0, b.1, b.2)) {
                best_any = Some(key);
            }
            if want.is_some_and(|t| may_add(&ab) & (1 << t) != 0)
                && best_match.is_none_or(|b| (key.0, key.1, key.2) < (b.0, b.1, b.2))
            {
                best_match = Some(key);
            }
        }
        best_match.or(best_any).map(|(_, _, _, i, c)| (i, c))
    }

    pub(super) fn locked_pips(&mut self, d: &Decision) -> Option<[u8; 8]> {
        let r = EmitStore::regions(self.g);
        let f = frame_at(r.frames, r.control.used, d.frame)?;
        let off = usize::from(f.at) + plan_offset(f.kind)?;
        let mut pips = [0u8; 8];
        pips.copy_from_slice(r.frames.get(off..off + 8)?);
        Some(pips)
    }

    fn short_mana_type(&mut self, seat: u8, pips: &[u8; 8]) -> Option<u8> {
        let cells = gx_core::mana::pool(self.g, seat);
        (0..unit::TYPES as u8).find(|&t| {
            let have: u32 = cells
                .iter()
                .filter(|&&c| {
                    let k = unit::key_of(c);
                    unit::class(k) == 0 && unit::ty(k) == t
                })
                .map(|&c| u32::from(unit::count(c)))
                .sum();
            u32::from(pips[usize::from(t)]) > have
        })
    }
}

#[path = "canon_mana_multi.rs"]
mod multi;

#[path = "canon_mana_chosen.rs"]
mod chosen;

#[path = "canon_mana_admit.rs"]
mod admitted;

#[cfg(test)]
#[path = "canon_mana_tests.rs"]
mod tests;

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
