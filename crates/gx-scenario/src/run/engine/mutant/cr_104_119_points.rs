// group: Cr104119Points + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::cr_104_119_points`: engine points for
//! the rules of how a game ends (CR 104: winning, losing, a draw, leaving),
//! of life (CR 119: the starting total, damage, payment, setting and
//! exchanging it) and of the start of the game (CR 103) that only a
//! store-rewriting wrong engine still proved (#6230). Each variant
//! turns on one `gx_state::mutant` point, a wrong branch where the rule is
//! carried out. A variant that replaces a fixture of the same mistake keeps
//! that fixture's name and rows. Compiled in a debug build only.

group! {
    Cr104119Points;
    /// The game goes on while one seat is left (CR 104.1).
    GameGoesOn,
    /// A concession makes the seat after the conceding seat leave
    /// (CR 104.3a).
    ConcessionNextSeatLeaves,
    /// A win effect makes the seat after the named one win (CR 104.2).
    WinGoesToNextSeat,
    /// The last seat left does not win: the game ends a draw (CR 104.2a).
    LastSeatDraws,
    /// A win effect ends the game as a draw (CR 104.2b).
    WinEffectIsADraw,
    /// A loss that leaves two seats ends the game as a draw (CR 104.3).
    TwoLeftEndsGame,
    /// Only a life total of exactly 0 loses; a negative one does not
    /// (CR 104.3b).
    OnlyZeroLifeLoses,
    /// Only exactly ten poison counters lose; more do not (CR 104.3d).
    PoisonLossOnlyAtTen,
    /// A lose-the-game effect makes its seat win (CR 104.3e).
    LoseEffectWins,
    /// A win effect for a seat that has lost makes it win anyway
    /// (CR 104.3f).
    LostSeatWins,
    /// A draw effect makes every seat left win (CR 104.4).
    DrawEveryoneWins,
    /// Seats that all leave at once win together (CR 104.4a).
    AllLeaversWin,
    /// A loss makes the seat after the loser leave (CR 104.5).
    LossLeavesNextSeat,
    /// Every format starts at the Commander life (CR 103.4, 119.1).
    StartAtCommanderLife,
    /// The starting life is read for four seats at any seat count
    /// (CR 119.1d).
    LifeReadForFourSeats,
    /// Damage to a seat makes the seat after it lose the life (CR 119.2).
    DamageLossToNextSeat,
    /// A payment of 0 life is a loss of 0 life (CR 119.4b).
    ZeroLifePaymentIsALoss,
    /// Setting a life total higher is a loss of the difference (CR 119.5).
    SetLifeUpIsALoss,
    /// An exchange of life totals that a "can't gain" or "can't lose" effect
    /// stops in half still does the other half (CR 119.7, 119.8).
    ExchangeHalfHappens,
    /// A would-gain replacement applies twice to one gain (CR 119.10).
    GainReplacementTwice,
    /// The seat that plays first draws on its first turn even in a two-seat
    /// game (CR 103.8a).
    FirstDrawKept,
    /// The first turn goes to seat one, not the starting seat (CR 103.8).
    FirstTurnToSeatOne,
    /// The starting seat is the one after the seat the random result names
    /// (CR 103.1).
    StartingSeatIsNextSeat,
    /// The starting seat's library is not shuffled at the deal (CR 103.3).
    StartingSeatUnshuffled,
    /// A seat at 0 or less life loses only once the stack is empty, not at
    /// the check before each priority, so a gain that resolves later saves it
    /// (CR 119.6, 704.5a, 117.5). No ledger row: only the `life-zone`
    /// template's cases kill it (`template::SPECS`).
    ZeroLifeWaitsForEmptyStack,
    /// A "can't win" effect stops the win of the last seat left once every
    /// opponent has left the game (CR 104.2a).
    CantWinStopsLastSeat,
    /// Exchanging life totals, or one with a size, exchanges nothing (CR 701.12c).
    ExchangeLifeIgnored,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::ExchangeLifeIgnored, "exchange-life-ignored"),
    (M::GameGoesOn, "game-goes-on"),
    (M::ConcessionNextSeatLeaves, "concession-next-seat-leaves"),
    (M::WinGoesToNextSeat, "win-goes-to-next-seat"),
    (M::LastSeatDraws, "last-seat-draws"),
    (M::WinEffectIsADraw, "win-effect-is-a-draw"),
    (M::TwoLeftEndsGame, "two-left-ends-game"),
    (M::OnlyZeroLifeLoses, "only-zero-life-loses"),
    (M::PoisonLossOnlyAtTen, "poison-loses-only-at-ten"),
    (M::LoseEffectWins, "lose-effect-wins"),
    (M::LostSeatWins, "lost-seat-wins"),
    (M::DrawEveryoneWins, "draw-everyone-wins"),
    (M::AllLeaversWin, "all-leavers-win"),
    (M::LossLeavesNextSeat, "loss-leaves-next-seat"),
    (M::StartAtCommanderLife, "start-at-commander-life"),
    (M::LifeReadForFourSeats, "life-read-for-four-seats"),
    (M::DamageLossToNextSeat, "damage-loss-to-next-seat"),
    (M::ZeroLifePaymentIsALoss, "zero-life-payment-is-a-loss"),
    (M::SetLifeUpIsALoss, "set-life-up-is-a-loss"),
    (M::ExchangeHalfHappens, "exchange-half-happens"),
    (M::GainReplacementTwice, "gain-replacement-twice"),
    (M::FirstDrawKept, "first-draw-kept"),
    (M::FirstTurnToSeatOne, "first-turn-to-seat-one"),
    (M::StartingSeatIsNextSeat, "starting-seat-is-next-seat"),
    (M::StartingSeatUnshuffled, "starting-seat-unshuffled"),
    (M::ZeroLifeWaitsForEmptyStack, "zero-life-waits-for-empty-stack"),
    (M::CantWinStopsLastSeat, "cant-win-stops-last-seat"),
];

