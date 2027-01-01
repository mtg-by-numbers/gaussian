//! `gx-core::control::cast::splice`: splice cast stage, targets and costs
//! (CR 702.47a-e, 612.10, 601.2b-c, 601.2f, 734).
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md), "Splice".
//! Stage 1 poses one `HAND` `Choose` frame (`reg == 0`, min 0, max 6) after
//! modes/X/flex; picking 2+ cards reveals them all and switches the same frame
//! into ordering mode (`reg >= 1`, min 1, max 1), holding remaining unordered
//! slots in `SET` and carrying one pick to `run` in `FrameChoose.filter`.

use core::mem::offset_of;
use gx_prog::casting::Casting;
use gx_prog::spell::{Pips, Spell, Target};
use gx_state::event::{EmitStore, Event, EventKind as K, designation as des};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::{
    ObjRef, d01_store_identity_zones::Slot, d04_control_stack::FrameChoose as FC, resolve,
};
use gx_state::{facts, zone};
use gx_view::chars;
use gx_view::derive::{Buffer, Program, ViewId};

use super::super::choose::{self, kind};
use super::super::resolve::splice::{count, mark};
use super::super::{Ask, Ctx, DecisionKind, Flow, FrameKind, FrameRef, GameStore, StepError};
use super::{CURSOR, N_TGT, SlotWalk, candidates, convoke, costs, total};
use crate::legal::{Sink, arg_of, class, class_of, code, operand::OBJECT_BASE};
use crate::{mana, marks::link, target};

const MAX_CARDS: usize = 6;
const MAX_TGT: usize = 8;
const MAX_PART_TGT: usize = 7;
const REG: usize = offset_of!(FC, reg);
const PICKED: usize = offset_of!(FC, picked);
const FILTER: usize = offset_of!(FC, filter);

type R<T> = Result<T, StepError>;
type Supply<'a> = (&'a mana::Supply, u8, u128);

fn slot_of<G: EmitStore + ?Sized>(g: &mut G, i: usize) -> Option<Slot> {
    g.regions().slots.get(i).copied()
}

fn rec_of(p: &dyn Program, card: u16) -> Option<Casting> {
    p.casting(card, 0).iter().find(|c| c.splice()).copied()
}

fn tgt_count<G: EmitStore + ?Sized>(g: &mut G, p: &dyn Program, o: ObjRef) -> usize {
    (0..count(g, o))
        .filter_map(|i| p.spell(mark(g, o, i)?.1, 0))
        .map(|s| s.targets.len())
        .sum()
}

fn part_at<'p, G: EmitStore + ?Sized>(
    g: &mut G,
    p: &'p dyn Program,
    o: ObjRef,
    (m, i): (usize, usize),
) -> Option<(Spell<'p>, usize, usize)> {
    let mut off = m;
    // A spell that left the stack has no count of them, only its marks (CR 608.2h, 707.10).
    let parts = if i < m {
        0
    } else if resolve(g.regions().slots, o).is_none() {
        MAX_CARDS
    } else {
        count(g, o)
    };
    for j in 0..parts {
        if let Some(sp) = mark(g, o, j).and_then(|(_, c)| p.spell(c, 0)) {
            if i < off + sp.targets.len() {
                return Some((sp, off, i - off));
            }
            off += sp.targets.len();
        }
    }
    None
}

#[inline]
pub(super) fn next_target<G: EmitStore + ?Sized>(
    g: &mut G,
    p: &dyn Program,
    o: ObjRef,
    m: usize,
    i: usize,
) -> Option<usize> {
    (count(g, o) != 0 && i.max(m) < m + tgt_count(g, p, o)).then_some(i.max(m))
}

pub(in crate::control) fn spec_at<G: EmitStore + ?Sized>(
    g: &mut G,
    p: &dyn Program,
    o: ObjRef,
    sp: Option<&Spell<'_>>,
    i: usize,
) -> Option<Target> {
    let s = sp?;
    let m = s.targets.len().min(MAX_TGT);
    if i < m {
        s.targets.get(i).copied()
    } else {
        part_at(g, p, o, (m, i)).and_then(|(ps, _, l)| ps.targets.get(l).copied())
    }
}

/// Sum of the splice mana costs on `o` (CR 702.47a, 601.2f): zero when none.
#[inline]
pub(super) fn pips<G: EmitStore + ?Sized>(g: &mut G, p: &dyn Program, o: ObjRef) -> Pips {
    let mut sum = [0u8; 8];
    for i in 0..count(g, o) {
        if let Some(r) = mark(g, o, i).and_then(|(_, c)| rec_of(p, c)) {
            add_pips(&mut sum, &r.pips);
        }
    }
    sum
}

