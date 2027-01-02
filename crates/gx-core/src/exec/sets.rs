//! The set ops of exec: `FOR_EACH_IN` (with its `NEXT`), `SET_OP`,
//! `SET_ADD`, `COUNT_SET`, `IN_SET`, `MOVE_SET` and `TAKE_TOP`, and — in the
//! child module [`cast`] — `CAST`, which turns a set register into spells
//! (CR 608.2g).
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
use gx_state::event::emit::{COLLECT_NONE, NO_REGEN, frame_set, set_tail};
use gx_state::event::{EmitStore, Event, EventKind as K, emit, stack_word};
use gx_state::journal::{FullLog, Journal};
use gx_state::store::ObjRef;
use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::derive::{Buffer, Source};

use super::{
    Exec, ExecError, Routine, SEAT_LIMIT, live, live_existing, position, zone_code, zone_of,
};

mod cast;
mod copy_card;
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
    /// `a` = the members of `b` the source (`ctx.self`) can be attached to now
    /// (CR 301.5, 701.3a); none when it has left the battlefield.
    pub const HOSTS: u16 = 5;
    /// `HOSTS_OF + r`: as [`HOSTS`], for the object of scalar register `r`.
    pub const HOSTS_OF: u16 = 6;
    /// `FIT_ON + r`: the members of `b` that can be attached to the object of
    /// scalar register `r` now.
    pub const FIT_ON: u16 = HOSTS_OF + 16;
    /// `ENTERS_ON + r`: the members of `b` that the card of scalar register `r`, put onto the battlefield under
    /// the ability's controller now, could be attached to as it enters (CR 303.4h, 301.5e).
    pub const ENTERS_ON: u16 = FIT_ON + 16;
    /// One past the last code that names a scalar register.
    pub const END: u16 = ENTERS_ON + 16;
    /// `a` = the members of `b` that can be sacrificed now (CR 608.2d, 614.17b).
    pub const GIVES: u16 = END;
    /// `a` = the members of `b` that are permanents whose copiable card is the one that the nearest `CREATE_TOKEN` or
    /// `CREATE_TOKEN_SIZED` before this op names (CR 111.3, 707.2); none without such an op.
    pub const MADE: u16 = 0x80;
    /// `TAKES + k`: `a` = the members of `b` that a counter of kind `k` (1 to 255) can be put on now
    /// (CR 122.1, 608.2d, 614.17c).
    pub const TAKES: u16 = 0x100;
}

/// `CAST`'s `b` flags (02 "Planned ops": free, may, copy, any number).
pub mod cast_flag {
    /// Without paying its mana cost (CR 118.9).
    pub const FREE: u16 = 1;
    /// "You may cast": a `Choose` (`kind::FLOW`) first, after `begin_cast`
    /// verifies at least one face is legally and affordably castable (CR 608.2g).
    pub const MAY: u16 = 2;
    /// "That player may cast it": operand `c` is the seat that casts and is asked, in the
    /// controller's place (CR 608.2d, 608.2g); above its low byte `c` is 0 for no cap or one more than
    /// the most mana value ([`by`]). Beside no other reader of `c`
    /// and no `PLAY`, `TRANSFORMED`, `MADNESS` or `SUSPEND`, which are its controller's own.
    pub const BY: u16 = 4;
    /// The seat and the most mana value (`0xFFFF`: any) that the operand `c` of a [`BY`] holds.
    pub const fn by(c: u32) -> (u32, u32) {
        let cap = match c >> 8 {
            0 => 0xFFFF,
            n => n - 1,
        };
        (c & 0xFF, cap)
    }
    /// Any number of the candidates, one at a time, the caster's choice each
    /// time (CR 608.2g, 608.2d, 107.1c): one pick list (min 0, `DONE`) over
    /// the castable candidates, posed again after each cast until `DONE` or
    /// none is left. The pick list is set register `a + 1`, a copy of `a`
    /// that the pick replaces, so the candidates not yet cast stay in `a`
    /// (`exec::sets::cast`); `MAY` adds nothing, since any number may be none.
    pub const ANY: u16 = 8;
    /// Not a cast: `COPY_STACK_OBJECT`'s copy, whose controller may choose
    /// new targets (CR 707.10c) in a `Cast` frame that starts at 601.2c
    /// and ends with no payment and no `CastCommitted` (707.10).
    pub const NEW_TARGETS: u16 = 16;
    /// The mode of a [`NEW_TARGETS`] request (0 a changed target, 1 a copy's) whose one
    /// target has to become another (CR 115.7a).
    pub const MUST_CHANGE: u8 = 2;
    /// Cast by its suspend trigger (CR 702.62a): cast-as mode
    /// `control::cast::suspend::SUSPEND`, whose creature spell gains haste.
    pub const SUSPEND: u16 = 256;
    /// Cast transformed: face 1 with `cast_as::TRANSFORMED` (CR 712.8a, 310.12b).
    pub const TRANSFORMED: u16 = 32;
    /// Cast at most one candidate (CR 608.2g): with two or more the caster
    /// chooses which one (`Choose` kind `SET`), and the others stay where
    /// they are. With [`MAY`](Self::MAY) too ("you may cast a spell"), the
    /// pick list is the one question, posed with one candidate or more and
    /// with none a pick (CR 608.2d), and no yes or no comes before it.
    pub const ONE: u16 = 64;
    /// Cast by paying its madness cost rather than its mana cost (CR
    /// 702.35a, 702.35b): the madness trigger's cast of the card it exiled
    /// (`trigger::madness`), cast-as mode `control::cast::origin::MADNESS`.
    /// With `c` a number and not `#65535`: rather by paying the cost of permission `c` of the routine
    /// (`gx_prog::side::Permit::cost`), "you may cast that card by paying .. rather than paying its mana cost"
    /// (CR 118.9). Beside it no cap and no filter.
    pub const MADNESS: u16 = 128;
    /// "You may play it", not "cast it": an option whose face is a land counts while its
    /// controller has a land play left (CR 305.2, 305.3, 712.9), which
    /// `control::resolve::begin_cast` asks. With [`MAY`](Self::MAY) in a `CAST`; a `HIDDEN`
    /// adds it itself.
    pub const PLAY: u16 = 512;
    /// The bit of `HIDDEN`'s link operand for "you may cast that card": it is not played,
    /// so an option whose face is a land never counts (CR 305.9, 601.1).
    pub const HIDDEN_CAST: u16 = 0x100;
    /// Mana of any type may be spent to cast the spell (`CAST` only; shares bit 16 with `NEW_TARGETS`,
    /// which only names a spell already on the stack, CR 609.4b).
    pub const ANY_TYPE: u16 = 16;
    /// "Cast an instant spell": only a face that is one is cast (CR 601.3e, 715.3a,
    /// 709.3a). The type asked for is the spell's, not the card's.
    pub const INSTANT_FACE: u16 = 1024;
    /// "Cast a sorcery spell", the same. Both bits: "an instant or sorcery spell".
    pub const SORCERY_FACE: u16 = 4096;
    /// "Cast a creature spell", or one of another permanent type: a face that is
    /// an instant or sorcery is not cast (CR 601.3e, 715.3a).
    pub const PERMANENT_FACE: u16 = 2048;
    /// `c` is a filter in the routine's constants and no cap: only a face that passes it
    /// is cast ("a spell that shares a card type with it"; CR 601.3e, 709.3a, 715.3a).
    pub const FACE_FILTER: u16 = 8192;
    /// "If that spell would be put into a graveyard, exile it instead" (CR 614.1a): the spell gets
    /// `facts::id::INTO_EXILE` as its cast commits (`control::cast::origin::rebound`).
    pub const INTO_EXILE: u16 = 16384;
    /// Beside [`INTO_EXILE`] and [`FACE_FILTER`]: only a spell that passes a filter of its own gets it, asked of
    /// the face as it is cast; the filter's words are behind those of the face's.
    pub const EXILE_FILTER: u16 = 32768;
    /// `ExecError::Cast`'s `face` when `MAY` asks `control::resolve::begin_cast`
    /// to filter `mode`'s mask to legally and affordably playable options
    /// (CR 601.2, 608.2g) and pose `YES`/`NO` only when at least one remains.
    pub const CHECK_MAY: u8 = 0xFE;
    /// `ExecError::Cast`'s `face` when the card has two or more castable
    /// faces (CR 709.3, 716.3, 712.8b): `mode` is then the mask of them over
    /// `control::resolve::begin_cast::options_of`, which the `Resolve` frame
    /// filters to those whose targets can be chosen (CR 601.2c) and asks.
    pub const ASK_FACE: u8 = 0xFF;
    /// The `aux` bit of a `CAST` or `HIDDEN` whose face question was asked: the low three
    /// bits are the offered options' mask, the pick is in register 7.
    pub const FACE_ASKED: u32 = 0x100;
    /// The `aux` bit of a `CAST` whose `MAY` check finished in `begin_cast`:
    /// the low three bits hold the playable options' mask, and register 7 holds
    /// the controller's answer (1 = yes, 0 = no or unplayable).
    pub const MAY_DONE: u32 = 0x200;
    /// The `aux` bit of a `CAST` with `ONE | MAY` whose pick list (none allowed)
    /// was posed: the re-run casts the pick, or nothing, without asking again.
    pub const SET_ASKED: u32 = 0x400;
    /// The `aux` bit of a `CAST` with [`INTO_EXILE`] while its `Cast` frame is above it.
    pub const EXILES: u32 = 1 << 27;
    /// The `aux` bits of a `CAST` that asks the frame for a cast by the cost of a permission ([`MADNESS`]): one more
    /// than the permission's row, or 0.
    pub const COST_AT: u32 = 12;
    const COST: u32 = 0x1FFF << COST_AT;
    const _: () = assert!(gx_prog::side::PERMIT_ROWS < 0x1FFF);

