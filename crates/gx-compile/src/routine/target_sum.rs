//! `gx-compile::routine::target_sum`: "the total mana value of those cards",
//! where the cards are targets (CR 608.2c, 608.2h, 202.3).
//!
//! | IR | Ops | CR |
//! |---|---|---|
//! | `Sum(p, Union(One(Target i), ..))` | `LOAD acc, #0`; for each place `GET v, rI, #p`, `EQ e, v, v`, `JUMP_IF e, #add`, `JUMP #next`, `ADD acc, acc, v` | 608.2c, 601.2c |
//!
//! `rI` is the target's copy register, so the number is the target's last known
//! one when an earlier instruction moved it (CR 608.2h). A place with no target
//! ("up to two") has a dead register: its `GET` is dead, and it adds nothing.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md).

use super::{Compiled, Text};
use crate::filter::Refusal;
use gx_ir::filter::{ObjRef, ObjSet, Prop};
use gx_prog::filter::prop;

/// The target places when every arm of a union is one target.
pub(super) fn places(arms: &[ObjSet]) -> Option<Vec<u8>> {
    arms.iter()
        .map(|a| match a {
            ObjSet::One(ObjRef::Target(i)) => Some(*i),
            _ => None,
        })
        .collect::<Option<Vec<u8>>>()
        .filter(|v| !v.is_empty())
}

/// The operand holding the total of `p` over `s`: over targets each as it last
/// was (CR 608.2h), else the loop over the set.
pub(super) fn total(
    p: Prop,
    s: &ObjSet,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<String, Refusal> {
    match s {
        ObjSet::Union(arms) => match places(arms) {
            Some(at) => line(p, &at, t),
            None => super::arith::fold("ADD", p, s, c, t),
        },
        _ => super::arith::fold("ADD", p, s, c, t),
    }
}

/// The operand holding the total of `p` over the targets at `places`.
fn line(p: Prop, places: &[u8], t: &mut Text<'_>) -> Result<String, Refusal> {
    let code = match p {
        Prop::Power => prop::POWER,
        Prop::Toughness => prop::TOUGHNESS,
        Prop::ManaValue => prop::MANA_VALUE,
        Prop::ColorCount => prop::COLOR_COUNT,
        Prop::StationPower => prop::STATION_POWER,
    };
    let acc = t.reg()?;
    let mark = t.next;
    let (v, live) = (t.reg()?, t.reg()?);
    t.lines.push(format!("LOAD r{acc}, #0"));
    for &i in places {
        t.lines.push(format!("GET r{v}, r{}, #{code}", t.copy(i)));
        t.lines.push(format!("EQ r{live}, r{v}, r{v}"));
        let at = t.pc();
        t.lines.push(format!("JUMP_IF r{live}, #{}", at + 2));
        t.lines.push(format!("JUMP #{}", at + 3));
        t.lines.push(format!("ADD r{acc}, r{acc}, r{v}"));
    }
    t.next = mark;
    Ok(format!("r{acc}"))
}
