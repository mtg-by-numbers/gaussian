//! `gx-compile::routine::seam::amass`: the choose-and-grow half of amass (CR
//! 701.47a, 701.47b).
//!
//! | IR | Ops | CR |
//! |---|---|---|
//! | `Effect::Amass { who, subtype, n }`, `who` the controller here | `COUNT rN, #army`; `LE rN, rN, #1`; `JUMP_IF rN, #one`; `CHOOSE_OBJ r0, #army, ctx.controller`; `JUMP #grow`; one: `SET_OP s0, s0, #0`; `FOR_EACH_OBJ rO, #army, #grow`; `SET_ADD s0, rO, #0`; `NEXT #..`; grow: `FOR_EACH_IN rO, s0, #end`; `ADD_COUNTERS rO, #PLUS_ONE, n`; `ADD_EFFECT #part, rO, #INDEFINITE`; `NEXT #grow`; end: `DESIGNATE ctx.controller, #DESIGNATE_AMASSED, #0` | 701.47a, 701.47b, 608.2d |
//!
//! `#army` is an Army creature that `who` controls on the battlefield
//! (`gx_ir::effect::army_of`). With two or more, that player chooses one (CR 608.2d). With one, it
//! is taken with no question, and with none (the token could not be made)
//! the routine does nothing. The chosen Army gets the counters, then one
//! indefinite layer-4 effect adds `subtype` to it (CR 613.1d, 611.2a). That
//! effect's part is `crate::effects::table_with`'s entry for this
//! instruction, the same slot a continuous effect would take. Adding a
//! subtype it already has changes nothing. The 0/0 token is made by the
//! `Effect::If` the lowering puts before this instruction. Every path ends on
//! the `DESIGNATE` that says that player amassed (CR 701.47b).
//!
//! A body that reads the Army it amassed (`ObjRef::Picked`) pins one more
//! register: `LOAD rP, #0` before the count, `LOAD rP, rO` in the grow loop.
//!
//! Refusals: `compile:registers`, `routine::amount`'s refusals for `n`.

use super::super::{Compiled, Text, amount, counter::PLUS_ONE, filter_ref, player};
use crate::effects::{INDEFINITE, next_part};
use crate::filter::Refusal;
use gx_ir::filter::{Filter, PlayerRef, Zone};
use gx_ir::value::Value;

/// An Army creature `who` controls on the battlefield (CR 109.2,
/// 701.47a).
pub(crate) fn army(who: PlayerRef) -> Result<Filter, Refusal> {
    let Some(Filter::AllOf(mut parts)) = gx_ir::effect::army_of(who) else {
        return Err("engine:amass actor".into());
    };
    // Scoped wrong compile (CR 109.2, 701.47a): omit the battlefield zone
    // filter so non-battlefield Army/changeling cards are counted too.
    if !crate::toggle::on("amass-counts-off-battlefield") {
        parts.push(Filter::Zone(Zone::Battlefield));
    }
    Ok(Filter::AllOf(parts))
}

/// Emits `ADD_COUNTERS` for the amassed Army in register `o`, crediting `who` (CR 122.6, 701.47a).
fn emit_amass_counters(who: &PlayerRef, o: u8, n: &str, t: &mut Text<'_>) -> Result<(), Refusal> {
    let putter = super::super::counter::putter_reg(who, t)?.map(|(r, _)| r);
    let kind = super::super::counter::with_putter(PLUS_ONE, putter);
    t.lines.push(format!("ADD_COUNTERS r{o}, #{kind}, {n}"));
    Ok(())
}

