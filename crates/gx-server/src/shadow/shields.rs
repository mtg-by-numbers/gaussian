//! The prevention shields our own agent chose this turn (CR 611.2a, 615.1).
//!
//! The wire lists no shield, so a staged board would forget one the moment its
//! spell resolves, and the search would cast the same protection again. The
//! session keeps what our own answer to "choose a colour" said (the turn, the
//! card, the colour); while the turn is the same, the stager adds the body row
//! the engine's own resolution leaves: the card's own created definition whose
//! source clause is that colour. An opponent's shield stays unknown.
//! Design: [28-rl-interface-spec.md](../../../../docs/hld/28-rl-interface-spec.md).

use gx_state::event::emit::{SHIELD_WORDS, emit, shield_flag, shield_to_words};
use gx_state::event::{Event, EventKind};
use gx_state::journal::NoJournal;
use gx_state::store::d07_replacement::Shield;
use gx_state::store::n4;
use gx_view::ce::part::Program;
use gx_view::repl_index::{filter, flags};

use super::{ShadowProgram, ShadowSession};
use crate::sbagent::choice::color_idx;
use crate::sbagent::msg::Choose;

/// `remaining` of a shield that prevents all of an amount (07-shield.toml).
const ALL: u16 = 0xFFFF;
/// Created definitions read of one routine: five colours and room to spare.
const DEFS: u16 = 16;

/// A colour our agent chose for a resolving spell.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChosenShield {
    turn: u32,
    card: u16,
    colour: u8,
}

/// Keeps our answer `cid` when it names a colour for a card that creates a
/// shield against that colour; what an earlier turn chose is dropped.
pub(super) fn note(sess: &mut ShadowSession, req: &Choose, cid: u64) {
    let turn = req.decision.observation.turn.max(1);
    sess.shields.retain(|s| s.turn == turn);
    let Some(c) = req
        .decision
        .candidates
        .iter()
        .find(|c| c.candidate_id == cid && c.semantic.kind == "choose_color")
    else {
        return;
    };
    let colour = c.semantic.raw_semantic.get("color");
    let colour = colour
        .and_then(gx_front::json::Value::str)
        .and_then(color_idx);
    let name = req.decision.context.source_name.as_deref();
    let card = name.and_then(|n| sess.lookup_card(n, false));
    let (Some(colour), Some(card)) = (colour.and_then(|c| u8::try_from(c).ok()), card) else {
        return;
    };
    let new = ChosenShield { turn, card, colour };
    if row(&sess.prog, &new, sess.own_seat).is_some() && !sess.shields.contains(&new) {
        sess.shields.push(new);
    }
}

/// The row the resolution of `s` leaves, or `None` when its card creates no
/// shield against that colour (a mana source asks for a colour as well).
fn row(prog: &ShadowProgram, s: &ChosenShield, seat: u8) -> Option<Shield> {
    let rider = prog.spell(s.card, 0)?.routine;
    let clause = filter::COLOUR_W + u16::from(s.colour);
    let index = (0..DEFS).find(|&i| {
        prog.repl_routine_at(rider, i)
            .is_some_and(|d| d.flags & flags::PREVENTION != 0 && d.source == clause)
    })?;
    Some(Shield {
        // It protects no one seat, so none that leaves ends it (CR 611.2a, 800.4a).
        recipient: u32::from(gx_prog::op::SHIELD_NO_RECIPIENT),
        remaining: ALL,
        source_filter: index,
        rider,
        bits_controller: seat,
        flags: shield_flag::BODY,
        ..Shield::ZERO
    })
}

/// Adds this turn's chosen shields to a staged board.
pub(super) fn restage(
    (g, d): (&mut n4::Store, &mut n4::Derived),
    prog: &ShadowProgram,
    sess: &ShadowSession,
    turn: u32,
) {
    for s in sess.shields.iter().filter(|s| s.turn == turn) {
        let free = g.shields_free.iter().enumerate();
        let Some(at) = free
            .filter(|(_, w)| **w != 0)
            .map(|(k, w)| k as u32 * 32 + w.trailing_zeros())
            .next()
        else {
            return;
        };
        let mut words = [0u16; SHIELD_WORDS];
        let Some(sh) = row(prog, s, sess.own_seat).filter(|sh| shield_to_words(sh, &mut words))
        else {
            continue;
        };
        debug_assert!(sh.remaining == ALL);
        let ev = Event::new(EventKind::ShieldAdd, 0).with_c(at);
        let _ = emit::<NoJournal, (), n4::Store>(g, d, &mut (), &ev, &words);
    }
}
