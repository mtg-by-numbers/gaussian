//! `gx-compile::routine::flow::may::pick`: "you may choose a card ...; if you
//! don't, ..." (CR 608.2c, 608.2d), `MayElse([[ChooseCards { n: 1 }], otherwise])`.
//!
//! The choice of the card is the "may": one pick list of up to one card, a done
//! answering no, and no yes or no before it (a choice over objects is one pick
//! list, 608.2d). Nothing to pick is a no too: the list is not posed and
//! "if you don't" holds (608.2d). The count of the set the pick moved
//! (`COUNT_SET`) tells which: some, and the second list is jumped; none, and it
//! runs.
//!
//! Design: [02-ir-program-filters.md](../../../../../../docs/hld/02-ir-program-filters.md) "Routine compile".

use crate::filter::Refusal;
use crate::routine::flow::{fill, hole};
use crate::routine::{Compiled, Text};
use gx_ir::effect::Effect;

/// Compiles the one up-to-one pick `pick` (a `ChooseCards`) then `otherwise`,
/// which runs when no card moved.
pub(super) fn line(
    pick: &Effect,
    otherwise: &[Effect],
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let left = t.this_way.mark();
    crate::routine::line(pick, c, t)?;
    let Some(set) = t.lines.iter().rev().find_map(|l| {
        l.strip_prefix("MOVE_SET s")?
            .split(',')
            .next()?
            .parse::<u8>()
            .ok()
    }) else {
        return Err("engine:flow".into());
    };
    // Wrong compile (scenario mutants): the second list never runs, or runs after a pick too.
    let never = crate::toggle::on("pay-by-doing-pick-else-never");
    let always = crate::toggle::on("pay-by-doing-pick-else-always");
    let mark = t.next;
    let d = t.reg()?;
    t.lines.push(format!("COUNT_SET r{d}, s{set}, #0"));
    let jump = hole(t);
    t.release(mark, c);
    let found_before = t.found_live;
    // CR 608.2c: the card picked is not there when none was.
    let picked = t.this_way.close_arm(left);
    if !never {
        crate::routine::created::lines(otherwise, c, t)?;
    }
    t.this_way.rejoin(left, picked);
    t.found_live |= found_before;
    let end = t.pc();
    fill(
        t,
        jump,
        if always {
            format!("JUMP #{}", jump + 1)
        } else {
            format!("JUMP_IF r{d}, #{end}")
        },
    );
    Ok(())
}
