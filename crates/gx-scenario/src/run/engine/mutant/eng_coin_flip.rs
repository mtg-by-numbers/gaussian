// group: EngCoinFlip + HOMES + SCOPED + POINTS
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
    /// "When you win the flip" triggers on a lost flip, and "when you lose" on a won one (wrong, CR 705.2).
    FlipTriggersSwapped,
    /// A flip by another player (such as the event's caster) flips for the
    /// ability's controller instead (wrong, CR 705.2, 705.3).
    FlipByReadsController,
    /// Of coins where only heads and tails count, one that comes up heads is won (wrong, CR 705.2).
    UncalledFlipIsWon,
    /// Each flip is won, also one that is lost (wrong, CR 705.2): what triggers on a win.
    LostFlipIsHeardAsWon,
    /// A series "until you lose a flip" ends with the first flip (wrong, CR 705.1).
    SeriesIsOneFlip,
    /// "Or choose to stop flipping" is never asked (wrong, CR 608.2d).
    SeriesNeverAsks,
    /// The flips lost are counted for those won (wrong, CR 705.2).
    LostFlipsAreCounted,
    /// The token enters and is never put onto the block (wrong, CR 509.4).
    TokenNotBlocking,
}

const WON: &str = "a-won-flip-pumps-the-creature-cast-after-blockers";
const LOST: &str = "a-lost-flip-leaves-the-creature-alone";
const UPKEEP_LOSS: &str = "a-real-upkeep-lost-flip-deals-three-damage-and-a-win-deals-none";
const CASTER_LOSS: &str = "a-real-cast-trigger-flips-for-the-caster-and-counters-on-a-loss";
const UNCALLED: &str = "a-real-uncalled-heads-flip-counters-and-tails-copies-target-spell";
const BLOCK: &str = "a-token-made-after-blockers-enters-blocking-the-attacker";

const HEADS: &str = "two-real-coins-that-come-up-heads-win-no-flip";
const COUNTED: &str = "a-real-creature-enters-and-gets-a-counter-for-each-flip-won";

pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped: CR ids and the scenario stems each must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::TailsWinsFlip,
        &["705.2"],
        &[WON, LOST, UPKEEP_LOSS, CASTER_LOSS],
    ),
    (
        M::FlipAlwaysWon,
        &["705.2"],
        &[LOST, UPKEEP_LOSS, CASTER_LOSS],
    ),
    (M::FlipLostRunsOnWin, &["705.2"], &[UPKEEP_LOSS, CASTER_LOSS]),
    (
        M::FlipTriggersSwapped,
        &["705.2"],
        &[
            "a-real-flip-won-copies-the-second-spell-as-it-last-was",
            "a-real-flip-lost-deals-the-mana-value-of-the-second-spell",
        ],
    ),
    (M::FlipByReadsController, &["705.2"], &[CASTER_LOSS]),
    (
        M::UncalledFlipIsWon,
        &["608.2h"],
        &[HEADS, "a-real-heads-or-tails-spell-wins-no-flip"],
    ),
    (
        M::LostFlipIsHeardAsWon,
        &["608.2h"],
        &[
            "a-real-flip-that-is-lost-makes-no-token",
            "a-real-series-of-flips-that-starts-with-a-loss-is-one-flip",
        ],
    ),
    (
        M::SeriesIsOneFlip,
        &["608.2h"],
        &["a-real-series-of-flips-ends-with-the-first-one-lost", COUNTED],
    ),
    (
        M::SeriesNeverAsks,
        &["608.2h"],
        &["a-real-gamble-stopped-after-one-win-deals-three-damage"],
    ),
    (
        M::LostFlipsAreCounted,
        &["608.2h", "705.2"],
        &[COUNTED, UNCALLED, "a-real-creature-enters-and-gets-no-counter-when-the-first-flip-is-lost"],
    ),
    (M::TokenNotBlocking, &["509.4"], &[BLOCK]),
];

pub const HOMES: &[(M, &str)] = &[
    (M::TailsWinsFlip, "gx-compile::routine::flow"),
    (M::FlipAlwaysWon, "gx-compile::routine::flow"),
    (M::FlipLostRunsOnWin, "gx-front::lower::dice"),
    (M::FlipTriggersSwapped, "gx-front::lower::dice"),
    (M::FlipByReadsController, "gx-compile::routine::flow"),
    (M::UncalledFlipIsWon, "gx-view::repl_index"),
    (M::LostFlipIsHeardAsWon, "gx-view::repl_index"),
    (M::SeriesIsOneFlip, "gx-compile::routine::dice"),
    (M::SeriesNeverAsks, "gx-compile::routine::dice"),
    (M::LostFlipsAreCounted, "gx-compile::routine::dice"),
    (M::TokenNotBlocking, "gx-compile::routine::tokens"),
];

/// The `gx_state::mutant::on` name of the wrong engines among them.
pub const POINTS: &[(M, &str)] = &[
    (M::UncalledFlipIsWon, "uncalled-flip-is-won"),
    (M::LostFlipIsHeardAsWon, "lost-flip-is-won"),
];

/// The toggle name a wrong compile turns on in `gx_front::toggle` and `gx_compile::toggle`.
pub const fn toggle(m: M) -> Option<&'static str> {
    Some(match m {
        M::TailsWinsFlip => "flip-tails-wins",
        M::FlipAlwaysWon => "flip-always-won",
        M::FlipLostRunsOnWin => "flip-lost-runs-on-win",
        M::FlipTriggersSwapped => "flip-triggers-swapped",
        M::FlipByReadsController => "flip-by-reads-controller",
        M::SeriesIsOneFlip => "coin-flipped-once",
        M::SeriesNeverAsks => "coin-series-never-asks",
        M::LostFlipsAreCounted => "flips-lost-are-counted",
        M::TokenNotBlocking => "blocking-token-not-blocking",
        M::UncalledFlipIsWon | M::LostFlipIsHeardAsWon => return None,
    })
}
