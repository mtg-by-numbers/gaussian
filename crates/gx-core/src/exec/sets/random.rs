//! `MOVE_SET s, #LIBRARY | RANDOM << 8, #cause`: the members of set register
//! `s`, cards of their owners' libraries, go to the bottom of those libraries
//! in a random order (CR 401.4: "in a random order", as "the rest on the bottom
//! of your library in a random order" says).
//!
//! The cards already sit in the library, so nothing changes zone (no
//! `ZoneMove`, CR 400.7): per library, in seat order, the members are listed
//! top-down, then each position but the last is drawn from the game's chance
//! source, one `Chance` row (`Purpose::Order`, bound the cards still to place; no seat is told its value)
//! a position: the drawn card of those left, counted top-down, goes next. One
//! `LibraryRandomBottom` row then puts the list at the bottom, first listed
//! highest (`gx-state::event::emit::library_order`), clears `known` and
//! `status::REVEALED` (CR 701.20d, 701.20e), and advances `incarnation` (CR
//! 701.20d: the reordered cards become new objects).
//! One card alone that every player saw, or its owner (`SHOWN_MOVE`, `OWNER_SAW_MOVE` in the cause operand), has no order to hide: it goes
//! there by a `ZoneMove` that keeps who knew it (CR 401.2, 701.20a).
//! The rows record every draw, so a replay and a tape give the same order
//! (03 "Randomness").
//!
//! When every member is outside its owner's library (a discover's exiled
//! cards), the order is drawn the same way and each card is then put on the
//! bottom of its owner's library in that order, one `ZoneMove` a card (CR
//! 401.4, 400.7); a set with members both in and out of their libraries is
//! not built: `Unsupported`. The reordered cards become new objects (CR 701.20d,
//! 400.7), so the fold clears their bits from every set register of the tail,
//! this register included.
//!
//! A set that is not in a library gets a random order as a loop takes its members (`take_at_random`, the
//! `RANDOM_ORDER` form of `FOR_EACH_IN`): a shuffled face-down pile (CR 701.24a).
//!
//! Cost: none when absent (only position `RANDOM` and that form route here); present, one
//! `Chance` row per card but the last and one `LibraryRandomBottom` row per
//! library.

use gx_prog::op::{Arg, Instr, OWNER_SAW_MOVE, RANDOM_ORDER, SHOWN_MOVE};
use gx_state::event::emit::seen;
use gx_state::event::{EmitStore, Event, EventKind as K, Purpose, emit};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::{ChanceSource, MAX_SHUFFLE};
use gx_state::store::ObjRef;
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::derive::{Buffer, Source};

use super::super::route::At;
use super::super::{Exec, ExecError, position, zone_code};

