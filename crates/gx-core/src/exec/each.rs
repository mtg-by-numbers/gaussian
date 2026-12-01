//! The loop and query ops of exec over objects and seats: `FOR_EACH_OBJ`,
//! `FOR_EACH_SEAT` (with their `NEXT`), `COUNT` and `GET`.
//!
//! Design: [02 "Op catalogue"](../../../../docs/hld/02-ir-program-filters.md#op-catalogue)
//! and "Filters in routines". A `filter` operand is the index of the
//! filter's first word in the routine's constant pool
//! (`gx_prog::filter::Filter::encode`, D14: constants in the program). No
//! list is built (D14): `FOR_EACH_OBJ` loads the first object in slot order
//! that passes the filter and `NEXT` the first after the loop register's
//! slot, so a loop over S slots reads each slot once, and a member that
//! left its zone mid-loop does not lose its place. `FOR_EACH_SEAT` walks
//! seats in turn order from the active seat (CR 101.4). Every object test
//! reads the `chars` entry, so a phased-out permanent is never a member
//! (CR 702.26b).
//!
//! Cost: only routines that hold these ops reach this module; a loop costs
//! one zone compare per slot and a filter test per slot in its zones.

use gx_prog::filter::{self as pf, FilterCx, prop, seats as seat_set};
use gx_prog::op::{Arg, Ctx, Instr, Opcode};
use gx_state::event::EmitStore;
use gx_state::store::ObjRef;
use gx_state::zone::{self, status};
use gx_view::derive::{Buffer, Source, ViewId};

use super::{Exec, ExecError, LEFT_AT, Routine, SEAT_LIMIT, live, seats};

