//! `gx-compile::routine::m1p_reveal`: the M1P-3 lane's compile path: reveal
//! until a card passes a filter, the found card cast free or put into a zone,
//! the revealed rest to the graveyard or the bottom (CR 701.20a, 701.57a,
//! 601.2, 118.9).
//!
//! | IR | Ops | CR |
//! |---|---|---|
//! | `RevealUntilRest { player, filter, to, rest, None, 0 }` | [`look::until`](super::super::library::look)'s loop over `TAKE_TOP s0, <player>, rI`, with `SET_OP s1, s1, #0` first; the found card leaves `s1` and goes to `to` (`MOVE r, #1, #0` hand, `#3` graveyard, `PUT_ONTO_BATTLEFIELD` for you); the rest: `MOVE_SET s1, #1024, #0` (bottom, random) or `MOVE_SET s1, #3, #0` (graveyard) | 701.20a, 401.4 |
//! | `RevealUntilRest { to: graveyard, rest: Graveyard, .. }` | the found card stays in `s1`: the whole set, found card included, goes in one `MOVE_SET s1, #3, #0` | 701.20a |
//! | `RevealUntilRest { to: hand, cast_free: Some(v), .. }` | the found card: `MOVE r, #5, #0` (exile); `SET_ADD s0, r, #0` (the move left the old object, CR 400.7: `r` follows it to the new one); `CHOOSE_MAY rD, ctx.controller`; `JUMP_IF_NOT rD, #after`; `CAST s0, #CAST_FREE, #v` (its mana value at most `v`); after: `MOVE_SET s0, #1, #0` (the card not cast goes to the hand) | 701.57a, 118.9, 601.2 |
//!
//! The loop takes one card at a time at depth `rI` (`TAKE_TOP`'s one-card
//! flag), so `s0` holds only the card being tested: once it passes, `s0` is
//! the found card. A move takes the moved object out of every set (CR 400.7), so after the
//! exile move the new object (the register follows it) is added to `s0` again, and the cast
//! and the hand move read it there. `CAST` skips a card
//! over the cap or with no spell, which stays in `s0` and goes to the hand
//! (CR 701.57a).
//!
//! The player is `You` (`ctx.controller`) or a seat register (a for-each
//! player's bound seat): that seat's library is revealed from, and its
//! graveyard takes the cards (each goes to its owner's). Onto the battlefield
//! only for you (`engine:reveal until another battlefield`). The cast is
//! asked of the ability's controller. Refusals: `into` other than 0
//! (`engine:reveal until into`), `rest` top (`engine:reveal until rest top`),
//! a cast limit that is not a constant of 0 to 65535 (`engine:reveal until
//! cast limit`), a cast with `to` other than the hand (`engine:reveal until
//! cast destination`), and `look::guard`'s (a mana ability, a second library
//! set).
//!
//! Approximation: discover exiles every revealed card (CR 701.57a), and the
//! rest then go to the bottom in a random order; here only the found card
//! goes to exile, and the others go to the bottom straight from the library
//! (no reader of an object across that move). The follow-up brief queued for
//! it finishes the exile leg.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::super::library::look::{ALL, ONE_ROOT, guard, random_bottom};
use super::super::{Compiled, Text, filter_ref_regs, player};
use crate::effects::CAST_FREE;
use crate::filter::Refusal;
use gx_ir::effect::Destination;
use gx_ir::filter::PlayerRef;
use gx_ir::library::{Dest, Library, Rest};
use gx_ir::value::Value;

/// `MOVE`'s and `MOVE_SET`'s zone operand: the hand.
const HAND: u16 = 1;
/// The graveyard.
const GRAVEYARD: u16 = 3;
/// Exile.
const EXILE: u16 = 5;

