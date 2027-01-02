//! `gx-compile::routine::flow::may::pick`: "you may choose a card ...; if you
//! don't, ..." (CR 608.2c, 608.2d), `MayElse([[ChooseCards { n: 1 }], otherwise])`.
//!
//! The choice of the card is the "may": one pick list of up to one card, a done
//! answering no, and no yes or no before it (a choice over objects is one pick
//! list, 608.2d). Nothing to pick is a no too: the list is not posed and
//! "if you don't" holds (608.2d). The count of the cards picked, taken before they
//! move (`COUNT_SET`), tells which: some, and the second list is jumped; none, and it
//! runs.
//!
//! "You may put a creature card from your hand onto the battlefield. If you do, ...; if you
//! don't, ..." ([`put`]) is one list too, and the count of the cards picked, taken before
//! they move, tells which: what becomes of a card put counts for nothing (CR 118.11).
//!
//! Design: [02-ir-program-filters.md](../../../../../../docs/hld/02-ir-program-filters.md) "Routine compile".

use crate::filter::Refusal;
use crate::routine::flow::{count_picked, fill, hole, must_arrive};
use crate::routine::{Compiled, Text};
use gx_ir::effect::Effect;

use super::{Close, close};

/// Compiles the one up-to-one pick `pick` (a `ChooseCards`) then `otherwise`,
/// which runs when no card was picked.
pub(super) fn line(
    pick: &Effect,
    otherwise: &[Effect],
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let left = t.this_way.mark();
    crate::routine::line(pick, c, t)?;
    // Wrong compile (scenario mutants): the second list never runs, or runs after a pick too.
    let never = crate::toggle::on("pay-by-doing-pick-else-never");
    let always = crate::toggle::on("pay-by-doing-pick-else-always");
    let mark = t.next;
    let d = count_picked(t)?;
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

/// Whether [`put`] says `steps`, a put from the hand and what follows it: something hangs on it, nothing
/// of that is on the permanent that arrives, and the register that collects it is free.
pub(super) fn stands_alone(steps: &[Effect], otherwise: Option<&[Effect]>, t: &Text<'_>) -> bool {
    let toggled =
        crate::toggle::on("may-set-yes-no") || crate::toggle::on("split-found-choice-skipped");
    let rest = steps.get(1..).unwrap_or_default();
    (otherwise.is_some() || !rest.is_empty())
        && !t.batched
        && !toggled
        && !crate::routine::created::any_reads(rest)
        && !(1..steps.len()).any(|i| crate::routine::entering::follows(steps, i))
        && !crate::routine::sacrifice::names_set(t, 0)
}

/// `PutFromHand` of up to one card, `rest` when one was picked and `otherwise` when none was
/// (CR 608.2c, 608.2d, 118.12).
pub(super) fn put(
    first: &Effect,
    rest: &[Effect],
    otherwise: Option<&[Effect]>,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let Effect::PutFromHand {
        filter,
        upto,
        tapped,
    } = first
    else {
        return Err("engine:flow".into());
    };
    let left = t.this_way.mark();
    let found_before = t.found_live;
    let (d, jump) = crate::routine::put_from_hand::line_collected(filter, *upto, *tapped, c, t)?;
    let arrived = if must_arrive() {
        super::super::filter_set_battlefield(0, c, t)?;
        t.lines.push(format!("COUNT_SET r{d}, s0, #0"));
        Some(hole(t))
    } else {
        None
    };
    // Wrong compiles (scenario mutants, CR 118.12): what hangs on it happens always, or never.
    let never = crate::toggle::on("put-card-arm-never");
    let (steps, other) = if never {
        (&[][..], None)
    } else {
        (rest, otherwise)
    };
    crate::routine::created::lines(steps, c, t)?;
    let x = Close {
        left,
        jump,
        d,
        none: None,
        found_before,
    };
    close(x, other, c, t)?;
    if let (true, Some(other)) = (never, otherwise) {
        crate::routine::created::lines(other, c, t)?;
    }
    if crate::toggle::on("put-card-arm-always") {
        fill(t, jump, format!("JUMP #{}", jump + 1));
    }
    if let Some(at) = arrived {
        let end = t.pc();
        fill(t, at, format!("JUMP_IF_NOT r{d}, #{end}"));
    }
    Ok(())
}
