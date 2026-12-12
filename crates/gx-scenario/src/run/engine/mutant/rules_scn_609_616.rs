//! `gx-scenario::run::engine::mutant::rules_scn_609_616`: the wrong engines of
//! the rules chunk for CR 609 to 616 (effects, layers, replacement and prevention). Each breaks one
//! mechanism of `gx-core`, `gx-view` or `gx-state` (its `HOMES` row), scoped
//! to the scenarios that prove it.

use super::hooks::Hooks;
use crate::run::Refusal;
use crate::run::engine::{Game, Layout};
use gx_state::event::emit::shield_flag;
use gx_prog::op::Opcode;
use gx_state::zone;
use std::any::Any;

group! {
    RulesScn609;
    /// A resolving spell's `SHIELD` creates no shield (CR 615.4 broken): a
    /// prevention made in response to a damage spell never exists before the
    /// damage event, so the damage is dealt.
    ShieldMadeTooLate,
    /// A draw from an empty library is not proposed to the replacement
    /// probe: no draw replacement is applied to it (CR 614.11 broken).
    EmptyDrawNotProposed,
    /// A sequence of draws stops once one of its draws has been replaced:
    /// the replacement's actions end it (CR 614.11a broken).
    ReplacedDrawEndsSequence,
    /// A draw of no cards still proposes one draw, so a draw replacement
    /// applies to an event that never happens (CR 614.7 broken).
    EmptyDrawProposed,
    /// A draw a replacement touched still leaves its card for the additional
    /// action that follows the draw: `DRAWN` names the library's top card
    /// whatever replaced the draw (CR 121.6c, 614.11b broken). An engine
    /// point in `gx-core::exec::seat_ops`.
    ReplacedDrawKeepsItsCard,
}

/// The `gx_state::mutant::on` name each point variant turns on.
pub const POINTS: &[(M, &str)] = &[(M::ReplacedDrawKeepsItsCard, "replaced-draw-keeps-its-card")];

/// This group declares no rule-wide row: each wrong engine is scoped.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong engines: CR ids and the scenario file stems each
/// must kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (M::ShieldMadeTooLate, &["614.4"], &["a-prevention-shield-made-in-response-stops-the-damage-but-never-undoes-earlier-damage"]),
    (M::EmptyDrawNotProposed, &["121.6a"], &["a-draw-replacement-applies-with-no-cards-in-the-library"]),
    (M::ReplacedDrawEndsSequence, &["121.6b"], &["a-replaced-draw-finishes-its-draws-before-the-sequence-resumes"]),
    (M::ReplacedDrawKeepsItsCard, &["614.11b"], &["a-replaced-draw-skips-the-action-on-the-cards-drawn-instead"]),
(
    M::ShieldMadeTooLate,
    &["615.4", "614.4"],
    &["a-prevention-shield-made-in-response-stops-the-damage-but-never-undoes-earlier-damage"],
),
(
    M::EmptyDrawNotProposed,
    &["614.11", "121.6a"],
    &["a-draw-replacement-applies-with-no-cards-in-the-library"],
),
(
    M::ReplacedDrawEndsSequence,
    &["614.11a", "121.6b"],
    &["a-replaced-draw-finishes-its-draws-before-the-sequence-resumes"],
),
(
    M::EmptyDrawProposed,
    &["614.7"],
    &["a-replacement-of-an-event-that-never-happens-does-nothing"],
),
    (
        M::ReplacedDrawKeepsItsCard,
        &["121.6c", "614.11b"],
        &[
            "a-replaced-draw-skips-the-action-on-the-cards-drawn-instead",
            "a-draw-replaced-by-a-non-draw-skips-the-action-on-the-top-card",
            "a-sequence-of-replaced-draws-skips-the-action-on-every-card-drawn",
            "a-real-card-with-a-replaced-draw-skips-its-reveal-and-discard",
        ],
    )];

/// The module (or mechanism) each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[(M::ShieldMadeTooLate, "gx-core::exec::effect"),
    (M::EmptyDrawNotProposed, "gx-core::exec"),
    (M::ReplacedDrawEndsSequence, "gx-core::exec"),
    (M::EmptyDrawProposed, "gx-core::exec"),
    (M::ReplacedDrawKeepsItsCard, "gx-core::exec::seat_ops"),
];

/// The snapshot and hook plan of one of this group's wrong engines
/// (`HookPlan::of`).
pub(super) const fn plan(_m: M) -> super::HookPlan {
    super::HookPlan::LANE
}

/// The used shield rows (the table's free bit is clear).
fn live_shields<G: Layout>(g: &mut Game<G>) -> Vec<usize> {
    let r = g.g.regions();
    (0..r.shields.len())
        .filter(|&k| r.shields_free.get(k / 32).is_some_and(|w| w & (1 << (k % 32)) == 0))
        .collect()
}

impl Hooks for M {
    /// `ReplacedDrawEndsSequence`: the `DRAW` op reads its count as 1, so the
    /// sequence's later draws never run (`gx-core::exec`'s draw loop).
    fn regs<G: Layout>(self, _g: &mut Game<G>, code: Opcode, mut regs: [u32; 8]) -> [u32; 8] {
        if self == M::ReplacedDrawEndsSequence && code == Opcode::Draw {
            regs[1] = regs[1].min(1);
        }
        if self == M::EmptyDrawProposed && code == Opcode::Draw {
            regs[1] = regs[1].max(1);
        }
        regs
    }

    /// `EmptyDrawNotProposed`: the `DRAW` op answers at once when the drawing
    /// seat's library is empty (`gx-core::exec`'s draw loop never proposes it).
    fn op<G: Layout>(self, g: &mut Game<G>, code: Opcode, regs: &[u32; 8]) -> Option<u32> {
        if self != M::EmptyDrawNotProposed || code != Opcode::Draw {
            return None;
        }
        let seat = regs[0] as usize;
        let r = g.g.regions();
        let empty = seat < usize::from(g.seats) && zone::segment(r.order, r.zones, r.index, zone::library(seat)).is_empty();
        empty.then_some(0)
    }

    /// `ShieldMadeTooLate`: a body shield row `SHIELD` just wrote
    /// (`gx-core::exec::effect`) has nothing left to prevent, so it never serves a damage
    /// event that follows.
    fn after<G: Layout>(
        self,
        g: &mut Game<G>,
        _b: &super::Before,
        _saved: Option<&dyn Any>,
    ) -> Result<(), Refusal> {
        if self == M::ShieldMadeTooLate {
            for k in live_shields(g) {
                let r = g.g.regions();
                if r.shields[k].flags & shield_flag::BODY != 0 {
                    r.shields[k].remaining = 0;
                }
            }
        }
        Ok(())
    }
}
