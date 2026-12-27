//! `gx-compile::routine::library::pile_set`: the controller separates a set of objects in
//! any zone into two piles, a player chooses one, and each pile has its fate (CR 700.3) as
//! routine ops.
//!
//! `Library::SeparateSet { set, chooser, chosen, other }`:
//!
//! | Step | Ops | CR |
//! |---|---|---|
//! | the objects | three free set registers `sA`, `sB`, `sS`, cleared; the set's objects `SET_ADD`ed to `sA`, then copied to `sB` | 700.3 |
//! | the split | `CHOOSE_HAND sA, #0, rK` in the `PILE` mode by the controller: any number of the objects, none to all, replace `sA`; `SET_OP sB, sA, #3` leaves the rest, so each object is in exactly one pile | 700.3a, 700.3d |
//! | the chooser | a player operand (`Some`) or one of the opponents picked by the controller with the piles made ([`piles::opponent`](super::piles::opponent): `CHOOSE_SEAT`; none left ends the routine) | 608.2c, 608.2d, 700.3, 800.4a |
//! | the pick | a choice of two options by the chooser, or a yes or no by the controller ([`piles::pick`](super::piles::pick)): 1 takes `sA`, 0 takes `sB` (swapped through `sS`) | 700.3, 800.4g |
//! | the piles | `chosen` to `sA` then `other` to `sB`: `MOVE_SET` (destroy, exile) or a battlefield loop under the controller. The one pile destroy a card says also says they can't be regenerated, so the destroy carries cause bit 9 | 701.8a, 701.19c, 406.1, 400.6 |
//!
//! No object moves while the piles are made (CR 700.3c); a pile is a set register, never an
//! object, and each of its objects takes its fate on its own (CR 700.3b). Refused by name: in
//! a batch.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::piles::{Opponent, opponent, pick};
use crate::filter::Refusal;
use crate::routine::{Compiled, Text, each_obj, emit_choose_hand_word, player, sacrifice};
use gx_ir::library::{PileFate, SeparateSet};
use gx_prog::op::choose_hand;

/// Compiles `Library::SeparateSet`.
pub(super) fn of(x: &SeparateSet, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    if t.batched {
        return Err("engine:piles in a batch".into());
    }
    // Each register is named by a line before the next is asked for.
    let (a, b, spare) = (set(t)?, set(t)?, set(t)?);
    each_obj(&x.set, true, false, t, c, |o| {
        format!("SET_ADD s{a}, {o}, #0")
    })?;
    t.lines.push(format!("SET_OP s{b}, s{a}, #1"));
    let k = t.reg()?;
    let split = |c: &mut Compiled, t: &mut Text<'_>| {
        // CR 700.3, 700.3d: the controller picks any number of the objects, none to all.
        emit_choose_hand_word(k, "ctx.controller", 0, u8::MAX, choose_hand::PILE, c, t);
        t.lines.push(format!("CHOOSE_HAND r{a}, #0, r{k}"));
        // CR 700.3a: the other pile is what the pick left out; the wrong compile keeps every object.
        if !crate::toggle::on("pile-set-overlap") {
            t.lines.push(format!("SET_OP s{b}, s{a}, #3"));
        }
    };
    // CR 608.2c, 608.2d: one of the opponents is named with the piles made; the wrong compile
    // names them first.
    let late = !crate::toggle::on("piles-name-chooser-first");
    if late {
        split(c, t);
    }
    let (who, none) = match x.chooser {
        Some(p) if !crate::toggle::on("pile-set-you-choose") => (player(&p, t)?, None),
        Some(_) => ("ctx.controller".to_owned(), None),
        None => {
            let Opponent {
                mask, seat, none, ..
            } = opponent(t)?;
            let who = if crate::toggle::on("pile-set-you-choose") {
                "ctx.controller".to_owned()
            } else {
                format!("r{seat}")
            };
            (who, Some((mask, none)))
        }
    };
    if !late {
        split(c, t);
    }
    // CR 700.3: the chooser takes a pile; option 1 is the controller's picks (`sA`).
    t.lines.push(pick(k, &who));
    let keep = t.pc();
    t.lines.push(String::new());
    t.lines.push(format!("SET_OP s{spare}, s{a}, #1"));
    t.lines.push(format!("SET_OP s{a}, s{b}, #1"));
    t.lines.push(format!("SET_OP s{b}, s{spare}, #1"));
    let take = t.pc();
    if let Some(l) = t.lines.get_mut(keep) {
        *l = format!("JUMP_IF r{k}, #{take}");
    }
    // CR 700.3b: the wrong compile treats the chosen pile as one object: its first card takes
    // the chosen fate and every other card of it goes with the other pile.
    if crate::toggle::on("pile-set-is-one-object") {
        t.lines.push(format!("SET_OP s{spare}, s{spare}, #0"));
        let head = t.pc();
        t.lines.push(String::new());
        t.lines.push(format!("SET_ADD s{spare}, r{k}, #0"));
        let out = t.pc() + 2;
        t.lines.push(format!("JUMP #{out}"));
        t.lines.push(format!("NEXT #{head}"));
        t.lines[head] = format!("FOR_EACH_IN r{k}, s{a}, #{out}");
        t.lines.push(format!("SET_OP s{b}, s{a}, #2"));
        t.lines.push(format!("SET_OP s{b}, s{spare}, #3"));
        t.lines.push(format!("SET_OP s{a}, s{spare}, #1"));
    }
    // The wrong compile with overlapping piles also acts on the whole second pile first, so
    // an object of both piles takes the second pile's fate and the first finds it gone.
    if crate::toggle::on("pile-set-overlap") {
        fate(x.other, b, k, t)?;
        fate(x.chosen, a, k, t)?;
    } else {
        fate(x.chosen, a, k, t)?;
        fate(x.other, b, k, t)?;
    }
    if let Some((mask, none)) = none {
        let end = t.pc();
        if let Some(l) = t.lines.get_mut(none) {
            *l = format!("JUMP_IF_NOT r{mask}, #{end}");
        }
    }
    Ok(())
}

/// A free set register, cleared (which names it for the next one).
fn set(t: &mut Text<'_>) -> Result<u8, Refusal> {
    let s = sacrifice::free_set(t, "piles")?;
    t.lines.push(format!("SET_OP s{s}, s{s}, #0"));
    Ok(s)
}

/// What happens to each object of the pile in set register `s` (`r` is a free register).
fn fate(f: Option<PileFate>, s: u8, r: u8, t: &mut Text<'_>) -> Result<(), Refusal> {
    match f {
        None => {}
        // CR 701.19c: cause bit 9, no regeneration shield saves a member.
        Some(PileFate::Destroy) => t.lines.push(format!("MOVE_SET s{s}, #3, #513")),
        Some(PileFate::Exile) => {
            t.lines.push(format!("MOVE_SET s{s}, #5, #3"));
            crate::routine::linked::moved(s, 5, t)?;
        }
        Some(PileFate::Battlefield) => {
            t.lines.push("BATCH_OPEN".into());
            let head = t.pc();
            t.lines.push(String::new());
            t.lines
                .push(format!("PUT_ONTO_BATTLEFIELD r{r}, ctx.controller, #0"));
            t.lines.push(format!("NEXT #{head}"));
            let end = t.pc();
            t.lines.push("BATCH_CLOSE".into());
            t.lines[head] = format!("FOR_EACH_IN r{r}, s{s}, #{end}");
        }
    }
    Ok(())
}
