//! Convoke, improvise, and delve canonical payment planning and silent pick-list
//! handling (`CanonSession`; CR 601.2g, 601.2h, 702.51a, 702.66a, 702.126a; G2).
//! Zero heap allocations.

use std::mem::offset_of;

use gx_core::control::cast::autopay::plan::{Cand as PlanCand, MAX_CANDS, Yield};
use gx_core::control::cast::{convoke, delve};
use gx_core::control::{
    Ctx, Decision, Env, FrameKind, Outcome, StepError, Topic, choose, frame_at,
};
use gx_core::legal::operand::{Action, OBJECT_BASE, decode};
use gx_prog::casting::{Casting, MAX_PER_FACE};
use gx_prog::spell::GENERIC;
use gx_state::event::{EmitStore, Event, EventKind, mana as unit};
use gx_state::journal::NoJournal;
use gx_state::store::{ObjRef, d04_control_stack::FrameChoose, d05_cast_resolve::CastFrame};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::{ce::part::Program, chars, derive::Buffer, derive::ViewId, repl_index};

use super::super::CanonSession;
use super::super::follow_script::{STEP_EXILE, STEP_TAP};
use super::multi::Multi;
use crate::canon_adapter::St;
use crate::canon_state::CountingRng;

pub(super) const ABIL_TAP_PAY: u8 = 253;
pub(super) const ABIL_DELVE: u8 = 254;

/// Mana-window alt-pay pick list: `(is_tap_pay, cast_frame)`.
pub(crate) type AltPick = (bool, u16);

pub(super) fn open_code(ab: u8, codes: &[u32]) -> Option<u16> {
    match ab {
        ABIL_TAP_PAY => codes.iter().position(|&c| convoke::is_code(c)),
        ABIL_DELVE => codes.iter().position(|&c| delve::is_code(c)),
        _ => None,
    }
    .map(|i| i as u16)
}

fn done_idx(codes: &[u32]) -> Option<u16> {
    Some(
        codes
            .iter()
            .position(|&c| matches!(decode(c), Action::Done))? as u16,
    )
}

fn obj_slot(code: u32) -> Option<u16> {
    match decode(code) {
        Action::Choose { n } => u16::try_from(n.checked_sub(OBJECT_BASE)?).ok(),
        _ => None,
    }
}

fn allowed_pips(recs: &[Casting], types: u16, colours: u8) -> u8 {
    let mut allow = 0u8;
    for rec in recs.iter().filter(|r| types & r.per_types != 0) {
        for (k, &p) in rec.pips.iter().enumerate() {
            allow |= u8::from(p != 0 && (k >= 5 || colours & (1 << k) != 0)) << k;
        }
    }
    allow
}

fn base_covers(base: &PlanCand, mask: u8, need_gen: bool) -> bool {
    let (mut bm, mut bg) = (0u8, false);
    match base.yield_ {
        Yield::Fixed { words, len, .. } => {
            for &w in &words[..usize::from(len)] {
                let k = unit::key_of(w);
                bm |= 1u8 << unit::ty(k);
                bg |= unit::attr(k) & unit::GENERIC != 0;
            }
        }
        Yield::Flex { rest, mask, .. } => {
            (bm, bg) = (mask, mask != 0 && unit::attr(rest) & unit::GENERIC != 0);
        }
    }
    mask & !bm == 0 && (!need_gen || bg)
}

fn tap_cand((r, cr, mask, can_gen): (u16, bool, u8, bool), gen_ty: Option<u8>) -> Option<PlanCand> {
    let (attr, key) = (if can_gen { unit::GENERIC } else { 0 }, u32::from(r));
    let mk = |t, a| PlanCand::fixed(key, cr, &[unit::word(unit::key(0, t, a), 1)], ABIL_TAP_PAY);
    let (k, ab) = (unit::key(0, 0, attr), [ABIL_TAP_PAY; unit::TYPES]);
    match mask.count_ones() {
        0 => mk(can_gen.then_some(gen_ty?)?, unit::GENERIC),
        1 => mk(mask.trailing_zeros() as u8, attr),
        _ => Some(PlanCand::flex(key, cr, k, mask, ab)),
    }
}

