//! `gx-core::trigger::its_turn`: a delayed trigger that waits for one turn which is not the turn it is
//! made in (CR 603.7a, 603.7b): "take an extra turn after this one. At the beginning of that turn's end
//! step, ...", "at the beginning of the end step on your next turn, ...",
//! "at the beginning of the next turn's upkeep, ...".
//!
//! The condition of its row is `cond::ITS_TURN`, and `Delayed.number` says which turn (`delayed::TURN`):
//!
//! | `value` | `number` | its turn is | it ends |
//! |---|---|---|---|
//! | `EXTRA_TURN` | the tag, 1 to 15, that `ADD_TURN` gave the turn it queued | the turn that runs with the tag | at the first cleanup after its turn has left the queue |
//! | `NEXT_TURN` | the low 16 bits of the number of the turn it is made in | the controller's first turn after that one | at the cleanup of that turn |
//! | `NEXT_TURN_OF_ANY` | the same | the first turn after that one, whoever's | at the cleanup of that turn |
//! | `TURN_OF_KEPT` | the same, not read | every turn of the player the record keeps | with its one trigger |
//! | `NEXT_TURN_OF_KEPT` | the same | that player's first turn after that one | at the cleanup of that turn |
//!
//! The tag stands beside the seat in the plan's queue (`turn_plan.extra_turns`), and while the turn
//! runs in the `Turn` frame (`control::turn::flag`). A turn that is skipped leaves the queue and never runs,
//! so its trigger never triggers (CR 500.11, 614.10); nor does one whose turn has no such step.
//!
//! Cost: none for a turn or a delayed trigger that is not of this kind.
//!
//! Design: [08-triggers.md](../../../../docs/hld/08-triggers.md).

use gx_prog::spell::{Cond, cond};
use gx_state::event::{EmitStore, emit::Regions};
use gx_state::store::d08_triggers::{Delayed, TrigEntry};
use gx_view::derive::Program;
use gx_view::trig_index::flags;

/// The tags there are: four bits, 0 for none.
const TAGS: u8 = 15;

/// The condition of the row of delayed record `d`, when it is of this kind.
fn waits(prog: &dyn Program, d: &Delayed) -> Option<Cond> {
    (d.subject_filter & gx_prog::delayed::PROGRAM != 0)
        .then(|| prog.trigger_cond(d.routine))
        .filter(|c| c.kind == cond::ITS_TURN)
}

/// Whether an extra turn with `tag` waits in the queue.
fn queued<B: ?Sized>(r: &Regions<'_, B>, tag: u16) -> bool {
    let n = usize::from(r.turn_plan.n_extra());
    let (turns, _) = r.turn_plan.extra_turns.as_chunks::<2>();
    turns.iter().take(n).any(|&[_, x]| u16::from(x) == tag)
}

/// Whether a live delayed record waits for the turn with `tag`.
fn waited_for<B: ?Sized>(r: &Regions<'_, B>, prog: &dyn Program, tag: u16) -> bool {
    crate::marks::used_rows(r.delayed_free, r.delayed.len())
        .filter_map(|i| r.delayed.get(i))
        .filter(|d| d.number == tag)
        .any(|d| waits(prog, d).is_some_and(|c| c.value == cond::EXTRA_TURN))
}

/// Engine point (CR 603.7b): wrong, every such turn has the same tag.
fn tags_shared() -> bool {
    gx_state::mutant::on("extra-turns-share-a-tag")
}

/// The tag for an extra turn that a delayed trigger waits for: the smallest that no turn in the
/// queue, no running turn and no delayed trigger has; `None` when every one is taken.
pub(crate) fn free_tag<G: EmitStore + ?Sized>(g: &mut G, prog: &dyn Program) -> Option<u8> {
    if tags_shared() {
        return Some(1);
    }
    let running = crate::control::turn::running_tag(g);
    let r = g.regions();
    (1..=TAGS).find(|&t| {
        let tag = u16::from(t);
        t != running
            && !queued(&r, tag)
            && !waited_for(&r, prog, tag)
            && !gx_view::ce::has_extra_turn_tag(r.ce, r.ce_free, u32::from(t))
    })
}

