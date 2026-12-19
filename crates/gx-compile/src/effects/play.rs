//! `gx-compile::effects::play`: "you may play/cast a card of a set" (CR 608.2g, 608.2d, 118.9).

use super::{
    CAST_ANY, CAST_FREE, CAST_MAY, CAST_ONE, emit_skips, filter_ref_regs, patch_skips, set_filter,
};
use crate::filter::Refusal;
use crate::routine::{Compiled, Text};
use gx_ir::filter::ObjSet;

/// Emits an [`gx_ir::play::PlayCards`] effect (CR 608.2g, 608.2d, 118.9):
/// fills `s0` from the plain zone set with `FOR_EACH_OBJ` + `SET_ADD s0`, then
/// emits `CAST s0, #flags, #65535`: `CAST_FREE` when `free`, `CAST_ONE` (one
/// card, its caster's choice) or, for a count of any number (`u8::MAX`, CR
/// 107.1c), `CAST_ANY` with its pick list in `s1`, and `CAST_MAY` when `may`
/// (a `May`'s one step).
pub(crate) fn play_cards(
    x: &gx_ir::play::PlayCards,
    may: bool,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let any = x.count == u8::MAX;
    if x.count != 1 && !any {
        return Err("engine:play cards count".into());
    }
    // `CAST_ANY`'s pick list is `s1`: an earlier line's `s1` would be lost.
    let names_s1 = |l: &String| {
        l.split(|ch: char| !ch.is_ascii_alphanumeric())
            .any(|w| w == "s1")
    };
    if any && t.lines.iter().any(names_s1) {
        return Err("engine:play cards beside a set register".into());
    }
    if !matches!(x.set, ObjSet::Zone { .. }) {
        return Err("engine:play cards set".into());
    }
    let (fl, excluded) = set_filter(&x.set).map_err(|_| "engine:play cards set".to_owned())?;
    let f = filter_ref_regs(c, &fl, t)?;
    let r = t.reg()?;
    t.lines.push("SET_OP s0, s0, #0".into());
    let head = t.lines.len();
    t.lines.push(String::new());
    let skips = emit_skips(t, r, &excluded)?;
    t.lines.push(format!("SET_ADD s0, r{r}, #0"));
    let nx = t.lines.len();
    t.lines.push(format!("NEXT #{head}"));
    let end = t.lines.len();
    if let Some(l) = t.lines.get_mut(head) {
        *l = format!("FOR_EACH_OBJ r{r}, {f}, #{end}");
    }
    patch_skips(&mut t.lines, &skips, nx);
    let count = if any { CAST_ANY } else { CAST_ONE };
    let flags = (u16::from(x.free) * CAST_FREE) | count | (u16::from(may) * CAST_MAY);
    if any {
        // Names `s1` so the routine's `regs` byte counts it (`effects::sets`).
        t.lines.push("SET_OP s1, s1, #0".into());
    }
    t.lines.push(format!("CAST s0, #{flags}, #65535"));
    Ok(())
}