/// The rule-wide engine points, each with the CR ids whose scenarios must
/// fail on it (a replaced fixture's rows, kept).
pub const ALL: &[(M, &[&str])] = &[
    (M::ExchangeLifeIgnored, &["701.12", "701.12c"]),
    (M::GameGoesOn, &["104.1"]),
    (M::ConcessionNextSeatLeaves, &["104.3a"]),
    (M::WinGoesToNextSeat, &["104.2"]),
    (M::LastSeatDraws, &["104.2a"]),
    (M::TwoLeftEndsGame, &["104.3"]),
    (M::PoisonLossOnlyAtTen, &["104.3d"]),
    (M::LoseEffectWins, &["104.3e"]),
    (M::LostSeatWins, &["104.3f"]),
    (M::DrawEveryoneWins, &["104.4"]),
    (M::AllLeaversWin, &["104.4a"]),
    (M::LossLeavesNextSeat, &["104.5"]),
    (M::DamageLossToNextSeat, &["119.2"]),
    (M::SetLifeUpIsALoss, &["119.5"]),
    (M::GainReplacementTwice, &["119.10"]),
    (M::FirstDrawKept, &["103.8a"]),
    (M::FirstTurnToSeatOne, &["103.8"]),
    (M::StartingSeatIsNextSeat, &["103.1"]),
    (M::StartingSeatUnshuffled, &["103.3"]),
];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    // Scoped: other citers of 119.7 stop a gain of life and exchange nothing.
    (
        M::ExchangeHalfHappens,
        &["119.7", "119.8"],
        &[
            "an-exchange-cannot-lower-a-seat-that-cannot-lose",
            "an-exchange-cannot-raise-a-seat-that-cannot-gain",
            "a-real-artifact-exchanges-the-life-of-two-players-or-nothing",
            "a-real-plant-exchanges-nothing-when-no-life-can-be-gained",
        ],
    ),
    (
        M::CantWinStopsLastSeat,
        &["104.2a"],
        &["conceded-opponents-give-the-win-despite-cant-win"],
    ),
    // The same with the opponents lost to state-based actions.
    (
        M::CantWinStopsLastSeat,
        &["104.3b"],
        &["lost-opponents-give-the-win-despite-cant-win"],
    ),
    // Scoped: its other citer also cites 104.2 and does not prove 104.2b
    // today; a row there would change 104.2b's pass count.
    (
        M::WinEffectIsADraw,
        &["104.2b"],
        &["a-real-card-stops-a-loss-and-a-win"],
    ),
    (
        M::OnlyZeroLifeLoses,
        &["104.3b"],
        &["zero-life-loses-at-the-next-priority"],
    ),
    (M::OnlyZeroLifeLoses, &["119.6"], &["negative-life-loses"]),
    (
        M::StartAtCommanderLife,
        &["103.4"],
        &[
            "a-real-four-seat-free-for-all-starts-every-seat-at-twenty",
            "duel-starts-at-twenty-and-the-first-seat-skips-its-draw",
        ],
    ),
    (M::StartAtCommanderLife, &["119.1"], &["a-duel-starts-at-twenty"]),
    (
        M::LifeReadForFourSeats,
        &["119.1d"],
        &["brawl-starts-at-twenty-five-with-two-seats"],
    ),
    (
        M::ZeroLifePaymentIsALoss,
        &["119.4b"],
        &[
            "paying-zero-life-emits-no-lose-life",
            "paying-zero-life-at-negative-life",
        ],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::ExchangeLifeIgnored, "event"),
    (M::GameGoesOn, "gx-core::control::game"),
    (M::ConcessionNextSeatLeaves, "gx-core::control::game"),
    (M::WinGoesToNextSeat, "gx-core::exec"),
    (M::LastSeatDraws, "gx-core::control::game"),
    (M::WinEffectIsADraw, "gx-core::exec"),
    (M::TwoLeftEndsGame, "gx-core::control::game"),
    (M::OnlyZeroLifeLoses, "gx-view::sba_cand"),
    (M::PoisonLossOnlyAtTen, "gx-view::sba_cand"),
    (M::LoseEffectWins, "gx-core::exec"),
    (M::LostSeatWins, "gx-core::exec"),
    (M::DrawEveryoneWins, "gx-core::exec"),
    (M::AllLeaversWin, "gx-core::control::game"),
    (M::LossLeavesNextSeat, "gx-core::exec"),
    (M::StartAtCommanderLife, "gx-core::control::game"),
    (M::LifeReadForFourSeats, "gx-core::control::game"),
    (M::DamageLossToNextSeat, "gx-core::act"),
    (M::ZeroLifePaymentIsALoss, "gx-core::control::activate"),
    (M::SetLifeUpIsALoss, "gx-core::exec"),
    (M::ExchangeHalfHappens, "gx-core::exec"),
    (M::GainReplacementTwice, "gx-core::replace"),
    (M::FirstDrawKept, "gx-core::control::turn"),
    (M::FirstTurnToSeatOne, "gx-core::control::game"),
    (M::StartingSeatIsNextSeat, "gx-core::control::game"),
    (M::StartingSeatUnshuffled, "gx-core::control::game"),
    (M::ZeroLifeWaitsForEmptyStack, "gx-core::control::sba"),
    (M::CantWinStopsLastSeat, "gx-core::replace::qual"),
];