/// Compiles a `Library::RevealUntilRest` (CR 701.20a, 701.57a).
pub(crate) fn until_rest(x: &Library, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    let Library::RevealUntilRest {
        player: who,
        filter,
        to,
        rest,
        cast_free,
        into,
    } = x
    else {
        return Err("compile:reveal until rest".into());
    };
    if *into != 0 {
        return Err("engine:reveal until into".into());
    }
    if *rest == Rest::Top {
        return Err("engine:reveal until rest top".into());
    }
    let cap = match cast_free {
        None => None,
        Some(Value::Fixed(v)) if (0..=0xffff).contains(v) => Some(*v),
        Some(_) => return Err("engine:reveal until cast limit".into()),
    };
    if cap.is_some() && *to != Dest::Zone(Destination::Hand) {
        return Err("engine:reveal until cast destination".into());
    }
    if *to == Dest::Battlefield && *who != PlayerRef::You {
        return Err("engine:reveal until another battlefield".into());
    }
    let put = match to {
        Dest::Battlefield => "PUT_ONTO_BATTLEFIELD {o}, ctx.controller, #0".to_owned(),
        Dest::Zone(Destination::Hand) => format!("MOVE {{o}}, #{HAND}, #0"),
        Dest::Zone(Destination::Graveyard) => format!("MOVE {{o}}, #{GRAVEYARD}, #0"),
        Dest::Zone(_) => return Err("engine:put zone".into()),
    };
    // The checks every look makes; the library's owner is read below.
    guard(&PlayerRef::You, c, t)?;
    let seat = player(who, t)?;
    // CR 401.4: the random bottom leaves `s1`'s bits as they were, so a second
    // run of this routine in the same frame starts from an empty set here.
    t.lines.push("SET_OP s1, s1, #0".into());
    let f = filter_ref_regs(c, filter, t)?;
    c.library = true;
    let (i, o, yes) = (t.reg()?, t.reg()?, t.reg()?);
    t.lines.push(format!("LOAD r{i}, #{ONE_ROOT}"));
    t.lines.push(format!("MUL r{i}, r{i}, #{ONE_ROOT}"));
    let again = t.pc();
    t.lines.push(format!("ADD r{i}, r{i}, #1"));
    t.lines.push(format!("TAKE_TOP s0, {seat}, r{i}"));
    let head = t.pc();
    t.lines.push(String::new());
    t.lines.push(format!("REVEAL r{o}, #{ALL}"));
    t.lines.push(format!("SET_ADD s1, r{o}, #0"));
    t.lines.push(format!("TEST r{yes}, {f}, r{o}"));
    t.lines.push(format!("JUMP_IF_NOT r{yes}, #{again}"));
    // The found card goes with the rest when both go to the graveyard.
    let whole = *to == Dest::Zone(Destination::Graveyard) && *rest == Rest::Graveyard;
    if !whole {
        t.lines.push(format!("SET_ADD s1, r{o}, #1"));
    }
    match cap {
        None if whole => {}
        None => t.lines.push(put.replace("{o}", &format!("r{o}"))),
        Some(v) => {
            // CR 701.57a: exiled, then cast free when its mana value is at
            // most `v`; not cast, it goes to the hand.
            let d = t.reg()?;
            t.lines.push(format!("MOVE r{o}, #{EXILE}, #0"));
            t.lines.push(format!("SET_ADD s0, r{o}, #0"));
            t.lines.push(format!("CHOOSE_MAY r{d}, ctx.controller"));
            let skip = t.pc();
            t.lines.push(String::new());
            t.lines.push(format!("CAST s0, #{CAST_FREE}, #{v}"));
            let after = t.pc();
            if let Some(l) = t.lines.get_mut(skip) {
                *l = format!("JUMP_IF_NOT r{d}, #{after}");
            }
            t.lines.push(format!("MOVE_SET s0, #{HAND}, #0"));
        }
    }
    let end = t.pc();
    if let Some(l) = t.lines.get_mut(head) {
        *l = format!("FOR_EACH_IN r{o}, s0, #{end}");
    }
    match rest {
        Rest::Bottom => random_bottom(t),
        Rest::Graveyard => t.lines.push(format!("MOVE_SET s1, #{GRAVEYARD}, #0")),
        Rest::Top => {}
    }
    Ok(())
}
