// group: EngCoinFlip + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::eng_coin_flip`: wrong compiles of "if you
//! win the flip" (CR 705.2) and of a token that enters blocking (CR 509.4), each
//! a one-line branch in `gx-compile` behind `toggle::on("name")`.

group! {
    EngCoinFlip;
    /// A tails result wins the flip (wrong, CR 705.2).
    TailsWinsFlip,
    /// Every flip is won, whatever the coin shows (wrong, CR 705.2).
    FlipAlwaysWon,
    /// A lost-flip branch runs on a won flip instead of a lost flip (wrong, CR 705.2).
    FlipLostRunsOnWin,
    /// A flip by another player (such as the event's caster) flips for the
    /// ability's controller instead (wrong, CR 705.2, 705.3).
    FlipByReadsController,
    /// The token enters and is never put onto the block (wrong, CR 509.4).
    TokenNotBlocking,
}

const WON: &str = "a-won-flip-pumps-the-creature-cast-after-blockers";
const LOST: &str = "a-lost-flip-leaves-the-creature-alone";
const UPKEEP_LOSS: &str = "a-real-upkeep-lost-flip-deals-three-damage-and-a-win-deals-none";
const CASTER_LOSS: &str = "a-real-cast-trigger-flips-for-the-caster-and-counters-on-a-loss";
const UNCALLED: &str = "a-real-uncalled-heads-flip-counters-and-tails-copies-target-spell";
const BLOCK: &str = "a-token-made-after-blockers-enters-blocking-the-attacker";

pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped: CR ids and the scenario stems each must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::TailsWinsFlip,
        &["705.2"],
        &[WON, LOST, UPKEEP_LOSS, CASTER_LOSS, UNCALLED],
    ),
    (
        M::FlipAlwaysWon,
        &["705.2"],
        &[LOST, UPKEEP_LOSS, CASTER_LOSS, UNCALLED],
    ),
    (M::FlipLostRunsOnWin, &["705.2"], &[UPKEEP_LOSS, CASTER_LOSS]),
    (M::FlipByReadsController, &["705.2"], &[CASTER_LOSS]),
    (M::TokenNotBlocking, &["509.4"], &[BLOCK]),
];

pub const HOMES: &[(M, &str)] = &[
    (M::TailsWinsFlip, "gx-compile::routine::flow"),
    (M::FlipAlwaysWon, "gx-compile::routine::flow"),
    (M::FlipLostRunsOnWin, "gx-front::lower::lanes::coin_flip"),
    (M::FlipByReadsController, "gx-compile::routine::flow"),
    (M::TokenNotBlocking, "gx-compile::routine::tokens"),
];

/// The toggle name a wrong compile turns on in `gx_front::toggle` and `gx_compile::toggle`.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::TailsWinsFlip => "flip-tails-wins",
        M::FlipAlwaysWon => "flip-always-won",
        M::FlipLostRunsOnWin => "flip-lost-runs-on-win",
        M::FlipByReadsController => "flip-by-reads-controller",
        M::TokenNotBlocking => "blocking-token-not-blocking",
    }
}
