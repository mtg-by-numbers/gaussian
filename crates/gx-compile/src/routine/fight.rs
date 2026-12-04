//! `gx-compile::routine::fight`: "each of those tokens fights a different
//! one of those creatures" (CR 701.14a, 111.1).
//!
//! | IR | Ops | CR |
//! |---|---|---|
//! | the `CreateTokens` before a `FightEach` | `COLLECT_NEXT s0` ahead of its creation ops | 111.1 |
//! | `FightEach { fighters: Created(_), others }` | `SET_OP s1, s1, #0`; a `FOR_EACH_OBJ` loop of `SET_ADD s1, r, #0`; `SET_OP s1, s0, #3`; `FIGHT_EACH s0, s1` | 701.14a |
//!
//! `s0` collects the tokens the creation batch makes; `s1` takes the objects
//! of `others` once they are made, less the tokens themselves. A fight
//! follows only a top-level `CreateTokens` made by one effect, which the
//! tokens' count loop makes in one batch: any other shape refuses
//! `shape:fight pairing` (no chosen pairing, CR 608.2d, is built).

use gx_ir::effect::Effect;
use gx_ir::filter::ObjSet;

use super::{Compiled, Text, each_obj};
use crate::filter::Refusal;

/// Whether effect `i` of `list` is a `CreateTokens` a `FightEach` over its
/// tokens follows at once: it collects its tokens.
pub(super) fn collects(list: &[Effect], i: usize) -> bool {
    matches!(list.get(i), Some(Effect::CreateTokens(_)))
        && matches!(
            list.get(i + 1),
            Some(Effect::FightEach {
                fighters: ObjSet::Created(_),
                ..
            })
        )
}

/// Compiles one `FightEach`.
pub(super) fn line(
    fighters: &ObjSet,
    others: &ObjSet,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let pairing = || "shape:fight pairing".to_owned();
    if !matches!(fighters, ObjSet::Created(_)) || !matches!(others, ObjSet::Zone { .. }) {
        return Err(pairing());
    }
    if t.batched || !t.lines.iter().any(|l| l == "COLLECT_NEXT s0") {
        return Err(pairing());
    }
    t.lines.push("SET_OP s1, s1, #0".into());
    each_obj(others, true, false, t, c, |o| {
        format!("SET_ADD s1, {o}, #0")
    })?;
    t.lines.push("SET_OP s1, s0, #3".into());
    t.lines.push("FIGHT_EACH s0, s1".into());
    Ok(())
}
