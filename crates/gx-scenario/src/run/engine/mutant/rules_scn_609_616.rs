//! `gx-scenario::run::engine::mutant::rules_scn_609_616`: the wrong engines of
//! the rules chunk for CR 609 to 616 (effects, layers, replacement and prevention). Each breaks one
//! mechanism of `gx-core`, `gx-view` or `gx-state` (its `HOMES` row), scoped
//! to the scenarios that prove it.

use super::hooks::Hooks;
use crate::run::Refusal;
use crate::run::engine::{Game, Layout};
use gx_prog::op::Opcode;
use gx_state::event::emit::shield_flag;
use std::any::Any;

group! {
    RulesScn609;
    /// A resolving spell's `SHIELD` creates no shield (CR 615.4 broken): a
    /// prevention made in response to a damage spell never exists before the
    /// damage event, so the damage is dealt.
    ShieldMadeTooLate,
    /// A sequence of draws stops once one of its draws has been replaced:
    /// the replacement's actions end it (CR 614.11a broken).
    ReplacedDrawEndsSequence,
    /// A draw a replacement touched still leaves its card for the additional
    /// action that follows the draw: `DRAWN` names the library's top card
    /// whatever replaced the draw (CR 121.6c, 614.11b broken). An engine
    /// point in `gx-core::exec::seat_ops`.
    ReplacedDrawKeepsItsCard,
    /// The draw of an optional replacement that its player declined leaves no card for the action
    /// that follows it (CR 121.6c broken: the draw was not replaced).
    DeclinedReplacementLosesTheCard,
    /// A draw that the routine run in place of a draw makes is a new event, so the effect that runs it is
    /// applied again (CR 614.5 broken).
    RoutineDrawStartsUnapplied,
    /// The rows that stand for such a routine are written with the draws behind them (CR 614.6 broken).
    DrawRoutineRowsWritten,
    /// Such a routine ends as an ability does: the active player gets priority in the middle of the effect
    /// that draws, with state-based actions and triggers (CR 603.3, 704.3 broken).
    DrawRoutineEndsAsAnAbility,
    /// The player who would draw causes a discard that is made in place of the draw, and not the controller of
    /// the effect that replaces it (CR 614.6 broken).
    DrawRoutineDiscardByTheDrawer,
    /// "The next time you would draw a card" is used up only after the routine in place of the draw, when the
    /// player may be gone with the effect (CR 614.5, 800.4a broken).
    DrawRoutineBeforeItsShieldIsUsed,
    /// Of what resolves only the spell whose draw was replaced stays when its player leaves, and not the
    /// routine that runs in place of the draw (CR 608.2m broken).
    DepartedRoutineGoesWithItsPlayer,
}

/// The `gx_state::mutant::on` name each point variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::ReplacedDrawKeepsItsCard, "replaced-draw-keeps-its-card"),
    (
        M::DeclinedReplacementLosesTheCard,
        "declined-replacement-loses-the-drawn-card",
    ),
    (
        M::RoutineDrawStartsUnapplied,
        "routine-draw-starts-unapplied",
    ),
    (M::DrawRoutineRowsWritten, "draw-routine-rows-written"),
    (
        M::DrawRoutineEndsAsAnAbility,
        "draw-routine-ends-as-an-ability",
    ),
    (
        M::DrawRoutineDiscardByTheDrawer,
        "draw-routine-discard-by-the-drawer",
    ),
    (
        M::DrawRoutineBeforeItsShieldIsUsed,
        "draw-routine-before-its-shield-is-used",
    ),
    (
        M::DepartedRoutineGoesWithItsPlayer,
        "departed-routine-goes-with-its-player",
    ),
];