/// The number the record of a trigger with the condition `c` keeps as it is made: the tag of the
/// newest extra turn or this turn's number; `None` when no turn was added for it.
pub(crate) fn kept<G: EmitStore + ?Sized>(g: &mut G, prog: &dyn Program, c: &Cond) -> Option<u16> {
    let r = g.regions();
    if c.value != cond::EXTRA_TURN {
        return Some(r.turn_plan.turn_no as u16);
    }
    let newest = (r.turn_plan.n_extra() > 0).then(|| r.turn_plan.extra_turns.get(1));
    let tag = newest.flatten().map_or(0, |&t| u16::from(t));
    (tag != 0 && (tags_shared() || !waited_for(&r, prog, tag))).then_some(tag)
}

/// Whether this turn is the one that the delayed trigger of entry `e` waits for (`cond::ITS_TURN`). The
/// row's event names the player of a "next turn", so another turn of the same number is none.
#[cold]
#[inline(never)]
pub(super) fn holds<G: EmitStore + ?Sized>(g: &mut G, e: &TrigEntry, c: &Cond) -> bool {
    // Engine point (CR 603.7a): wrong, the first such step after it was made is taken.
    if gx_state::mutant::on("its-turn-is-any-turn") {
        return true;
    }
    if e.flags & flags::DELAYED == 0 {
        return false;
    }
    let running = u16::from(crate::control::turn::running_tag(g));
    let r = g.regions();
    let Some(d) = r.delayed.get(usize::from(e.row)) else {
        return false;
    };
    if c.value == cond::EXTRA_TURN {
        d.number != 0 && d.number == running
    } else {
        // Engine point (CR 603.7a, wrong): "that player's next turn" is the one it is made in.
        let any =
            c.value == cond::TURN_OF_KEPT || gx_state::mutant::on("their-next-turn-is-this-one");
        let later = any || d.number != r.turn_plan.turn_no as u16;
        later && (!of_kept(c) || active_is_kept(&r, d))
    }
}

/// Whether the turn that `c` asks for is one of the player its record keeps (CR 603.7a).
fn of_kept(c: &Cond) -> bool {
    matches!(c.value, cond::TURN_OF_KEPT | cond::NEXT_TURN_OF_KEPT)
}

/// Whether the player that delayed record `d` keeps has this turn.
fn active_is_kept<B: ?Sized>(r: &Regions<'_, B>, d: &Delayed) -> bool {
    // Engine point (CR 603.7a, wrong): the turn of its controller is taken.
    if gx_state::mutant::on("their-turn-is-yours") {
        return r.turn_plan.active == d.controller;
    }
    d.player == r.turn_plan.active + 1
}

/// Whether the turn that delayed record `d` waits for is over as this turn is cleaned up, or never
/// comes (CR 500.11, 514.2, 603.7b).
pub(crate) fn over<G: EmitStore + ?Sized>(g: &mut G, d: &Delayed, c: &Cond) -> bool {
    let r = g.regions();
    if c.value == cond::EXTRA_TURN {
        return !queued(&r, d.number);
    }
    // The step it waits for may be skipped, and then a later one is the next (CR 603.7b).
    if c.value == cond::TURN_OF_KEPT {
        return false;
    }
    let its = match c.value {
        cond::NEXT_TURN_OF_ANY => true,
        cond::NEXT_TURN_OF_KEPT => active_is_kept(&r, d),
        _ => r.turn_plan.active == d.controller,
    };
    // Engine point (CR 603.7b): wrong, a turn with no such step leaves it waiting.
    !gx_state::mutant::on("its-turn-is-a-later-turn")
        && its
        && d.number != r.turn_plan.turn_no as u16
}
