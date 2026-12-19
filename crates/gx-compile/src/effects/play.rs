//! `gx-compile::effects::play`: "you may play/cast a card of a set" (CR 608.2g, 608.2d, 118.9).

use super::{CAST_FREE, CAST_MAY, CAST_ONE, emit_skips, filter_ref_regs, patch_skips, set_filter};
use crate::filter::Refusal;
use crate::routine::{Compiled, Text};
use gx_ir::filter::ObjSet;

/// Emits an [`gx_ir::play::PlayCards`] effect (CR 608.2g, 608.2d, 118.9):
/// fills `s0` from the plain zone set with `FOR_EACH_OBJ` + `SET_ADD s0`, then
/// emits `CAST s0, #flags, #65535`: `CAST_FREE` when `free`, always `CAST_ONE`
/// (one card, its caster's choice), `CAST_MAY` when `may` (a `May`'s one step).
pub(crate) fn play_cards(
    x: &gx_ir::play::PlayCards,
    may: bool,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    if x.count != 1 {
        return Err("engine:play cards count".into());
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
    let flags = (u16::from(x.free) * CAST_FREE) | CAST_ONE | (u16::from(may) * CAST_MAY);
    t.lines.push(format!("CAST s0, #{flags}, #65535"));
    Ok(())
}
