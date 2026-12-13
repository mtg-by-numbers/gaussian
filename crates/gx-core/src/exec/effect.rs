//! `gx-core::exec` continuous-effect op (CR 611.2; 06 "Records" and
//! "Locked sets"): `ADD_EFFECT effect, obj, duration`.
//!
//! `ADD_EFFECT` stages one `CeAdd` through the routine's open batch (one
//! batch of its own when none is open). Operands (02 "Op catalogue"):
//! - `a`, an immediate: bits 0 to 7 the effect's first part in the
//!   program's part list of the running routine (`Program::part(routine,
//!   i)`; the record expands to the parts after it up to a gap); bits 8 to
//!   11, when not 0, name set register `(a >> 8) - 1` as the scope.
//! - `b`, the affected object when `a` names no set (a target register or
//!   `ctx.self`). A dead or stale one makes nothing (CR 608.2b, 400.7).
//! - `c`, the duration code (`ce::dur`): until end of turn (CR 611.2a, ends
//!   in cleanup, 514.2), until end of combat, until the controller's next
//!   turn or for as long as the source stays on the battlefield (CR 611.2b).
//!
//! The record (06-ce-record.toml): its source is `ctx.source`, its
//! controller `ctx.controller`, its routine the running one (found as the
//! stack object resolving it: the spell itself, or the ability whose
//! source is `ctx.source`), its timestamp the store's next, which the fold
//! stamps (CR 613.7). A part marked `from_regs` names in `p` and `t` the
//! registers whose values are copied into the record's `regs` now: X is
//! fixed when the effect is made (CR 611.2d). The scope is one locked
//! object, or the set register's members copied into a free locked set
//! (CR 611.2c): an object that arrives later is not affected.
//!
//! A full record table or locked-set pool, or a full staging buffer, is
//! `ExecError::Staging`: a counted capacity stall (`control::exec_error`,
//! D6), never a panic.
//!
//! Cost: the op runs only when a routine holds it. One record costs one
//! `CeAdd` (14 payload words, plus S/16 for a locked set: the set is copied
//! once); the scans are the 32-bit free masks, the open batch's staged
//! rows and the stack segment. Nothing runs per event, decision or slot.

use gx_prog::op::{Ctx, Instr, Opcode, REGS};
use gx_state::event::emit::{
    SHIELD_WORDS, ce_flag, ce_scope, dur, record_to_words, set_tail, shield_dur, shield_flag,
};
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::store::ObjRef;
use gx_state::store::d06_layers::CeRecord;
use gx_state::store::d07_replacement::Shield;
use gx_state::zone;
use gx_view::derive::Source;

use super::{Exec, ExecError, Routine, SEAT_LIMIT, live, live_existing};

mod full_sets;
mod guard;

/// u32 words of the largest locked set (S/32 at eight seats).
const LOCKED_WORDS_MAX: usize = gx_state::store::n8::SET_WORDS;

/// `a`'s bits naming the set register (plus one).
const SET_SHIFT: u16 = 8;

/// `a`'s bit for a live scope (`gx_compile::effects::LIVE_SCOPE`): the record
/// has no locked scope and its part's filter is read at each walk (CR 611.2c).
const LIVE_SCOPE: u16 = 1 << 12;

/// Whether bit `i` of a free mask is set (free).
fn free(words: &[u32], i: usize) -> bool {
    words.get(i / 32).is_some_and(|w| w & (1 << (i % 32)) != 0)
}

/// Whether `obj` is a live, phased-in permanent on the battlefield (CR 702.26b).
fn on_battlefield<G: EmitStore + ?Sized>(g: &mut G, obj: u32) -> bool {
    let n = g.regions().n;
    live_existing(g, obj)
        .and_then(|si| g.regions().slots.get(si))
        .is_some_and(|s| s.zone == zone::battlefield(n))
}

