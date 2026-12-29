//! `gx-core::exec::attraction`: open an Attraction (CR 701.51), and the visit of the Attractions a roll lights up
//! (CR 701.52a, 702.159a).
//!
//! - `OPEN_ATTRACTION rD, seat`: `rD` is the top card of the seat's Attraction deck, dead when there is none. The
//!   `PUT_ONTO_BATTLEFIELD` after it opens the card, and the record of it (`DESIGNATE rD, DESIGNATE_ACT, OPENED`)
//!   is written only when the card is a permanent then (CR 701.51c).
//! - `DESIGNATE seat, DESIGNATE_ACT, ROLLED_TO_VISIT` with the result: [`visits`], which the turn-based action
//!   writes too (`control::step::attraction`; CR 703.4g).
//!
//! Design: [15-everything-in.md](../../../../docs/hld/15-everything-in.md), the Attractions row.
//!
//! Cost: only a routine that names the op, or a roll to visit, pays: one pass over the battlefield.

use crate::marks::done;
use gx_prog::op::Ctx;
use gx_prog::spell::tally::edge;
use gx_state::event::emit::act_kind;
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::store::ObjRef;
use gx_state::zone::{self, status};
use gx_view::derive::{Buffer, Program, Source};
use gx_view::{attraction, chars};

use super::route::At;
use super::{Exec, ExecError};

/// The slot and the reference of the phased-in Attraction at place `i` of the battlefield that `seat` controls; the
/// caller pulled `chars`. `Err` past the last permanent, `Ok(None)` for any other permanent.
fn mine<G: EmitStore + Source + ?Sized>(
    g: &mut G,
    d: &G::Derived,
    prog: &dyn Program,
    (seat, i): (u8, usize),
) -> Result<Option<usize>, ()>
where
    G::Derived: Buffer,
{
    let r = g.regions();
    let on = zone::segment(r.order, r.zones, r.index, zone::battlefield(r.n));
    let si = usize::from(*on.get(i).ok_or(())?);
    let out = (r.slots.get(si)).is_none_or(|s| s.status & status::PHASED_OUT != 0);
    let v = d.view();
    let is = |e: &gx_state::store::d06_layers::ChEntry| {
        // Engine point (CR 701.52a): wrong, another player's Attractions are visited too.
        let whose = e.controller() == seat || gx_state::mutant::on("visits-every-players");
        whose && chars::has_subtype(prog, e, prog.attraction_subtype())
    };
    Ok((!out && chars::get(&v, si).as_ref().is_some_and(is)).then_some(si))
}

/// Whether `seat` controls an Attraction (CR 703.4g); the caller pulled `chars`.
pub(crate) fn controls<G: EmitStore + Source + ?Sized>(
    g: &mut G,
    d: &G::Derived,
    prog: &dyn Program,
    seat: u8,
) -> bool
where
    G::Derived: Buffer,
{
    (0..)
        .map_while(|i| mine(g, d, prog, (seat, i)).ok())
        .any(|x| x.is_some())
}

