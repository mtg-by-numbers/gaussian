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
        Effect::AddCounters { on, .. }
        | Effect::RemoveCounters(on, ..)
        | Effect::Tap(on)
        | Effect::Untap(on)
        | Effect::Destroy(on)
        | Effect::DestroyNoRegen(on)
        | Effect::Regenerate(on)
        | Effect::Move(on, _) => matches!(on, ObjSet::Created(_)),
        Effect::Continuous(x) => matches!(x.on, Recipient::Objects(ObjSet::Created(_))),
        Effect::DelayedTrigger(d) => matches!(d.hold, Some(ObjSet::Created(_))),
        _ => false,
    }
}

fn is_creation(e: &Effect) -> bool {
    matches!(
        e,
        Effect::CreateTokens(_)
            | Effect::CreateTokensTapped(_)
            | Effect::CreateTokensAttached(..)
            | Effect::CreateTokensAttacking(..)
            | Effect::CreateTokenCopies(_)
            | Effect::Populate(_)
    )
}

/// Whether effect `i` of `list` is a token creation read before any second creation (CR 111.1).
pub(super) fn collects(list: &[Effect], i: usize) -> bool {
    list.get(i).is_some_and(is_creation)
        && !list[..i].iter().any(is_creation)
        && list[i + 1..]
            .iter()
            .take_while(|e| !is_creation(e))
            .any(reads)
}

/// Compiles the instructions of `list` in order, each `CreateTokens` the next
/// one reads collecting its objects first ([`collects`]), releasing scratch
/// registers after each instruction.
pub(super) fn lines(list: &[Effect], c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    let mark = t.next;
    for i in 0..list.len() {
        if collects(list, i) {
            t.lines.push(COLLECT.into());
        }
        super::reflexive::step(list, i, c, t)?;
        t.release(mark, c);
    }
    Ok(())
}

/// Refuses unless `s0` holds the objects the last collected creation made:
/// a `COLLECT_NEXT s0` was emitted, outside a union batch, no later line
/// overwrites `s0`, and at least one creation of one slot came after it.
pub(crate) fn ready(t: &Text<'_>) -> Result<(), Refusal> {
    let at = t.lines.iter().rposition(|l| l == COLLECT).ok_or(AS_SET)?;
    let touched = t.lines[at + 1..].iter().any(|l| {
        !l.starts_with("FOR_EACH_IN ")
            && (l.starts_with("CHOOSE_OBJ r0,")
                || l.starts_with("CHOOSE_OBJS ")
                || l.starts_with("SEARCH ")
                || l.split([' ', ',']).any(|w| w == "s0"))
    });
    let mut keys = t.lines[at + 1..].iter().filter_map(|l| {
        l.strip_prefix("CREATE_TOKEN ")
            .map(|r| (false, r))
            .or_else(|| l.strip_prefix("CREATE_TOKEN_COPY ").map(|r| (true, r)))
            .or_else(|| {
                l.strip_prefix("CREATE_TOKEN_COPY_EXCEPT ")
                    .map(|r| (true, r))
            })
            .and_then(|(c, r)| r.split(", ").nth(1).map(|k| (c, k)))
    });
    let first = keys.next();
    if t.batched || touched || first.is_none() || keys.any(|k| Some(k) != first) {
        return Err(AS_SET.into());
    }
    Ok(())
}

/// Multiple ops per created object in a `FOR_EACH_IN` loop over `s0`, inside
/// its own batch unless `alone` (CR 608.2c).
pub(super) fn each_ops(
    alone: bool,
    t: &mut Text<'_>,
    emit: impl Fn(&str, &mut Vec<String>),
) -> Result<(), Refusal> {
    ready(t)?;
    let r = t.reg()?;
    if !alone {
        t.lines.push("BATCH_OPEN".into());
    }
    let head = t.pc();
    t.lines.push(String::new());
    emit(&format!("r{r}"), &mut t.lines);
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
