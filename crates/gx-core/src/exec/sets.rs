//! The set ops of exec: `FOR_EACH_IN` (with its `NEXT`), `SET_OP`,
//! `SET_ADD`, `COUNT_SET`, `IN_SET`, `MOVE_SET` and `TAKE_TOP`.
//!
//! Design: [02 "Set registers"](../../../../docs/hld/02-ir-program-filters.md#set-registers)
//! and the catalogue rows. A set register is one bit per slot in the
//! `Resolve` frame's set tail (04-frame-resolve-sets.toml); exec reads it
//! straight from the frame bytes and writes it by `FrameSet`, 8 bytes at a
//! time, so undo marks and the `Full` log see every write (D6, D17). The
//! stale-slot sweep of `gx-state` keeps members live (CR 400.7): a member
//! that left its zone has left every set, so a set bit always names the
//! slot's current object.

use gx_prog::op::{Arg, Instr, Opcode};
use gx_state::event::emit::{COLLECT_NONE, frame_set, set_tail};
use gx_state::event::{EmitStore, Event, EventKind as K, emit};
use gx_state::journal::{FullLog, Journal};
use gx_state::store::ObjRef;
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::derive::{Buffer, Source};

use super::{Exec, ExecError, Routine, SEAT_LIMIT, live, position, zone_of};

mod random;

/// `SET_OP`'s `c` codes (02 "Planned ops": clear, copy, union, difference,
/// intersection).
pub mod set_op {
    /// `a` = {}.
    pub const CLEAR: u16 = 0;
    /// `a` = `b`.
    pub const COPY: u16 = 1;
    /// `a` = `a` | `b`.
    pub const UNION: u16 = 2;
    /// `a` = `a` - `b`.
    pub const DIFFERENCE: u16 = 3;
    /// `a` = `a` & `b`.
    pub const INTERSECTION: u16 = 4;
}

/// `CAST`'s `b` flags (02 "Planned ops": free, may, copy, any number).
pub mod cast_flag {
    /// Without paying its mana cost (CR 118.9).
    pub const FREE: u16 = 1;
    /// "You may cast": a `Choose` first (not built).
    pub const MAY: u16 = 2;
    /// A copy is cast (CR 707.12; not built).
    pub const COPY: u16 = 4;
    /// Any number of the candidates (not built).
    pub const ANY: u16 = 8;
    /// Not a cast: `COPY_STACK_OBJECT`'s copy, whose controller may choose
    /// new targets (CR 707.10c) in a `Cast` frame that starts at 601.2c
    /// and ends with no payment and no `CastCommitted` (707.10).
    pub const NEW_TARGETS: u16 = 16;
    /// Cast transformed: face 1 with `cast_as::TRANSFORMED` (CR 712.8a, 310.12b).
    pub const TRANSFORMED: u16 = 32;
}

/// `TAKE_TOP`'s count flag: only the one card at that depth (bit 16; a
/// register value, as `LOAD r, #256` then `MUL r, r, #256` makes it).
pub const TAKE_ONE: u32 = 0x1_0000;

/// The geometry of the frame's set tail.
#[derive(Clone, Copy)]
struct Tail {
    /// Byte offset of the tail in the frame bytes.
    at: usize,
    /// Set registers it holds.
    k: usize,
    /// Bytes per register: S/8.
    len: usize,
}

impl Tail {
    fn reg(self, i: usize) -> Option<usize> {
        (i < self.k).then_some(self.at + set_tail::SETS + i * self.len)
    }
}