    /// `aux` with the permission row `row`, or none, in its place.
    pub(crate) fn with_cost(aux: u32, row: Option<u16>) -> u32 {
        aux & !COST | row.map_or(0, |r| (u32::from(r) + 1) << COST_AT & COST)
    }

    /// The permission row that `aux` holds.
    pub(crate) const fn cost_of(aux: u32) -> Option<u16> {
        match (aux & COST) >> COST_AT {
            0 => None,
            r => Some((r - 1) as u16),
        }
    }
}

/// Whether a face with card types `types` is one a `CAST` with `flags` may cast
/// ([`cast_flag::INSTANT_FACE`], [`cast_flag::SORCERY_FACE`],
/// [`cast_flag::PERMANENT_FACE`]; CR 601.3e).
pub(crate) const fn face_fits(flags: u16, types: u16) -> bool {
    let (instant, sorcery) = (types & 1 << 6 != 0, types & 1 << 13 != 0);
    let (i, s) = (cast_flag::INSTANT_FACE, cast_flag::SORCERY_FACE);
    (flags & (i | s) == 0 || (instant && flags & i != 0) || (sorcery && flags & s != 0))
        && !((instant || sorcery) && flags & cast_flag::PERMANENT_FACE != 0)
}

/// The mana value of `card` cast as `face`: that face's printed one, with each hybrid and
/// Phyrexian symbol counted and X as 0 (CR 202.3e, 202.3f, 202.3g). A sum of the spell's
/// `cost` is less: those symbols are not in it (`Program::flex_pips`).
pub(crate) fn face_value(prog: &dyn gx_view::derive::Program, card: u16, face: u8) -> u32 {
    u32::from(prog.face(card, face).mana_value)
}

/// `TAKE_TOP`'s count flag: only the one card at that depth (bit 16; a
/// register value, as `LOAD r, #256` then `MUL r, r, #256` makes it).
pub const TAKE_ONE: u32 = 0x1_0000;

/// The most cards of more than one library that one batch puts into graveyards: a replacement can make them
/// several times as many, and the undo records of all have to fit the mark buffer (03 "Savepoints").
const TOGETHER: usize = 80;
/// A batch that ends inside a library is a full one ([`crate::replace::rider::FULL`]).
const _: () = assert!(
    crate::replace::rider::FULL <= stack_word::MAX_GROUP
        && crate::replace::rider::FULL <= gx_state::store::n2::S / 2
);

/// The geometry of the frame's set tail.
#[derive(Clone, Copy)]
pub(super) struct Tail {
    /// Byte offset of the tail in the frame bytes.
    pub(super) at: usize,
    /// Set registers it holds.
    k: usize,
    /// Bytes per register: S/8.
    pub(super) len: usize,
}

impl Tail {
    fn reg(self, i: usize) -> Option<usize> {
        (i < self.k).then_some(self.at + set_tail::SETS + i * self.len)
    }
}

