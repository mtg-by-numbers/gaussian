//! `gx-compile::routine::created`: the objects a token-making instruction just
//! made, read by the next instruction ("create a 0/0 Fractal token, put X
//! +1/+1 counters on it"; "create three tokens, they gain haste until end of
//! turn"; CR 111.1, 608.2c).
//!
//! | IR | Ops | CR |
//! |---|---|---|
//! | a `CreateTokens` the next instruction reads as `Created(_)` | `COLLECT_NEXT s0` ahead of its creation ops | 111.1 |
//! | `AddCounters { on: Created(_) }` and every other per-object instruction | `BATCH_OPEN`; `FOR_EACH_IN r, s0, #end`; the op on `r`; `NEXT`; `BATCH_CLOSE` | 608.2c |
//! | `Continuous { on: Objects(Created(_)) }` | `ADD_EFFECT #part\|SET_SCOPE` over `s0` as it is (CR 611.2c) | 611.2c |
//!
//! `s0` collects the creation batch, as for a fight (`routine::fight`). Only
//! the instruction right after one `CreateTokens` of the same list reads it,
//! and only when nothing between wrote `s0`; any other shape keeps the
//! refusal `compile:one object as a set`.

use gx_ir::effect::{Effect, Recipient};
use gx_ir::filter::ObjSet;

use super::{Compiled, Text};
use crate::filter::Refusal;

/// The refusal for a `Created` set this module cannot read.
const AS_SET: &str = "compile:one object as a set";

/// The collect line a `CreateTokens` read by its next instruction gets.
const COLLECT: &str = "COLLECT_NEXT s0";

/// Whether `e` reads the objects an earlier instruction created.
fn reads(e: &Effect) -> bool {
    match e {
        Effect::AddCounters { on, .. } | Effect::RemoveCounters(on, ..) => {
            matches!(on, ObjSet::Created(_))
        }
        Effect::Continuous(x) => matches!(x.on, Recipient::Objects(ObjSet::Created(_))),
        _ => false,
    }
}

/// Whether effect `i` of `list` is a `CreateTokens` whose objects the next
/// instruction reads: it collects them as they are made (CR 111.1).
/// A list with an earlier `CreateTokens` keeps the refusal: its reader could
/// mean either creation.
pub(super) fn collects(list: &[Effect], i: usize) -> bool {
    let made = |e: &Effect| matches!(e, Effect::CreateTokens(_));
    list.get(i).is_some_and(made)
        && list.get(i + 1).is_some_and(reads)
        && !list[..i].iter().any(made)
}

/// Compiles the instructions of `list` in order, each `CreateTokens` the next
/// one reads collecting its objects first ([`collects`]).
pub(super) fn lines(list: &[Effect], c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    for i in 0..list.len() {
        if collects(list, i) {
            t.lines.push(COLLECT.into());
        }
        super::reflexive::step(list, i, c, t)?;
    }
    Ok(())
}

/// Refuses unless `s0` holds the objects the last collected creation made:
/// a `COLLECT_NEXT s0` was emitted, outside a union batch, no later line
/// names `s0`, and no creation of another token slot came after it.
pub(crate) fn ready(t: &Text<'_>) -> Result<(), Refusal> {
    let at = t.lines.iter().rposition(|l| l == COLLECT).ok_or(AS_SET)?;
    let touched = t.lines[at + 1..]
        .iter()
        .any(|l| l.split([' ', ',']).any(|w| w == "s0"));
    // Every `CREATE_TOKEN` after the collect names the same token slot: a
    // second creation since then is what `s0` no longer holds (CR 608.2c).
    let mut slots = t.lines[at + 1..]
        .iter()
        .filter_map(|l| l.strip_prefix("CREATE_TOKEN "))
        .filter_map(|l| l.split(", ").nth(1));
    let first = slots.next();
    let again = slots.any(|k| Some(k) != first);
    if t.batched || touched || again {
        return Err(AS_SET.into());
    }
    Ok(())
}

/// One op per created object: `op(r)` in a `FOR_EACH_IN` loop over `s0`,
/// inside its own batch unless `alone` (CR 608.2c).
pub(super) fn each(
    alone: bool,
    t: &mut Text<'_>,
    op: impl Fn(&str) -> String,
) -> Result<(), Refusal> {
    ready(t)?;
    let r = t.reg()?;
    if !alone {
        t.lines.push("BATCH_OPEN".into());
    }
    let head = t.pc();
    t.lines.push(String::new());
    t.lines.push(op(&format!("r{r}")));
    t.lines.push(format!("NEXT #{head}"));
    let end = t.pc();
    if let Some(l) = t.lines.get_mut(head) {
        *l = format!("FOR_EACH_IN r{r}, s0, #{end}");
    }
    if !alone {
        t.lines.push("BATCH_CLOSE".into());
    }
    Ok(())
}