impl Exec<'_> {
    /// Runs `MOVE_SET`: position `RANDOM` here, every other the set
    /// family's (`set_step`).
    pub(in crate::exec) fn move_set_step<
        J: Journal,
        L: FullLog + ?Sized,
        G: EmitStore + Source,
        C: ChanceSource,
    >(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        log: &mut L,
        chance: &mut C,
        at: &At<'_, '_>,
    ) -> Result<(), ExecError>
    where
        G::Derived: Buffer,
    {
        let &At { ins, pc, .. } = at;
        if (Self::imm(ins.args[1]) >> 8) as u8 != position::RANDOM {
            return self.move_set::<J, L, G, C>(g, d, log, chance, ins, pc);
        }
        self.random_bottom::<J, L, G, C>(g, d, log, chance, ins, pc)
    }

    /// `FOR_EACH_IN dst, s | RANDOM_ORDER, #end` (CR 701.24a, 708.6): one member of set register `s`, drawn
    /// among those left, goes to `dst` and out of the set; with the set empty, jumps to `#end`. One `Chance` row a
    /// member but the last, written at once where no draw is staged, as the loop runs inside a batch that holds its moves.
    pub(in crate::exec) fn take_at_random<
        J: Journal,
        L: FullLog + ?Sized,
        G: EmitStore + Source,
        C: ChanceSource,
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
        let set = Arg::Imm(Self::imm(b) & !RANDOM_ORDER);
        let (t, reg) = self.set_reg(g, set, pc, op)?;
        let (mut si, mut left) = (0, 0u32);
        while let Some(o) = Self::member_from(g, t, reg, si) {
            si = usize::from(ObjRef::from_u32(o).slot) + 1;
            left += 1;
        }
        if left == 0 {
            self.pc = Self::imm(c);
            return Ok(());
        }
        let mut x = 0;
        if left > 1 {
            let (drawn, next) = self.chance(g, chance, Purpose::Order, left, pc)?;
            let row = Event::chance(0, Purpose::Order, left, drawn, C::FLAG);
            // A row written at once is folded ahead of one still staged, whose draw came first: after such a one it is
            // staged too.
            let staged = self.work.staged.get(..self.staged);
            if staged.is_some_and(|s| s.iter().any(|e| e.kind == K::Chance as u8)) {
                self.stage(row, pc)?;
                self.commit(0, next);
            } else {
                emit::<J, L, G>(g, d, log, &row, &[]).map_err(|err| ExecError::Emit {
                    pc,
                    row: 0,
                    err,
                })?;
                // The row has moved the header's generator on: the next draw starts from there.
                self.commit(0, next);
                self.rng = None;
            }
            x = drawn;
        }
        let (mut si, mut taken) = (0, None);
        for _ in 0..=x {
            let o = Self::member_from(g, t, reg, si).ok_or(ExecError::Operand { pc, op })?;
            let o = ObjRef::from_u32(o);
            si = usize::from(o.slot) + 1;
            taken = Some(o);
        }
        let o = taken.ok_or(ExecError::Operand { pc, op })?;
        let slot = usize::from(o.slot);
        let at = reg + slot / 64 * 8;
        let word = Self::word(g, at) & !(1 << (slot % 64));
        Self::put_word::<J, L, G>(g, d, log, at, word, pc)?;
        self.set(a, o.to_u32());
        Ok(())
    }

    /// The members of the set go to the bottom of their libraries in a random
    /// order (see the module doc).
    fn random_bottom<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source, C: ChanceSource>(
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
        if Self::imm(b) as u8 != zone_code::LIBRARY {
            return Err(ExecError::Unsupported(op));
        }
        self.need_flush(pc)?;
        let (t, reg) = self.set_reg(g, a, pc, op)?;
        let (mut si, mut home, mut away) = (0, 0usize, 0usize);
        while let Some(o) = Self::member_from(g, t, reg, si) {
            let r = ObjRef::from_u32(o);
            si = usize::from(r.slot) + 1;
            let at_home = g
                .regions()
                .slots
                .get(usize::from(r.slot))
                .is_some_and(|s| s.zone == zone::library(usize::from(s.owner())));
            if at_home {
                home += 1;
            } else {
                away += 1;
            }
        }
        // Every member outside its library: drawn, then moved in that order.
        if home == 0 && away > 0 {
            return self.random_into_library::<J, L, G, C>(g, d, log, chance, (t, reg), pc);
        }
        if away > 0 {
            return Err(ExecError::Unsupported(op));
        }
        let saw = Self::imm(c);
        for seat in 0..g.regions().n {
            self.random_library::<J, L, G, C>(g, d, log, chance, (reg, seat, saw), pc)?;
        }
        Ok(())
    }

    /// One library's part: the members of the set register at frame byte
    /// `reg` in `seat`'s library, drawn into a random order and put at its
    /// bottom by one `LibraryRandomBottom` row.
    fn random_library<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source, C: ChanceSource>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        log: &mut L,
        chance: &mut C,
        (reg, seat, saw): (usize, usize, u16),
        pc: u16,
    ) -> Result<(), ExecError>
    where
        G::Derived: Buffer,
    {
        let staging = ExecError::Staging(pc);
        // Flush any prior staged rows before building the list at offset 0:
        // a mid-loop flush of `Chance` draws below resets `self.staged` and
        // `self.payload` to 0 without touching `self.work.payload[1..=k]`, so
        // offset 0 stays valid across any flush.
        if self.staged > 0 || self.payload > 0 {
            self.flush::<J, L, G>(g, d, log, pc)?;
            self.payload = 0;
        }
        let k = {
            let r = g.regions();
            let lib = (zone::library(seat), r.n);
            let words = self.work.payload.get_mut(1..).ok_or(staging)?;
            let mut k = 0usize;
            for s in zone::cards(r.order, r.zones, r.index, r.slots, lib) {
                let si = usize::from(s);
                let hit = r
                    .frames
                    .get(reg + si / 8)
                    .is_some_and(|b| b & (1 << (si % 8)) != 0);
                if hit {
                    *words.get_mut(k).ok_or(staging)? = s;
                    k += 1;
                }
            }
            k
        };
        if k == 0 {
            return Ok(());
        }
        if k > MAX_SHUFFLE {
            return Err(staging);
        }
        // CR 401.2, 701.20a: one card alone has no order to hide; who saw it knows it there.
        if k == 1 && saw & (SHOWN_MOVE | OWNER_SAW_MOVE) != 0 {
            let slot = *self.work.payload.get(1).ok_or(staging)?;
            let (sl, owner) = {
                let r = g.regions();
                let sl = r.slots.get(usize::from(slot)).copied();
                (
                    sl.ok_or(staging)?,
                    zone::widen_seat(seat as u8, r.seat_facts),
                )
            };
            let o = ObjRef {
                slot,
                incarnation: sl.incarnation,
            };
            // Its owner alone sees which card was left: hidden from who knew it before.
            let others = sl.known & !owner;
            // Engine point (CR 401.2): wrong, who knew the card knows that it is the one left.
            let follows = gx_state::mutant::on("card-left-unseen-stays-known");
            if saw & SHOWN_MOVE == 0 && others != 0 && !follows {
                let ev = Event::new(K::Conceal, 0).with_a(o.to_u32());
                self.stage(ev.with_b(u32::from(others)), pc)?;
            }
            let to = pack_dest(zone::library(seat), Pos::Bottom);
            let ev = Event::zone_move(0, o.to_u32(), to, Cause::Effect);
            self.stage(ev.with_b(seen::SHOWN), pc)?;
            return self.flush::<J, L, G>(g, d, log, pc);
        }
        for i in 0..k - 1 {
            let bound = (k - i) as u32;
            // A long list's draws go in batches of what the staging holds.
            // `Chance` carries zero payload words, so flushing them leaves
            // `self.work.payload[1..=k]` intact at offset 0.
            if self.staged + 2 >= self.work.staged.len() {
                self.flush::<J, L, G>(g, d, log, pc)?;
            }
            let (x, next) = self.chance(g, chance, Purpose::Order, bound, pc)?;
            let ev = Event::chance(0, Purpose::Order, bound, x, C::FLAG).with_seat(seat as u8);
            self.stage(ev, pc)?;
            self.commit(0, next);
            // The drawn card goes next; the ones it passes keep their order.
            let lo = 1 + i;
            self.work
                .payload
                .get_mut(lo..=lo + x as usize)
                .ok_or(staging)?
                .rotate_right(1);
        }
        *self.work.payload.get_mut(0).ok_or(staging)? = k as u16;
        let ev = Event::new(K::LibraryRandomBottom, 0)
            .with_seat(seat as u8)
            .with_c(0);
        self.stage(ev, pc)?;
        self.payload = 1 + k;
        self.flush::<J, L, G>(g, d, log, pc)
    }

    /// Every member is outside its owner's library (a discover's exiled
    /// cards, CR 701.57a): the members, listed by slot, are drawn into a
    /// random order as [`Self::random_library`] draws (one `Chance` row a
    /// card but the last), then each is put on the bottom of its owner's
    /// library in that order, one `ZoneMove` a card (CR 401.4, 400.7).
    fn random_into_library<
        J: Journal,
        L: FullLog + ?Sized,
        G: EmitStore + Source,
        C: ChanceSource,
    >(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        log: &mut L,
        chance: &mut C,
        (t, reg): (super::Tail, usize),
        pc: u16,
    ) -> Result<(), ExecError>
    where
        G::Derived: Buffer,
    {
        let staging = ExecError::Staging(pc);
        if self.staged > 0 || self.payload > 0 {
            self.flush::<J, L, G>(g, d, log, pc)?;
            self.payload = 0;
        }
        let mut k = 0usize;
        let mut si = 0;
        while let Some(o) = Self::member_from(g, t, reg, si) {
            let r = ObjRef::from_u32(o);
            si = usize::from(r.slot) + 1;
            if k >= MAX_SHUFFLE {
                return Err(staging);
            }
            *self.work.payload.get_mut(1 + k).ok_or(staging)? = r.slot;
            k += 1;
        }
        for i in 0..k.saturating_sub(1) {
            let bound = (k - i) as u32;
            if self.staged + 2 >= self.work.staged.len() {
                self.flush::<J, L, G>(g, d, log, pc)?;
            }
            let (x, next) = self.chance(g, chance, Purpose::Order, bound, pc)?;
            self.stage(Event::chance(0, Purpose::Order, bound, x, C::FLAG), pc)?;
            self.commit(0, next);
            let lo = 1 + i;
            self.work
                .payload
                .get_mut(lo..=lo + x as usize)
                .ok_or(staging)?
                .rotate_right(1);
        }
        for i in 0..k {
            if self.staged + 2 >= self.work.staged.len() {
                self.flush::<J, L, G>(g, d, log, pc)?;
            }
            let si = *self.work.payload.get(1 + i).ok_or(staging)?;
            let s = g
                .regions()
                .slots
                .get(usize::from(si))
                .copied()
                .ok_or(staging)?;
            let o = ObjRef {
                slot: si,
                incarnation: s.incarnation,
            };
            let to = pack_dest(zone::library(usize::from(s.owner())), Pos::Bottom);
            let ev = Event::zone_move(0, o.to_u32(), to, Cause::Effect);
            // Two or more in a random order: nobody knows which lies where. One alone is seen to go there.
            let hidden = u32::from(k > 1) * seen::RANDOM;
            self.stage(ev.with_b(hidden), pc)?;
        }
        self.flush::<J, L, G>(g, d, log, pc)
    }
}