/// The slot that `SET_ADD` of object `v` marks. What is done to a set is not done to a permanent that is phased
/// out, though a trigger still knows it (CR 702.26b).
fn addable<G: EmitStore + ?Sized>(g: &mut G, v: u32) -> Option<usize> {
    let si = live_existing(g, v);
    // Engine points (CR 702.26b, 702.26e): wrong, an effect on the set reaches it.
    if si.is_none()
        && (gx_state::mutant::on("set-takes-a-phased-out-member")
            || super::each::reaches_phased_out())
    {
        return live(g, v);
    }
    si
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

    /// `prop::DEALT` of `v`: what the last damage step this frame collected dealt (CR 120.3, 608.2c).
    #[cold]
    #[inline(never)]
    pub(super) fn dealt<G: EmitStore + ?Sized>(&self, g: &mut G, v: u32, arg: u8) -> u32 {
        let Some(at) = self.sets else {
            return 0;
        };
        // Engine point: the damage of the step reads as none.
        if gx_state::mutant::on("dealt-damage-unread") {
            return 0;
        }
        let word = Self::word(g, at as usize + set_tail::RUN);
        let hurt = u32::from((word >> 16) as u8);
        match arg {
            0 => (word >> 32) as u32,
            1 => u32::from(v < 8 && hurt & 1 << v != 0),
            _ => hurt.count_ones(),
        }
    }

    /// The byte offset of register `a` (an immediate set index).
    pub(super) fn set_reg<G: EmitStore + ?Sized>(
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
    pub(super) fn put_word<J: Journal, L: FullLog + ?Sized, G: EmitStore + ?Sized>(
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

    pub(super) fn word<G: EmitStore + ?Sized>(g: &mut G, at: usize) -> u64 {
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

    /// The next member of set register `reg` in library order (seat 0's top
    /// card first), after the `*k` library cards already visited; `*k` moves
    /// past the one returned.
    fn library_member<G: EmitStore + ?Sized>(g: &mut G, reg: usize, k: &mut usize) -> Option<u32> {
        let r = g.regions();
        let libs = (0..r.n).flat_map(|s| {
            let lib = (zone::library(s), r.n);
            zone::cards(r.order, r.zones, r.index, r.slots, lib)
        });
        let member = |&(_, si): &(usize, u16)| {
            let byte = r.frames.get(reg + usize::from(si) / 8);
            byte.is_some_and(|b| b & 1 << (si % 8) != 0)
        };
        let (at, slot) = libs.enumerate().skip(*k).find(member)?;
        *k = at + 1;
        let incarnation = r.slots.get(usize::from(slot))?.incarnation;
        Some(ObjRef { slot, incarnation }.to_u32())
    }

    /// The next member of the register at `reg` a `MOVE_SET` moves, in library or in slot order; `at` is where it goes on.
    fn next_member<G: EmitStore + ?Sized>(
        g: &mut G,
        (t, reg, by_library): (Tail, usize, bool),
        at: &mut usize,
    ) -> Option<u32> {
        if by_library {
            return Self::library_member(g, reg, at);
        }
        let o = Self::member_from(g, t, reg, *at)?;
        *at = usize::from(ObjRef::from_u32(o).slot) + 1;
        Some(o)
    }

    /// The first member at or after slot `from`, as its current ObjRef.
    pub(super) fn member_from<G: EmitStore + ?Sized>(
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
        match op {
            Opcode::ForEachIn => self.for_each_in(g, ins, pc)?,
            Opcode::Next => self.next_in(g, routine, ins, pc)?,
            Opcode::CountSet | Opcode::InSet => {
                let (t, reg) = self.set_reg(g, b, pc, op)?;
                let n = if op == Opcode::InSet {
                    let Some(v) = self.val(routine, c, pc, op)? else {
                        return Ok(());
                    };
                    u32::from(live(g, v).is_some_and(|si| Self::has(g, reg, si)))
                } else {
                    // 1: the objects a move took. A filter needs the filter tables (02).
                    if Self::imm(c) > 1 {
                        return Err(ExecError::Unsupported(op));
                    }
                    Self::members(g, (t, reg), Self::imm(c) == 1)
                };
                self.set(a, n);
            }
            Opcode::SetAdd => self.set_add::<J, L, G>(g, d, log, routine, ins, pc)?,
            Opcode::SetOp => self.set_op::<J, L, G>(g, d, log, routine, ins, pc)?,
            Opcode::TakeTop => self.take_top::<J, L, G>(g, d, log, routine, ins, pc)?,
            Opcode::CopyCard => self.copy_card::<J, L, G>(g, d, log, routine, ins, pc)?,
            Opcode::CopyOfCard => self.copy_of_card::<J, L, G>(g, d, log, routine, ins, pc)?,
            Opcode::Cast => self.cast::<J, L, G>(g, d, log, routine, ins, pc)?,
            other => return Err(ExecError::Unsupported(other)),
        }
        Ok(())
    }

    /// `SET_ADD a, b, #c`: the object `b` holds goes into the set `a` (`c = 0`), or out of it
    /// (`c = 1`). With `c = 2`, the slot of `b` goes into `a` even if `b` has left its zone or
    /// changed incarnation, so a pick among a trigger's event group keeps departed members for
    /// last-known-information reads (CR 608.2h). With `c = 3`, the slot goes into `a` only when
    /// `b` is still live, or its event-group row's public-zone `new_ref` is still live in that
    /// zone (CR 400.7e): a look-back trigger's member that is still where the event put it.
    fn set_add<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source>(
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
        let (_, reg) = self.set_reg(g, a, pc, op)?;
        let Some(v) = self.val(routine, b, pc, op)? else {
            return Ok(());
        };
        let code = Self::imm(c);
        let Some(si) = (if code == 2 {
            (v >= SEAT_LIMIT)
                .then(|| usize::from(ObjRef::from_u32(v).slot))
                .filter(|&si| si < g.regions().slots.len())
        } else if code == 3 {
            self.find_for_action(g, v)
        } else {
            addable(g, v)
        }) else {
            return Ok(());
        };
        let at = reg + si / 64 * 8;
        let bit = 1u64 << (si % 64);
        let w = Self::word(g, at);
        let w = match code {
            0 | 2 | 3 => w | bit,
            1 => w & !bit,
            _ => return Err(bad),
        };
        Self::put_word::<J, L, G>(g, d, log, at, w, pc)?;
        Ok(())
    }

    /// `SET_OP a, b, #code` ([`set_op`]).
    fn set_op<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source>(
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
        let (t, left) = self.set_reg(g, a, pc, op)?;
        let (_, right) = self.set_reg(g, b, pc, op)?;
        let code = Self::imm(c);
        if code > set_op::TAKES {
            return self.keep_takers::<J, L, G>(g, d, log, (code, t, left, right), pc);
        }
        if code == set_op::MADE {
            return self.keep_made::<J, L, G>(g, d, log, routine, (t, left, right), pc);
        }
        if code == set_op::GIVES {
            for w in (0..t.len).step_by(8) {
                let v = Self::word(g, right + w);
                Self::put_word::<J, L, G>(g, d, log, left + w, v, pc)?;
            }
            // Nothing in the game's cards forbids a move: every member stays.
            if !self.work.derive.prog.has_cant_move() {
                return Ok(());
            }
            let (pc, reg) = (pc.wrapping_add(1), Self::imm(a) as u8);
            return Err(ExecError::Sift { pc, reg });
        }
        if code > set_op::INTERSECTION {
            let what = self.attaching(routine, code, pc)?;
            return self.keep_hosts::<J, L, G>(g, d, log, (what, code, t, left, right), pc);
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
        Ok(())
    }

    /// The object a [`set_op::HOSTS`] or later code asks about:
    /// the source, or the one register `r` holds, if any.
    fn attaching(
        &self,
        routine: &Routine<'_>,
        code: u16,
        pc: u16,
    ) -> Result<Option<u32>, ExecError> {
        let op = Opcode::SetOp;
        match code {
            set_op::HOSTS => Ok(Some(self.ctx_of(gx_prog::op::Ctx::Source))),
            set_op::HOSTS_OF..set_op::END => {
                let r = (code - set_op::HOSTS_OF) % 16;
                self.val(routine, Arg::Reg(r as u8), pc, op)
            }
            _ => Err(ExecError::Operand { pc, op }),
        }
    }

    /// [`set_op::HOSTS`], [`set_op::HOSTS_OF`]: register `left` holds the
    /// members of `right` that `what` can be attached to, or with
    /// [`set_op::FIT_ON`] that can be attached to it, by its and their
    /// characteristics now, or with [`set_op::ENTERS_ON`] that it could enter attached to; none when `what` is
    /// no live permanent, or no card that could enter.
    #[cold]
    #[inline(never)]
    fn keep_hosts<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        log: &mut L,
        (what, code, t, left, right): (Option<u32>, u16, Tail, usize, usize),
        pc: u16,
    ) -> Result<(), ExecError>
    where
        G::Derived: Buffer,
    {
        let me = what.and_then(|o| live_existing(g, o));
        for w in (0..t.len).step_by(8) {
            let mut rest = Self::word(g, right + w);
            let mut v = 0u64;
            while rest != 0 {
                let bit = rest.isolate_lowest_one();
                rest ^= bit;
                let h = w * 8 + bit.trailing_zeros() as usize;
                let Some(x) = me else { continue };
                let ok = if code < set_op::FIT_ON {
                    self.can_attach(g, d, (x, h), pc)?
                } else if code < set_op::ENTERS_ON {
                    self.can_attach(g, d, (h, x), pc)?
                } else {
                    self.enters_on(g, d, (x, h), pc)?
                };
                if ok {
                    v |= bit;
                }
            }
            Self::put_word::<J, L, G>(g, d, log, left + w, v, pc)?;
        }
        Ok(())
    }

    /// [`set_op::MADE`]: register `left` holds the members of `right` made as the creation before `pc` says.
    #[cold]
    #[inline(never)]
    fn keep_made<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        log: &mut L,
        routine: &Routine<'_>,
        (t, left, right): (Tail, usize, usize),
        pc: u16,
    ) -> Result<(), ExecError>
    where
        G::Derived: Buffer,
    {
        let before = routine.ops.get(..usize::from(pc)).unwrap_or_default();
        let card = before.iter().rev().find_map(|op| {
            let i = Instr::decode(*op).ok()?;
            match (i.op, i.args) {
                (Opcode::CreateToken | Opcode::CreateTokenSized, [_, Arg::Imm(card), _]) => {
                    Some(card)
                }
                _ => None,
            }
        });
        self.pull_chars(g, d, pc)?;
        for w in (0..t.len).step_by(8) {
            let mut rest = Self::word(g, right + w);
            let mut v = 0u64;
            while rest != 0 {
                let bit = rest.isolate_lowest_one();
                rest ^= bit;
                let si = w * 8 + bit.trailing_zeros() as usize;
                let e = gx_view::chars::get(&d.view(), si);
                if e.is_some_and(|e| Some(gx_view::ce::part::copy_val::card(e.copy)) == card) {
                    v |= bit;
                }
            }
            Self::put_word::<J, L, G>(g, d, log, left + w, v, pc)?;
        }
        Ok(())
    }

    /// [`set_op::TAKES`]: register `left` holds the members of `right` that are live permanents and
    /// that no rule keeps a counter of the kind off.
    #[cold]
    #[inline(never)]
    fn keep_takers<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        log: &mut L,
        (code, t, left, right): (u16, Tail, usize, usize),
        pc: u16,
    ) -> Result<(), ExecError>
    where
        G::Derived: Buffer,
    {
        let op = Opcode::SetOp;
        let kind = u8::try_from(code - set_op::TAKES).map_err(|_| ExecError::Operand { pc, op })?;
        for w in (0..t.len).step_by(8) {
            let mut rest = Self::word(g, right + w);
            let mut v = 0u64;
            while rest != 0 {
                let bit = rest.isolate_lowest_one();
                rest ^= bit;
                let si = w * 8 + bit.trailing_zeros() as usize;
                let o = g.regions().slots.get(si).map(|s| ObjRef {
                    slot: si as u16,
                    incarnation: s.incarnation,
                });
                if o.is_some_and(|o| self.takes(g, d, o.to_u32(), kind)) {
                    v |= bit;
                }
            }
            Self::put_word::<J, L, G>(g, d, log, left + w, v, pc)?;
        }
        Ok(())
    }

    /// `FOR_EACH_IN dst, set, #end`: loads the first live member of set register
    /// `set` into `dst`, or jumps to `#end` when the set is empty.
    pub(super) fn for_each_in<G: EmitStore + ?Sized>(
        &mut self,
        g: &mut G,
        ins: &Instr,
        pc: u16,
    ) -> Result<(), ExecError> {
        let [a, b, c] = ins.args;
        let (t, reg) = self.set_reg(g, b, pc, ins.op)?;
        match Self::member_from(g, t, reg, 0) {
            Some(o) => self.set(a, o),
            None => self.pc = Self::imm(c),
        }
        Ok(())
    }

    /// `NEXT` over a `FOR_EACH_IN` loop: the member after the loop
    /// register's slot, in slot order, back to the op after the head; past
    /// the last it falls through. Other loop heads are not built.
    pub(super) fn next_in<G: EmitStore + ?Sized>(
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
        let (t, reg) = self.set_reg(g, a, pc, op)?;
        for w in (0..t.len).step_by(8) {
            Self::put_word::<J, L, G>(g, d, log, reg + w, 0, pc)?;
        }
        let (Some(s), Some(n)) = (self.val(routine, b, pc, op)?, self.val(routine, c, pc, op)?)
        else {
            return Ok(());
        };
        let s = Self::seat(g, s, pc, op)?;
        // CR 107.1b, 800.4a: a negative count or a departed seat takes nothing.
        if (n as i32) < 0 || super::each::left(g, s) {
            return Ok(());
        }
        let from_bottom = n & 0x8000 != 0 && !gx_state::mutant::on("take-bottom-reads-top");
        let one = n & TAKE_ONE != 0;
        let graveyard = n & 0x2_0000 != 0 && !gx_state::mutant::on("take-graveyard-reads-library");
        let n = (n & 0x7fff) as usize;
        let taken = if one { n.saturating_sub(1)..n } else { 0..n };
        // One walk of the library or graveyard, gathered before a word is written.
        let mut words = [0u64; crate::control::activate::SLOT_WORDS / 2];
        {
            let r = g.regions();
            let z = if graveyard {
                zone::graveyard(s as usize)
            } else {
                zone::library(s as usize)
            };
            let mut cards = zone::cards(r.order, r.zones, r.index, r.slots, (z, r.n));
            let mut from_bottom = from_bottom.then(|| cards.clone().rev());
            let mut next = || {
                from_bottom
                    .as_mut()
                    .map_or_else(|| cards.next(), Iterator::next)
            };
            for i in 0..taken.end {
                let Some(slot) = next().map(usize::from) else {
                    break;
                };
                if let Some(w) = words.get_mut(slot / 64).filter(|_| i >= taken.start) {
                    *w |= 1 << (slot % 64);
                }
            }
        }
        for (at, w) in (reg..).step_by(8).zip(words).take(t.len / 8) {
            if w != 0 {
                Self::put_word::<J, L, G>(g, d, log, at, w, pc)?;
            }
        }
        Ok(())
    }

    /// `MOVE_SET`'s position code: the position, whether the members move in library order, and
    /// whether they are exiled face down (CR 406.3).
    fn set_position(&self, zop: u16, pc: u16, op: Opcode) -> Result<(Pos, bool, bool), ExecError> {
        let how = (zop >> 8) as u8;
        let down = how & position::FACE_DOWN != 0 && zop as u8 == zone_code::EXILE;
        let how = if down {
            how & !position::FACE_DOWN
        } else {
            how
        };
        // CR 401.7: each member with that many cards above it; its owner arranges them after (CR 401.4).
        if how > position::FROM_TOP && zop as u8 == zone_code::LIBRARY {
            let above = u16::from(how & !position::FROM_TOP);
            return Ok((Pos::FromTop(above), false, false));
        }
        // The same, with a number that was counted before.
        if how & !position::REGISTER == position::BENEATH && zop as u8 == zone_code::LIBRARY {
            let r = usize::from(how & position::REGISTER);
            let above = self.regs.r.get(r).ok_or(ExecError::Operand { pc, op })?;
            return Ok((Pos::FromTop(*above.min(&0xFFFE) as u16), false, false));
        }
        let by_library = how == position::IN_LIBRARY_ORDER;
        let pos = match how & !position::IN_LIBRARY_ORDER {
            // Engine point `top-position-goes-to-bottom` (CR 701.24g).
            position::TOP if gx_state::mutant::on("top-position-goes-to-bottom") => Pos::Bottom,
            position::TOP => Pos::Top,
            position::BOTTOM => Pos::Bottom,
            // Positions 2 and 3 (shuffled in, owner orders) are not built;
            // 4, random, is `random`'s (routed there before this op).
            _ => return Err(ExecError::Unsupported(op)),
        };
        Ok((pos, by_library, down))
    }

    /// Stages the card `r` becomes by the move just staged face down and known to no player
    /// (CR 406.3): `TurnFaceDown` alone leaves it known to `owner`.
    fn stage_unseen(&mut self, r: ObjRef, owner: u8, pc: u16) -> Result<(), ExecError> {
        let after = ObjRef {
            slot: r.slot,
            incarnation: zone::next_incarnation(r.incarnation),
        };
        let row = |k| Event::new(k, 0).with_a(after.to_u32());
        self.stage(row(K::TurnFaceDown), pc)?;
        self.stage(row(K::Conceal).with_b(1 << owner), pc)
    }

    /// `MOVE_SET` (02 "Planned semantics"; CR 400.7j, 608.2c): every member
    /// moves in one event batch, in slot order; the register then holds the
    /// objects that batch put into the destination zone ("exiled this
    /// way"): the tail collects the batch (the sweep sets each moved slot's
    /// bit), and a member a replacement sent elsewhere (614.1a) is dropped.
    /// For `Cause::Destroy`, only permanents on the battlefield that are not
    /// indestructible are staged (CR 701.8a, 702.12b); a phased-out member is
    /// staged for no cause at all (CR 702.26b).
    /// Cards put from libraries into exile or graveyards may be more than the staged rows hold: the set then keeps those that
    /// don't fit and [`Self::move_rest`] moves them as more of the same event.
    pub(super) fn move_set<
        J: Journal,
        L: FullLog + ?Sized,
        G: EmitStore + Source,
        C: gx_state::rng::ChanceSource,
    >(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        log: &mut L,
        chance: &mut C,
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
        // Bit 8 of the cause operand: keep the members' last-known images
        // (CR 608.2h, 400.7j), which `act::lki` captures before the batch.
        // Bit 9: a destroy that can't be regenerated (CR 701.8, 701.19c). Bit 10: every player sees
        // which cards move ([`super::zone_move::shown`]). Bit 12: see [`kept`]. Bit 13: `set_tail::CAPTURE_ONE`.
        let no_regen =
            Self::imm(c) & 0x200 != 0 && !gx_state::mutant::on("move-set-ignores-no-regen");
        if matches!(cause, Cause::Create | Cause::Cease | Cause::Meld)
            || Self::imm(c) & !(gx_prog::op::FOUND_IN_PUBLIC | gx_prog::op::ONE_FOR_EACH) > 0x7ff
            || (no_regen && cause != Cause::Destroy)
        {
            return Err(bad);
        }
        let one = Self::imm(c) & gx_prog::op::ONE_FOR_EACH != 0;
        let capture =
            u64::from(Self::imm(c) >> 8 & 1) | (u64::from(one) * u64::from(set_tail::CAPTURE_ONE));
        let (pos, by_library, down) = self.set_position(zop, pc, op)?;
        let n = g.regions().n;
        let destroy = cause == Cause::Destroy;
        let (mut si, mut k, mut split, mut lib) = (0, 0u8, false, zone::NONE);
        while let Some(o) = Self::next_member(g, (t, reg, by_library), &mut si) {
            let r = ObjRef::from_u32(o);
            if !self.has_room(g, (reg, zop), r, &mut lib) {
                split = true;
                break;
            }
            let at = g.regions();
            let (zn, owner, exit, gone) =
                at.slots
                    .get(r.slot as usize)
                    .map_or((zone::NONE, 0, None, false), |s| {
                        (
                            s.zone,
                            s.owner(),
                            super::zone_move::stack_exit(s, n),
                            s.zone == zone::battlefield(n) && s.status & status::PHASED_OUT != 0
                                || super::obj_ops::ceased(&at, s),
                        )
                    });
            // CR 701.8a, 702.12b: only a non-indestructible permanent is destroyed.
            if destroy
                && (zn != zone::battlefield(n) || self.indestructible(g, d, r.slot as usize, pc)?)
            {
                continue;
            }
            // CR 702.26b: a phased-out permanent is treated as though it does
            // not exist and cannot be affected, whatever the cause.
            // CR 800.4a: nor does the resolving spell itself once its caster has left.
            if gone || past_eight(&mut k) {
                continue;
            }
            let to = zone_of(zop as u8, owner as usize, n).ok_or(bad)?;
            // CR 702.34a: a spell cast from a graveyard is exiled instead.
            let (to, pos) = exit.map_or((to, pos), |z| (z, Pos::Top));
            let ev = Event::zone_move(0, o, pack_dest(to, pos), cause);
            let ev = ev.with_b(super::zone_move::shown(Self::imm(c), to, n));
            let flags = if no_regen { NO_REGEN } else { ev.flags() };
            self.stage(ev.with_flags(flags), pc)?;
            if down {
                self.stage_unseen(r, owner, pc)?;
            }
            // Engine point (CR 603.10a): a batch for each object, so none leaves with the others.
            if gx_state::mutant::on("batch-split") {
                self.flush_via::<J, L, G, C>(g, d, log, chance, pc)?;
            }
        }
        // The register is cleared and collects the batch (02 algorithm); what has still to move stays in it.
        self.aux = u32::from(split) * Self::members(g, (t, reg), false);
        self.take_staged::<J, L, G>(g, d, log, (t, reg, !split), pc)?;
        // The batch `act` takes next is the header's `batch_next` (peeked).
        let batch = u64::from(g.regions().header.batch_next);
        // Only `collect`, `batch` and `capture` change: the head's `k` and
        // `lki_n` stay as the first entry wrote them
        // (04-frame-resolve-sets.toml; CR 400.7, 608.2h).
        let sh = 8 * set_tail::COLLECT;
        let bb = 8 * set_tail::BATCH;
        let cb = 8 * set_tail::CAPTURE;
        let keep = !((0xffu64 << sh) | (0xffff_ffffu64 << bb) | (0xffu64 << cb));
        let head = (Self::word(g, t.at) & keep)
            | u64::from(Self::imm(a)) << sh
            | batch << bb
            | capture << cb;
        Self::put_word::<J, L, G>(g, d, log, t.at, head, pc)?;
        // A suspension leaves the collect set; the restart ends it. A
        // replacement that shuffles its object in draws from `chance`
        // (CR 614.6, 701.24a), as the one-object moves do.
        self.flush_via::<J, L, G, C>(g, d, log, chance, pc)?;
        self.move_rest::<J, L, G, C>(g, d, log, chance, ins, pc)
    }

    /// The staged rows of one card of a `MOVE_SET` to `zop` that goes on in a further batch when they are full, three
    /// for one exiled face down. Only a move from libraries, in their order, into exile or graveyards does, for no
    /// ability of a card in a library hears the others go; any other move has no such end.
    fn splits(zop: u16) -> Option<usize> {
        let how = (zop >> 8) as u8;
        let to = matches!(zop as u8, zone_code::EXILE | zone_code::GRAVEYARD);
        let down = how & position::FACE_DOWN != 0;
        (to && how & position::IN_LIBRARY_ORDER != 0).then_some(if down { 3 } else { 1 })
    }

    /// Whether the card `r` goes in the batch being staged, always where the move to `zop` has no end ([`Self::splits`]). The members of the register at `reg` in
    /// one library go together when one batch holds them, for what is about one player's cards asks or hears
    /// of them once: "if a player would mill" (CR 614.5), "whenever a player mills" (CR 603.2c). `lib` is the library of
    /// the card before. No batch is larger than the event group of a trigger, which also leaves the rows a
    /// replacement needs for a mill of twice as many. A batch is undone whole, so into graveyards it takes the cards of
    /// several libraries only while they are few ([`TOGETHER`]).
    fn has_room<G: EmitStore + ?Sized>(
        &mut self,
        g: &mut G,
        (reg, zop): (usize, u16),
        r: ObjRef,
        lib: &mut u8,
    ) -> bool {
        let Some(each) = Self::splits(zop) else {
            return true;
        };
        let most = (self.work.staged.len()).min(stack_word::MAX_GROUP);
        let z = (g.regions().slots.get(usize::from(r.slot))).map_or(zone::NONE, |s| s.zone);
        let first = core::mem::replace(lib, z) != z;
        // Engine point (CR 614.5): wrong, a library's cards go in two batches though one holds them.
        let cut = gx_state::mutant::on("large-mill-cuts-a-library");
        let whole = first && !cut;
        let cards = if whole && self.staged > 0 {
            let at = g.regions();
            let own = zone::cards(at.order, at.zones, at.index, at.slots, (z, at.n));
            let bit = |s: u16| {
                at.frames
                    .get(reg + usize::from(s) / 8)
                    .map(|b| b >> (s % 8) & 1)
            };
            own.filter(|&s| bit(s) == Some(1)).count()
        } else {
            1
        };
        let milled = zop as u8 == zone_code::GRAVEYARD;
        let most = if milled && self.staged > 0 && (first || cut) {
            TOGETHER
        } else {
            most
        };
        let room = self.staged + cards * each <= most;
        if !room && milled {
            let rows = self.work.staged.get_mut(..self.staged).unwrap_or(&mut []);
            crate::replace::milled::cut(g, rows, z, reg);
        }
        room
    }

    /// Ends the `MOVE_SET` `ins`, whose first batch is done: the members it had no room for are
    /// still in their libraries, and go in further batches that keep the first one's id. They are one event
    /// (CR 101.4, 608.2e): an ability that hears "one or more" of them is pending for that id already, and
    /// the set tail collects by it. A suspension comes back here.
    pub(super) fn move_rest<
        J: Journal,
        L: FullLog + ?Sized,
        G: EmitStore + Source,
        C: gx_state::rng::ChanceSource,
    >(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        log: &mut L,
        chance: &mut C,
        ins: &Instr,
        pc: u16,
    ) -> Result<(), ExecError>
    where
        G::Derived: Buffer,
    {
        let [a, b, c] = ins.args;
        let (zop, cause) = (Self::imm(b), Self::imm(c));
        if Self::splits(zop).is_some() {
            let (t, reg) = self.set_reg(g, a, pc, ins.op)?;
            let (pos, _, down) = self.set_position(zop, pc, ins.op)?;
            let n = g.regions().n;
            let bad = ExecError::Operand { pc, op: ins.op };
            let why = Cause::from_u8(cause as u8).ok_or(bad)?;
            // `aux` is how many there were at first, kept over a suspension; 0 when one batch held them. It bounds
            // the batches, whatever a replacement does with a card on its way.
            while self.aux != 0 && u32::from(self.iter) <= self.aux {
                let (mut k, mut lib) = (0, zone::NONE);
                while let Some(o) = Self::library_member(g, reg, &mut k) {
                    let r = ObjRef::from_u32(o);
                    if !self.has_room(g, (reg, zop), r, &mut lib) {
                        break;
                    }
                    let owner =
                        (g.regions().slots.get(usize::from(r.slot))).map_or(0, |s| s.owner());
                    let to = zone_of(zop as u8, usize::from(owner), n).ok_or(bad)?;
                    let ev = Event::zone_move(0, o, pack_dest(to, pos), why);
                    self.stage(ev.with_b(super::zone_move::shown(cause, to, n)), pc)?;
                    if down {
                        self.stage_unseen(r, owner, pc)?;
                    }
                }
                if self.staged == 0 {
                    break;
                }
                self.take_staged::<J, L, G>(g, d, log, (t, reg, false), pc)?;
                let first = Self::word(g, t.at) >> (8 * set_tail::BATCH);
                // Engine point (CR 101.4): wrong, the cards that had no room go after the others.
                if !gx_state::mutant::on("large-exile-is-many-events") {
                    self.goes_on = Some(first as u16);
                }
                self.flush_via::<J, L, G, C>(g, d, log, chance, pc)?;
            }
            self.aux = 0;
        }
        self.end_collect::<J, L, G>(g, d, log, zop, cause, pc)
    }

    /// Takes the cards the staged rows move out of the set register at `reg`: the batch collects those that
    /// move, and one a replacement keeps where it is isn't tried again with the rest. `every`: empties the register, nothing is left to move.
    fn take_staged<J: Journal, L: FullLog + ?Sized, G: EmitStore + ?Sized>(
        &self,
        g: &mut G,
        d: &mut G::Derived,
        log: &mut L,
        (t, reg, every): (Tail, usize, bool),
        pc: u16,
    ) -> Result<(), ExecError> {
        let rows = self.work.staged.get(..self.staged).unwrap_or(&[]);
        for w in 0..t.len / 8 {
            let slots = (rows.iter().filter(|e| e.kind == K::ZoneMove as u8))
                .map(|e| usize::from(ObjRef::from_u32(e.a).slot));
            let gone = (slots.filter(|s| s / 64 == w)).fold(0u64, |m, s| m | 1 << (s % 64));
            let at = reg + w * 8;
            let left = if every { 0 } else { Self::word(g, at) & !gone };
            Self::put_word::<J, L, G>(g, d, log, at, left, pc)?;
        }
        Ok(())
    }

    /// Ends a `MOVE_SET`'s collect: `collect` back to none. For `Cause::Destroy`,
    /// an original member whose destruction succeeded stays in the set even when
    /// a replacement redirected its destination (e.g. exile instead of graveyard,
    /// CR 701.8a, 614.1a), while any battlefield object (such as a token created
    /// by an `EXILE_RIDER` replacement in the same batch) is dropped. For every
    /// other cause (a discard keeps a redirected member too, CR 702.35a, a
    /// sacrifice does, CR 701.21a, and so does a mill, CR 701.17c), members not now in
    /// their owner's zone of code `zop` are dropped (CR 614.1a): [`kept`].
    pub(super) fn end_collect<J: Journal, L: FullLog + ?Sized, G: EmitStore + ?Sized>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        log: &mut L,
        zop: u16,
        cause: u16,
        pc: u16,
    ) -> Result<(), ExecError> {
        let public = cause & gx_prog::op::FOUND_IN_PUBLIC != 0;
        let cause = Cause::from_u8(cause as u8).ok_or(ExecError::Operand {
            pc,
            op: Opcode::MoveSet,
        })?;
        let Ok(t) = self.tail(g, pc, Opcode::MoveSet) else {
            return Ok(());
        };
        let head = Self::word(g, t.at);
        let sh = 8 * set_tail::COLLECT;
        let cb = 8 * set_tail::CAPTURE;
        let i = (head >> sh & 0xff) as usize;
        let reset = (head & !((0xff << sh) | (0xff << cb))) | u64::from(COLLECT_NONE) << sh;
        if let Some(reg) = t.reg(i) {
            let n = g.regions().n;
            for w in (0..t.len).step_by(8) {
                let mut v = Self::word(g, reg + w);
                let mut bits = v;
                while bits != 0 {
                    let si = w * 8 + bits.trailing_zeros() as usize;
                    bits &= bits - 1;
                    let slot = g.regions().slots.get(si);
                    let keep = slot.is_some_and(|s| kept((cause, public), s, zop as u8, n));
                    if !keep {
                        v &= !(1 << (si % 64));
                    }
                }
                Self::put_word::<J, L, G>(g, d, log, reg + w, v, pc)?;
            }
        }
        Self::put_word::<J, L, G>(g, d, log, t.at, reset, pc)
    }

    /// CR 205.4e: pulls `chars` and checks whether `seat`
    /// controls a phased-in legendary creature or planeswalker.
    #[cold]
    #[inline(never)]
    pub(super) fn controls_legend<G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        seat: u8,
        pc: u16,
    ) -> Result<bool, ExecError>
    where
        G::Derived: Buffer,
    {
        self.work
            .derive
            .pull(&*g, d, gx_view::derive::ViewId::Chars)
            .map_err(super::derive_err(pc))?;
        let v = d.view();
        Ok(crate::control::cast::legend::holds_legend(g, &v, seat))
    }

    /// `GET` wrapper: reads captured set LKI when `prop::MOVED_LKI` is set.
    pub(super) fn get_or_lki<G: EmitStore + Source + ?Sized>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        v: u32,
        prop: u16,
        pc: u16,
    ) -> Result<Option<u32>, ExecError>
    where
        G::Derived: Buffer,
    {
        use gx_prog::filter::prop as P;
        let (p, arg) = (prop as u8, (prop >> 8) as u8);
        if p == P::LEADS {
            return Ok(Some(u32::from(Self::leads(g, v, arg))));
        }
        if arg & P::MOVED_LKI != 0
            && !matches!(p, P::PIPS | P::MANA_SPENT)
            && !gx_state::mutant::on("moved-set-reads-now")
        {
            return Ok(Self::get_moved_lki(g, v, p, arg));
        }
        self.get(g, d, v, p, arg, pc)
    }

    /// Whether card `v`, which a move took from the battlefield, is the one card that stands for its permanent
    /// ([`gx_prog::filter::prop::LEADS`]).
    fn leads<G: EmitStore + ?Sized>(g: &mut G, v: u32, arg: u8) -> bool {
        use gx_prog::filter::prop::MOVED_LKI;
        let slot = ObjRef::from_u32(v).slot;
        // Engine point (CR 713.8e, 731.3): wrong, each card of a permanent is an object that moved.
        v < SEAT_LIMIT
            || gx_state::mutant::on("merged-permanent-moves-as-many")
            || if arg & MOVED_LKI != 0 {
                crate::act::moved_lki(g, (usize::from(arg & !MOVED_LKI), true), slot).is_some()
            } else {
                crate::act::lki::beside_first(g, usize::from(slot)).is_none()
            }
    }

    /// How many members the set register at `reg` has; `moved`: how many objects that is, for what a move took
    /// from the battlefield (CR 713.8e, 731.3).
    fn members<G: EmitStore + ?Sized>(g: &mut G, (t, reg): (Tail, usize), moved: bool) -> u32 {
        let bytes = g.regions().frames.get(reg..reg + t.len);
        let all = bytes.map_or(0, |s| s.iter().map(|b| b.count_ones()).sum());
        let r = g.regions();
        if !moved || crate::control::step::none_used(r.links_free, r.links.len()) {
            return all;
        }
        let (mut n, mut si) = (0, 0);
        while let Some(o) = Self::member_from(g, t, reg, si) {
            si = usize::from(ObjRef::from_u32(o).slot) + 1;
            n += u32::from(Self::leads(g, o, 0));
        }
        n
    }

    #[cold]
    #[inline(never)]
    fn get_moved_lki<G: EmitStore + ?Sized>(g: &mut G, v: u32, p: u8, arg: u8) -> Option<u32> {
        use gx_prog::filter::prop;
        let slot = (v >= SEAT_LIMIT).then(|| ObjRef::from_u32(v).slot)?;
        let l = crate::act::moved_lki(g, (usize::from(arg & !prop::MOVED_LKI), false), slot)?;
        let e = gx_view::chars::from_bytes(&l.chars_copy);
        match p {
            prop::CONTROLLER => Some(u32::from(l.controller())),
            // CR 608.2h: a card type of the member as it last existed.
            t if (prop::LKI_TYPE..prop::LKI_TYPE + 16).contains(&t) => Some(u32::from(
                gx_view::chars::types(&e) >> (t - prop::LKI_TYPE) & 1,
            )),
            _ => super::each::number(&e, p),
        }
    }
}

