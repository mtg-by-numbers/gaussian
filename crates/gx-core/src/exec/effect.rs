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
    ce_flag, ce_scope, dur, record_to_words, set_tail, shield_dur, shield_flag,
};
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::store::ObjRef;
use gx_state::store::d06_layers::CeRecord;
use gx_state::store::d07_replacement::Shield;
use gx_state::zone;
use gx_view::derive::{Buffer, Source, ViewId};

use super::{Exec, ExecError, Routine, SEAT_LIMIT, live, live_existing};

pub(crate) mod arrival;
pub(in crate::exec) mod copied;
mod designated;
mod full_records;
mod full_sets;
mod guard;
mod left_out;

/// u32 words of the largest locked set (S/32 at eight seats).
pub(crate) const LOCKED_WORDS_MAX: usize = gx_state::store::n8::SET_WORDS;

/// `a`'s bits naming the set register (plus one).
pub(in crate::exec) const SET_SHIFT: u16 = 8;

/// `a`'s bit for a live scope (`gx_compile::effects::LIVE_SCOPE`): the record
/// has no locked scope and its part's filter is read at each walk (CR 611.2c).
pub(in crate::exec) const LIVE_SCOPE: u16 = 1 << 12;

/// Whether bit `i` of a free mask is set (free).
pub(in crate::exec) fn free(words: &[u32], i: usize) -> bool {
    words.get(i / 32).is_some_and(|w| w & (1 << (i % 32)) != 0)
}

/// The status bits of `obj` when it is a live, phased-in permanent on the
/// battlefield (CR 702.26b).
fn on_battlefield<G: EmitStore + ?Sized>(g: &mut G, obj: u32) -> Option<u16> {
    let n = g.regions().n;
    live_existing(g, obj)
        .and_then(|si| g.regions().slots.get(si))
        .filter(|s| s.zone == zone::battlefield(n))
        .map(|s| s.status)
}

