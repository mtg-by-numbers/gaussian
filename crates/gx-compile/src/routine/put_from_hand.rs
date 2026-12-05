//! `gx-compile::routine::put_from_hand`: putting cards from a hand onto the
//! battlefield (CR 608.2d, 400.6, 614.1d).
//!
//! | IR | Ops | CR |
//! |---|---|---|
//! | `PutFromHand { filter, upto: 1, tapped }` | `CHOOSE_HAND r0, #f, ctx.controller`; `BATCH_OPEN`; `FOR_EACH_IN r1, s0, #end`; `PUT_ONTO_BATTLEFIELD r1, ctx.controller, #tapped`; `NEXT`; `BATCH_CLOSE` | 608.2d, 400.6, 614.1d |
//!
//! `CHOOSE_HAND` poses an `OBJECT` choice at the chooser's own hand (the
//! `HAND_ZONE` flag, `min` 0, so "you may" may choose none: CR 608.2d) and
//! delivers the pick into set register `s0`. The put is one batch, so several
//! cards enter together; the entry itself is `PUT_ONTO_BATTLEFIELD`, which
//! stages one `ZoneMove` through `act`, under the ability controller's
//! control (CR 110.2a) and tapped when `tapped` (CR 614.1d: the move carries
//! `enter_face::TAPPED`, so no "becomes tapped" event occurs).
//!
//! When an earlier line already names `s0`, the pick goes to the first set
//! register no line names (`sacrifice::free_set`), so an earlier
//! instruction's set is never overwritten (CR 608.2c).
//!
//! Refusals: `engine:put from hand in a mana ability`, `engine:put from hand
//! in a batch` (a suspension would split the batch, D4), `engine:put from
//! hand count` (not exactly one card), and `engine:put from hand beside a set
//! register` from [`free_set`](super::sacrifice::free_set) when every set
//! register is named.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::{Compiled, Text, filter_ref_regs, player, sacrifice};
use crate::filter::Refusal;
use gx_ir::filter::{Filter, PlayerRef};

/// Compiles putting up to `upto` cards passing `filter` from hand into `t`.
pub(super) fn line(
    filter: &Filter,
    upto: u8,
    tapped: bool,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    if !c.adds.is_empty() {
        return Err("engine:put from hand in a mana ability".into());
    }
    if t.batched {
        return Err("engine:put from hand in a batch".into());
    }
    if upto != 1 {
        return Err("engine:put from hand count".into());
    }
    let set_reg = sacrifice::free_set(t, "put from hand")?;
    let f = filter_ref_regs(c, filter, t)?;
    let seat = player(&PlayerRef::You, t)?;
    t.lines.push(format!("CHOOSE_HAND r{set_reg}, {f}, {seat}"));
    t.lines.push("BATCH_OPEN".into());
    let head = t.pc();
    t.lines.push(String::new());
    let r = t.reg()?;
    t.lines.push(format!(
        "PUT_ONTO_BATTLEFIELD r{r}, {seat}, #{}",
        u8::from(tapped)
    ));
    t.lines.push(format!("NEXT #{head}"));
    let end = t.pc();
    t.lines.push("BATCH_CLOSE".into());
    if let Some(l) = t.lines.get_mut(head) {
        *l = format!("FOR_EACH_IN r{r}, s{set_reg}, #{end}");
    }
    Ok(())
}