fn add_pips(dst: &mut Pips, src: &Pips) -> bool {
    for (a, &b) in dst.iter_mut().zip(src) {
        let Some(s) = a.checked_add(b) else {
            return false;
        };
        *a = s;
    }
    true
}

fn push_slot(sink: &mut Option<&mut Sink>, si: usize) -> bool {
    sink.as_deref_mut()
        .is_none_or(|s| !s.push(code(class::CHOOSE, OBJECT_BASE + si as u32)))
}

/// Splice cast operations over a live [`Ctx`].
pub(crate) struct Ops<'a, 'b, 'c, J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    pub(crate) &'a mut Ctx<'b, 'c, J, L, G, C>,
);

impl<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource> Ops<'_, '_, '_, J, L, G, C> {
    fn picked(&mut self, at: usize) -> ([u16; MAX_CARDS], usize) {
        let (mut slots, mut k) = ([0u16; MAX_CARDS], 0);
        for i in 0..self.0.g.regions().slots.len() {
            if choose::picked_slot(self.0.g, at, i)
                && let Some(d) = slots.get_mut(k)
            {
                (*d, k) = (i as u16, k + 1);
            }
        }
        (slots, k)
    }

    fn picked_state(&mut self, at: Option<usize>) -> (usize, usize, Pips) {
        let Some(at) = at else { return (0, 0, [0; 8]) };
        let (p, (slots, k)) = (self.0.env.derive.prog, self.picked(at));
        let (mut t, mut sum) = (0, [0u8; 8]);
        for &si in slots.get(..k).unwrap_or(&[]) {
            if let Some(s) = slot_of(self.0.g, usize::from(si)) {
                t += p.spell(s.card, 0).map_or(0, |sp| sp.targets.len());
                if let Some(r) = rec_of(p, s.card) {
                    add_pips(&mut sum, &r.pips);
                }
            }
        }
        (k, t, sum)
    }

    pub(super) fn enumerate_target(
        &mut self,
        o: ObjRef,
        sp: &Spell<'_>,
        i: usize,
        sink: &mut Sink,
    ) -> R<()> {
        let p = self.0.env.derive.prog;
        let m = sp.targets.len().min(MAX_TGT);
        if let Some((ps, _, l)) = part_at(self.0.g, p, o, (m, i))
            && let Some(spec) = ps.targets.get(l).copied()
            && (!candidates::upto::optional(p.up_to_targets(ps.routine), l)
                || sink.push(candidates::upto::DONE))
        {
            let by = super::controller(self.0.g, o);
            return candidates::candidates(self.0, &spec, o.slot, (by, 0), |c| {
                sink.push(code(class::CHOOSE, c))
            });
        }
        Ok(())
    }

    pub(super) fn answer_done_or_upto(&mut self, at: usize, obj_off: usize, act: u32) -> R<()> {
        let o = ObjRef::from_u32(self.0.read(at + obj_off, 4) as u32);
        let (i, p) = (self.0.read(at + CURSOR, 1) as usize, self.0.env.derive.prog);
        let m = super::spell_of(self.0.g, p, o.slot).map_or(0, |s| s.targets.len().min(MAX_TGT));
        if i < m {
            return candidates::upto::answer_done(self.0, at, obj_off, act);
        }
        let (ps, start, l) = part_at(self.0.g, p, o, (m, i)).ok_or(StepError::OutOfRange)?;
        let mask = p.up_to_targets(ps.routine);
        if act != candidates::upto::DONE || !candidates::upto::optional(mask, l) {
            return Err(StepError::OutOfRange);
        }
        let end = start + candidates::upto::word_end(mask, l, ps.targets.len());
        self.0.set(at + CURSOR, 1, end as u64)
    }

    pub(super) fn targets_legal(
        &mut self,
        o: ObjRef,
        sp: &Spell<'_>,
        (by, col): (u8, u8),
    ) -> R<bool> {
        let k = count(self.0.g, o);
        if k == 0 {
            return Ok(true);
        }
        let (p, main) = (self.0.env.derive.prog, sp.targets.len().min(MAX_TGT));
        let n = (main + tgt_count(self.0.g, p, o)).min(MAX_TGT);
        let (t, mut at) = (super::targets_of(self.0.g, o, n), main);
        for j in 0..k {
            let Some(ps) = mark(self.0.g, o, j).and_then(|(_, c)| p.spell(c, 0)) else {
                continue;
            };
            let mask = p.up_to_targets(ps.routine);
            for (l, spec) in ps.targets.iter().enumerate() {
                let Some(&v) = t.get(at) else {
                    return Ok(false);
                };
                let opt = v == crate::exec::UNCHOSEN && candidates::upto::optional(mask, l);
                if !opt && !target::legal(self.0, spec, v, (by, o.to_u32()), col)? {
                    return Ok(false);
                }
                at += 1;
            }
        }
        Ok(true)
    }

    fn pay_supply(&mut self, cf: FrameRef, seat: u8) -> R<(mana::Supply, u8, u128)> {
        self.0.pull(ViewId::SbaCand)?;
        let mut cells = super::super::activate::try_potential(self.0, seat)?;
        let admit = super::super::admit::admit(self.0, cf)?;
        let gn = convoke::frame_units(self.0, cf, seat, admit, &mut cells)?;
        Ok((cells, gn, admit))
    }

    fn can_add(
        &mut self,
        (cf, o, main, seat): (FrameRef, ObjRef, &Spell<'_>, u8),
        (cells, gn, admit): Supply<'_>,
        (n, tgts, mut sum): (usize, usize, Pips),
        slot: usize,
    ) -> R<bool> {
        let (p, h) = (self.0.env.derive.prog, zone::hand(usize::from(seat)));
        let Some((r, sp)) = (n < MAX_CARDS)
            .then(|| slot_of(self.0.g, slot).filter(|s| s.zone == h))
            .flatten()
            .and_then(|s| Some((rec_of(p, s.card)?, p.spell(s.card, 0)?)))
        else {
            return Ok(false);
        };
        let pt = tgts + sp.targets.len();
        if pt > MAX_PART_TGT
            || main.targets.len().min(MAX_TGT) + pt > MAX_TGT
            || !add_pips(&mut sum, &r.pips)
        {
            return Ok(false);
        }
        self.0.pull(ViewId::Chars)?;
        let q = chars::get(&self.0.d.view(), usize::from(o.slot)).is_some_and(|e| {
            (r.subtype != 0 || r.per_types != 0)
                && (r.subtype == 0 || chars::has_subtype(p, &e, r.subtype))
                && (r.per_types == 0 || chars::types(&e) & r.per_types != 0)
        });
        let up = p.up_to_targets(sp.routine);
        // CR 601.2b, 118.3: a cost that cannot be paid cannot be chosen.
        if !q || (r.alt.kind != 0 && costs::count(self.0, o, seat, &r.alt)? < r.alt.n) {
            return Ok(false);
        }
        for (i, t) in sp.targets.iter().enumerate() {
            if !t.gift_only
                && !t.kicked_only
                && !candidates::upto::optional(up, i)
                && candidates::first_candidate(self.0, t, o.slot, (seat, 0))?.is_none()
            {
                return Ok(false);
            }
        }
        let Some(mut t) = total::locked_with(self.0, cf, o, main, &[0; 8], (0, sum))? else {
            return Ok(false);
        };
        t.generic = t.generic.saturating_sub(u16::from(gn));
        Ok(mana::pays(cells, &t, admit))
    }

    fn scan_open(
        &mut self,
        cf: FrameRef,
        at: Option<usize>,
        seat: u8,
        mut sink: Option<&mut Sink>,
    ) -> R<bool> {
        if !self.0.env.has_casting {
            return Ok(false);
        }
        let (p, o) = (self.0.env.derive.prog, super::obj(self.0, cf));
        let mut walk = SlotWalk::empty();
        {
            let r = self.0.g.regions();
            let skip = at.is_none()
                && (gx_state::store::resolve(r.slots, o)
                    .and_then(|si| r.facts.get(usize::from(si)))
                    .is_some_and(|&w| facts::get(w, facts::SPLICED) != 0)
                    // Engine point (CR 702.47a, 702.102b): wrong, a fused spell takes no splice.
                    || gx_state::mutant::on("fused-spell-takes-no-splice")
                        && r.slots
                            .get(usize::from(o.slot))
                            .is_some_and(|s| s.cast_as == gx_state::event::emit::cast_as::FUSED));
            if skip {
                return Ok(false);
            }
            for &si in zone::segment(r.order, r.zones, r.index, zone::hand(usize::from(seat))) {
                if r.slots
                    .get(usize::from(si))
                    .is_some_and(|s| rec_of(p, s.card).is_some())
                {
                    walk.insert(si);
                }
            }
        }
        let st = self.picked_state(at);
        let Some(main) = (st.0 < MAX_CARDS && !walk.is_empty())
            .then(|| super::spell_for(self.0, p, cf, o.slot))
            .flatten()
        else {
            return Ok(false);
        };
        let (cells, gn, admit) = self.pay_supply(cf, seat)?;
        let mut found = false;
        while let Some(si) = walk.pop() {
            let slot = usize::from(si);
            if !at.is_some_and(|a| choose::picked_slot(self.0.g, a, slot))
                && self.can_add((cf, o, &main, seat), (&cells, gn, admit), st, slot)?
            {
                found = true;
                if push_slot(&mut sink, slot) {
                    return Ok(true);
                }
            }
        }
        Ok(found)
    }

    pub(super) fn next_stage(
        &mut self,
        f: FrameRef,
        o: ObjRef,
        sp: &Spell<'_>,
        seat: u8,
    ) -> R<u16> {
        let ann =
            super::flex::needs_announce(self.0, f, o, sp) || self.scan_open(f, None, seat, None)?;
        Ok(if ann {
            super::stage::ANNOUNCE
        } else {
            super::stage::TARGETS
        })
    }

    #[inline(never)]
    pub(super) fn advance_or_targets(&mut self, f: FrameRef, seat: u8) -> R<Flow> {
        if !self.scan_open(f, None, seat, None)? {
            return self
                .0
                .set_pc(f.at, super::stage::TARGETS)
                .map(|()| Flow::Continue);
        }
        let s = choose::Spec {
            kind: kind::HAND,
            seat,
            min: 0,
            max: MAX_CARDS as u8,
            apnap: false,
            dest: f.at,
            reg: 0,
        };
        choose::push(self.0, &s).map(|_| Flow::Continue)
    }

    pub(crate) fn enumerate(&mut self, cf: FrameRef, at: usize, sink: &mut Sink) -> R<()> {
        let seat = self.0.read(at + offset_of!(FC, seat), 1) as u8;
        self.list_open((cf, at, seat), Some(sink))?;
        if self.0.read(at + REG, 1) == 0 {
            sink.push(code(class::DONE, 0));
        }
        Ok(())
    }

    pub(crate) fn is_choose(&mut self, at: usize) -> Option<FrameRef> {
        let ck = self.0.read(at + offset_of!(FC, ckind), 1) as u8;
        let d = self.0.read(at + offset_of!(FC, dest), 2) as u16;
        (ck == kind::HAND)
            .then(|| self.0.frame(d))?
            .filter(|f| f.kind == FrameKind::Cast)
    }

    fn list_open(
        &mut self,
        (cf, at, seat): (FrameRef, usize, u8),
        mut sink: Option<&mut Sink>,
    ) -> R<bool> {
        if self.0.read(at + REG, 1) == 0 {
            return self.scan_open(cf, Some(at), seat, sink);
        }
        let (slots, k) = self.picked(at);
        for &si in slots.get(..k).unwrap_or(&[]) {
            if push_slot(&mut sink, usize::from(si)) {
                return Ok(true);
            }
        }
        Ok(k > 0)
    }

    pub(crate) fn run(&mut self, f: FrameRef, cf: FrameRef) -> R<Flow> {
        let at = f.at as usize;
        let seat = self.0.read(at + offset_of!(FC, seat), 1) as u8;
        let (pk, max) = (
            self.0.read(at + PICKED, 1),
            self.0.read(at + offset_of!(FC, max), 1),
        );
        self.0.pull(ViewId::Chars)?;
        if pk < max && self.list_open((cf, at, seat), None)? {
            return Ok(Flow::Decide(Ask {
                seat,
                answerer: seat,
                kind: DecisionKind::Choose,
            }));
        }
        self.deliver(f, cf)?;
        Ok(Flow::Continue)
    }

    fn set_bit(&mut self, at: usize, slot: usize, on: bool) -> R<()> {
        let (off, bit) = (at + choose::SET + slot / 8, 1u8 << (slot % 8));
        let b = self.0.read(off, 1) as u8;
        self.0
            .set(off, 1, u64::from(if on { b | bit } else { b & !bit }))
    }

    pub(crate) fn answer(&mut self, cf: FrameRef, at: usize, seat: u8, act: u32) -> R<()> {
        let ord = self.0.read(at + REG, 1) != 0;
        if !ord && class_of(act) == class::DONE {
            let max = self.0.read(at + offset_of!(FC, max), 1);
            return self.0.set(at + PICKED, 1, max);
        }
        let slot = (class_of(act) == class::CHOOSE)
            .then(|| arg_of(act).checked_sub(OBJECT_BASE))
            .flatten()
            .ok_or(StepError::OutOfRange)? as usize;
        if ord {
            if !choose::picked_slot(self.0.g, at, slot) {
                return Err(StepError::OutOfRange);
            }
            self.0.set(at + FILTER, 2, slot as u64)?;
            return self.0.set(at + PICKED, 1, 1);
        }
        let (p, o) = (self.0.env.derive.prog, super::obj(self.0, cf));
        let main = super::spell_for(self.0, p, cf, o.slot).ok_or(StepError::OutOfRange)?;
        let (st, (cells, gn, admit)) = (self.picked_state(Some(at)), self.pay_supply(cf, seat)?);
        if choose::picked_slot(self.0.g, at, slot)
            || !self.can_add((cf, o, &main, seat), (&cells, gn, admit), st, slot)?
        {
            return Err(StepError::OutOfRange);
        }
        self.set_bit(at, slot, true)?;
        let pk = self.0.read(at + PICKED, 1) as u8;
        self.0.set(at + PICKED, 1, u64::from(pk.saturating_add(1)))
    }

    fn deliver(&mut self, f: FrameRef, cf: FrameRef) -> R<()> {
        let (at, o) = (f.at as usize, super::obj(self.0, cf));
        let reg = self.0.read(at + REG, 1) as u8;
        if reg == 0 {
            let (slots, k) = self.picked(at);
            let chosen = slots.get(..k).unwrap_or(&[]);
            if k == 0 {
                return self.finish(cf, o, 0);
            }
            let (all, b) = ((1u32 << self.0.seats()) - 1, self.0.batch()?);
            for &si in chosen {
                if let Some(s) = slot_of(self.0.g, usize::from(si)) {
                    let obj = (u32::from(s.incarnation) << 16) | u32::from(si);
                    self.0
                        .emit_with(&Event::new(K::Reveal, b).with_a(obj).with_b(all), &[])?;
                }
            }
            if k == 1 {
                if let Some(&si) = chosen.first() {
                    self.emit_mark(b, o, 0, si)?;
                }
                return self.finish(cf, o, 1);
            }
            self.0.set(at + REG, 1, 1)?;
            self.0.set(at + offset_of!(FC, min), 1, 1)?;
            self.0.set(at + offset_of!(FC, max), 1, 1)?;
            return self.0.set(at + PICKED, 1, 0);
        }
        let slot = self.0.read(at + FILTER, 2) as usize;
        self.set_bit(at, slot, false)?;
        let b = self.0.batch()?;
        self.emit_mark(b, o, usize::from(reg - 1), slot as u16)?;
        let (left, rem) = self.picked(at);
        if rem > 1 {
            self.0.set(at + REG, 1, u64::from(reg) + 1)?;
            return self.0.set(at + PICKED, 1, 0);
        }
        if let Some(&last) = left.first().filter(|_| rem == 1) {
            self.emit_mark(b, o, usize::from(reg), last)?;
        }
        self.finish(cf, o, usize::from(reg) + rem)
    }

    fn emit_mark(&mut self, b: u16, o: ObjRef, i: usize, si: u16) -> R<()> {
        if let Some(s) = slot_of(self.0.g, usize::from(si)) {
            let val = (u32::from(link::SPLICE.0) + i as u32) | (u32::from(s.card) << 16);
            self.0.emit_with(
                &Event::new(K::LinkSet, b).with_a(o.to_u32()).with_b(val),
                &[],
            )?;
        }
        Ok(())
    }

    fn finish(&mut self, cf: FrameRef, o: ObjRef, k: usize) -> R<()> {
        let b = self.0.batch()?;
        let c = u32::from(des::SPLICED) | (((1 + k) as u32) << 8);
        self.0.emit_with(
            &Event::new(K::Designate, b).with_a(o.to_u32()).with_c(c),
            &[],
        )?;
        let p = self.0.env.derive.prog;
        if k > 0
            && let Some(main) = super::spell_of(self.0.g, p, o.slot)
        {
            let n = (main.targets.len().min(MAX_TGT) + tgt_count(self.0.g, p, o)).min(MAX_TGT);
            self.0.set(cf.at as usize + N_TGT, 1, n as u64)?;
        }
        self.0.pop().map(|_| ())
    }
}