impl Exec<'_> {
    /// Context slot `c`.
    pub(super) fn ctx_of(&self, c: Ctx) -> u32 {
        self.ctx.slots.get(c as usize).copied().unwrap_or(0)
    }

    /// The filter a `filter` operand names in the routine's constant pool.
    fn filter_at(
        routine: &Routine<'_>,
        a: Arg,
        pc: u16,
        op: Opcode,
    ) -> Result<pf::Filter, ExecError> {
        let k = usize::from(Self::imm(a));
        routine
            .consts
            .get(k..)
            .and_then(pf::Filter::decode)
            .ok_or(ExecError::Operand { pc, op })
    }

    /// The first slot from `from` whose object passes `f` for the
    /// ability's controller, as an ObjRef.
    fn first_match<G: EmitStore + Source + ?Sized>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        f: &pf::Filter,
        from: usize,
    ) -> Option<u32>
    where
        G::Derived: Buffer,
    {
        let _ = self.work.derive.pull(&*g, d, ViewId::Chars);
        let source = self.ctx_of(Ctx::Source);
        let cx = FilterCx {
            controller: self.ctx_of(Ctx::Controller) as u8,
            source,
            attached: if f.reads_attached() {
                crate::trigger::attached_of(g.regions().slots, source)
            } else {
                0
            },
        };
        let prog = self.work.derive.prog;
        let v = d.view();
        let r = g.regions();
        let free = zone::NONE;
        for (si, s) in r.slots.iter().enumerate().skip(from) {
            if s.zone == free || s.status & status::PHASED_OUT != 0 {
                continue;
            }
            let Some(e) = gx_view::chars::get(&v, si) else {
                continue;
            };
            let o = ObjRef {
                slot: si as u16,
                incarnation: s.incarnation,
            }
            .to_u32();
            if pf::test(f, &gx_view::chars::candidate(prog, &e, o, f), &cx) {
                return Some(o);
            }
        }
        None
    }

    /// The first seat at or after turn-order position `k` from the active
    /// seat in seat set `set` (`gx_prog::filter::seats`).
    fn first_seat<G: EmitStore + ?Sized>(&self, g: &mut G, set: u16, k: usize) -> Option<u32> {
        let n = seats(g);
        let left = u32::from(g.regions().seat_fields.get(LEFT_AT).copied().unwrap_or(0));
        let active = self.ctx_of(Ctx::Active) as usize;
        let me = self.ctx_of(Ctx::Controller) as usize;
        (k..n)
            .map(|i| (active + i) % n.max(1))
            .find(|&s| left & (1 << s) == 0 && (set == seat_set::ALL || s != me))
            .map(|s| s as u32)
    }

    /// Runs `FOR_EACH_OBJ`, `FOR_EACH_SEAT`, `COUNT` or `GET`.
    pub(super) fn each_step<G: EmitStore + Source>(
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
        match op {
            Opcode::ForEachObj => {
                let f = Self::filter_at(routine, b, pc, op)?;
                match self.first_match(g, d, &f, 0) {
                    Some(o) => self.set(a, o),
                    None => self.pc = Self::imm(c),
                }
            }
            Opcode::ForEachSeat => match self.first_seat(g, Self::imm(b), 0) {
                Some(s) => self.set(a, s),
                None => self.pc = Self::imm(c),
            },
            Opcode::Count => {
                let f = Self::filter_at(routine, b, pc, op)?;
                let (mut n, mut from) = (0u32, 0usize);
                while let Some(o) = self.first_match(g, d, &f, from) {
                    n += 1;
                    from = usize::from(ObjRef::from_u32(o).slot) + 1;
                }
                self.set(a, n);
            }
            Opcode::Get => {
                let Some(v) = self.val(routine, b, pc, op)? else {
                    if let Arg::Reg(r) = a {
                        self.regs.dead |= 1 << r;
                    }
                    return Ok(());
                };
                match self.get(g, d, v, Self::imm(c) as u8) {
                    Some(x) => self.set(a, x),
                    // CR 608.2b: an object that is gone leaves the register dead.
                    None => {
                        if let Arg::Reg(r) = a {
                            self.regs.dead |= 1 << r;
                        }
                    }
                }
            }
            other => return Err(ExecError::Unsupported(other)),
        }
        Ok(())
    }

    /// `GET` of `LIFE` (CR 119.1): the life total of seat `v`; 0 for a seat
    /// that has left the game (CR 800.4a); no value for a non-seat.
    fn life_of<G: EmitStore + ?Sized>(g: &mut G, v: u32) -> Option<u32> {
        let s = usize::try_from(v).ok().filter(|&s| s < seats(g))?;
        let left = u32::from(g.regions().seat_fields.get(LEFT_AT).copied().unwrap_or(0));
        if left & (1 << s) != 0 {
            return Some(0);
        }
        g.regions().seats.get(s).map(|x| x.life as u32)
    }

    /// `GET`: property `p` of the object `v` names.
    fn get<G: EmitStore + Source + ?Sized>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        v: u32,
        p: u8,
    ) -> Option<u32>
    where
        G::Derived: Buffer,
    {
        if p == prop::LIFE {
            return Self::life_of(g, v);
        }
        let Some(si) = live(g, v) else {
            // CR 113.7a, 608.2h: a departed ability source reads its held LKI.
            let e = crate::act::held_source_lki(g, v)?;
            return match p {
                prop::CONTROLLER => Some(u32::from(e.controller())),
                prop::POWER => Some(e.power as i32 as u32),
                prop::TOUGHNESS => Some(e.toughness as i32 as u32),
                prop::MANA_VALUE => Some(u32::from(e.mana_value)),
                _ => None,
            };
        };
        if p == prop::OWNER {
            return g.regions().slots.get(si).map(|s| u32::from(s.owner()));
        }
        // CR 301.5, 303.4: live attachment link only, no LKI fallback.
        if p == prop::ATTACHED {
            let r = g.regions();
            let host = r.slots.get(si)?.attached;
            return (host != 0
                && gx_state::store::resolve(r.slots, ObjRef::from_u32(host)).is_some())
            .then_some(host);
        }
        if matches!(p, prop::KICKS | prop::KICK_0 | prop::KICK_1) {
            let sl = g.regions().slots.get(si)?;
            let f = if sl.stack_source == 0 {
                sl.cast_flags & gx_prog::casting::kick::MASK
            } else {
                0
            };
            return Some(match p {
                prop::KICKS => u32::from(gx_prog::casting::kick::total(f)),
                prop::KICK_0 => u32::from(f & 1),
                prop::KICK_1 => u32::from((f >> 1) & 1),
                _ => 0,
            });
        }
        let _ = self.work.derive.pull(&*g, d, ViewId::Chars);
        let e = gx_view::chars::get(&d.view(), si);
        match p {
            prop::CONTROLLER => Some(match e {
                Some(e) => u32::from(e.controller()),
                None => u32::from(g.regions().slots.get(si)?.controller()),
            }),
            prop::POWER => e.map(|e| e.power as i32 as u32),
            prop::TOUGHNESS => e.map(|e| e.toughness as i32 as u32),
            prop::MANA_VALUE => e.map(|e| u32::from(e.mana_value)),
            _ => None,
        }
    }

    /// `NEXT` over a `FOR_EACH_OBJ` or `FOR_EACH_SEAT` head `h` at `head`:
    /// the next member after the loop register's, back to the op after the
    /// head; past the last it falls through.
    pub(super) fn next_each<G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        routine: &Routine<'_>,
        h: &Instr,
        head: u16,
        pc: u16,
    ) -> Result<(), ExecError>
    where
        G::Derived: Buffer,
    {
        let [dst, b, _] = h.args;
        let cur = self.val(routine, dst, pc, Opcode::Next)?;
        let next = if h.op == Opcode::ForEachObj {
            let f = Self::filter_at(routine, b, pc, Opcode::Next)?;
            let from = match cur {
                Some(v) if v >= SEAT_LIMIT => usize::from(ObjRef::from_u32(v).slot) + 1,
                _ => usize::MAX,
            };
            self.first_match(g, d, &f, from)
        } else {
            let n = seats(g).max(1);
            let active = self.ctx_of(Ctx::Active) as usize;
            let k = match cur {
                Some(s) if (s as usize) < n => (s as usize + n - active % n) % n + 1,
                _ => n,
            };
            self.first_seat(g, Self::imm(b), k)
        };
        if let Some(x) = next {
            self.set(dst, x);
            self.pc = head.wrapping_add(1);
        }
        Ok(())
    }
}
