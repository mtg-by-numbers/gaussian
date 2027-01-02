// group: UntilNextTurn + HOMES + SCOPED + POINTS + PLAN
//! `gx-scenario::run::engine::mutant::until_next_turn`: engine points for a
//! continuous effect that lasts until its controller's next turn (CR 611.2a,
//! 500.1). The first is a one-line wrong branch in `gx-view::ce::durations`
//! behind `gx_state::mutant::on("name")`; `CoreEngine` turns the `POINTS` name
//! on for each engine call (docs/hld/16-scenarios.md, "Engine points"; a debug
//! build only). The second is an [`after`](Hooks::after) hook: the engine's
//! turn start asks only the seats with a record of their own, so the wrong
//! end is made from outside, as the record's end when any turn has begun.

use super::hooks::Hooks;
use crate::run::Refusal;
use crate::run::engine::{Game, Layout};
use gx_state::event::emit::dur;
use gx_state::event::{Event, EventKind};

group! {
    UntilNextTurn;
    /// The effect ends in the cleanup step of the turn it was made in, as an
    /// "until end of turn" one does (wrong, CR 611.2a, 500.1).
    UntilNextTurnEndsAtCleanup,
    /// The effect ends as the next turn of any seat begins, not its
    /// controller's (wrong, CR 500.1).
    UntilNextTurnEndsAnyTurn,
    /// "Until the end of your next turn" takes the turn it was made in for that one (wrong, CR 611.2a).
    NextTurnEndIsThisTurns,
    /// It ends as that turn begins (wrong, CR 514.2).
    NextTurnEndIsItsBeginning,
    /// It goes on for good once its player has left the game (wrong, CR 800.4m).
    NextTurnEndOutlastsALeaver,
    /// The turn its player leaves in does not end it, one more has to come (wrong, CR 800.4j, 800.4m).
    NextTurnEndNeedsItsPlayer,
    /// An effect "during that player's next turn" applies from the moment it is made (wrong, CR 611.2a).
    NextTurnEffectAppliesAtOnce,
    /// The next turn of any player is that turn (wrong, CR 611.2a).
    NextTurnEffectIsAnyones,
    /// Made in a turn of that player, it is about the turn that goes on (wrong, CR 500.7, 611.2a).
    NextTurnEffectIsThisTurns,
    /// "Its controller's next turn" is that of the player who controlled it as the effect was made (wrong, CR 109.4, 611.2a).
    NextTurnEffectStaysWithItsFirstPlayer,
    /// The creatures of the player who made an order to attack obey it, not those of the player it names (wrong, CR 508.1d).
    AttackOrderOnItsMaker,
    /// A battle is a permanent of its protector (wrong, CR 310.9).
    AttackBanOnBattlesByProtector,
    /// An effect "during that extra turn" wakes on any extra turn, not only the one it was made with (wrong, CR 500.7, 611.2a).
    ExtraTurnEffectWakesOnAnyExtra,
}

/// The `gx_state::mutant::on` name each engine point turns on.
pub const POINTS: &[(M, &str)] = &[
    (
        M::UntilNextTurnEndsAtCleanup,
        "until-next-turn-ends-at-cleanup",
    ),
    (M::NextTurnEndIsThisTurns, "next-turn-end-is-this-turns"),
    (
        M::NextTurnEndIsItsBeginning,
        "next-turn-end-is-its-beginning",
    ),
    (
        M::NextTurnEndOutlastsALeaver,
        "next-turn-end-outlasts-a-leaver",
    ),
    (
        M::NextTurnEndNeedsItsPlayer,
        "next-turn-end-needs-its-player",
    ),
    (M::NextTurnEffectAppliesAtOnce, "next-turn-effect-applies-at-once"),
    (M::NextTurnEffectIsAnyones, "next-turn-effect-is-anyones"),
    (M::NextTurnEffectIsThisTurns, "next-turn-effect-is-this-turns"),
    (
        M::NextTurnEffectStaysWithItsFirstPlayer,
        "next-turn-effect-stays-with-its-first-player",
    ),
    (M::AttackOrderOnItsMaker, "attack-order-on-its-maker"),
    (M::AttackBanOnBattlesByProtector, "attack-ban-on-battles-by-protector"),
    (M::ExtraTurnEffectWakesOnAnyExtra, "extra-turn-effect-wakes-on-any-extra"),
];

/// Only the `after` hook of the second variant reads the log.
pub(super) const fn plan(_m: M) -> super::HookPlan {
    super::HookPlan::ext(false, false, false)
}

const TURN_BEGIN: u8 = EventKind::TurnBegin as u8;