/// Compiles `Effect::Amass { who, n, .. }` into `t`; the subtype rides the
/// effect's part.
pub(in crate::routine) fn line(
    who: &PlayerRef,
    n: &Value,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let part = next_part(t)?;
    let f = filter_ref(c, &army(*who)?, t)?;
    // Scoped wrong compile (CR 701.47a): the ability's controller picks for whoever amasses.
    let seat = if crate::toggle::on("amass-picked-by-the-controller") {
        "ctx.controller".to_owned()
    } else {
        player(who, t)?
    };
    let n = amount(n, c, t)?;
    let (k, o) = (t.reg()?, t.reg()?);
    // CR 701.47a, 608.2c: a later instruction that reads the Army amass chose
    // reads it as the body's pick (`ObjRef::Picked`); `rP` holds it, or stays 0
    // when there was none. Every amass of such a body takes its place in the
    // body's picks, read or not, as the lowering counts them.
    let pin = if format!("{:?}", t.effects).contains("Picked(") {
        if t.batched {
            return Err("engine:choose one in a batch".into());
        }
        let r = t.reg()?;
        t.lines.push(format!("LOAD r{r}, #0"));
        t.picked.push(r);
        Some(r)
    } else {
        None
    };
    // CR 603.12: a "when you do" that names the Army takes it along.
    let kept = if t.this_way.read() {
        let s = crate::routine::sacrifice::free_set_past_library(t, "amassed Army")?;
        t.lines.push(format!("SET_OP s{s}, s{s}, #0"));
        Some(s)
    } else {
        None
    };
    t.lines.push(format!("COUNT r{k}, {f}"));
    t.lines.push(format!("LE r{k}, r{k}, #1"));
    let to_one = t.lines.len();
    t.lines.push(String::new());
    t.lines.push(format!("CHOOSE_OBJ r0, {f}, {seat}"));
    let to_grow = t.lines.len();
    t.lines.push(String::new());
    let one = t.lines.len();
    t.lines.push("SET_OP s0, s0, #0".into());
    let head = t.lines.len();
    t.lines.push(String::new());
    t.lines.push(format!("SET_ADD s0, r{o}, #0"));
    t.lines.push(format!("NEXT #{head}"));
    let grow = t.lines.len();
    t.lines.push(String::new());
    if let Some(r) = pin {
        // Scoped wrong compile (CR 701.47c): the Army the body reads is set only
        // when no choice was made, so a chosen Army is not "the Army you amassed".
        if crate::toggle::on("amassed-army-unset-when-chosen") {
            let at = t.lines.len();
            t.lines.push(format!("JUMP_IF r{k}, #{}", at + 2));
            t.lines.push(format!("JUMP #{}", at + 3));
        }
        t.lines.push(format!("LOAD r{r}, r{o}"));
    }
    if let Some(s) = kept {
        t.lines.push(format!("SET_ADD s{s}, r{o}, #0"));
    }
    if !crate::toggle::on("amass-counters-dropped") {
        emit_amass_counters(who, o, &n, t)?;
    }
    // Scoped wrong compile (CR 701.47a): the Army does not become the
    // subtype. The table keeps its part, so later parts keep their slots.
    if !crate::toggle::on("amass-type-not-added") {
        t.lines
            .push(format!("ADD_EFFECT #{part}, r{o}, #{INDEFINITE}"));
    }
    t.lines.push(format!("NEXT #{grow}"));
    let end = t.lines.len();
    // CR 701.47b: the player amassed, Army or none. Scoped wrong compile:
    // no amass event.
    if !crate::toggle::on("amass-not-heard") {
        let id = gx_prog::enter::DESIGNATE_AMASSED;
        t.lines.push(format!("DESIGNATE {seat}, #{id}, #0"));
    }
    for (at, l) in [
        (to_one, format!("JUMP_IF r{k}, #{one}")),
        (to_grow, format!("JUMP #{grow}")),
        (head, format!("FOR_EACH_OBJ r{o}, {f}, #{grow}")),
        (grow, format!("FOR_EACH_IN r{o}, s0, #{end}")),
    ] {
        if let Some(x) = t.lines.get_mut(at) {
            *x = l;
        }
    }
    if let Some(s) = kept {
        crate::routine::results::leave(t, t.this_way.at, crate::routine::results::Place::Set(s));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn army_filter_restricts_to_battlefield_unless_mutated() {
        let Filter::AllOf(parts) = army(PlayerRef::You).unwrap() else {
            panic!("expected AllOf");
        };
        assert!(parts.contains(&Filter::Zone(Zone::Battlefield)));
        crate::toggle::with(Some("amass-counts-off-battlefield"), || {
            let Filter::AllOf(bad) = army(PlayerRef::You).unwrap() else {
                panic!("expected AllOf");
            };
            assert!(!bad.contains(&Filter::Zone(Zone::Battlefield)));
        });
    }
}