/// This group declares no rule-wide row: each wrong engine is scoped.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong engines: CR ids and the scenario file stems each
/// must kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::ShieldMadeTooLate,
        &["614.4"],
        &["a-prevention-shield-made-in-response-stops-the-damage-but-never-undoes-earlier-damage"],
    ),
    (
        M::ReplacedDrawEndsSequence,
        &["121.6b"],
        &["a-replaced-draw-finishes-its-draws-before-the-sequence-resumes"],
    ),
    (
        M::ReplacedDrawKeepsItsCard,
        &["614.11b"],
        &["a-replaced-draw-skips-the-action-on-the-cards-drawn-instead"],
    ),
    (
        M::ShieldMadeTooLate,
        &["615.4", "614.4"],
        &["a-prevention-shield-made-in-response-stops-the-damage-but-never-undoes-earlier-damage"],
    ),
    (
        M::ReplacedDrawEndsSequence,
        &["614.11a", "121.6b"],
        &["a-replaced-draw-finishes-its-draws-before-the-sequence-resumes"],
    ),
    (
        M::ReplacedDrawKeepsItsCard,
        &["121.6c", "614.11b"],
        &[
            "a-replaced-draw-skips-the-action-on-the-cards-drawn-instead",
            "a-draw-replaced-by-a-non-draw-skips-the-action-on-the-top-card",
            "a-sequence-of-replaced-draws-skips-the-action-on-every-card-drawn",
            "a-real-card-with-a-replaced-draw-skips-its-reveal-and-discard",
            "a-real-draw-replaced-by-the-answer-to-a-question-skips-the-discard",
        ],
    ),
    (
        M::DeclinedReplacementLosesTheCard,
        &["121.6c"],
        &["a-real-draw-whose-dredge-is-declined-still-discards-the-card-it-drew"],
    ),
    (
        M::RoutineDrawStartsUnapplied,
        &["614.5"],
        &["a-real-replaced-draw-is-not-replaced-twice-by-one-effect", "a-real-enchantment-has-each-explore-begin-with-a-scry", "a-player-chooses-between-two-real-effects-on-an-explore"],
    ),
    (
        M::DrawRoutineRowsWritten,
        &["614.6"],
        &["a-real-draw-replaced-by-a-look-at-three-takes-one-and-buries-two"],
    ),
    (
        M::DrawRoutineBeforeItsShieldIsUsed,
        &["614.5"],
        &["a-player-who-leaves-while-others-discard-in-place-of-their-draw-draws-no-more"],
    ),
    (
        M::DepartedRoutineGoesWithItsPlayer,
        &["608.2m"],
        &["a-player-who-leaves-while-each-player-returns-a-permanent-in-place-of-their-draw-stops-nobody"],
    ),
    (
        M::DrawRoutineEndsAsAnAbility,
        &["603.3"],
        &["a-real-look-in-place-of-a-draw-ends-without-putting-triggers-on-the-stack"],
    ),
    (
        M::DrawRoutineEndsAsAnAbility,
        &["614.11a"],
        &["a-real-look-in-place-of-a-draw-ends-without-state-based-actions"],
    ),
    (
        M::DrawRoutineDiscardByTheDrawer,
        &["614.6"],
        &[
            "a-real-card-discarded-in-place-of-a-draw-for-an-opponents-effect-enters-the-battlefield",
        ],
    ),
];

/// The module (or mechanism) each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::ShieldMadeTooLate, "gx-core::exec::effect"),
    (M::ReplacedDrawEndsSequence, "gx-core::exec"),
    (M::ReplacedDrawKeepsItsCard, "gx-core::exec::seat_ops"),
    (
        M::DeclinedReplacementLosesTheCard,
        "gx-core::exec::seat_ops",
    ),
    (
        M::RoutineDrawStartsUnapplied,
        "gx-core::control::replace::ran",
    ),
    (M::DrawRoutineRowsWritten, "gx-core::control::replace::ran"),
    (
        M::DrawRoutineDiscardByTheDrawer,
        "gx-core::replace::filters",
    ),
    (M::DrawRoutineBeforeItsShieldIsUsed, "gx-core::control::replace::ran"),
    (M::DepartedRoutineGoesWithItsPlayer, "gx-core::control::resolve::later"),
    (M::DrawRoutineEndsAsAnAbility, "gx-core::control::resolve"),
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
        .filter(|&k| {
            r.shields_free
                .get(k / 32)
                .is_some_and(|w| w & (1 << (k % 32)) == 0)
        })
        .collect()
}

impl Hooks for M {
    /// `ReplacedDrawEndsSequence`: the `DRAW` op reads its count as 1, so the
    /// sequence's later draws never run (`gx-core::exec`'s draw loop).
    fn regs<G: Layout>(self, _g: &mut Game<G>, code: Opcode, mut regs: [u32; 8]) -> [u32; 8] {
        if self == M::ReplacedDrawEndsSequence && code == Opcode::Draw {
            regs[1] = regs[1].min(1);
        }
        regs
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