impl Exec<'_> {
    /// Whether `scope` already holds a live or staged suspect record (CR 701.60d).
    fn already_suspected<G: EmitStore + ?Sized>(&self, g: &mut G, scope: u32) -> bool {
        let prog = self.work.derive.prog;
        let r = g.regions();
        let in_store = r.ce.iter().enumerate().any(|(k, rec)| {
            !free(r.ce_free, k)
                && rec.scope == scope
                && prog
                    .part(rec.routine, rec.part)
                    .is_some_and(|p| crate::control::combat::require::is_suspect(&p))
        });
        if in_store {
            return true;
        }
        self.work.staged.iter().take(self.staged).any(|ev| {
            ev.event_kind() == Some(K::CeAdd)
                && self
                    .work
                    .payload
                    .get(ev.a as usize..)
                    .and_then(gx_state::event::emit::record_from_words)
                    .is_some_and(|rec| {
                        rec.scope == scope
                            && prog
                                .part(rec.routine, rec.part)
                                .is_some_and(|p| crate::control::combat::require::is_suspect(&p))
                    })
        })
    }

    /// Ends any prior Ring-bearer record controlled by `ctl` if its scope is
    /// not `scope` (CR 701.54a). Returns `true` when `scope` is already `ctl`'s
    /// Ring-bearer so no new record is needed.
    fn replace_ring_bearer<G: EmitStore + ?Sized>(
        &mut self,
        g: &mut G,
        ctl: u8,
        scope: u32,
        pc: u16,
    ) -> Result<bool, ExecError> {
        let prog = self.work.derive.prog;
        let mut same = false;
        let mut ends = [0u16; 4];
        let mut n = 0;
        {
            let r = g.regions();
            for (k, rec) in r.ce.iter().enumerate() {
                if free(r.ce_free, k) || rec.controller() != ctl {
                    continue;
                }
                let is_rb = prog
                    .part(rec.routine, rec.part)
                    .is_some_and(|p| crate::control::combat::require::is_ring_bearer(&p));
                if !is_rb {
                    continue;
                }
                if rec.scope == scope {
                    same = true;
                } else if let Some(slot) = ends.get_mut(n) {
                    *slot = k as u16;
                    n += 1;
                }
            }
        }
        for &k in ends.iter().take(n) {
            self.stage(Event::new(K::CeEnd, 0).with_c(u32::from(k)), pc)?;
        }
        Ok(same)
    }
    /// Indices the open batch's staged `CeAdd` rows already claim: records
    /// in the low word, locked sets in the high word, as bit masks of the
    /// first 32 records (enough: a batch holds few effects).
    fn claimed(&self) -> (u64, u32) {
        let (mut recs, mut sets) = (0u64, 0u32);
        for ev in self.work.staged.iter().take(self.staged) {
            if ev.event_kind() != Some(K::CeAdd) {
                continue;
            }
            if let Some(b) = 1u64.checked_shl(ev.c()) {
                recs |= b;
            }
            let w = self.work.payload.get(ev.a as usize + 2..ev.a as usize + 4);
            if let Some(&[lo, hi]) = w {
                let scope = u32::from(lo) | u32::from(hi) << 16;
                if let Some(s) = ce_scope::set(scope) {
                    sets |= 1 << s;
                }
            }
        }
        (recs, sets)
    }

    /// The running routine's id: an explicit routine id (a fused spell's
    /// running half, CR 702.102d, or a non-stack mana ability, CR 605.3b,
    /// 605.4a), else the resolving stack object's (`self.stack_obj`), else
    /// the stack object that is `ctx.source` itself (a spell) or whose source
    /// it is (an ability), topmost first.
    pub(super) fn routine_id<G: EmitStore + ?Sized>(&self, g: &mut G) -> u16 {
        // CR 702.102d, 605.3b, 605.4a: explicit routine id when the routine is
        // not the stack object's own (fused half) or has no stack object (mana).
        if let Some(r) = self.explicit_routine {
            return r;
        }
        if self.stack_obj != 0 {
            let o = ObjRef::from_u32(self.stack_obj);
            if let Some(s) = g.regions().slots.get(usize::from(o.slot))
                && s.incarnation == o.incarnation
            {
                return s.stack_ability;
            }
        }
        let src = self
            .ctx
            .slots
            .get(Ctx::Source as usize)
            .copied()
            .unwrap_or(0);
        let r = g.regions();
        for &slot in zone::segment(r.order, r.zones, r.index, zone::stack(r.n)) {
            let Some(s) = r.slots.get(usize::from(slot)) else {
                continue;
            };
            let me = ObjRef {
                slot,
                incarnation: s.incarnation,
            };
            if (s.stack_source == 0 && me.to_u32() == src) || (src != 0 && s.stack_source == src) {
                return s.stack_ability;
            }
        }
        0
    }

    /// The members of set register `i`, as locked-set words (S/32).
    fn set_words<G: EmitStore + ?Sized>(
        &self,
        g: &mut G,
        i: usize,
        out: &mut [u16],
        pc: u16,
    ) -> Result<(), ExecError> {
        let bad = ExecError::Operand {
            pc,
            op: Opcode::AddEffect,
        };
        let at = usize::from(self.sets.ok_or(bad)?);
        let r = g.regions();
        let k = usize::from(*r.frames.get(at + set_tail::K).ok_or(bad)?);
        let len = r.slots.len() / 8;
        if i >= k {
            return Err(bad);
        }
        let reg = at + set_tail::SETS + i * len;
        let bytes = r.frames.get(reg..reg + len).ok_or(bad)?;
        for (pair, four) in out
            .as_chunks_mut::<2>()
            .0
            .iter_mut()
            .zip(bytes.as_chunks::<4>().0)
        {
            let w = u32::from_le_bytes(*four);
            *pair = [w as u16, (w >> 16) as u16];
        }
        Ok(())
    }

    /// Runs `ADD_EFFECT` (CR 611.2) or `SHIELD` (D-M1S-3; CR 614.1, 615.1).
    pub(super) fn effect_step<G: EmitStore + Source + ?Sized>(
        &mut self,
        g: &mut G,
        routine: &Routine<'_>,
        ins: &Instr,
        pc: u16,
    ) -> Result<(), ExecError> {
        match ins.op {
            Opcode::Shield => self.shield_step(g, routine, ins, pc),
            Opcode::Regenerate => self.regenerate_step(g, routine, ins, pc),
            _ => self.add_effect_step(g, routine, ins, pc),
        }
    }

    /// Runs `SHIELD recipient, remaining, form` (D-M1S-3; CR 614.1, 615.1,
    /// 615.7): `form` in `0x00..=0x7F` stages a body row whose creating routine
    /// is the resolving stack object's, `form` recording which of that
    /// routine's definitions serves the row in `source_filter`
    /// (07-shield.toml); `form == SHIELD_PLAIN` (`0x80`) stages a plain
    /// prevention row (`flags = 0`, `rider = 0`, `remaining` the damage left).
    fn shield_step<G: EmitStore + Source + ?Sized>(
        &mut self,
        g: &mut G,
        routine: &Routine<'_>,
        ins: &Instr,
        pc: u16,
    ) -> Result<(), ExecError> {
        let op = Opcode::Shield;
        let bad = ExecError::Operand { pc, op };
        let [a, b, c] = ins.args;
        let form = Self::imm(c);
        if matches!(
            form,
            gx_prog::op::SHIELD_ONCE_SOURCE | gx_prog::op::SHIELD_ONCE_SOURCE_ANY
        ) {
            return self.once_source_shield_step(g, routine, ins, pc);
        }
        let plain = form == gx_prog::op::SHIELD_PLAIN;
        if form > 0x7F && !plain {
            return Err(bad);
        }
        let Some(recipient) = self.val(routine, a, pc, op)? else {
            return Ok(());
        };
        let Some(rem) = self.val(routine, b, pc, op)? else {
            return Ok(());
        };
        let remaining = u16::try_from(super::amount(rem)).map_err(|_| bad)?; // CR 107.1b
        // A plain prevention shield of 0 prevents nothing, and `ShieldAdd`
        // rejects `remaining == 0` when `BODY` is clear (CR 615.7).
        if plain && remaining == 0 {
            return Ok(());
        }
        // A recipient ObjRef that no longer resolves makes nothing (CR 608.2b, 400.7).
        if recipient >= SEAT_LIMIT && live(g, recipient).is_none() {
            return Ok(());
        }
        if !plain && form > 0 && gx_state::mutant::on("body-shield-index-ignored") {
            return Ok(());
        }
        let sh = Shield {
            recipient,
            source: self
                .ctx
                .slots
                .get(Ctx::Source as usize)
                .copied()
                .unwrap_or(0),
            remaining,
            source_filter: if plain { 0 } else { form },
            rider: if plain { 0 } else { self.routine_id(g) },
            bits_controller: self
                .ctx
                .slots
                .get(Ctx::Controller as usize)
                .map_or(0, |&s| s as u8),
            flags: if plain { 0 } else { shield_flag::BODY },
        };
        self.stage_shield(&*g, &sh, pc)
    }

    /// Runs `REGENERATE obj` (CR 701.19a, 614.8): stages a `ShieldAdd` for a
    /// regeneration shield on a permanent: it ends at cleanup (CR 514.2,
    /// `shield_dur::END_OF_TURN`, the row's 0), and its first use ends it
    /// (`ONCE`). A dead or stale operand, or one that is not a permanent on the
    /// battlefield, gets none (CR 608.2b, 400.7).
    fn regenerate_step<G: EmitStore + Source + ?Sized>(
        &mut self,
        g: &mut G,
        routine: &Routine<'_>,
        ins: &Instr,
        pc: u16,
    ) -> Result<(), ExecError> {
        let op = Opcode::Regenerate;
        let Some(obj) = self.val(routine, ins.args[0], pc, op)? else {
            return Ok(());
        };
        // The shield's duration code (`shield_dur`): the compile writes 0, the
        // turn's end (CR 514.2); STATIC and the clocks are the row's own.
        let expires = u8::try_from(Self::imm(ins.args[1]))
            .ok()
            .filter(|&d| d <= shield_dur::END_OF_COMBAT)
            .ok_or(ExecError::Operand { pc, op })?;
        if !on_battlefield(g, obj) {
            return Ok(());
        }
        let mut sh = Shield {
            recipient: obj,
            source: self
                .ctx
                .slots
                .get(Ctx::Source as usize)
                .copied()
                .unwrap_or(0),
            remaining: 1,
            flags: shield_flag::REGENERATION | shield_flag::ONCE,
            ..Shield::ZERO
        };
        sh.set_expires(expires);
        sh.set_controller(
            self.ctx
                .slots
                .get(Ctx::Controller as usize)
                .map_or(0, |&s| s as u8),
        );
        let at = self.payload;
        let ev = crate::replace::add_event(&*g, &sh, self.work.payload, at, 0)
            .ok_or(ExecError::Staging(pc))?;
        self.stage(ev, pc)?;
        self.payload += SHIELD_WORDS;
        Ok(())
    }

    /// The registers a part read from the register file (`from_regs`, CR
    /// 611.2d) at the effect's first part, or `None` when one of them is dead:
    /// the op that would have filled it added nothing, so the effect adds
    /// nothing (CR 608.2b, 707.2).
    fn part_regs(
        &self,
        prog: &dyn gx_view::ce::part::Program,
        rid: u16,
        part: u8,
        bad: ExecError,
    ) -> Result<Option<[i16; 3]>, ExecError> {
        for i in 0..8u8 {
            let Some(p) = prog.part(rid, part.wrapping_add(i)) else {
                break;
            };
            if p.from_regs {
                let reg = |x: i16| -> Result<Option<i16>, ExecError> {
                    let r = usize::try_from(x)
                        .ok()
                        .filter(|&r| r < usize::from(REGS))
                        .ok_or(bad)?;
                    if self.regs.dead & (1 << r) != 0 {
                        return Ok(None);
                    }
                    Ok(self
                        .regs
                        .r
                        .get(r)
                        .map(|&v| gx_prog::filter::sat_i16(v as i32)))
                };
                // The marked part names its register in `t`: seat to `regs[1]`.
                if p.op == gx_view::ce::part::Op::Rule
                    && p.p == crate::control::combat::require::ATTACK_PLAYER
                {
                    return Ok(reg(p.t)?.map(|y| [0, y, 0]));
                }
                return Ok(match (reg(p.p)?, reg(p.t)?) {
                    (Some(x), Some(y)) => Some([x, y, 0]),
                    _ => None,
                });
            }
        }
        Ok(Some([0; 3]))
    }

    /// Whether `v` names the object an open batch's staged move onto the
    /// battlefield makes: the slot's next incarnation, with the move of its
    /// current one staged (CR 400.7, 611.2e). Outside a batch no object is
    /// pending, so the move has been applied and `v` is live or stale.
    fn entering_in_batch<G: EmitStore + ?Sized>(&self, g: &mut G, v: u32) -> bool {
        if !self.open || v < SEAT_LIMIT || gx_state::mutant::on("entry-effect-after-entry") {
            return false;
        }
        let new = ObjRef::from_u32(v);
        let r = g.regions();
        let bf = zone::battlefield(r.n);
        let Some(s) = r.slots.get(usize::from(new.slot)) else {
            return false;
        };
        if zone::next_incarnation(s.incarnation) != new.incarnation {
            return false;
        }
        let old = ObjRef {
            slot: new.slot,
            incarnation: s.incarnation,
        };
        self.work.staged.iter().take(self.staged).any(|ev| {
            ev.event_kind() == Some(K::ZoneMove)
                && ev.a == old.to_u32()
                && zone::unpack_dest(ev.c()).0 == bf
        })
    }

    /// The scope of an effect on the object `v` names: the live object, or the
    /// one a move staged in the open batch makes (CR 611.2e: the effect
    /// applies as the permanent enters, its record staged after the move).
    fn scope_of<G: EmitStore + ?Sized>(&self, g: &mut G, v: u32) -> Option<u32> {
        let Some(si) = live_existing(g, v) else {
            return self.entering_in_batch(g, v).then_some(v);
        };
        let incarnation = g.regions().slots.get(si).map_or(0, |s| s.incarnation);
        let slot = si as u16;
        Some(ObjRef { slot, incarnation }.to_u32())
    }

    /// Runs `ADD_EFFECT` (CR 611.2).
    fn add_effect_step<G: EmitStore + ?Sized>(
        &mut self,
        g: &mut G,
        routine: &Routine<'_>,
        ins: &Instr,
        pc: u16,
    ) -> Result<(), ExecError> {
        let op = ins.op;
        let [a, b, c] = ins.args;
        let bad = ExecError::Operand { pc, op };
        let (a, kind) = (Self::imm(a), Self::imm(c));
        let part = a as u8;
        let set = usize::from(a >> SET_SHIFT & 0xF);
        let live_scope = a & LIVE_SCOPE != 0;
        let dur_kind = match u8::try_from(kind) {
            Ok(
                d @ (dur::INDEFINITE
                | dur::END_OF_TURN
                | dur::END_OF_COMBAT
                | dur::UNTIL_YOUR_NEXT_TURN
                | dur::WHILE_ON_BATTLEFIELD
                | dur::WHILE_CONTROLLED),
            ) => d,
            _ => return Err(bad),
        };
        let scope = if live_scope || set != 0 {
            0
        } else {
            let Some(v) = self.val(routine, b, pc, op)? else {
                return Ok(());
            };
            let Some(scope) = self.scope_of(g, v) else {
                return Ok(());
            };
            scope
        };
        let rid = self.routine_id(g);
        let prog = self.work.derive.prog;
        let first = prog.part(rid, part).ok_or(bad)?;
        let Some(regs) = self.part_regs(prog, rid, part, bad)? else {
            return Ok(());
        };
        let src = self
            .ctx
            .slots
            .get(Ctx::Source as usize)
            .copied()
            .unwrap_or(0);
        // CR 701.60: a suspect record targets a battlefield permanent (701.60b),
        // lasts until that permanent leaves (701.60a), and does nothing if the
        // permanent is already suspected (701.60d).
        // CR 701.54a: a Ring-bearer record targets a battlefield creature,
        // replaces any previous Ring-bearer of the same seat, and lasts while
        // that seat controls it (`WHILE_CONTROLLED`).
        let suspect = crate::control::combat::require::is_suspect(&first);
        let ring = crate::control::combat::require::is_ring_bearer(&first);
        let until = if suspect {
            if set != 0 || !on_battlefield(g, scope) || self.already_suspected(g, scope) {
                return Ok(());
            }
            scope
        } else if ring {
            if set != 0 || !on_battlefield(g, scope) {
                return Ok(());
            }
            let ctl = self
                .ctx
                .slots
                .get(Ctx::Controller as usize)
                .map_or(0, |&s| s as u8);
            if self.replace_ring_bearer(g, ctl, scope, pc)? {
                return Ok(());
            }
            scope
        } else if dur_kind == dur::WHILE_ON_BATTLEFIELD {
            // CR 611.2b: "for as long as" the source stays on the battlefield; when
            // it is already gone the duration never begins and nothing is made.
            if !on_battlefield(g, src) {
                return Ok(());
            }
            src
        } else {
            0
        };
        let rec = CeRecord {
            src,
            until,
            scope,
            routine: rid,
            part,
            layer: first.layer,
            dur_kind,
            regs,
            ..CeRecord::ZERO
        };
        if set == 0 && !live_scope && !suspect && !ring && dur_kind == dur::INDEFINITE {
            self.end_superseded(g, &rec, pc)?;
        }
        self.stage_record(g, rec, set, pc)
    }

    /// Ends the live record `rec` makes again (CR 613.7, 613.8c, 611.2a;
    /// #3203): the same source, routine, part, scope and controller,
    /// indefinite, made of parts that set a state (a later one re-sets it
    /// exactly), with a layer-4 part. It goes only when no other live effect
    /// stands in the way (`guard`): one with a part in a layer the record
    /// writes that was stamped after the old record or may read a
    /// characteristic, be it a record (a locked set or no scope counts as
    /// touching) or a static that functions now. The new record, stamped last,
    /// then re-applies everything the old one did, so the walk's result is
    /// unchanged and `chars::dep::MAX` counts one effect, not one per
    /// activation. Layers 5, 6 and 7 parts go with the record: each is a set
    /// (never a count), so the later one covers them.
    fn end_superseded<G: EmitStore + ?Sized>(
        &mut self,
        g: &mut G,
        rec: &CeRecord,
        pc: u16,
    ) -> Result<(), ExecError> {
        let prog = self.work.derive.prog;
        let ctl = self
            .ctx
            .slots
            .get(Ctx::Controller as usize)
            .map_or(0, |&s| s as u8);
        let sets_state = |p: &gx_view::ce::part::Part| {
            matches!(
                p.op,
                gx_view::ce::part::Op::AddTypes
                    | gx_view::ce::part::Op::SetTypes
                    | gx_view::ce::part::Op::RemoveTypes
                    | gx_view::ce::part::Op::AddSubtypes
                    | gx_view::ce::part::Op::RemoveSubtypes
                    | gx_view::ce::part::Op::SetSubtypes
                    | gx_view::ce::part::Op::SetCreatureSubtypes
                    | gx_view::ce::part::Op::AddColors
                    | gx_view::ce::part::Op::SetColors
                    | gx_view::ce::part::Op::AddKeywords
                    | gx_view::ce::part::Op::RemoveKeywords
                    | gx_view::ce::part::Op::SetPt
                    | gx_view::ce::part::Op::SetPower
                    | gx_view::ce::part::Op::SetToughness
            ) && !p.cda
                && !p.from_regs
        };
        // The record's parts: all set a state, and one is layer 4.
        let mut l4 = false;
        let mut written = 0u16;
        for i in 0..gx_view::ce::RECORD_PARTS {
            let Some(p) = prog.part(rec.routine, rec.part.wrapping_add(i)) else {
                break;
            };
            if !sets_state(&p) {
                return Ok(());
            }
            l4 |= p.layer == gx_view::ce::part::layer::L4;
            written |= 1 << p.layer;
        }
        // A `CeAdd` staged in this batch is stamped after the old record.
        if !l4 || self.claimed().0 != 0 {
            return Ok(());
        }
        let ending = |k: usize| {
            self.work
                .staged
                .iter()
                .take(self.staged)
                .any(|ev| ev.event_kind() == Some(K::CeEnd) && ev.c() as usize == k)
        };
        let old = {
            let r = g.regions();
            let mut best: Option<(usize, u32)> = None;
            for (k, o) in r.ce.iter().enumerate() {
                let same = o.src == rec.src
                    && o.scope == rec.scope
                    && o.routine == rec.routine
                    && o.part == rec.part
                    && o.dur_kind == rec.dur_kind
                    && o.until == rec.until
                    && o.regs == rec.regs
                    && o.controller() == ctl;
                if !same || free(r.ce_free, k) || ending(k) {
                    continue;
                }
                if best.is_none_or(|(_, ts)| o.ts > ts) {
                    best = Some((k, o.ts));
                }
            }
            let Some((k, ts)) = best else {
                return Ok(());
            };
            let between = r.ce.iter().enumerate().any(|(j, o)| {
                // An object scope that is not this one cannot touch it.
                let touches = o.scope == rec.scope
                    || o.scope < ce_scope::SET + ce_scope::SETS
                    || o.flags() & ce_flag::LOCKED == 0;
                j != k
                    && !free(r.ce_free, j)
                    && (guard::copies(prog, o)
                        || touches && guard::in_the_way(prog, o, o.ts > ts, written))
            });
            if between || guard::static_in_the_way(r.slots, r.n, prog, rec.scope, written) {
                return Ok(());
            }
            Some(k)
        };
        if let Some(k) = old {
            self.stage(Event::new(K::CeEnd, 0).with_c(k as u32), pc)?;
        }
        Ok(())
    }

    /// Stages `rec` as a `CeAdd` into a free record, with set register
    /// `set - 1` copied into a free locked set when `set` is not 0.
    fn stage_record<G: EmitStore + ?Sized>(
        &mut self,
        g: &mut G,
        mut rec: CeRecord,
        set: usize,
        pc: u16,
    ) -> Result<(), ExecError> {
        let (recs, sets) = self.claimed();
        let stall = ExecError::Staging(pc);
        // PROTOTYPE (#1994): a locked set fixed empty at resolution affects
        // nothing for the effect's whole duration (CR 611.2c), so no record
        // and no locked set are taken for it.
        if set != 0 {
            let words = g.regions().slots.len() / 16;
            let mut probe = [0u16; 2 * LOCKED_WORDS_MAX];
            let t = probe.get_mut(..words).ok_or(stall)?;
            self.set_words(g, set - 1, t, pc)?;
            if t.iter().all(|&w| w == 0) {
                return Ok(());
            }
        }
        let (k, locked) = {
            let r = g.regions();
            let k = (0..r.ce.len())
                .find(|&k| free(r.ce_free, k) && (k >= 64 || recs & 1 << k == 0))
                .ok_or(stall)?;
            let locked = if set == 0 {
                None
            } else {
                let s = (0..ce_scope::SETS as usize)
                    .find(|&s| free(r.locked_free, s) && sets & 1 << s == 0);
                Some(match s {
                    Some(s) => s,
                    // Mutant: a full pool never reclaims, and the effect is dropped.
                    None if gx_state::mutant::on("emptied-locked-set-not-reclaimed") => {
                        return Ok(());
                    }
                    None => self.free_a_set(g, sets, pc)?,
                })
            };
            (k, locked)
        };
        if let Some(s) = locked {
            rec.scope = ce_scope::SET + s as u32;
        }
        rec.set_controller(
            self.ctx
                .slots
                .get(Ctx::Controller as usize)
                .map_or(0, |&s| s as u8),
        );
        // CR 611.2c: a live scope (no locked set, no object) is not locked.
        if set != 0 || rec.scope != ce_scope::NONE {
            rec.set_flags(ce_flag::LOCKED);
        }
        let words = if locked.is_some() {
            g.regions().slots.len() / 16
        } else {
            0
        };
        let at = self.payload;
        let n = gx_state::event::emit::RECORD_WORDS + words;
        let mut locked_words = [0u16; 2 * LOCKED_WORDS_MAX];
        let tail = locked_words.get_mut(..words).ok_or(stall)?;
        if set != 0 {
            self.set_words(g, set - 1, tail, pc)?;
        }
        let dst = self.work.payload.get_mut(at..at + n).ok_or(stall)?;
        let (head, rest) = dst.split_at_mut(gx_state::event::emit::RECORD_WORDS);
        if !record_to_words(&rec, head) {
            return Err(stall);
        }
        rest.copy_from_slice(tail);
        let ev = Event::new(K::CeAdd, 0).with_a(at as u32).with_c(k as u32);
        self.stage(ev, pc)?;
        self.payload += n;
        Ok(())
    }
}
