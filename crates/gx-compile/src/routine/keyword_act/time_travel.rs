//! `gx-compile::routine::keyword_act::time_travel`: `KeywordAct::TimeTravel` (CR 701.56a) as
//! routine ops.
//!
//! | Step | Ops |
//! |---|---|
//! | the permanents you control with a time counter and the suspended cards you own | `SET_OP sA, sA, #0`; `SET_ADD sA` for each |
//! | which of them get a counter: one pick list, any number | `SET_OP sR` the same set; `CHOOSE_HAND rA, #0, rK` in the mode `AMONG` |
//! | which of the others lose one: one pick list, any number | `SET_OP sR, sA, #3`; `CHOOSE_HAND rR, #0, rK` |
//! | the counters, as one batch | `ADD_COUNTERS` over `sA`, `REMOVE_COUNTERS` over `sR` |
//!
//! An object of neither list is one of those not chosen.
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use super::super::sacrifice::free_set;
use super::super::{Compiled, Text, counter, emit_choose_hand_word, mill_this_way, pick};
use crate::filter::Refusal;
use crate::toggle::on;
use gx_ir::effect::Counter;
use gx_ir::filter::{Filter, KeywordFamily, ObjSet, Relation, Zone};
use gx_ir::value::{Cmp, Value};
use gx_prog::op::choose_hand;

/// The objects one time travel offers (CR 701.56a, 702.62b).
fn offered() -> ObjSet {
    let counted = || Filter::Counters {
        kind: Counter::Time,
        cmp: Cmp::Ge,
        value: Value::Fixed(1),
    };
    let of = |zone, parts| ObjSet::Zone {
        zone,
        players: None,
        filter: Filter::AllOf(parts),
    };
    let here = of(
        Zone::Battlefield,
        vec![counted(), Filter::Controller(Relation::You)],
    );
    let suspended = of(
        Zone::Exile,
        vec![
            counted(),
            Filter::Owner(Relation::You),
            Filter::HasFamily(KeywordFamily::Suspend),
        ],
    );
    // Wrong compile (CR 701.56a): the suspended cards are not offered.
    if on("time-travel-battlefield-only") {
        return here;
    }
    ObjSet::Union(vec![here, suspended])
}

/// Compiles one time travel.
pub(super) fn line(c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    if c.in_mana_ability() {
        return Err("engine:time travel in a mana ability".into());
    }
    if t.batched {
        return Err("engine:time travel in a batch".into());
    }
    let mark = t.next;
    let add = free_set(t, "time travel")?;
    t.lines.push(format!("SET_OP s{add}, s{add}, #0"));
    let time = counter::of(Counter::Time, t.st)?;
    mill_this_way::collect_into(&offered(), add, c, t)?;
    c.regs = c.regs.max(t.next);
    t.next = mark;
    let take = free_set(t, "time travel")?;
    t.lines.push(format!("SET_OP s{take}, s{take}, #0"));
    t.lines.push(format!("SET_OP s{take}, s{add}, #2"));
    let k = t.reg()?;
    let any = u8::MAX;
    emit_choose_hand_word(k, "ctx.controller", 0, any, choose_hand::AMONG, c, t);
    t.lines.push(format!("CHOOSE_HAND r{add}, #0, r{k}"));
    // Wrong compile (CR 701.56a): what gets a counter may lose it again.
    if !on("time-travel-offers-twice") {
        pick::left_over(take, add, t);
    }
    t.lines.push(format!("CHOOSE_HAND r{take}, #0, r{k}"));
    t.lines.push("BATCH_OPEN".into());
    for (set, op) in [(add, "ADD_COUNTERS"), (take, "REMOVE_COUNTERS")] {
        mill_this_way::each_in(set, None, false, c, t, |o, lines| {
            lines.push(format!("{op} {o}, #{time}, #1"));
        })?;
    }
    t.lines.push("BATCH_CLOSE".into());
    c.regs = c.regs.max(t.next);
    t.next = mark;
    Ok(())
}