/// Keeps at most `lim` lowest-ref copies per shape within capacity `cap`.
fn push_capped(
    buf: &mut [PlanCand; MAX_CANDS],
    len: &mut usize,
    (cap, lim): (usize, usize),
    c: PlanCand,
) {
    let (mut same, mut worst) = (0usize, None::<(u32, usize)>);
    for (i, x) in buf[..*len].iter().enumerate() {
        if x.creature == c.creature && x.yield_ == c.yield_ {
            same += 1;
            if worst.is_none_or(|(k, _)| x.key > k) {
                worst = Some((x.key, i));
            }
        }
    }
    if same >= lim.clamp(1, cap.max(1)) {
        if let Some((_, wi)) = worst.filter(|&(wk, _)| c.key < wk) {
            buf[wi] = c;
        }
    } else if *len < cap {
        buf[*len] = c;
        *len += 1;
    }
}

impl<P: Program> CanonSession<'_, P> {
    /// Identifies a convoke/improvise or delve pick list whose dest is `Cast`.
    pub(crate) fn altpay_pick_kind(&mut self, d: &Decision) -> Option<AltPick> {
        let r = EmitStore::regions(self.g);
        let f = (d.topic == Topic::Permanent)
            .then(|| frame_at(r.frames, r.control.used, d.frame))??;
        let at = (f.kind == FrameKind::Choose).then_some(usize::from(f.at))?;
        let ck = *r.frames.get(at + offset_of!(FrameChoose, ckind))?;
        let db = r.frames.get(at + offset_of!(FrameChoose, dest)..)?;
        let dest = u16::from_le_bytes([*db.first()?, *db.get(1)?]);
        // The pick list of a cost part (CR 601.2h) is a decision, not a way to pay mana.
        let ok = ck & 0x0f == choose::kind::OBJECT
            && choose::several::paid_by(r.frames, r.control.used, f).is_none()
            && frame_at(r.frames, r.control.used, dest)?.kind == FrameKind::Cast;
        ok.then_some((ck & choose::kind::GRAVE_ZONE == 0, dest))
    }

    /// With `ev = None`, pulls `ReplIndex` and reports whether any replacement
    /// listens for `kind`; with `Some(ev)`, reports whether a `CANT` blocks `ev`.
    fn repl_check(&mut self, kind: EventKind, ev: Option<Event>) -> bool {
        let (mut env, mut log) = (Env::new(&mut self.rng, self.book, &mut *self.x), ());
        let mut cx = Ctx::<NoJournal, (), St, CountingRng>::new(self.g, self.d, &mut log, &mut env);
        if ev.is_none() && cx.pull(ViewId::ReplIndex).is_err() {
            return false;
        }
        let Ok(idx) = repl_index::read(&*cx.d) else {
            return false;
        };
        let Some(ev) = ev else {
            return idx.kinds() & kind.mask() != 0;
        };
        let (p, ch, e) = (cx.env.derive.prog, cx.d.view(), &repl_index::EMPTY);
        let c = gx_core::replace::probe(cx.g, p, &idx, &ch, &ev, e, &[]);
        !repl_index::is_empty(&c) && gx_core::replace::narrow(&idx, &c).1
    }

    /// Appends convoke/improvise and delve candidates into `cands[n..]`.
    pub(super) fn add_altpay(
        &mut self,
        (d, codes, pips): (&Decision, &[u32], &[u8; 8]),
        (cands, multi): (&mut [PlanCand; MAX_CANDS], &mut Multi),
        mut n: usize,
        payers: &[(u16, u8)],
    ) -> usize {
        let has_c = codes.iter().any(|&c| convoke::is_code(c));
        let has_d = codes.iter().any(|&c| delve::is_code(c));
        if !has_c && !has_d {
            return n;
        }
        let gen_ty = (0..6u8).rev().find(|&t| pips[usize::from(t)] == 0);
        if has_c {
            n = self.add_tap_pay((d, pips, gen_ty), (cands, multi), n, payers);
        }
        if let Some(ty) = (has_d && pips[GENERIC] > 0).then_some(gen_ty).flatten() {
            n = self.add_delve((d.seat, pips[GENERIC], ty), cands, n);
        }
        n
    }

    fn scan_tap_pay(&mut self, frame: u16, seat: u8, raw: &mut [(u16, u8, u16); 128]) -> usize {
        let cf = self.book.has_casting().then(|| {
            let r = EmitStore::regions(self.g);
            let f = frame_at(r.frames, r.control.used, frame)?;
            let off = (f.kind == FrameKind::Cast)
                .then_some(usize::from(f.at) + offset_of!(CastFrame, obj))?;
            let o = ObjRef::from_u32(u32::from_le_bytes(
                r.frames.get(off..off + 4)?.try_into().ok()?,
            ));
            let sl = r.slots.get(usize::from(o.slot))?;
            (sl.status & status::FACE_DOWN == 0).then_some((sl.card, sl.face))
        });
        let Some((card, face)) = cf.flatten() else {
            return 0;
        };
        let (mut recs, mut nr) = ([Casting::NONE; MAX_PER_FACE], 0usize);
        for &c in chars::casting_active(self.book, card, face).filter(|c| c.tap_pay()) {
            if let Some(dst) = recs.get_mut(nr) {
                *dst = c;
                nr += 1;
            }
        }
        let (mut nraw, v, r) = (0usize, self.d.view(), EmitStore::regions(self.g));
        for &si in zone::segment(r.order, r.zones, r.index, zone::battlefield(r.n)) {
            let Some((inc, e)) = r
                .slots
                .get(usize::from(si))
                .filter(|s| s.status & (status::TAPPED | status::PHASED_OUT) == 0)
                .and_then(|s| chars::get(&v, usize::from(si)).map(|e| (s.incarnation, e)))
                .filter(|(_, e)| e.controller() == seat)
            else {
                continue;
            };
            let allow = allowed_pips(&recs[..nr], chars::types(&e), chars::colours(&e));
            if allow != 0 && nraw < raw.len() {
                raw[nraw] = (si, allow, inc);
                nraw += 1;
            }
        }
        nraw
    }

    fn add_tap_pay(
        &mut self,
        (d, pips, gen_ty): (&Decision, &[u8; 8], Option<u8>),
        (cands, multi): (&mut [PlanCand; MAX_CANDS], &mut Multi),
        n: usize,
        payers: &[(u16, u8)],
    ) -> usize {
        let check = self.repl_check(EventKind::Tap, None);
        let _ = chars::pull(&*self.g, &mut *self.d, self.book, &mut *self.x);
        let mut raw = [(0u16, 0u8, 0u16); 128];
        let nraw = self.scan_tap_pay(d.frame, d.seat, &mut raw);
        let need = (0..unit::TYPES).fold(0u8, |m, t| m | (u8::from(pips[t] > 0) << t));
        let (mut added, mut na, cap) =
            ([PlanCand::EMPTY; MAX_CANDS], 0, MAX_CANDS.saturating_sub(n));
        for &(slot, allow, inc) in &raw[..nraw] {
            let obj = (u32::from(inc) << 16) | u32::from(slot);
            if check && self.repl_check(EventKind::Tap, Some(Event::tap(0, obj))) {
                continue;
            }
            let Some(r) = self
                .refs
                .ref_of(self.g, slot)
                .filter(|&r| !payers.iter().any(|&(p, _)| p == r))
            else {
                continue;
            };
            let mask = allow & 0x3f & need;
            let cg = allow & (1 << GENERIC) != 0 && pips[GENERIC] > 0;
            let Some(tap) = tap_cand((r, self.slot_is_creature(slot), mask, cg), gen_ty) else {
                continue;
            };
            if let Some(i) = cands[..n].iter().position(|c| c.key == u32::from(r)) {
                if multi.contains(i) || multi.taps_others(i) || !base_covers(&cands[i], mask, cg) {
                    multi.push_alt(i, cands[i], tap);
                }
            } else {
                let typed: usize = (0..6)
                    .map(|t| usize::from(mask & (1 << t) != 0) * usize::from(pips[t]))
                    .sum();
                let lim = typed + usize::from(cg) * usize::from(pips[GENERIC]);
                push_capped(&mut added, &mut na, (cap, lim), tap);
            }
        }
        cands[n..n + na].copy_from_slice(&added[..na]);
        n + na
    }

    fn add_delve(
        &mut self,
        (seat, generic, gen_ty): (u8, u8, u8),
        cands: &mut [PlanCand; MAX_CANDS],
        n: usize,
    ) -> usize {
        let cap = usize::from(generic).min(MAX_CANDS.saturating_sub(n));
        if cap == 0 {
            return n;
        }
        let check = self.repl_check(EventKind::ZoneMove, None);
        if check {
            let _ = chars::pull(&*self.g, &mut *self.d, self.book, &mut *self.x);
        }
        let (mut raw, mut nraw) = ([(0u16, 0u16); 128], 0usize);
        let dest = {
            let (r, gy) = (
                EmitStore::regions(self.g),
                zone::graveyard(usize::from(seat)),
            );
            for &si in zone::segment(r.order, r.zones, r.index, gy) {
                if let Some(s) = r.slots.get(usize::from(si))
                    && s.status & (status::TOKEN | status::COPY) == 0
                    && nraw < raw.len()
                {
                    raw[nraw] = (si, s.incarnation);
                    nraw += 1;
                }
            }
            pack_dest(zone::exile(r.n), Pos::Top)
        };
        let (mut added, mut na) = ([PlanCand::EMPTY; MAX_CANDS], 0usize);
        let w = [unit::word(unit::key(0, gen_ty, unit::GENERIC), 1)];
        for &(slot, inc) in &raw[..nraw] {
            let obj = (u32::from(inc) << 16) | u32::from(slot);
            let ev = Event::zone_move(0, obj, dest, Cause::Exile);
            if check && self.repl_check(EventKind::ZoneMove, Some(ev)) {
                continue;
            }
            if let Some(r) = self.refs.ref_of(self.g, slot)
                && let Some(c) = PlanCand::fixed(u32::from(r), false, &w, ABIL_DELVE)
            {
                push_capped(&mut added, &mut na, (cap, cap), c);
            }
        }
        cands[n..n + na].copy_from_slice(&added[..na]);
        n + na
    }

    fn pick_idx(&mut self, codes: &[u32], want: u16) -> Option<u16> {
        codes.iter().enumerate().find_map(|(i, &c)| {
            (self.refs.ref_of(self.g, obj_slot(c)?) == Some(want)).then_some(i as u16)
        })
    }

    /// Answers a convoke/improvise or delve pick list silently (G2).
    pub(crate) fn altpay_pick_answer(
        &mut self,
        d: &Decision,
        codes: &[u32],
    ) -> Option<Result<Outcome, StepError>> {
        let kind = self.altpay_pick_kind(d)?;
        if self.follow.on() {
            return Some(self.altpay_pick_follow(*d, codes, kind));
        }
        let (cf, ab) = (kind.1, if kind.0 { ABIL_TAP_PAY } else { ABIL_DELVE });
        if self.mana_plan.frame == cf && !self.mana_plan.fallback {
            let p = &self.mana_plan;
            let pi =
                (0..usize::from(p.len)).find(|&i| p.used & (1u32 << i) == 0 && p.abils[i] == ab);
            if let Some(pi) = pi {
                let r = p.refs[pi];
                if let Some(ci) = self.pick_idx(codes, r) {
                    self.mana_plan.used |= 1u32 << pi;
                    return Some(self.apply_altpay_pick(d, kind, (Some(r), ci)));
                }
                self.note_mana_fallback(cf, "next");
            }
            if let Some(ci) = done_idx(codes) {
                return Some(self.apply_altpay_pick(d, kind, (None, ci)));
            }
        }
        let (r, off) = (EmitStore::regions(self.g), offset_of!(FrameChoose, picked));
        let f = frame_at(r.frames, r.control.used, d.frame);
        let picked = f
            .and_then(|f| r.frames.get(usize::from(f.at) + off))
            .copied()
            .unwrap_or(0);
        let pick = (picked == 0).then(|| {
            codes
                .iter()
                .enumerate()
                .find_map(|(i, &c)| Some((self.refs.ref_of(self.g, obj_slot(c)?)?, i as u16)))
        });
        let choice = pick
            .flatten()
            .map_or((None, done_idx(codes).unwrap_or(0)), |(r, i)| (Some(r), i));
        Some(self.apply_altpay_pick(d, kind, choice))
    }

    fn apply_altpay_pick(
        &mut self,
        d: &Decision,
        kind: AltPick,
        (obj, idx): (Option<u16>, u16),
    ) -> Result<Outcome, StepError> {
        if self.pay.on() && obj.is_some() {
            self.pay.note_altpay(kind.0, obj);
        }
        let out = self.apply_native(d, idx)?;
        self.pay_left_frame(kind.1, &out);
        Ok(out)
    }

    fn altpay_pick_follow(
        &mut self,
        d: Decision,
        codes: &[u32],
        kind: AltPick,
    ) -> Result<Outcome, StepError> {
        let want = if kind.0 { STEP_TAP } else { STEP_EXILE };
        while let Some(step) = self.follow.next_step().filter(|s| s.kind == want) {
            if let Some(ci) = self.pick_idx(codes, step.arg) {
                self.follow.advance();
                let out = self.apply_native(&d, ci)?;
                return Ok(self.follow_after_frame(d, kind.1, out));
            }
            self.follow.defer();
        }
        let Some(ci) = done_idx(codes) else {
            return Ok(self.follow_stop(d, "short"));
        };
        let out = self.apply_native(&d, ci)?;
        Ok(self.follow_after_frame(d, kind.1, out))
    }
}
