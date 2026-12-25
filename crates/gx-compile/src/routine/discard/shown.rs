//! `gx-compile::routine::discard::shown`: a player shows cards of their hand and another
//! chooses among them what is discarded (CR 608.2d, 609.3, 701.20a, 701.20e, 701.9a).
//!
//! | `Discard::ChosenFromShown` | Compiled | CR |
//! |---|---|---|
//! | `shown: Some(n)` | `CHOOSE_HAND sK` of `n` cards by the hand's player; a `REVEAL` of each | 608.2d, 609.3, 701.20a |
//! | `shown: None` | a `REVEAL` or `LOOK_AT` of every card; those that match collected into `sK` | 701.20a, 701.20e |
//! | then | `CHOOSE_HAND sK` among `sK` by `chooser`; `MOVE_SET sK, #3, #4` | 608.2d, 701.9a |
//!
//! A part of the hand with a test on the chosen card refuses by name: no card needs it.
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use super::super::library::look::{each_in, reveal_mask};
use super::super::{Compiled, Text, each_obj, filter_ref_regs, sacrifice};
use super::picked::{counted, discard, hand, waits};
use crate::filter::Refusal;
use crate::toggle::on;
use gx_ir::discard::Discard;
use gx_ir::filter::{Filter, PlayerRef};
use gx_prog::op::choose_hand;

/// Compiles `Discard::ChosenFromShown` into `t` (module docs).
pub(super) fn line(x: &Discard, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    let Discard::ChosenFromShown {
        chooser,
        from,
        shown,
        filter,
        count,
        upto,
        reveal,
    } = x
    else {
        return Err("compile:discard shown".into());
    };
    waits(c, t)?;
    if shown.is_some() && (*filter != Filter::Any || !reveal) {
        return Err("engine:discard of a shown card that matches".into());
    }
    let reg = sacrifice::free_set(t, "discard")?;
    let mark = t.next;
    // Test-only wrong compile (CR 701.20a): the whole hand is shown.
    if let Some(n) = shown.as_ref().filter(|_| !on("discard-shown-is-the-hand")) {
        let f = filter_ref_regs(c, &Filter::Any, t)?;
        // Test-only wrong compile (CR 608.2d): the other player picks what is shown.
        let who = if on("discard-shown-picked-by-the-chooser") {
            chooser
        } else {
            from
        };
        let k = counted((n, false), who, choose_hand::HAND, c, t)?;
        t.lines.push(format!("CHOOSE_HAND r{reg}, {f}, r{k}"));
        let o = t.reg()?;
        each_in(reg, o, &format!("REVEAL {{o}}, #{}", reveal_mask()), t);
    } else {
        if *reveal {
            each_obj(&hand(*from, Filter::Any), false, false, t, c, |o| {
                format!("REVEAL {o}, #{}", reveal_mask())
            })?;
        } else if *chooser == PlayerRef::You {
            super::super::m1p::look::look_hand(from, c, t)?;
        } else {
            return Err("engine:chosen discard look chooser".into());
        }
        t.lines.push(format!("SET_OP s{reg}, s{reg}, #0"));
        // Test-only wrong compile (CR 608.2d): any card shown can be chosen.
        let f = if on("discard-shown-drops-filter") {
            Filter::Any
        } else {
            filter.clone()
        };
        each_obj(&hand(*from, f), true, false, t, c, |o| {
            format!("SET_ADD s{reg}, {o}, #0")
        })?;
    }
    c.regs = c.regs.max(t.next);
    t.next = mark;
    // Test-only wrong compiles (CR 608.2d): the hand's player chooses, or a choice that may
    // take none must be made.
    let who = if on("discard-shown-owner-chooses") {
        from
    } else {
        chooser
    };
    let upto = *upto && !on("discard-shown-forced");
    let k = counted((count, upto), who, choose_hand::AMONG, c, t)?;
    t.lines.push(format!("CHOOSE_HAND r{reg}, #0, r{k}"));
    c.regs = c.regs.max(t.next);
    t.next = mark;
    discard(reg, *from, t);
    Ok(())
}
