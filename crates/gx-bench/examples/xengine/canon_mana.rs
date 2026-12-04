//! Canonical mana payment for `CanonSession` (D-XPAR1; CR 601.2g, 601.2h, 605.3a).
//!
//! Runs with `game::Options { autopay: false }`: at the first mana window of a
//! cast or activation, computes the canonical paying subset over offered
//! `Action::Mana` mechanical sources via `gx_core::control::cast::autopay::plan::best`,
//! keyed by canonical object ref (`self.refs.ref_of`) with `creature` from the
//! object's current layer-derived types, storing the chosen refs in a fixed
//! `[u16; MAX_CANDS]` array on `CanonSession` (zero heap allocations).

use std::mem::offset_of;

use gx_compile::layout::types;
use gx_core::control::cast::autopay::mechanical;
use gx_core::control::cast::autopay::plan::{self, Cand as PlanCand, MAX_CANDS};
use gx_core::control::{Decision, FrameKind, Outcome, StepError, frame_at};
use gx_core::legal::operand::{Action, decode};
use gx_oracle::canon::REF_NONE;
use gx_oracle::trace::ExceptionClass;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::op::{Arg, Instr, Opcode};
use gx_prog::spell::Ability;
use gx_state::event::{EmitStore, mana as unit};
use gx_state::store::d05_cast_resolve::CastFrame;
use gx_state::store::d10_combat::{FrameAttackers, FrameBlockers};
use gx_view::ce::part::Program;
use gx_view::chars;
use gx_view::derive::Buffer;

use super::CanonSession;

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
fn yield_of(op: Op, consts: &[u32]) -> Option<u32> {
    if op.opcode != Opcode::AddMana as u8 {
        return None;
    }
    let ins = Instr::decode(op).ok()?;
    match ins.args.get(1)? {
        Arg::Const(k) => consts.get(usize::from(*k)).copied(),
        Arg::Imm(v) => Some(u32::from(*v)),
        _ => None,
    }
}

/// Returns the mana key of `ab` when it adds exactly one unit of one valid type.
fn one_unit_of(ab: &Ability<'_>) -> Option<u16> {
    let mut out = None;
    for &op in ab.effect.ops {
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

/// Builds a fixed-yield `PlanCand` from a mechanical ability's constant ops.
fn fixed_cand_of(key: u32, creature: bool, ab: &Ability<'_>, abil: u8) -> Option<PlanCand> {
    let mut words = [0u32; 16];
    let mut n = 0usize;
    for &op in ab.effect.ops {
        if let Some(w) = yield_of(op, ab.effect.consts) {
            *words.get_mut(n)? = w;
            n += 1;
        }
    }
    PlanCand::fixed(key, creature, &words[..n], abil)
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
        }
    }

    fn note(&mut self, ab_idx: u8, ab: &Ability<'_>) {
        if self.first.is_some() {
            self.multi = true;
        } else {
            self.first = Some(ab_idx);
        }
        match one_unit_of(ab) {
            Some(k) if self.units && self.rest.is_none_or(|r| r == k & 0xf0ff) => {
                self.rest = Some(k & 0xf0ff);
                let t = unit::ty(k);
                if let Some(a) = self.abil.get_mut(usize::from(t)).filter(|a| **a == u8::MAX) {
                    *a = ab_idx;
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
        // recorded the same way.
        self.pay_open(&d);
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

    fn slot_ability_face(&mut self, slot: u16) -> Option<(u16, u8, bool)> {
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
        out: &mut [PlanCand; MAX_CANDS],
        n: &mut usize,
    ) -> Option<()> {
        let Some(first) = m.first else {
            return Some(());
        };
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
        codes: &[u32],
        out: &mut [PlanCand; MAX_CANDS],
    ) -> Option<usize> {
        chars::pull(&*self.g, &mut *self.d, self.book, &mut *self.x).ok()?;
        let mut n = 0usize;
        let mut cur: Option<SlotMech> = None;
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
            if mechanical(&ab) == 0 {
                continue;
            }
            if let Some(cm) = cur.as_mut() {
                if cm.slot == slot {
                    cm.note(ability, &ab);
                    continue;
                }
                self.push_slot_cand(cm, out, &mut n)?;
            }
            let mut next = SlotMech::new(slot);
            next.note(ability, &ab);
            cur = Some(next);
        }
        if let Some(cm) = cur.as_ref() {
            self.push_slot_cand(cm, out, &mut n)?;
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
        let n = self
            .collect_window_cands(codes, &mut cands)
            .ok_or("cands")?;
        let pool = gx_core::mana::pool(self.g, d.seat);
        let mut chosen = [false; MAX_CANDS];
        match plan::best(&pool, &pips, &cands[..n], &mut chosen[..n]) {
            None => return Err("best"),
            Some(0) => return Err("empty"),
            Some(_) => {}
        }
        let mut assigned = [unit::NO_TYPE; MAX_CANDS];
        if !plan::assign(&pool, &pips, &cands[..n], &chosen[..n], &mut assigned[..n]) {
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

#[cfg(test)]
mod plan_offset_tests {
    use super::*;

    #[test]
    fn plan_offset_covers_every_mana_window_frame() {
        for k in [
            FrameKind::Cast,
            FrameKind::Activate,
            FrameKind::DeclareAttackers,
            FrameKind::DeclareBlockers,
        ] {
            assert!(plan_offset(k).is_some(), "{k:?}");
        }
        assert_eq!(plan_offset(FrameKind::Choose), None);
    }
}
