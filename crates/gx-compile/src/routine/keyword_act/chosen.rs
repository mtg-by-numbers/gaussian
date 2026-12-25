//! `gx-compile::routine::keyword_act::chosen`: `KeywordAct::CountersOnChosen`,
//! one permanent the controller chooses gets counters (CR 122.1, 608.2d, 701.71a),
//! and `KeywordAct::Exploit`, one creature they may sacrifice (CR 702.110a).
//!
//! | IR | Ops | CR |
//! |---|---|---|
//! | `CountersOnChosen { set, counter, n }` | `COUNT rK, #f`; `LE rK, rK, #1`; `JUMP_IF rK, #one`; `CHOOSE_OBJ rS, #f, ctx.controller`; `JUMP #put`; one: `SET_OP sS, sS, #0`; `FOR_EACH_OBJ rO, #f, #put`; `SET_ADD sS, rO, #0`; `NEXT #..`; put: `FOR_EACH_IN rO, sS, #end`; `ADD_COUNTERS rO, #counter, n`; `NEXT #put` | 122.1, 608.2d |
//! | `Exploit` | `CHOOSE_OBJ rS, #creatures you control, ctx.controller` up to one; `FOR_EACH_IN rO, sS, #end`; `BATCH_OPEN`; `MOVE rO, #3, #2`; `DESIGNATE rO, #DESIGNATE_EXPLOITED, ctx.controller`; `BATCH_CLOSE`; `NEXT` | 702.110a, 702.110b |
//!
//! With two or more candidates the controller chooses one, in one pick list.
//! With one it is taken and nothing is asked, and with none nothing happens.
//! `sS` is a set register no earlier line names (`sacrifice::free_set`).
//!
//! Refusals: `engine:choose one in a batch` and `engine:choose one in a mana
//! ability` (a suspension there is not built, D4), `engine:choose one set` for
//! anything but a battlefield set, and `routine::amount`'s for `n`.

use super::super::sacrifice::{CHOOSE_OBJ_UPTO, free_set};
use super::super::{Compiled, Text, amount, counter, filter_ref_regs};
use crate::filter::Refusal;
use gx_ir::effect::Counter;
use gx_ir::filter::{CardType, Filter, ObjSet, Relation, Zone};
use gx_ir::value::Value;
use gx_prog::enter::DESIGNATE_EXPLOITED;

/// Compiles `KeywordAct::CountersOnChosen { set, counter: k, n }` into `t`.
pub(super) fn counters_on(
    set: &ObjSet,
    k: Counter,
    n: &Value,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    if !c.adds.is_empty() {
        return Err("engine:choose one in a mana ability".into());
    }
    if t.batched {
        return Err("engine:choose one in a batch".into());
    }
    let ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter,
    } = set
    else {
        return Err("engine:choose one set".into());
    };
    let id = counter::of(k)?;
    let n = amount(n, c, t)?;
    // CR 701.39a, 608.2h: a number the filter compares with is read once, before the choice.
    let f = filter_ref_regs(c, filter, t)?;
    let s = free_set(t, "choose one")?;
    let (few, o) = (t.reg()?, t.reg()?);
    let at = t.lines.len();
    let (one, put, end) = (at + 5, at + 9, at + 12);
    t.lines.extend([
        format!("COUNT r{few}, {f}"),
        format!("LE r{few}, r{few}, #1"),
        format!("JUMP_IF r{few}, #{one}"),
        format!("CHOOSE_OBJ r{s}, {f}, ctx.controller"),
        format!("JUMP #{put}"),
        format!("SET_OP s{s}, s{s}, #0"),
        format!("FOR_EACH_OBJ r{o}, {f}, #{put}"),
        format!("SET_ADD s{s}, r{o}, #0"),
        format!("NEXT #{}", one + 1),
        format!("FOR_EACH_IN r{o}, s{s}, #{end}"),
        format!("ADD_COUNTERS r{o}, #{id}, {n}"),
        format!("NEXT #{put}"),
    ]);
    Ok(())
}

/// Compiles `KeywordAct::Exploit` (CR 702.110a, 702.110b) into `t`: one pick of up
/// to one creature the controller controls. The sacrifice and the exploit are one
/// batch, so a creature that exploits itself is still seen to have done it.
pub(super) fn exploit(c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    if !c.adds.is_empty() || t.batched {
        return Err("engine:exploit in a batch or a mana ability".into());
    }
    let yours = Filter::AllOf(vec![
        Filter::Type(CardType::Creature),
        Filter::Controller(Relation::You),
    ]);
    let f = filter_ref_regs(c, &yours, t)?;
    let s = free_set(t, "exploit")?;
    let (k, o) = (t.reg()?, t.reg()?);
    // Mutant: a creature must be sacrificed.
    let upto = if crate::toggle::on("exploit-must-sacrifice") {
        0
    } else {
        CHOOSE_OBJ_UPTO
    };
    t.lines.push(format!("ADD r{k}, ctx.controller, #{upto}"));
    t.lines.push(format!("CHOOSE_OBJ r{s}, {f}, r{k}"));
    let at = t.lines.len();
    let heard = format!("DESIGNATE r{o}, #{DESIGNATE_EXPLOITED}, ctx.controller");
    let mut each = vec![
        "BATCH_OPEN".to_owned(),
        // The register names the new object once `MOVE` ran (CR 400.7), so the
        // exploit is staged first, while it names the creature.
        heard,
        format!("MOVE r{o}, #3, #2"),
        "BATCH_CLOSE".to_owned(),
    ];
    // Mutant: the exploit is an event of its own after the sacrifice.
    if crate::toggle::on("exploit-after-the-sacrifice") {
        each[1..].rotate_left(1);
    }
    t.lines
        .push(format!("FOR_EACH_IN r{o}, s{s}, #{}", at + each.len() + 2));
    t.lines.extend(each);
    t.lines.push(format!("NEXT #{at}"));
    Ok(())
}
