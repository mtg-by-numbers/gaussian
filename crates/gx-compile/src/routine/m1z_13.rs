//! `gx-compile::routine::m1z_13`: `Cond::EventSubjectIs` (CR 603.2, 608.2h).
//!
//! "If that land is a Plains": the object the trigger's event names is the
//! one member of its event group (a trigger that reads the group carries
//! `this::GROUP`, CR 603.2), so the test loops over that group:
//!
//! | `Cond::EventSubjectIs(f)` | ops | CR |
//! |---|---|---|
//! | in a trigger body | `LOAD acc, #0`, `FOR_EACH_OBJ m, #group, #end`, `TEST t, #f, m`, `MAX acc, acc, t`, `NEXT` | 603.2, 608.2h |
//! | anywhere else | refused `engine:event subject outside a trigger` | 603.2 |
//!
//! `TEST` reads a live object as it is now and an object that left its zone
//! from the copy the group held (CR 608.2h), but for its counters, which are counted
//! ([`super::counter_test::of_event`]). A test that asks whether
//! the object is on the battlefield says no for one that left (CR 603.4).

use super::{Compiled, Refusal, Text, event_group_filter_ref};
use gx_ir::filter::{Filter, Zone};

/// The test of `Cond::EventSubjectIs(f)`: a register holding 1 when the
/// event's object passes `f`, else 0.
pub(super) fn event_subject_is(
    f: &Filter,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<String, Refusal> {
    if !t.trigger {
        return Err("engine:event subject outside a trigger".into());
    }
    super::counter_test::of_member(f)?;
    let test = match super::counter_test::apart(f) {
        true => None,
        false => Some(super::filter_ref(c, f, t)?),
    };
    let (acc, member) = (t.reg()?, t.reg()?);
    t.lines.push(format!("LOAD r{acc}, #0"));
    let head = t.lines.len();
    t.lines.push(String::new());
    let m = format!("r{member}");
    let hit = match test {
        None => super::counter_test::of_event(&m, f, c, t)?,
        Some(test) => {
            let d = t.reg()?;
            t.lines.push(format!("TEST r{d}, {test}, {m}"));
            d
        }
    };
    if stands(f) {
        super::flow::only_live(hit, &m, t)?;
    }
    t.lines.push(format!("MAX r{acc}, r{acc}, r{hit}"));
    t.lines.push(format!("NEXT #{head}"));
    let group = event_group_filter_ref(c);
    let end = t.lines.len();
    if let Some(l) = t.lines.get_mut(head) {
        *l = format!("FOR_EACH_OBJ r{member}, {group}, #{end}");
    }
    Ok(format!("r{acc}"))
}

/// Whether `f` asks of a permanent that it is on the battlefield still.
fn stands(f: &Filter) -> bool {
    match f {
        Filter::Zone(z) => *z == Zone::Battlefield,
        Filter::AllOf(v) => v.iter().any(stands),
        _ => false,
    }
}
