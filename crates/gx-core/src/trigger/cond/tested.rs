//! `gx-core::trigger::cond::tested`: the general intervening "if" (CR 603.4,
//! [`cond::TESTED`](gx_prog::spell::cond::TESTED)): the row runs the ops its own routine
//! starts with, the condition the ability asks again as it resolves, on the state right
//! after the event. It writes nothing.
//!
//! The ops are the ones [`tested::runs`] lists; the compiler refuses a condition with any
//! other. An op of no value leaves its register dead, and a condition of no value does not
//! hold (CR 608.2b), as in `crate::exec`.
//!
//! Cost: only a trigger with such a row pays, when its event occurred: one pass over the
//! slots for each count or loop over objects.
//!
//! Design: [08-triggers.md](../../../../../docs/hld/08-triggers.md).

use gx_prog::filter::{
    Filter, FilterCx, NO_CHOSEN_COLOUR, NO_CHOSEN_PLAYER, NO_CHOSEN_QUALITY, NO_DEFENDING, prop,
};
use gx_prog::op::{Arg, Ctx, Instr, Opcode, REGS};
use gx_prog::spell::{Cond, Spell, tested};
use gx_state::event::{EmitStore, Event};
use gx_state::store::ObjRef;
use gx_view::chars;
use gx_view::derive::{Buffer, Program, Source, View};

use crate::exec::{Exec, SEAT_LIMIT, arith, each, party_size, tally};

/// The most ops one test runs: a loop over every slot of a full table, with room.
const BUDGET: usize = 16_384;
/// The slots a loop over objects remembers, in words: every slot of the largest store.
const WORDS: usize = gx_state::store::n8::S / 64;

/// One test as it runs.
struct Run<'a, 'v> {
    v: &'a View<'v>,
    prog: &'a dyn Program,
    effect: &'a Spell<'a>,
    ctl: u8,
    source: u32,
    /// The player the event names, "that player" (CR 603.2).
    player: Option<u32>,
    /// The event, `None` for a state trigger's state (CR 603.8).
    ev: Option<&'a Event>,
    regs: [Option<u32>; REGS as usize],
    /// The objects of the running loop, by slot: found once, as it starts.
    members: [u64; WORDS],
}

/// Whether the condition the routine of `effect` starts with holds for its ability,
/// controlled by `ctl`, whose source is `source`, right after event `ev`, an attack on the player
/// `attacked` when the row names that player; of a state trigger, with no event, now (CR 603.8).
#[cold]
#[inline(never)]
pub(in crate::trigger) fn holds<G: EmitStore + Source + ?Sized, D: Buffer + ?Sized>(
    (g, d, prog): (&mut G, &D, &dyn Program),
    effect: &Spell<'_>,
    c: &Cond,
    (ctl, source): (u8, u32),
    (ev, attacked): (Option<&Event>, Option<u8>),
) -> bool {
    let v = &d.view();
    let player = attacked.or_else(|| super::event_seat(g, v, ev));
    let mut run = Run {
        v,
        player: player.map(u32::from),
        prog,
        effect,
        ctl,
        source,
        ev,
        regs: [None; REGS as usize],
        members: [0; WORDS],
    };
    let (mut pc, end) = tested::ops_of(c.value);
    for _ in 0..BUDGET {
        if pc == end {
            return true;
        }
        let op = run.effect.ops.get(usize::from(pc)).copied();
        let Some(i) = op
            .and_then(|op| Instr::decode(op).ok())
            .filter(tested::runs)
        else {
            return false;
        };
        if i.op == Opcode::Ret {
            return false;
        }
        let Some(next) = run.step(g, &i, pc) else {
            return false;
        };
        pc = next;
    }
    false
}

impl Run<'_, '_> {
    /// The value of operand `a`; `None` when it has none.
    fn val<G: EmitStore + ?Sized>(&self, g: &mut G, a: Arg) -> Option<u32> {
        match a {
            Arg::Reg(r) => self.regs.get(usize::from(r)).copied().flatten(),
            Arg::Imm(n) => Some(u32::from(n)),
            Arg::Const(k) => self.effect.consts.get(usize::from(k)).copied(),
            Arg::Ctx(Ctx::Controller) => Some(u32::from(self.ctl)),
            Arg::Ctx(Ctx::Active) => Some(u32::from(g.regions().turn_plan.active)),
            Arg::Ctx(Ctx::EventA) => self.player,
            _ => None,
        }
    }

    fn set(&mut self, a: Arg, x: Option<u32>) {
        if let Arg::Reg(r) = a
            && let Some(cell) = self.regs.get_mut(usize::from(r))
        {
            *cell = x;
        }
    }

