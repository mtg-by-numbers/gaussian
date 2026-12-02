//! `MOVE_SET s, #LIBRARY | RANDOM << 8, #cause`: the members of set register
//! `s`, cards of their owners' libraries, go to the bottom of those libraries
//! in a random order (CR 401.4: "in a random order", as "the rest on the bottom
//! of your library in a random order" says).
//!
//! The cards already sit in the library, so nothing changes zone (no
//! `ZoneMove`, no new object, CR 400.7): per library, in seat order, the
//! members are listed top-down, then each position but the last is drawn from
//! the game's chance source, one `Chance` row (`Purpose::Pick`, bound the cards
//! still to place) a position: the drawn card of those left, counted top-down,
//! goes next. One `LibraryOrder` row then puts the list at the bottom, first
//! listed highest (`gx-state::event::emit::library_order`). The rows record
//! every draw, so a replay and a tape give the same order (03 "Randomness").
//!
//! A member outside its owner's library (a random bottom from another zone) is
//! not built: `Unsupported`. The register is left as it was: its members are
//! still the same objects in the same zone.
//!
//! Cost: none when absent (only position `RANDOM` routes here); present, one
//! `Chance` row per card but the last and one `LibraryOrder` row per library.

use gx_prog::op::Instr;
use gx_state::event::emit::library_order::order_head;
use gx_state::event::{EmitStore, Event, EventKind as K, Purpose};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::zone;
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
        let &At { routine, ins, pc } = at;
        if (Self::imm(ins.args[1]) >> 8) as u8 != position::RANDOM {
            return self.set_step::<J, L, G>(g, d, log, routine, ins, pc);
        }
        self.random_bottom::<J, L, G, C>(g, d, log, chance, ins, pc)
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
        let [a, b, _] = ins.args;
        if Self::imm(b) as u8 != zone_code::LIBRARY {
            return Err(ExecError::Unsupported(op));
        }
        self.need_flush(pc)?;
        let (t, reg) = self.set_reg(g, a, pc, op)?;
        let mut si = 0;
        while let Some(o) = Self::member_from(g, t, reg, si) {
            let r = ObjRef::from_u32(o);
            si = usize::from(r.slot) + 1;
            let home = g
                .regions()
                .slots
                .get(usize::from(r.slot))
                .is_some_and(|s| s.zone == zone::library(usize::from(s.owner())));
            if !home {
                return Err(ExecError::Unsupported(op));
            }
        }
        for seat in 0..g.regions().n {
            self.random_library::<J, L, G, C>(g, d, log, chance, (reg, seat), pc)?;
        }
        Ok(())
    }

    /// One library's part: the members of the set register at frame byte
    /// `reg` in `seat`'s library, drawn into a random order and put at its
    /// bottom by one `LibraryOrder` row.
    fn random_library<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source, C: ChanceSource>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        log: &mut L,
        chance: &mut C,
        (reg, seat): (usize, usize),
        pc: u16,
    ) -> Result<(), ExecError>
    where
        G::Derived: Buffer,
    {
        let staging = ExecError::Staging(pc);
        // The list is built at the payload's end, after the head word; a
        // flush of the draws below leaves those words alone.
        let at = self.payload;
        let k = {
            let r = g.regions();
            let lib = zone::segment(r.order, r.zones, r.index, zone::library(seat));
            let words = self.work.payload.get_mut(at + 1..).ok_or(staging)?;
            let mut k = 0usize;
            for &s in lib {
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
        let count = u8::try_from(k).map_err(|_| staging)?;
        for i in 0..k - 1 {
            let bound = (k - i) as u32;
            // A long list's draws go in batches of what the staging holds.
            if self.staged + 2 >= self.work.staged.len() {
                self.flush::<J, L, G>(g, d, log, pc)?;
            }
            let (x, next) = self.chance(g, chance, Purpose::Pick, bound, pc)?;
            let ev = Event::chance(0, Purpose::Pick, bound, x, C::FLAG).with_seat(seat as u8);
            self.stage(ev, pc)?;
            self.commit(0, next);
            // The drawn card goes next; the ones it passes keep their order.
            let lo = at + 1 + i;
            self.work
                .payload
                .get_mut(lo..=lo + x as usize)
                .ok_or(staging)?
                .rotate_right(1);
        }
        *self.work.payload.get_mut(at).ok_or(staging)? = order_head(count, true);
        let ev = Event::new(K::LibraryOrder, 0)
            .with_seat(seat as u8)
            .with_c(at as u32);
        self.stage(ev, pc)?;
        self.payload = at + 1 + k;
        Ok(())
    }
}