impl Exec<'_> {
    fn tail<G: EmitStore + ?Sized>(
        &self,
        g: &mut G,
        pc: u16,
        op: Opcode,
    ) -> Result<Tail, ExecError> {
        let bad = ExecError::Operand { pc, op };
        let at = self.sets.ok_or(bad)? as usize;
        let r = g.regions();
        let k = usize::from(*r.frames.get(at + set_tail::K).ok_or(bad)?);
        Ok(Tail {
            at,
            k,
            len: r.slots.len() / 8,
        })
    }

    /// The byte offset of register `a` (an immediate set index).
    fn set_reg<G: EmitStore + ?Sized>(
        &self,
        g: &mut G,
        a: Arg,
        pc: u16,
        op: Opcode,
    ) -> Result<(Tail, usize), ExecError> {
        let t = self.tail(g, pc, op)?;
        let i = usize::from(Self::imm(a));
        Ok((t, t.reg(i).ok_or(ExecError::Operand { pc, op })?))
    }

    /// Writes 8 bytes of frame at `at` by `FrameSet`, when they change.
    fn put_word<J: Journal, L: FullLog + ?Sized, G: EmitStore + ?Sized>(
        g: &mut G,
        d: &mut G::Derived,
        log: &mut L,
        at: usize,
        v: u64,
        pc: u16,
    ) -> Result<(), ExecError> {
        let old = g
            .regions()
            .frames
            .get(at..at + 8)
            .and_then(|b| b.try_into().ok())
            .map(u64::from_le_bytes);
        if old == Some(v) {
            return Ok(());
        }
        let off = u16::try_from(at).map_err(|_| ExecError::Pc(pc))?;
        let ev = Event::new(K::FrameSet, 0)
            .with_b(v as u32)
            .with_a((v >> 32) as u32)
            .with_c(frame_set(off, 8));
        emit::<J, L, G>(g, d, log, &ev, &[]).map_err(|err| ExecError::Emit { pc, row: 0, err })?;
        Ok(())
    }

    /// Empties set register `reg` of the frame's set tail, if present, via
    /// `FrameSet` (D6, D17). Used when `CHOOSE_OBJ` skips on a dead register
    /// (CR 608.2b) so a subsequent `MOVE_SET` is a no-op even if an earlier op
    /// wrote to `reg`.
    pub(super) fn clear_set<J: Journal, L: FullLog + ?Sized, G: EmitStore + ?Sized>(
        &self,
        g: &mut G,
        d: &mut G::Derived,
        log: &mut L,
        reg: u8,
        pc: u16,
    ) -> Result<(), ExecError> {
        let Some(at) = self.sets else {
            return Ok(());
        };
        let at = at as usize;
        let r = g.regions();
        let Some(&k) = r.frames.get(at + set_tail::K) else {
            return Ok(());
        };
        let i = usize::from(reg);
        if i >= usize::from(k) {
            return Ok(());
        }
        let len = r.slots.len() / 8;
        let base = at + set_tail::SETS + i * len;
        for w in (0..len).step_by(8) {
            Self::put_word::<J, L, G>(g, d, log, base + w, 0, pc)?;
        }
        Ok(())
    }

    fn word<G: EmitStore + ?Sized>(g: &mut G, at: usize) -> u64 {
        g.regions()
            .frames
            .get(at..at + 8)
            .and_then(|b| b.try_into().ok())
            .map_or(0, u64::from_le_bytes)
    }

    fn has<G: EmitStore + ?Sized>(g: &mut G, reg: usize, si: usize) -> bool {
        g.regions()
            .frames
            .get(reg + si / 8)
            .is_some_and(|b| b & (1 << (si % 8)) != 0)
    }

    /// The first member at or after slot `from`, as its current ObjRef.
    fn member_from<G: EmitStore + ?Sized>(
        g: &mut G,
        t: Tail,
        reg: usize,
        from: usize,
    ) -> Option<u32> {
        let r = g.regions();
        let bytes = r.frames.get(reg..reg + t.len)?;
        let mut si = from;
        while si < t.len * 8 {
            let b = *bytes.get(si / 8)? >> (si % 8);
            if b == 0 {
                si = (si / 8 + 1) * 8;
                continue;
            }
            si += b.trailing_zeros() as usize;
            let s = r.slots.get(si)?;
            let o = ObjRef {
                slot: si as u16,
                incarnation: s.incarnation,
            };
            return Some(o.to_u32());
        }
        None
    }

    /// Runs a set op (`op` is one of this module's); a jump sets the pc.
    pub(super) fn set_step<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        log: &mut L,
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
        match op {
            Opcode::ForEachIn => {
                let (t, reg) = self.set_reg(g, b, pc, op)?;
                match Self::member_from(g, t, reg, 0) {
                    Some(o) => self.set(a, o),
                    None => self.pc = Self::imm(c),
                }
            }
            Opcode::Next => self.next_in(g, routine, ins, pc)?,
            Opcode::CountSet | Opcode::InSet => {
                let (t, reg) = self.set_reg(g, b, pc, op)?;
                let n = if op == Opcode::InSet {
                    let Some(v) = self.val(routine, c, pc, op)? else {
                        return Ok(());
                    };
                    u32::from(live(g, v).is_some_and(|si| Self::has(g, reg, si)))
                } else {
                    // A filter other than 0 needs the filter tables (02).
                    if Self::imm(c) != 0 {
                        return Err(ExecError::Unsupported(op));
                    }
                    let r = g.regions();
                    r.frames
                        .get(reg..reg + t.len)
                        .map_or(0, |s| s.iter().map(|b| b.count_ones()).sum())
                };
                self.set(a, n);
            }
            Opcode::SetAdd => {
                let (_, reg) = self.set_reg(g, a, pc, op)?;
                let Some(v) = self.val(routine, b, pc, op)? else {
                    return Ok(());
                };
                let Some(si) = live(g, v) else {
                    return Ok(());
                };
                let at = reg + si / 64 * 8;
                let bit = 1u64 << (si % 64);
                let w = Self::word(g, at);
                let w = match Self::imm(c) {
                    0 => w | bit,
                    1 => w & !bit,
                    _ => return Err(bad),
                };
                Self::put_word::<J, L, G>(g, d, log, at, w, pc)?;
            }
            Opcode::SetOp => {
                let (t, left) = self.set_reg(g, a, pc, op)?;
                let (_, right) = self.set_reg(g, b, pc, op)?;
                let code = Self::imm(c);
                if code > set_op::INTERSECTION {
                    return Err(bad);
                }
                for w in (0..t.len).step_by(8) {
                    let (x, y) = (Self::word(g, left + w), Self::word(g, right + w));
                    let v = match code {
                        set_op::CLEAR => 0,
                        set_op::COPY => y,
                        set_op::UNION => x | y,
                        set_op::DIFFERENCE => x & !y,
                        _ => x & y,
                    };
                    Self::put_word::<J, L, G>(g, d, log, left + w, v, pc)?;
                }
            }
            Opcode::MoveSet => self.move_set::<J, L, G>(g, d, log, ins, pc)?,
            Opcode::TakeTop => self.take_top::<J, L, G>(g, d, log, routine, ins, pc)?,
            Opcode::Cast => self.cast::<J, L, G>(g, d, log, routine, ins, pc)?,
            other => return Err(ExecError::Unsupported(other)),
        }
        Ok(())
    }

    /// `NEXT` over a `FOR_EACH_IN` loop: the member after the loop
    /// register's slot, in slot order, back to the op after the head; past
    /// the last it falls through. Other loop heads are not built.
    fn next_in<G: EmitStore + ?Sized>(
        &mut self,
        g: &mut G,
        routine: &Routine<'_>,
        ins: &Instr,
        pc: u16,
    ) -> Result<(), ExecError> {
        let head = Self::imm(ins.args[0]);
        let op = *routine.ops.get(head as usize).ok_or(ExecError::Pc(head))?;
        let h = Instr::decode(op).map_err(|err| ExecError::Decode { pc: head, err })?;
        if h.op != Opcode::ForEachIn {
            return Err(ExecError::Unsupported(Opcode::Next));
        }
        let [dst, set, _] = h.args;
        let (t, reg) = self.set_reg(g, set, pc, Opcode::Next)?;
        let cur = match self.val(routine, dst, pc, Opcode::Next)? {
            Some(v) if v >= SEAT_LIMIT => ObjRef::from_u32(v).slot as usize + 1,
            _ => t.len * 8,
        };
        if let Some(o) = Self::member_from(g, t, reg, cur) {
            self.set(dst, o);
            self.pc = head.wrapping_add(1);
        }
        Ok(())
    }

    /// `TAKE_TOP` (02 "Set registers"; CR 401.4): the register holds the top
    /// `c` cards of seat `b`'s library, or the bottom `c` when bit 15 of `c`
    /// is set, as the library stands now. The set is one bit per slot, so
    /// its members come back in slot order; a count of 1 names the one card
    /// the library order picks. A count past the library takes all of it.
    /// With [`TAKE_ONE`] (bit 16, every higher bit clear) the register holds
    /// only the card at depth `c` (the `c`th from the top, 1 the top card),
    /// none past the library: one card at a time for "reveal until" (CR
    /// 701.20a).
    fn take_top<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        log: &mut L,
        routine: &Routine<'_>,
        ins: &Instr,
        pc: u16,
    ) -> Result<(), ExecError> {
        let op = ins.op;
        let [a, b, c] = ins.args;
        let (Some(s), Some(n)) = (self.val(routine, b, pc, op)?, self.val(routine, c, pc, op)?)
        else {
            return Ok(());
        };
        let s = Self::seat(g, s, pc, op)?;
        let (t, reg) = self.set_reg(g, a, pc, op)?;
        for w in (0..t.len).step_by(8) {
            Self::put_word::<J, L, G>(g, d, log, reg + w, 0, pc)?;
        }
        let from_bottom = n & 0x8000 != 0;
        let one = n >> 16 == TAKE_ONE >> 16;
        let n = (n & 0x7fff) as usize;
        for i in if one { n.saturating_sub(1)..n } else { 0..n } {
            let slot = {
                let r = g.regions();
                let lib = zone::segment(r.order, r.zones, r.index, zone::library(s as usize));
                let k = if from_bottom {
                    lib.len().checked_sub(i + 1)
                } else {
                    Some(i)
                };
                match k.and_then(|k| lib.get(k)) {
                    Some(&si) => si as usize,
                    None => break,
                }
            };
            let at = reg + slot / 64 * 8;
            let w = Self::word(g, at) | 1u64 << (slot % 64);
            Self::put_word::<J, L, G>(g, d, log, at, w, pc)?;
        }
        Ok(())
    }

    /// `MOVE_SET` (02 "Planned semantics"; CR 400.7j, 608.2c): every member
    /// moves in one event batch, in slot order; the register then holds the
    /// objects that batch put into the destination zone ("exiled this
    /// way"): the tail collects the batch (the sweep sets each moved slot's
    /// bit), and a member a replacement sent elsewhere (614.1a) is dropped.
    /// For `Cause::Destroy`, only permanents on the battlefield that are not
    /// indestructible are staged (CR 701.8a, 702.12b); a phased-out member is
    /// staged for no cause at all (CR 702.26b).
    fn move_set<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        log: &mut L,
        ins: &Instr,
        pc: u16,
    ) -> Result<(), ExecError>
    where
        G::Derived: Buffer,
    {
        let op = ins.op;
        let [a, b, c] = ins.args;
        let bad = ExecError::Operand { pc, op };
        // One batch of its own: batches do not nest (03).
        self.need_flush(pc)?;
        let (t, reg) = self.set_reg(g, a, pc, op)?;
        let zop = Self::imm(b);
        let cause = Cause::from_u8(Self::imm(c) as u8).ok_or(bad)?;
        if matches!(cause, Cause::Create | Cause::Cease | Cause::Meld) || Self::imm(c) > 0xff {
            return Err(bad);
        }
        let pos = match (zop >> 8) as u8 {
            position::TOP => Pos::Top,
            position::BOTTOM => Pos::Bottom,
            // Positions 2 and 3 (shuffled in, owner orders) are not built;
            // 4, random, is `random`'s (routed there before this op).
            _ => return Err(ExecError::Unsupported(op)),
        };
        let n = g.regions().n;
        let destroy = cause == Cause::Destroy;
        let mut si = 0;
        while let Some(o) = Self::member_from(g, t, reg, si) {
            let r = ObjRef::from_u32(o);
            si = r.slot as usize + 1;
            let (zn, owner, st) = g
                .regions()
                .slots
                .get(r.slot as usize)
                .map_or((zone::NONE, 0, 0), |s| (s.zone, s.owner(), s.status));
            // CR 701.8a, 702.12b: only a non-indestructible permanent is destroyed.
            if destroy
                && (zn != zone::battlefield(n) || self.indestructible(g, d, r.slot as usize, pc)?)
            {
                continue;
            }
            // CR 702.26b: a phased-out permanent is treated as though it does
            // not exist and cannot be affected, whatever the cause.
            if zn == zone::battlefield(n) && st & status::PHASED_OUT != 0 {
                continue;
            }
            let to = zone_of(zop as u8, owner as usize, n).ok_or(bad)?;
            self.stage(Event::zone_move(0, o, pack_dest(to, pos), cause), pc)?;
        }
        // The register is cleared and collects the batch (02 algorithm).
        for w in (0..t.len).step_by(8) {
            Self::put_word::<J, L, G>(g, d, log, reg + w, 0, pc)?;
        }
        // The batch `act` takes next is the header's `batch_next` (peeked).
        let batch = u64::from(g.regions().header.batch_next);
        let i = Self::imm(a) as u64;
        // Only `collect` and `batch` change: the head's `k`, `lki_n` and
        // reserve byte stay as the first entry wrote them
        // (04-frame-resolve-sets.toml; CR 400.7, 608.2h).
        let sh = 8 * set_tail::COLLECT;
        let bb = 8 * set_tail::BATCH;
        let keep = !((0xffu64 << sh) | (0xffff_ffffu64 << bb));
        let head = (Self::word(g, t.at) & keep) | i << sh | batch << bb;
        Self::put_word::<J, L, G>(g, d, log, t.at, head, pc)?;
        // A suspension leaves the collect set; the restart ends it.
        self.flush::<J, L, G>(g, d, log, pc)?;
        self.end_collect::<J, L, G>(g, d, log, zop, pc)
    }

    /// Ends a `MOVE_SET`'s collect: `collect` back to none, and members
    /// that are not now in their owner's zone of code `zop` dropped (614.1a).
    pub(super) fn end_collect<J: Journal, L: FullLog + ?Sized, G: EmitStore + ?Sized>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        log: &mut L,
        zop: u16,
        pc: u16,
    ) -> Result<(), ExecError> {
        let Ok(t) = self.tail(g, pc, Opcode::MoveSet) else {
            return Ok(());
        };
        let head = Self::word(g, t.at);
        let sh = 8 * set_tail::COLLECT;
        let i = (head >> sh & 0xff) as usize;
        let reset = (head & !(0xff << sh)) | u64::from(COLLECT_NONE) << sh;
        if let Some(reg) = t.reg(i) {
            let n = g.regions().n;
            for w in (0..t.len).step_by(8) {
                let mut v = Self::word(g, reg + w);
                let mut bits = v;
                while bits != 0 {
                    let si = w * 8 + bits.trailing_zeros() as usize;
                    bits &= bits - 1;
                    let here = g.regions().slots.get(si).and_then(|s| {
                        zone_of(zop as u8, s.owner() as usize, n).map(|z| z == s.zone)
                    });
                    if here != Some(true) {
                        v &= !(1 << (si % 64));
                    }
                }
                Self::put_word::<J, L, G>(g, d, log, reg + w, v, pc)?;
            }
        }
        Self::put_word::<J, L, G>(g, d, log, t.at, reset, pc)
    }

    /// `CAST` (CR 608.2g, 118.9; 05 "Cast during resolution"): the first
    /// candidate, in slot order, whose mana value is at most the cap `c`
    /// (`#0xFFFF` none) leaves the set and is cast: [`ExecError::Cast`]
    /// asks the `Resolve` frame to push its `Cast` frame. With no candidate
    /// left the op is done. Candidates over the cap stay in the set.
    fn cast<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        log: &mut L,
        routine: &Routine<'_>,
        ins: &Instr,
        pc: u16,
    ) -> Result<(), ExecError>
    where
        G::Derived: Buffer,
    {
        let op = ins.op;
        let [a, b, c] = ins.args;
        let flags = Self::imm(b);
        let allowed = cast_flag::FREE | cast_flag::MAY | cast_flag::TRANSFORMED;
        if flags & !allowed != 0 {
            return Err(ExecError::Unsupported(op));
        }
        self.need_flush(pc)?;
        let Some(cap) = self.val(routine, c, pc, op)? else {
            return Ok(());
        };
        let (t, reg) = self.set_reg(g, a, pc, op)?;
        let prog = self.work.derive.prog;
        let transformed = flags & cast_flag::TRANSFORMED != 0;
        let may = flags & cast_flag::MAY != 0;
        let mut from = 0;
        while let Some(o) = Self::member_from(g, t, reg, from) {
            let si = ObjRef::from_u32(o).slot as usize;
            from = si + 1;
            let (card, face, st) = g
                .regions()
                .slots
                .get(si)
                .map_or((0, 0, 0), |s| (s.card, s.face, s.status));
            let Some(cast_face) = cast_candidate_face(prog, card, face, st, transformed) else {
                continue;
            };
            // CR 305.9, 608.2g: a card with no spell (a land) is never
            // cast; it stays in the set like one over the cap.
            let Some(sp) = prog.spell(card, cast_face) else {
                continue;
            };
            let mv: u32 = if transformed {
                u32::from(prog.face(card, 0).mana_value)
            } else {
                sp.cost.iter().map(|&p| u32::from(p)).sum()
            };
            if cap != 0xFFFF && mv > cap {
                continue;
            }
            // CR 205.4e, 608.2g: a legendary instant or sorcery cannot be cast
            // without a controlled phased-in legendary creature or planeswalker,
            // so do not pose the "may" choice or emit ExecError::Cast.
            let printed = prog.face(card, cast_face);
            if crate::control::cast::legend::is_legendary_spell(printed.types, printed.supertypes)
                && !self.controls_legend(g, d, pc, op)?
            {
                continue;
            }
            if may && self.aux == 0 {
                let ctl = self
                    .ctx
                    .slots
                    .get(gx_prog::op::Ctx::Controller as usize)
                    .copied()
                    .unwrap_or(0);
                let seat = Self::seat(g, ctl, pc, op)?;
                self.aux = 1;
                self.set(Arg::Reg(7), 0);
                return Err(ExecError::Choose {
                    pc,
                    kind: crate::control::choose::kind::FLOW,
                    seat,
                    min: 1,
                    max: 1,
                    reg: 7,
                });
            }
            let at = reg + si / 64 * 8;
            let w = Self::word(g, at) & !(1u64 << (si % 64));
            Self::put_word::<J, L, G>(g, d, log, at, w, pc)?;
            if may {
                self.aux = 0;
                if self.regs.r[7] == 0 {
                    continue;
                }
            }
            return Err(ExecError::Cast {
                pc,
                card: o,
                flags: flags & !cast_flag::MAY,
            });
        }
        Ok(())
    }

    /// CR 205.4e: pulls `chars` and checks whether the routine's controller
    /// controls a phased-in legendary creature or planeswalker.
    #[cold]
    #[inline(never)]
    fn controls_legend<G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        pc: u16,
        op: Opcode,
    ) -> Result<bool, ExecError>
    where
        G::Derived: Buffer,
    {
        let ctl = self
            .ctx
            .slots
            .get(gx_prog::op::Ctx::Controller as usize)
            .copied()
            .unwrap_or(0);
        let seat = Self::seat(g, ctl, pc, op)?;
        if self
            .work
            .derive
            .pull(&*g, d, gx_view::derive::ViewId::Chars)
            .is_err()
        {
            return Ok(false);
        }
        let v = d.view();
        Ok(crate::control::cast::legend::holds_legend(g, &v, seat))
    }
}

/// Face index a `CAST` candidate uses, or `None` when a transformed cast is
/// impossible for this object (CR 712.8a, 310.12b).
fn cast_candidate_face(
    prog: &dyn gx_view::ce::part::Program,
    card: u16,
    face: u8,
    st: u16,
    transformed: bool,
) -> Option<u8> {
    if !transformed {
        return Some(face);
    }
    if st & (zone::status::TOKEN | zone::status::COPY) != 0
        || prog.layout(card) != gx_view::ce::part::layout::TRANSFORMING
        || prog.face(card, 1).types & crate::control::cast::UNCASTABLE != 0
    {
        return None;
    }
    Some(1)
}
