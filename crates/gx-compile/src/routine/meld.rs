//! `gx-compile::routine::meld`: `Effect::Meld` (CR 701.42a, 701.42b, 713.1).
//!
//! The IR names the melded card, and the partner, by name; the program holds
//! neither as an id the compiler could know. The partner is found by the
//! meld-partner atom (`Filter::Named`), which the engine reads through
//! `Program::meld_pair` for the source card, and card `#0` of `MELD` asks for
//! the card that pair makes, so a routine names no card.
//!
//! | IR | Ops | CR |
//! |---|---|---|
//! | `Meld { objects: battlefield set that holds the partner, into }` | `LOAD rS, ctx.self`; `CHOOSE_OBJ sN, #f, ctx.controller` (`f`: the set, its controller and owner you); `FOR_EACH_IN rO, sN`: `MELD rS, rO, #0`; `NEXT` | 701.42a, 701.42b |
//!
//! A source that is gone, a partner the controller does not both own and
//! control, or no partner at all: nothing melds (the op kills the pair).
//!
//! Design: [11-copy-faces.md](../../../../docs/hld/11-copy-faces.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::sacrifice::free_set;
use super::{Compiled, Text};
use crate::filter::Refusal;
use gx_ir::filter::{Filter, ObjSet, Relation, Zone};

/// Compiles `Effect::Meld { objects, .. }` into `t`: the card the pair makes is
/// the one the program names for the source, not the IR's `into`.
pub(super) fn line(objects: &ObjSet, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    let ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter,
    } = objects
    else {
        return Err("engine:meld set".into());
    };
    if !names_partner(filter) {
        return Err("engine:meld without a partner".into());
    }
    let set = free_set(t, "meld")?;
    let mine = Filter::AllOf(vec![
        filter.clone(),
        Filter::Controller(Relation::You),
        Filter::Owner(Relation::You),
    ]);
    let src = t.reg()?;
    t.lines.push(format!("LOAD r{src}, ctx.self"));
    let mark = t.next;
    let f = super::operand::filter_ref_partner(c, &mine, t)?;
    t.lines
        .push(format!("CHOOSE_OBJ r{set}, {f}, ctx.controller"));
    t.next = mark;
    let o = t.reg()?;
    let head = t.pc();
    t.lines.push(String::new());
    t.lines.push(format!("MELD r{src}, r{o}, #0"));
    t.lines.push(format!("NEXT #{head}"));
    let end = t.pc();
    if let Some(l) = t.lines.get_mut(head) {
        *l = format!("FOR_EACH_IN r{o}, s{set}, #{end}");
    }
    Ok(())
}

/// Whether `f` holds the name test in every branch: a set that is not the
/// partner's name would meld whatever it holds.
fn names_partner(f: &Filter) -> bool {
    match f {
        Filter::Named(_) => true,
        Filter::AllOf(v) => v.iter().any(names_partner),
        _ => false,
    }
}