impl Exec<'_> {
    /// Indices the open batch's staged `CeAdd` rows already claim: records
    /// (the first 64, [`Self::claims`] finds the others) and locked sets, as bit masks.
    fn claimed(&self) -> (u64, u32) {
        let (mut recs, mut sets) = (0u64, 0u32);
        for ev in self.adds() {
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

    /// Whether the open batch claims record `k`: `recs` ([`Self::claimed`]) holds the first 64, a
    /// later one is looked up in the staged rows.
    fn claims(&self, recs: u64, k: usize) -> bool {
        if k < 64 {
            return recs & 1 << k != 0;
        }
        self.adds().any(|e| e.c() as usize == k)
    }

    /// The open batch's staged `CeAdd` rows.
    fn adds(&self) -> impl Iterator<Item = &Event> {
        let staged = self.work.staged.iter().take(self.staged);
        staged.filter(|e| e.event_kind() == Some(K::CeAdd))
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
        d: &mut G::Derived,
        routine: &Routine<'_>,
        ins: &Instr,
        pc: u16,
    ) -> Result<(), ExecError>
    where
        G::Derived: Buffer,
    {
        match ins.op {
            Opcode::Shield => self.shield_step(g, routine, ins, pc),
            Opcode::Regenerate => self.regenerate_step(g, routine, ins, pc),
            Opcode::KeywordsOf => {
                self.keywords_of_step(g, d, &super::route::At { routine, ins, pc })
            }
            _ => self.add_effect_step(g, d, routine, ins, pc),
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
        let counted = form & 0xFF <= 0x7F && form & gx_prog::op::SHIELD_BODY_COUNTED != 0;
        let (form, flags, ends) = super::shield::body_form(form).ok_or(bad)?;
        if super::shield::once_source(form) {
            return self.once_source_shield_step(g, routine, ins, pc);
        }
        if form == gx_prog::op::SHIELD_SKIP_STEP_THIS_TURN {
            return self.skip_step_shield(g, routine, ins, pc);
        }
        let rider = super::shield::redirect_rider(form);
        let plain = form == gx_prog::op::SHIELD_PLAIN || rider.is_some();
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
        // A shield against the next 0 damage does nothing (CR 615.7).
        if remaining == 0 && (plain || counted) {
            return Ok(());
        }
        // CR 609.7a: an ability on the stack stands for its source that is gone, which was chosen.
        let chosen = !plain && Self::imm(c) & gx_prog::op::SHIELD_BODY_CHOSEN != 0;
        let departed = chosen
            .then(|| crate::control::choose::departed::named(g, recipient))
            .flatten();
        // A recipient ObjRef that no longer resolves makes nothing (CR 608.2b, 400.7).
        if recipient >= SEAT_LIMIT && departed.is_none() && live(g, recipient).is_none() {
            return Ok(());
        }
        let recipient = departed.unwrap_or(recipient);
        let Some((source, chosen_flag)) = self.row_source(g, Self::imm(c)) else {
            return Ok(());
        };
        if !plain && form > 0 && gx_state::mutant::on("body-shield-index-ignored") {
            return Ok(());
        }
        let mut sh = Shield {
            recipient,
            source,
            remaining,
            source_filter: if plain { 0 } else { form },
            rider: if plain {
                rider.unwrap_or(0)
            } else {
                self.routine_id(g)
            },
            bits_controller: self
                .ctx
                .slots
                .get(Ctx::Controller as usize)
                .map_or(0, |&s| s as u8),
            flags: flags | chosen_flag,
        };
        self.shield_maker(g, &mut sh);
        // Engine point (CR 611.2a, wrong): it ends with the turn.
        if !gx_state::mutant::on("made-row-ends-with-turn") {
            sh.set_expires(ends);
        }
        self.stage_shield(&*g, &sh, pc)
    }

    /// The body row `sh` keeps the last-known row of the object that made it when that has left already and the text
    /// that follows the row reads it (CR 608.2h, 615.5; `emit::shield_lki`).
    fn shield_maker<G: EmitStore + Source + ?Sized>(&self, g: &mut G, sh: &mut Shield) {
        let text = crate::act::delayed_source::text_of(self.work.derive.prog, sh);
        let row = text.and_then(|t| self.source_row(g, t, sh.source).checked_add(1));
        sh.source = row.map_or(sh.source, u32::from);
    }

    /// Runs `REGENERATE obj` (CR 701.19a, 614.8): stages a `ShieldAdd` for a
    /// regeneration shield on a permanent: it ends at cleanup (CR 514.2,
    /// `shield_dur::END_OF_TURN`, the row's 0), and its first use ends it
    /// (`ONCE`). A dead or stale operand, or one that is not a permanent on the
    /// battlefield, gets none (CR 608.2b, 400.7).
    ///
    /// [`gx_prog::op::CANT_REGENERATE`] in place of the duration: the permanent can't be regenerated this
    /// turn (CR 701.19c), noted on it ([`crate::marks::done`]).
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
        let arg = Self::imm(ins.args[1]);
        let ban = arg == gx_prog::op::CANT_REGENERATE;
        let expires = u8::try_from(arg)
            .ok()
            .filter(|&d| d <= shield_dur::END_OF_COMBAT)
            .or(ban.then_some(0))
            .ok_or(ExecError::Operand { pc, op })?;
        if on_battlefield(g, obj).is_none() {
            return Ok(());
        }
        if ban {
            use crate::marks::done;
            let Some(ev) = done::add(g, obj, done::CANT_REGENERATE) else {
                return Ok(());
            };
            return self.stage(ev, pc);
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
        // Each permanent of the batch takes a shield row of its own.
        self.stage_shield(&*g, &sh, pc)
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
                // A `BLOCKED_BY` rule part with `from_regs` carries a 32-bit
                // `ObjRef` in register `REGS - 1`, split across `regs[0..2]`
                // (CR 509.1c, 611.2c).
                if p.op == gx_view::ce::part::Op::Rule
                    && p.p == crate::control::combat::require::BLOCKED_BY
                {
                    let r = usize::from(REGS) - 1;
                    if self.regs.dead & (1 << r) != 0 {
                        return Ok(None);
                    }
                    let v = self.regs.r.get(r).copied().unwrap_or(0);
                    return Ok(Some([v as u16 as i16, (v >> 16) as u16 as i16, 0]));
                }
                if p.op == gx_view::ce::part::Op::Copy {
                    return Ok(self.copy_regs((p.p, p.t)));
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
    /// battlefield makes, a card's or a token's ([`crate::act::entering::made`], CR 111.1, 400.7,
    /// 611.2e). Outside a batch no object is pending, so the move has been
    /// applied and `v` is live or stale.
    fn entering_in_batch<G: EmitStore + ?Sized>(&self, g: &mut G, v: u32) -> bool {
        if !self.open || v < SEAT_LIMIT || gx_state::mutant::on("entry-effect-after-entry") {
            return false;
        }
        let staged = self.work.staged.get(..self.staged).unwrap_or(&[]);
        crate::act::entering::made(g, staged, staged.len(), v)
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

    /// CR 701.54a: clears the way for `scope` to be its controller's Ring-bearer;
    /// `false` when no record is to be made.
    fn take_ring_bearer<G: EmitStore + ?Sized>(
        &mut self,
        g: &mut G,
        scope: u32,
        pc: u16,
    ) -> Result<bool, ExecError> {
        if on_battlefield(g, scope).is_none() {
            return Ok(false);
        }
        let ctl = self
            .ctx
            .slots
            .get(Ctx::Controller as usize)
            .map_or(0, |&s| s as u8);
        Ok(!self.replace_ring_bearer(g, ctl, scope, pc)?)
    }

    /// The duration kind and the object that ends an effect of duration `dur_kind` on its source `src`, `on`
    /// being whether it is on one object, which, and a kind of counter ([`Self::lone_counter`]); `None` when it does not begin (CR 611.2b).
    fn lasts<G: EmitStore + Source + ?Sized>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        (src, dur_kind): (u32, u8),
        on: (bool, u32, u8),
        pc: u16,
    ) -> Result<Option<(u8, u32)>, ExecError>
    where
        G::Derived: Buffer,
    {
        if dur_kind == dur::DURING_NEXT_TURN_OF && u32::from(on.2) == dur::OF_ITS_CONTROLLER {
            // CR 611.2a, 109.4: whose turn is found as a turn begins.
            let Some(si) = live_existing(g, on.1).filter(|_| on.0) else {
                return Ok(None);
            };
            let now = g
                .regions_ref()
                .slots
                .get(si)
                .map_or(0, |s| u32::from(s.controller()));
            if taken_for_next(g.regions_ref().turn_plan.active, now) {
                return Ok(Some((dur::END_OF_TURN, 0)));
            }
            // Engine point (CR 109.4): wrong, the turn of the player who controls it now.
            let stays = gx_state::mutant::on("next-turn-effect-stays-with-its-first-player");
            return Ok(Some((
                dur_kind,
                if stays { now } else { dur::OF_ITS_CONTROLLER },
            )));
        }
        if dur_kind == dur::DURING_NEXT_TURN_OF {
            // CR 611.2c: whose turn is found as it is made; the register holds a player still in the game.
            let seat = (self.regs.dead & 1u8.checked_shl(u32::from(on.2)).unwrap_or(0) == 0)
                .then(|| self.regs.r.get(usize::from(on.2)).copied())
                .flatten()
                .filter(|&s| s < super::seats(g) as u32);
            let active = g.regions().turn_plan.active;
            if seat.is_some_and(|s| taken_for_next(active, s)) {
                return Ok(Some((dur::END_OF_TURN, 0)));
            }
            return Ok(seat.map(|s| (dur_kind, s)));
        }
        if dur_kind == dur::DURING_ADDED_COMBAT {
            // CR 500.8: the phase was added just before, in this batch or an earlier one of the resolution.
            let staged = (self.work.staged.iter().take(self.staged))
                .filter(|e| crate::control::turn::adds_combat(e))
                .count() as u32;
            let n = staged + crate::control::turn::combats_waiting(g);
            return Ok((n != 0).then_some((dur_kind, n)));
        }
        if dur_kind == dur::DURING_EXTRA_TURN {
            // CR 500.7, 611.2a: the extra turn was added just before, in this batch or an earlier
            // one of the resolution; its tag (1..=15) names that turn alone.
            let tag = (self.work.staged.iter().take(self.staged))
                .rev()
                .find(|e| e.event_kind() == Some(K::AddTurn))
                .map(|e| e.flags())
                .or_else(|| {
                    let p = &g.regions_ref().turn_plan;
                    (p.n_extra() > 0).then(|| p.extra_turns.get(1).copied().unwrap_or(0))
                })
                .unwrap_or(0);
            return Ok((tag != 0).then_some((dur_kind, u32::from(tag))));
        }
        if dur_kind == dur::END_OF_COMBAT_OF {
            // CR 611.2a, 109.4: whose phase is found as one goes on; the one that goes on now is not the next.
            let Some(si) = live_existing(g, on.1).filter(|_| on.0) else {
                return Ok(None);
            };
            if gx_view::ce::combat_settled() {
                let now = g.regions_ref().slots.get(si).map_or(0, |s| s.controller());
                return Ok(Some((dur_kind, crate::control::step::combat_of(g, now))));
            }
            let seat = crate::control::step::active(g);
            let phase = crate::control::step::combat_of(g, seat);
            let made_in = match phase == u32::from(seat) {
                true => dur::OF_ITS_CONTROLLER,
                false => phase,
            };
            return Ok(Some((dur_kind, made_in)));
        }
        if !guard::ends_by_state(dur_kind) {
            return Ok(guard::in_exile(g, dur_kind, (src, on.2)));
        }
        let lone = self.lone_counter(g, dur_kind, on);
        let begins = self.begins(g, d, (src, dur_kind), pc)?;
        Ok(begins
            .then(|| guard::while_until(dur_kind, (src, lone), on_battlefield(g, src)))
            .flatten())
    }

    /// Whether an effect of duration `dur_kind` on its source `src` begins (CR 611.2b): the duration did not
    /// end before now, and "for as long as you control" it has the ability's controller control it now.
    fn begins<G: EmitStore + Source + ?Sized>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        (src, dur_kind): (u32, u8),
        pc: u16,
    ) -> Result<bool, ExecError>
    where
        G::Derived: Buffer,
    {
        if crate::act::while_over::is_over(g, self.stack_obj, dur_kind) {
            return Ok(false);
        }
        // Engine point (CR 611.2b): wrong, nobody asks who controls the source, so the effect begins and ends.
        if !dur::needs_control(dur_kind)
            || gx_state::mutant::on("while-controlled-begins-for-anyone")
        {
            return Ok(true);
        }
        let Some(si) = live_existing(g, src) else {
            return Ok(false);
        };
        let derive = &mut self.work.derive;
        derive
            .pull(&*g, d, ViewId::Chars)
            .map_err(crate::exec::error::derive_err(pc))?;
        let you = self.ctx.slots.get(Ctx::Controller as usize).copied();
        let has = gx_view::chars::controller_at(&d.view(), si);
        Ok(has.map(u32::from) == you)
    }

    /// The kind `id` of counter that an effect of duration `dur_kind` on the `one` object `scope` lasts with:
    /// a counter staged beside the effect counts, as it is put on together with it.
    fn lone_counter<G: EmitStore + ?Sized>(
        &self,
        g: &mut G,
        dur_kind: u8,
        (one, scope, id): (bool, u32, u8),
    ) -> Option<u8> {
        if dur_kind == dur::WHILE_AFFECTED_TAPPED {
            let there = one
                && (guard::affected_tapped(g, dur_kind, scope) || self.staged_for(K::Tap, scope));
            return there.then_some(0);
        }
        let there = one
            && (guard::has_counter(g, dur_kind, (scope, id))
                || self.staged_for(K::AddCounters, scope));
        there.then_some(id)
    }

    /// Runs `ADD_EFFECT` (CR 611.2).
    fn add_effect_step<G: EmitStore + Source + ?Sized>(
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
        let bad = ExecError::Operand { pc, op };
        let (a, kind, ctr) = (Self::imm(a), Self::imm(c) & 0xff, (Self::imm(c) >> 8) as u8);
        let part = a as u8;
        let live_scope = a & LIVE_SCOPE != 0;
        let set = guard::set_reg(a, live_scope);
        let mut dur_kind = guard::dur_kind(kind).ok_or(bad)?;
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
        let Some(regs) = guard::resolve_regs(
            &first,
            (a, b, live_scope),
            (super::seats(g), bad),
            |x| self.val(routine, x, pc, op),
            || self.part_regs(prog, rid, part, bad),
        )?
        else {
            return Ok(());
        };
        if full_records::is_noop_mod_pt(prog, rid, part, &first, regs) {
            return Ok(());
        }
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
            if set != 0 || on_battlefield(g, scope).is_none() || self.stays_as_it_is(g, d, scope) {
                return Ok(());
            }
            dur_kind = designated::suspect_dur(dur_kind);
            scope
        } else if ring {
            if set != 0 || !self.take_ring_bearer(g, scope, pc)? {
                return Ok(());
            }
            scope
        } else {
            let on = (set == 0 && !live_scope, scope, ctr);
            let Some((dk, u)) = self.lasts(g, d, (src, dur_kind), on, pc)? else {
                return Ok(());
            };
            dur_kind = dk;
            u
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
        self.stage_less(g, d, (rec, set), pc)?;
        self.end_older_copies(g, &rec, pc)?;
        if suspect {
            self.flag_designation(g, scope, (gx_state::facts::id::SUSPECTED, 0), true, pc)?;
        }
        self.drop_arrival_triggers(g, (rid, part, set), pc)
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
        // The record's parts: all set a state, and one is layer 4.
        let mut l4 = false;
        let mut written = 0u16;
        for i in 0..gx_view::ce::RECORD_PARTS {
            let Some(p) = prog.part(rec.routine, rec.part.wrapping_add(i)) else {
                break;
            };
            if !guard::sets_state(&p) {
                return Ok(());
            }
            l4 |= p.layer == gx_view::ce::part::layer::L4;
            written |= 1 << p.layer;
        }
        // A `CeAdd` staged in this batch is stamped after the old record.
        if !l4 || self.adds().next().is_some() {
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
        (set, only): (usize, left_out::Only<'_>),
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
            left_out::keep(t, only);
            // CR 508.1c: "only these can attack" of none keeps every creature home.
            if t.iter().all(|&w| w == 0)
                && !crate::control::combat::only_these(self.work.derive.prog, &rec)
            {
                return Ok(());
            }
        }
        self.copy_record(g, &mut rec, pc)?;
        let r = g.regions();
        let spare = (0..r.ce.len()).find(|&k| free(r.ce_free, k) && !self.claims(recs, k));
        let k = spare.map_or_else(|| self.free_a_record(g, pc), Ok)?;
        let r = g.regions();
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
        if let Some(s) = locked {
            rec.scope = ce_scope::SET + s as u32;
        }
        rec.set_controller(
            self.ctx
                .slots
                .get(Ctx::Controller as usize)
                .map_or(0, |&s| s as u8),
        );
        // CR 611.2c: a live scope (no locked set, no object) is not locked; mark
        // RULES so gx-blob canonicalizes any excluded ObjRef in regs[0..2].
        rec.set_flags(if set != 0 || rec.scope != ce_scope::NONE {
            ce_flag::LOCKED
        } else {
            ce_flag::RULES
        });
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
            left_out::keep(tail, only);
        }
        let dst = self.work.payload.get_mut(at..at + n).ok_or(stall)?;
        let (head, rest) = dst.split_at_mut(gx_state::event::emit::RECORD_WORDS);
        if !record_to_words(&rec, head) {
            return Err(stall);
        }
        rest.copy_from_slice(tail);
        let mut ev = Event::new(K::CeAdd, 0).with_a(at as u32).with_c(k as u32);
        // CR 611.2e: what replaces the entry reads the object as it enters.
        if set == 0 && self.entering_in_batch(g, rec.scope) {
            if arrival::keeps_enter_triggers()
                && arrival::removes_all(self.work.derive.prog, rec.routine, rec.part)
            {
                return Ok(());
            }
            ev = crate::act::entering::changed::row(ev, (rec.routine, rec.part));
        }
        self.stage(ev, pc)?;
        self.payload += n;
        Ok(())
    }
}

/// Engine point (CR 611.2a): wrong, the turn of `active` that goes on is the next turn of `seat`. Never so in play.
#[inline(always)]
fn taken_for_next(active: u8, seat: u32) -> bool {
    seat == u32::from(active) && gx_state::mutant::on("next-turn-effect-is-this-turns")
}