    /// Runs op `i` at `pc`; the op after it, or `None` for a routine that is not well formed.
    fn step<G: EmitStore + Source + ?Sized>(
        &mut self,
        g: &mut G,
        i: &Instr,
        pc: u16,
    ) -> Option<u16> {
        let [a, b, c] = i.args;
        let next = pc + 1;
        match i.op {
            Opcode::Load => {
                let x = self.val(g, b);
                self.set(a, x);
            }
            Opcode::Jump => return imm(a),
            Opcode::JumpIf | Opcode::JumpIfNot => {
                // CR 608.2b: a test of no value takes neither jump.
                let taken = (self.val(g, a)).is_some_and(|x| (x != 0) == (i.op == Opcode::JumpIf));
                return if taken { imm(b) } else { Some(next) };
            }
            Opcode::Count => {
                let f = self.filter(b)?;
                let cx = super::context(g, self.v, &f, (self.ctl, self.source), self.ev);
                let n = super::tally(g, self.v, self.prog, &f, &cx, None);
                self.set(a, (!unchosen(&f, &cx)).then_some(n as u32));
            }
            Opcode::Test => {
                let f = self.filter(b)?;
                let cx = super::context(g, self.v, &f, (self.ctl, self.source), self.ev);
                let of = (self.source, &f, &cx);
                let yes = super::obj_matches((&mut *g, self.v, self.prog), of, true);
                self.set(a, Some(u32::from(yes)));
            }
            Opcode::CountCounters => {
                let here =
                    gx_state::store::resolve(g.regions().slots, ObjRef::from_u32(self.source));
                let kind = imm(c)? as u8;
                let n = here.map(|si| crate::exec::counters::counters_on(g, usize::from(si), kind));
                // Engine point (CR 122.1): wrong, a count is read as one byte.
                let n = match gx_state::mutant::on("tested-counters-are-a-byte") {
                    true => n.map(|n| n & 0xFF),
                    false => n,
                };
                self.set(a, n);
            }
            Opcode::ForEachObj => {
                self.find(g, b)?;
                let first = self.member(g, 0);
                return self.enter(a, first, next, imm(c)?);
            }
            Opcode::ForEachSeat => {
                let first = self.seat(g, imm(b)?, 0);
                return self.enter(a, first, next, imm(c)?);
            }
            Opcode::Next => return self.again(g, imm(a)?, next),
            // CR 508.5: `tested::runs` lets no other property of the source be read.
            Opcode::Get if b == Arg::Ctx(Ctx::Source) => {
                // Engine point (CR 508.5): wrong, the ability's controller is asked.
                let s = match gx_state::mutant::on("tested-defender-is-the-controller") {
                    true => self.ctl,
                    false => crate::control::combat::defended::defending_of_source(g, self.source),
                };
                self.set(a, (s != NO_DEFENDING).then_some(u32::from(s)));
            }
            Opcode::Get => {
                let v = self.val(g, b);
                let x = v.and_then(|v| self.get(g, v, imm(c)?));
                self.set(a, x);
            }
            Opcode::GetTally => {
                let id = imm(c)?;
                let s = self
                    .val(g, b)
                    .filter(|&s| (s as usize) < crate::exec::seats(g));
                let n =
                    s.and_then(|s| tally::read_for(g, self.prog, (s as usize, id), self.source));
                self.set(a, n);
            }
            op => {
                let (x, y) = (self.val(g, b), self.val(g, c));
                self.set(a, x.zip(y).and_then(|(x, y)| arith::simple(op, x, y)));
            }
        }
        Some(next)
    }

    /// The op a loop goes to with `found` for its register `a`: its first, or past it.
    fn enter(&mut self, a: Arg, found: Option<u32>, body: u16, past: u16) -> Option<u16> {
        if found.is_some() {
            self.set(a, found);
        }
        Some(if found.is_some() { body } else { past })
    }

    /// `NEXT` of the loop whose head is op `head`.
    fn again<G: EmitStore + ?Sized>(&mut self, g: &mut G, head: u16, past: u16) -> Option<u16> {
        let h = Instr::decode(*self.effect.ops.get(usize::from(head))?).ok()?;
        let cur = self.val(g, h.args[0]);
        let found = match h.op {
            Opcode::ForEachObj => {
                let from = usize::from(ObjRef::from_u32(cur?).slot) + 1;
                self.member(g, from)
            }
            _ => {
                let active = usize::from(g.regions().turn_plan.active);
                let k = each::place_after(g, active, cur);
                self.seat(g, imm(h.args[1])?, k)
            }
        };
        self.enter(h.args[0], found, head + 1, past)
    }

