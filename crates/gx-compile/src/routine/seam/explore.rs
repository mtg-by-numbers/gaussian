//! `gx-compile::routine::seam::explore`: the compiled explore routine (CR
//! 701.44a, 701.44b, 701.44c).
//!
//! | IR | Ops | CR |
//! |---|---|---|
//! | `Effect::Explore(o)`, `o` the source or a target | `GET rW, o, #CONTROLLER`; `TAKE_TOP s0, rW, #1`; `FOR_EACH_IN rC, s0, #none`; `REVEAL rC, #ALL`; `TEST rY, #land, rC`; `JUMP_IF_NOT rY, #nonland`; `MOVE rC, #HAND, #0`; `ADD rW, rW, #256`; `JUMP #end`; nonland: `ADD_COUNTERS o, #PLUS_ONE, #1`; `CHOOSE_MAY rY, rW`; `ADD rW, rW, #512`; `JUMP_IF_NOT rY, #end`; `MOVE rC, #GRAVEYARD, #0`; `JUMP #end`; none: `ADD_COUNTERS o, #PLUS_ONE, #1`; end: `DESIGNATE o, #DESIGNATE_EXPLORED, rW` | 701.44a, 701.44b, 701.44c |
//! | `Effect::Explore(EventSubject)`, in a trigger body | the same, inside `routine::evmember`'s loop, the member as `o` | 603.2, 608.2h |
//! | any other object | refused by [`super::super::guards::resolve_obj`]'s name | |
//!
//! The exploring permanent's controller reveals, takes the land and decides
//! whether the nonland card goes to the graveyard (CR 701.44a). `GET` reads
//! a permanent that has left the battlefield as it last existed, so a gone
//! permanent's last controller still reveals and decides (CR 701.44c); the
//! counter on a gone object does nothing (CR 608.2b). An empty library
//! reveals nothing, which is not a land: the permanent gets its counter.
//! The loop's body leaves by a jump, so the routine goes on after it. Every
//! path ends on the `DESIGNATE` that says the permanent explored (CR 701.44b).
//!
//! Refusals: `look::guard`'s (a mana ability, a second library set in the
//! body), `compile:registers`.

use super::super::library::look::{guard, reveal_mask};
use super::super::{Compiled, Text, counter::PLUS_ONE, filter_ref, guards::resolve_obj};
use crate::filter::Refusal;
use gx_ir::filter::{CardType, Filter, ObjRef, PlayerRef};
use gx_prog::filter::prop;

/// `MOVE`'s zone operand: the owner's hand.
const HAND: u16 = 1;
/// `MOVE`'s zone operand: the owner's graveyard.
const GRAVEYARD: u16 = 3;

/// Compiles `Effect::Explore(o)` into `t`.
pub(in crate::routine) fn line(
    o: ObjRef,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    guard(&PlayerRef::You, c, t)?;
    // CR 603.2, 608.2h: "that creature explores" is the event's object.
    if o == ObjRef::EventSubject {
        return super::super::evmember::each(c, t, |c, t, o| explore(o, c, t));
    }
    let o = resolve_obj(o, t)?;
    explore(&o, c, t)
}

/// The front end asks for the same numbers (`gx_ir::effect`).
const _: () = {
    use gx_ir::effect as acts;
    use gx_prog::enter::{EXPLORED_LAND, EXPLORED_NONLAND};
    assert!(acts::EXPLORED_LAND as u32 == EXPLORED_LAND);
    assert!(acts::EXPLORED_NONLAND as u32 == EXPLORED_NONLAND);
};

/// The seat in `w` also says that a land card was revealed, or another card (CR 701.44a): what the explore's event
/// tells its hearers (`gx_prog::enter::DESIGNATE_EXPLORED`).
fn shown(w: u8, land: bool, t: &mut Text<'_>) {
    use gx_prog::enter::{EXPLORED_LAND, EXPLORED_NONLAND};
    // Scoped wrong compile (CR 701.44a): every card revealed is a land card.
    let land = land || crate::toggle::on("explored-card-is-a-land");
    let card = if land {
        EXPLORED_LAND
    } else {
        EXPLORED_NONLAND
    };
    t.lines.push(format!("ADD r{w}, r{w}, #{}", card << 8));
}

/// The explore of the permanent the operand `o` names.
fn explore(o: &str, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    let land = filter_ref(c, &Filter::Type(CardType::Land), t)?;
    c.library = true;
    let (w, card, yes) = (t.reg()?, t.reg()?, t.reg()?);
    let gate = super::super::about_to(o, (gx_prog::repl::qual::EXPLORES, "#1"), yes, t);
    t.lines
        .push(format!("GET r{w}, {o}, #{}", prop::CONTROLLER));
    t.lines.push(format!("TAKE_TOP s0, r{w}, #1"));
    let head = t.lines.len();
    t.lines.push(String::new());
    t.lines.push(format!("REVEAL r{card}, #{}", reveal_mask()));
    t.lines.push(format!("TEST r{yes}, {land}, r{card}"));
    let to_nonland = t.lines.len();
    t.lines.push(String::new());
    // Scoped wrong compile (CR 701.44a): a land is put into the hand and the
    // permanent gets a counter anyway.
    if crate::toggle::on("explore-land-gets-counter") {
        t.lines.push(format!("ADD_COUNTERS {o}, #{PLUS_ONE}, #1"));
    }
    t.lines.push(format!(
        "MOVE r{card}, #{HAND}, #{}",
        gx_prog::op::SHOWN_MOVE
    ));
    shown(w, true, t);
    let mut ends = vec![t.lines.len()];
    t.lines.push(String::new());
    let nonland = t.lines.len();
    t.lines.push(format!("ADD_COUNTERS {o}, #{PLUS_ONE}, #1"));
    t.lines.push(format!("CHOOSE_MAY r{yes}, r{w}"));
    shown(w, false, t);
    ends.push(t.lines.len());
    t.lines.push(String::new());
    // Scoped wrong compile (CR 701.44a): the "yes" puts nothing anywhere.
    if !crate::toggle::on("explore-never-bins") {
        t.lines.push(format!("MOVE r{card}, #{GRAVEYARD}, #0"));
    }
    ends.push(t.lines.len());
    t.lines.push(String::new());
    let none = t.lines.len();
    t.lines.push(format!("ADD_COUNTERS {o}, #{PLUS_ONE}, #1"));
    let end = t.lines.len();
    // CR 701.44b: every path ends here, so the permanent has explored whatever
    // the reveal found. Scoped wrong compile: no explore event.
    if !crate::toggle::on("explore-not-heard") {
        let id = gx_prog::enter::DESIGNATE_EXPLORED;
        t.lines.push(format!("DESIGNATE {o}, #{id}, r{w}"));
    }
    super::super::land_gate(gate, t);
    if let Some(l) = t.lines.get_mut(head) {
        *l = format!("FOR_EACH_IN r{card}, s0, #{none}");
    }
    if let Some(l) = t.lines.get_mut(to_nonland) {
        *l = format!("JUMP_IF_NOT r{yes}, #{nonland}");
    }
    for (k, at) in ends.into_iter().enumerate() {
        let op = if k == 1 {
            format!("JUMP_IF_NOT r{yes}, #{end}")
        } else {
            format!("JUMP #{end}")
        };
        if let Some(l) = t.lines.get_mut(at) {
            *l = op;
        }
    }
    Ok(())
}