impl Hooks for M {
    fn after<G: Layout>(
        self,
        g: &mut Game<G>,
        b: &super::Before,
        _saved: Option<&dyn std::any::Any>,
    ) -> Result<(), Refusal> {
        if self != M::UntilNextTurnEndsAnyTurn || g.log.of(TURN_BEGIN) == b.turns {
            return Ok(());
        }
        let ends: Vec<usize> = {
            let r = g.g.regions();
            r.ce.iter()
                .enumerate()
                .filter(|&(k, rec)| {
                    r.ce_free
                        .get(k / 32)
                        .is_some_and(|w| w & (1 << (k % 32)) == 0)
                        && rec.dur_kind == dur::UNTIL_YOUR_NEXT_TURN
                })
                .map(|(k, _)| k)
                .collect()
        };
        for k in ends {
            g.emit(Event::new(EventKind::CeEnd, 0).with_c(k as u32))?;
        }
        Ok(())
    }
}

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::UntilNextTurnEndsAtCleanup,
        &["500.1"],
        &["a-real-until-your-next-turn-shrink-holds-through-three-turns"],
    ),
    (
        M::UntilNextTurnEndsAnyTurn,
        &["500.1"],
        &["a-real-until-your-next-turn-shrink-holds-through-three-turns"],
    ),
    (
        M::NextTurnEndIsThisTurns,
        &["611.2a"],
        &[
            "a-real-theft-until-the-end-of-your-next-turn-lasts-through-that-turn",
            "a-real-roll-of-twenty-takes-a-creature-until-the-end-of-your-next-turn",
            "a-real-order-to-attack-a-player-lasts-until-the-end-of-your-next-turn",
            "a-real-granted-can-t-be-sacrificed-ends-at-the-end-of-the-next-turn",
        ],
    ),
    (
        M::NextTurnEndIsItsBeginning,
        &["611.2a"],
        &[
            "a-real-theft-until-the-end-of-your-next-turn-lasts-through-that-turn",
            "a-real-theft-until-the-end-of-your-next-turn-ends-with-an-extra-turn",
            "a-real-granted-can-t-be-sacrificed-ends-at-the-end-of-the-next-turn",
        ],
    ),
    (
        M::NextTurnEndOutlastsALeaver,
        &["800.4m"],
        &["a-real-order-until-the-end-of-a-leavers-next-turn-ends-as-that-turn-would-have-begun"],
    ),
    (
        M::NextTurnEndNeedsItsPlayer,
        &["800.4j"],
        &["a-real-order-until-the-end-of-your-next-turn-ends-with-the-turn-its-player-left-in"],
    ),
    (M::NextTurnEffectAppliesAtOnce, &["611.2a"], &["a-real-order-stops-each-opponents-instants-in-their-own-next-turn"]),
    (M::NextTurnEffectIsAnyones, &["611.2a"], &[ "a-real-order-stops-each-opponents-instants-in-their-own-next-turn"]),
    (M::NextTurnEffectIsThisTurns, &["611.2a"], &["a-real-wall-keeps-the-creature-it-blocked-home-for-its-controllers-next-turn"]),
    (
        M::NextTurnEffectStaysWithItsFirstPlayer,
        &["611.2a"],
        &[
            "a-real-walls-hold-goes-to-the-player-who-took-the-creature",
            "a-real-walls-hold-waits-for-the-player-who-has-the-creature-by-then",
        ],
    ),
    (M::AttackOrderOnItsMaker, &["611.2a"], &["a-real-dare-makes-a-players-creatures-attack-you-in-their-next-turn-alone"]),
    (M::AttackBanOnBattlesByProtector, &["310.9"], &["a-real-host-and-their-permanents-are-safe-from-those-who-drew"]),
    (M::ExtraTurnEffectWakesOnAnyExtra, &["500.7"], &["a-real-power-up-bans-power-up-only-during-its-own-extra-turn-when-stacked"]),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::UntilNextTurnEndsAtCleanup, "gx-view::ce::durations"),
    (M::UntilNextTurnEndsAnyTurn, "gx-view::ce::durations"),
    (M::NextTurnEndIsThisTurns, "gx-view::ce::durations"),
    (M::NextTurnEndIsItsBeginning, "gx-view::ce::durations"),
    (M::NextTurnEndOutlastsALeaver, "gx-view::ce::durations"),
    (M::NextTurnEndNeedsItsPlayer, "gx-view::ce::durations"),
    (M::NextTurnEffectAppliesAtOnce, "gx-state::event::emit::ce"),
    (M::NextTurnEffectIsAnyones, "gx-view::ce::durations"),
    (M::NextTurnEffectIsThisTurns, "gx-core::exec::effect"),
    (M::NextTurnEffectStaysWithItsFirstPlayer, "gx-core::exec::effect"),
    (M::AttackOrderOnItsMaker, "gx-core::control::combat::checks::effect_block"),
    (M::AttackBanOnBattlesByProtector, "gx-core::control::combat::checks::attack_where"),
    (M::ExtraTurnEffectWakesOnAnyExtra, "gx-view::ce::durations"),
];
