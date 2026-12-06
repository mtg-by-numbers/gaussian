//! `gx-scenario::run::engine::mutant::rules_scn_607_615b`: the wrong engines
//! of the rules slice for CR 607, 614 and 615 (linked abilities, "can't"
//! effects, prevention shields made for several recipients). Each breaks one
//! mechanism of `gx-core`, `gx-view` or `gx-state` (its `HOMES` row), scoped
//! to the scenarios that prove it. One is an engine point (a one-line wrong
//! branch behind `gx_state::mutant::on("name")`, compiled in a debug build
//! only; docs/hld/16-scenarios.md, "Engine points").

use super::hooks::Hooks;
use crate::run::Refusal;
use crate::run::engine::{Game, Layout};
use gx_state::event::emit::shield_flag;
use gx_state::zone;
use std::any::Any;

group! {
    RulesScn607b;
    /// A choice that one linked ability already reads is not seen by a second
    /// ability linked to it: the cost modification that names "the chosen
    /// type" reads no choice, though the static pump beside it still does
    /// (CR 607.4 broken). An engine point in `gx-core::control::cast`.
    SecondLinkedReaderUnread,
    /// A permanent with a "can't enter" effect that enters sends the
    /// permanents already on the battlefield back to their owners' hands:
    /// the "can't" effect goes back in time (CR 614.17a broken).
    CantEffectReachesBack,
    /// A resolving spell that names several recipients leaves one prevention
    /// shield, kept by the first: the other recipients have none, and the
    /// first has them all (CR 615.11 broken).
    ShieldsCollapseToOneRecipient,
    /// An "as though it had flash" player rule is never honoured when checking
    /// cast timing (CR 609.4 broken). An engine point in
    /// `gx-core::control::cast::flash`.
    AsThoughFlashIgnored,
    /// Only the first active "as though it had flash" player rule is checked;
    /// a second permission is ignored (CR 609.4a broken). An engine point in
    /// `gx-core::control::cast::flash`.
    SecondAsThoughFlashIgnored,
}

/// The `gx_state::mutant::on` name each point variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::SecondLinkedReaderUnread, "second-linked-reader-unread"),
    (M::AsThoughFlashIgnored, "as-though-flash-ignored"),
    (
        M::SecondAsThoughFlashIgnored,
        "second-as-though-flash-ignored",
    ),
];

/// This group declares no rule-wide row: each wrong engine is scoped.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong engines: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::SecondLinkedReaderUnread,
        &["607.4"],
        &["one-choice-is-read-by-two-linked-abilities"],
    ),
    (
        M::CantEffectReachesBack,
        &["614.17a"],
        &["a-cant-effect-does-not-undo-what-already-happened"],
    ),
    (
        M::ShieldsCollapseToOneRecipient,
        &["615.11"],
        &["a-resolving-spell-makes-one-shield-for-each-recipient-it-names"],
    ),
    (
        M::AsThoughFlashIgnored,
        &["609.4"],
        &["an-as-though-flash-effect-applies-only-to-casting"],
    ),
    (
        M::SecondAsThoughFlashIgnored,
        &["609.4a"],
        &["two-as-though-flash-effects-each-apply"],
    ),
];

/// The module (or mechanism) each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::SecondLinkedReaderUnread, "gx-compile::layout"),
    (M::CantEffectReachesBack, "gx-core::replace"),
    (M::ShieldsCollapseToOneRecipient, "gx-state::store"),
    (M::AsThoughFlashIgnored, "gx-core::control::cast::flash"),
    (
        M::SecondAsThoughFlashIgnored,
        "gx-core::control::cast::flash",
    ),
];

/// The snapshot and hook plan of one of this group's wrong engines
/// (`HookPlan::of`): the `after` hook reads the slots as they were before.
pub(super) const fn plan(_m: M) -> super::HookPlan {
    super::HookPlan::ext(true, false, false)
}

/// The used body shield rows (the table's free bit is clear).
fn body_shields<G: Layout>(g: &mut Game<G>) -> Vec<usize> {
    let r = g.g.regions();
    (0..r.shields.len())
        .filter(|&k| {
            r.shields_free.get(k / 32).is_some_and(|w| w & (1 << (k % 32)) == 0)
                && r.shields[k].flags & shield_flag::BODY != 0
        })
        .collect()
}

impl Hooks for M {
    fn after<G: Layout>(
        self,
        g: &mut Game<G>,
        b: &super::Before,
        _saved: Option<&dyn Any>,
    ) -> Result<(), Refusal> {
        match self {
            M::ShieldsCollapseToOneRecipient => {
                let rows = body_shields(g);
                if let Some(&first) = rows.first() {
                    let r = g.g.regions();
                    let to = r.shields[first].recipient;
                    for k in rows {
                        r.shields[k].recipient = to;
                    }
                }
            }
            M::CantEffectReachesBack => back_in_time(g, b)?,
            M::SecondLinkedReaderUnread
            | M::AsThoughFlashIgnored
            | M::SecondAsThoughFlashIgnored => {}
        }
        Ok(())
    }
}

/// `CantEffectReachesBack`: when the stand-in "can't enter" permanent has just
/// entered, every other permanent already on the battlefield returns to its
/// owner's hand.
fn back_in_time<G: Layout>(g: &mut Game<G>, b: &super::Before) -> Result<(), Refusal> {
    let n = g.n();
    let bf = zone::battlefield(n);
    let back: Vec<(usize, usize)> = {
        let r = g.g.regions();
        let barred = gx_view::repl_index::stub::CANT_ENTER;
        let entered = r
            .slots
            .iter()
            .zip(b.slots.iter())
            .any(|(now, was)| now.zone == bf && was.zone != bf && now.card == barred);
        if !entered {
            return Ok(());
        }
        (0..r.slots.len())
            .filter(|&i| !zone::bit(r.free, i) && r.slots[i].zone == bf && r.slots[i].card != barred)
            .map(|i| (i, usize::from(r.slots[i].owner())))
            .collect()
    };
    for (si, owner) in back {
        g.move_slot_dirty(si, bf, zone::hand(owner), zone::Pos::Top)?;
    }
    Ok(())
}