/// What a roll to visit with `result` is, by `seat` (CR 701.52a): the act of the player, and one for each Attraction
/// they control with that number lit up, each given to `put` for one batch. The caller pulled `chars`.
pub(crate) fn visits<G: EmitStore + Source + ?Sized, E>(
    g: &mut G,
    d: &G::Derived,
    prog: &dyn Program,
    (seat, result): (u8, u32),
    put: &mut dyn FnMut(Event) -> Result<(), E>,
) -> Result<(), E>
where
    G::Derived: Buffer,
{
    let act = |kind, a| {
        Event::new(K::Act, 0)
            .with_cause(kind)
            .with_seat(seat)
            .with_a(a)
            .with_b(result)
    };
    let counted = (prog.history_watches().iter()).any(|w| w.edge == edge::VISITED);
    put(act(act_kind::ROLLED_TO_VISIT, 0))?;
    let mut i = 0;
    while let Ok(at) = mine(g, d, prog, (seat, i)) {
        i += 1;
        let Some((si, slot)) = at.and_then(|si| Some((si, *g.regions().slots.get(si)?))) else {
            continue;
        };
        let lights = attraction::lights(prog, &d.view(), &slot, si);
        let lit = (1..=8).contains(&result) && lights >> (result - 1) & 1 != 0;
        // Engine point (CR 702.159a): wrong, a number that is not lit up counts.
        if lit || gx_state::mutant::on("visits-an-unlit-number") {
            let it = ObjRef {
                slot: si as u16,
                incarnation: slot.incarnation,
            };
            let it = it.to_u32();
            let noted = counted.then(|| done::add(g, it, done::VISITED));
            // Engine point (CR 701.52a): wrong, an Attraction visited twice counts as two.
            let again = noted == Some(None) && !gx_state::mutant::on("visited-twice-counts-twice");
            put(act(act_kind::VISITED, it).with_c(u32::from(again)))?;
            if let Some(Some(note)) = noted {
                put(note)?;
            }
        }
    }
    Ok(())
}

impl Exec<'_> {
    /// `OPEN_ATTRACTION` (module doc).
    pub(super) fn open_attraction_step<G: EmitStore + ?Sized>(
        &mut self,
        g: &mut G,
        at: &At<'_, '_>,
    ) -> Result<(), ExecError> {
        let (op, pc) = (at.ins.op, at.pc);
        let [dst, who, _] = at.ins.args;
        let Some(who) = self.val(at.routine, who, pc, op)? else {
            self.kill(dst);
            return Ok(());
        };
        let s = Self::seat(g, who, pc, op)?;
        let r = g.regions();
        let deck = zone::segment(r.order, r.zones, r.index, zone::attraction_deck(s.into()));
        // Engine point (CR 701.51b): wrong, the bottom card is opened.
        let card = if gx_state::mutant::on("opens-the-bottom-attraction") {
            deck.last()
        } else {
            deck.first()
        };
        match card.and_then(|&slot| Some((slot, r.slots.get(usize::from(slot))?.incarnation))) {
            Some((slot, incarnation)) => self.set(dst, ObjRef { slot, incarnation }.to_u32()),
            None => self.kill(dst),
        }
        Ok(())
    }

    /// The seat's roll to visit, with its result (CR 701.52a), staged in one batch ([`visits`]).
    pub(super) fn roll_to_visit<G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        (seat, result, pc): (u8, u32, u16),
    ) -> Result<(), ExecError>
    where
        G::Derived: Buffer,
    {
        self.pull_chars(g, d, pc)?;
        let prog = self.work.derive.prog;
        visits(g, d, prog, (seat, result), &mut |ev| self.stage(ev, pc))
    }

    /// The record that the permanent `obj` was opened (CR 701.51c): nothing for a card that did not arrive on the
    /// battlefield, nor in a program that hears none.
    pub(super) fn opened<G: EmitStore + ?Sized>(
        &mut self,
        g: &mut G,
        obj: u32,
        pc: u16,
    ) -> Result<(), ExecError> {
        if !crate::act::acts_on::heard(self.work.derive.prog) {
            return Ok(());
        }
        let r = g.regions();
        let bf = zone::battlefield(r.n);
        let there = gx_state::store::resolve(r.slots, ObjRef::from_u32(obj))
            .and_then(|si| r.slots.get(usize::from(si)))
            .filter(|s| s.zone == bf);
        // Engine point (CR 701.51c): wrong, an Attraction that went elsewhere was opened too.
        let seat = match there {
            Some(s) => s.controller(),
            None if gx_state::mutant::on("opened-though-it-never-entered") => {
                self.ctx_of(Ctx::Controller) as u8
            }
            None => return Ok(()),
        };
        let ev = Event::new(K::Act, 0)
            .with_cause(act_kind::OPENED)
            .with_seat(seat)
            .with_a(obj);
        self.stage(ev, pc)
    }
}