    /// The first seat of set `set` at or after place `k` of the turn order (CR 101.4).
    fn seat<G: EmitStore + ?Sized>(&self, g: &mut G, set: u16, k: usize) -> Option<u32> {
        let active = usize::from(g.regions().turn_plan.active);
        each::seat_from(g, (active, usize::from(self.ctl)), set, k)
    }

    /// The filter whose words operand `a` names.
    fn filter(&self, a: Arg) -> Option<Filter> {
        Filter::decode(self.effect.consts.get(usize::from(imm(a)?)..)?)
    }

    /// Finds the objects the filter at `a` passes, for the loop that starts here.
    fn find<G: EmitStore + ?Sized>(&mut self, g: &mut G, a: Arg) -> Option<()> {
        let f = self.filter(a)?;
        let mut found = [0; WORDS];
        // CR 603.2, 601.2i: the spell whose cast the event is, now on the stack.
        if f.is_event_group() {
            let si = ObjRef::from_u32(crate::trigger::subject::subject_of(g, self.ev?, false)).slot;
            *found.get_mut(usize::from(si) / 64)? = 1 << (si % 64);
            self.members = found;
            return Some(());
        }
        let cx = super::context(g, self.v, &f, (self.ctl, self.source), self.ev);
        super::each_passing(g, self.v, self.prog, &f, &cx, |si, _| {
            if let Some(w) = found.get_mut(si / 64) {
                *w |= 1 << (si % 64);
            }
        });
        self.members = found;
        Some(())
    }

    /// The first object of the running loop in slot `from` or after it.
    fn member<G: EmitStore + ?Sized>(&self, g: &mut G, from: usize) -> Option<u32> {
        let slots = g.regions().slots;
        let is = |si: usize| {
            self.members
                .get(si / 64)
                .is_some_and(|w| w >> (si % 64) & 1 != 0)
        };
        let si = (from..slots.len()).find(|&si| is(si))?;
        let incarnation = slots.get(si)?.incarnation;
        let o = ObjRef {
            slot: si as u16,
            incarnation,
        };
        Some(o.to_u32())
    }

    /// `GET` of property word `p` of the seat or object `x`.
    fn get<G: EmitStore + Source + ?Sized>(&self, g: &mut G, x: u32, p: u16) -> Option<u32> {
        let (mut id, arg) = (p as u8, (p >> 8) as u8);
        if let Some(n) = Exec::seat_prop(g, x, &mut id, arg) {
            return n;
        }
        if id == prop::PARTY {
            return party_size::of(g, self.prog, self.v, x);
        }
        if id == prop::RING_BEARER {
            return crate::control::combat::require::ring_bearer_of(g, self.v, self.prog, x);
        }
        if x < SEAT_LIMIT {
            return None;
        }
        let si = usize::from(gx_state::store::resolve(
            g.regions().slots,
            ObjRef::from_u32(x),
        )?);
        // CR 108.3: of an object in any zone.
        if id == prop::OWNER {
            return (g.regions().slots.get(si)).map(|s| u32::from(s.owner()));
        }
        let e = chars::get(self.v, si)?;
        // Engine point (CR 202.1, 105.2): wrong, the row asks the spell's colour, not its mana cost.
        if id == prop::PIPS && gx_state::mutant::on("mana-symbols-condition-asks-colour") {
            return Some(u32::from(arg & chars::colours(&e) != 0));
        }
        if id == prop::PIPS {
            return Some(chars::devotion::symbols(self.prog, &g.facts(), &e, si, arg));
        }
        each::number(&e, id)
    }
}

/// Whether `f` asks for what the source chose and it chose nothing, as a permanent that became a
/// copy of one that chooses (CR 607.5a): a count of that has no value, not none.
fn unchosen(f: &Filter, cx: &FilterCx) -> bool {
    // Engine point (CR 607.5a): an undefined choice is counted as a choice nothing passes.
    f.reads_chosen()
        && !gx_state::mutant::on("undefined-choice-counts-none")
        && cx.chosen_type == 0
        && cx.chosen_colour == NO_CHOSEN_COLOUR
        && cx.chosen_player == NO_CHOSEN_PLAYER
        && cx.chosen_card_type == NO_CHOSEN_QUALITY
        && cx.chosen_parity == NO_CHOSEN_QUALITY
        && cx.chosen_object.is_none()
}

/// An immediate operand.
const fn imm(a: Arg) -> Option<u16> {
    match a {
        Arg::Imm(n) => Some(n),
        _ => None,
    }
}