/// Counts one member a `MOVE_SET` stages. Engine point (CR 601.2c, 608.2c): past the eighth,
/// the batch stages no more, as if the cards moved were eight registers wide.
fn past_eight(k: &mut u8) -> bool {
    *k = k.saturating_add(1);
    *k > 8 && gx_state::mutant::on("move-set-stages-eight")
}

/// Whether `s`, a member a `MOVE_SET` of `cause` to the zone of code `zop` moved, stays in
/// the set as the move ends ([`Exec::end_collect`]), in a game of `n` seats. With `public`
/// ([`gx_prog::op::FOUND_IN_PUBLIC`]) one that went to another public zone stays too.
fn kept((cause, public): (Cause, bool), s: &Slot, zop: u8, n: usize) -> bool {
    let own = s.owner() as usize;
    let moved_from = |z: u8| s.zone != zone::NONE && s.zone != z;
    match cause {
        // CR 701.9a, 702.35a: a discarded card stays in the set when a
        // replacement sent it to another zone (madness exiles it, and it was
        // still discarded); only a card that never left the hand is dropped.
        Cause::Discard if !gx_state::mutant::on("discard-batch-drops-redirected") => {
            moved_from(zone::hand(own))
        }
        // CR 701.8a, 614.1a: destroyed, wherever it went.
        Cause::Destroy if !gx_state::mutant::on("destroy-batch-drops-redirected") => {
            moved_from(zone::battlefield(n))
        }
        // CR 701.21a: a sacrifice is done when the permanent is moved; a
        // replacement that sends it elsewhere (shuffled into the library)
        // does not undo it, so only a permanent that stayed is dropped.
        Cause::Sacrifice if !gx_state::mutant::on("sacrifice-batch-drops-redirected") => {
            moved_from(zone::battlefield(n))
        }
        // CR 701.17c: a milled card is found in the zone it moved to instead,
        // unless that zone is hidden.
        Cause::Mill => moved_from(zone::library(own)) && s.zone != zone::hand(own),
        // CR 400.7j, 400.2: found wherever it went, but in a library or a hand it was not sent to. One still on the
        // battlefield is phased out and never moved (CR 702.26b).
        _ if public && !gx_state::mutant::on("found-in-public-is-dropped") => {
            let hidden = s.zone == zone::library(own) || s.zone == zone::hand(own);
            // CR 903.9b: a commander that went to the command zone in place of its library may do so
            // each time it would go there: it is left there and its owner is not asked again.
            let commander = zop == zone_code::LIBRARY && s.zone == zone::command(n);
            zone_of(zop, own, n) == Some(s.zone)
                || (moved_from(zone::battlefield(n)) && !hidden && !commander)
        }
        _ => zone_of(zop, own, n) == Some(s.zone),
    }
}
