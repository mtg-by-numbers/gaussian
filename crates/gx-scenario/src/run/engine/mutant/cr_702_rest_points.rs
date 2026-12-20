// group: Cr702RestPoints + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::cr_702_rest_points`: engine points for
//! the CR 702 keyword rules that only a store-rewriting or card-rewriting
//! wrong engine still proved after the earlier batches (#6230). Each variant
//! turns on one `gx_state::mutant` point, a wrong branch where the rule is
//! carried out: in `gx-core::control::cast`, the exile of a flashback or
//! aftermath spell leaving the stack, the locked total, the printed tap-pay
//! records and the gift target count; the gift promise read by
//! `gx-core::facts` and carried onto the permanent by `gx-state::event`; the
//! deathtouch mark check of `gx-core::control::sba`; in
//! `gx-core::control::combat`, the evasion checks, the attack check, the
//! damage steps and the trample excess; the lifelink gain of `gx-core::act`.
//! A variant that replaces a fixture of the same mistake keeps its name and
//! rows. Compiled in a debug build only.

group! {
    Cr702RestPoints;
    /// A spell cast with flashback goes to the graveyard, not exile, when it
    /// leaves the stack (CR 702.34a).
    FlashbackStaysInGraveyard,
    /// A spell cast as an aftermath half that leaves the stack goes to its
    /// owner's graveyard, not to exile (CR 702.127a).
    AftermathToGraveyard,
    /// Convoke and improvise are read as a cost reduction applied while the
    /// total cost is locked, not a payment after it (CR 702.51b, 702.126b).
    ConvokeAsReduction,
    /// Delve is read as a cost reduction applied while the total cost is
    /// locked, not a payment after it (CR 702.66b).
    DelveAsReduction,
    /// The gift's promise is recorded but never read: a resolving spell's
    /// "if the gift was promised" reads it as declined (CR 702.174k).
    GiftPromiseUnread,
    /// A declined gift keeps its gift-only targets: the target count and the
    /// chosen targets are those of a promised gift (CR 702.174m).
    DeclinedGiftKeepsTarget,
    /// The gift's promise is not carried from the spell onto the permanent it
    /// becomes (CR 702.174b).
    GiftNotCarried,
    /// The deathtouch mark is not consumed by the check that reads it: it
    /// stays while damage stays (CR 704.5h, 702.2b).
    DeathtouchSticks,
    /// Flying's block restriction is read on the blocker, not the attacker:
    /// a creature without flying blocks a flier (CR 702.9, 702.9b).
    FlyingReadOnTheBlocker,
    /// Haste is read for tap costs only: a summoning-sick creature with haste
    /// may not attack (CR 702.10).
    HasteOnlyForTapCosts,
    /// Combat damage a lifelink source deals to a player gains its controller
    /// no life (CR 702.15).
    LifelinkMissesCombatToPlayers,
    /// Double strike is read as first strike: no damage in the regular combat
    /// damage step (CR 702.4).
    DoubleStrikeReadAsFirstStrike,
    /// The excess damage trample assigns past the blockers is never dealt
    /// (CR 702.19).
    TrampleExcessLost,
    /// Horsemanship's block restriction is read on the blocker: a creature
    /// without horsemanship blocks one that has it (CR 702.31).
    HorsemanshipReadOnTheBlocker,
    /// Intimidate's block restriction is read on the blocker: a creature that
    /// shares no colour with an intimidate attacker blocks it (CR 702.13a).
    IntimidateReadOnTheBlocker,
    /// Skulk's block restriction is read on the blocker: a creature with
    /// greater power blocks a skulk attacker (CR 702.118).
    SkulkReadOnTheBlocker,
    /// Convoke and improvise tap-pay records are ignored, so the spell has
    /// neither (CR 702.51a, 702.126a).
    ConvokeIgnored,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::FlashbackStaysInGraveyard, "flashback-stays-in-graveyard"),
    (M::AftermathToGraveyard, "aftermath-to-graveyard"),
    (M::ConvokeAsReduction, "convoke-as-reduction"),
    (M::DelveAsReduction, "delve-as-reduction"),
    (M::GiftPromiseUnread, "gift-promise-unread"),
    (M::DeclinedGiftKeepsTarget, "declined-gift-keeps-target"),
    (M::GiftNotCarried, "gift-not-carried"),
    (M::DeathtouchSticks, "deathtouch-sticks"),
    (M::FlyingReadOnTheBlocker, "flying-read-on-the-blocker"),
    (M::HasteOnlyForTapCosts, "haste-only-for-tap-costs"),
    (M::LifelinkMissesCombatToPlayers, "lifelink-misses-combat-to-players"),
    (M::DoubleStrikeReadAsFirstStrike, "double-strike-read-as-first-strike"),
    (M::TrampleExcessLost, "trample-excess-lost"),
    (M::HorsemanshipReadOnTheBlocker, "horsemanship-read-on-the-blocker"),
    (M::IntimidateReadOnTheBlocker, "intimidate-read-on-the-blocker"),
    (M::SkulkReadOnTheBlocker, "skulk-read-on-the-blocker"),
    (M::ConvokeIgnored, "convoke-ignored"),
];

/// The rule-wide engine points, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[
    (M::FlashbackStaysInGraveyard, &["702.34", "702.34a"]),
    (M::ConvokeAsReduction, &["702.51b", "702.126b"]),
    (M::DelveAsReduction, &["702.66b"]),
    (M::DeathtouchSticks, &["702.12a"]),
    (M::ConvokeIgnored, &["702.51a", "702.126", "702.126a"]),
];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::AftermathToGraveyard,
        &["702.127a", "701.6a"],
        &[
            "aftermath-half-is-cast-from-the-graveyard-and-exiled-as-it-resolves",
            "aftermath-countered-spell-is-exiled",
            "aftermath-copy-of-a-spell-is-not-exiled",
            "aftermath-spell-returned-to-its-owners-hand-is-exiled",
        ],
    ),
    // The scenario where 702.174k is the cited id the row credits; in
    // `a-promised-gift-is-given-first` it is lent to `GiftNeverPromised`.
    (
        M::GiftPromiseUnread,
        &["702.174k"],
        &["a-real-gift-of-a-card-makes-the-chosen-player-draw"],
    ),
    // The scenario where 702.174m is the cited id the row credits; the
    // others keep their fixture (`GiftOnlyAlwaysChosen`).
    (
        M::DeclinedGiftKeepsTarget,
        &["702.174m"],
        &["a-gift-only-target-is-chosen-only-when-promised"],
    ),
    // Only a gift permanent's enters trigger reads the carried fact.
    (
        M::GiftNotCarried,
        &["702.174b"],
        &["a-gift-creature-gives-its-gift-when-it-enters"],
    ),
    // The keyword titles and definitions: each scenario's keyword read wrong,
    // crediting the one id the scenario cites for the keyword as a whole.
    (
        M::FlyingReadOnTheBlocker,
        &["702.9"],
        &["flying-twice-blocked-only-by-reach"],
    ),
    (
        M::FlyingReadOnTheBlocker,
        &["702.9a"],
        &["a-real-flyer-is-blocked-only-by-a-flyer-or-reach"],
    ),
    (
        M::HasteOnlyForTapCosts,
        &["702.10"],
        &["haste-twice-attacks-when-sick"],
    ),
    (
        M::LifelinkMissesCombatToPlayers,
        &["702.15"],
        &["lifelink-twice-gains-once"],
    ),
    (
        M::DoubleStrikeReadAsFirstStrike,
        &["702.4"],
        &["double-strike-twice-strikes-twice"],
    ),
    (
        M::TrampleExcessLost,
        &["702.19a"],
        &["trample-twice-passes-the-excess"],
    ),
    (
        M::TrampleExcessLost,
        &["702.19"],
        &["trample-with-no-blocker-left-assigns-all-to-the-player"],
    ),
    (
        M::HorsemanshipReadOnTheBlocker,
        &["702.31"],
        &["horsemanship-twice-blocked-only-by-riders"],
    ),
    (
        M::IntimidateReadOnTheBlocker,
        &["702.13a"],
        &["intimidate-twice-needs-a-shared-colour"],
    ),
    (
        M::SkulkReadOnTheBlocker,
        &["702.118"],
        &[
            "skulk-is-an-evasion-ability",
            "skulk-twice-not-blocked-by-greater-power",
        ],
    ),
    // The keyword on the blocker only (#6440): the block the point refuses is
    // legal, while a fixture that drops the keyword still allows it.
    (
        M::HorsemanshipReadOnTheBlocker,
        &["702.31b"],
        &["a-creature-with-horsemanship-may-block-one-without-it"],
    ),
    (
        M::IntimidateReadOnTheBlocker,
        &["702.13b"],
        &["a-creature-with-intimidate-may-block-one-sharing-no-colour"],
    ),
    (
        M::SkulkReadOnTheBlocker,
        &["702.118b"],
        &["a-creature-with-skulk-may-block-one-with-greater-power"],
    ),
];

/// The module each engine point breaks (the rule-map Home column).
pub const HOMES: &[(M, &str)] = &[
    (M::FlashbackStaysInGraveyard, "gx-core::control::cast::origin"),
    (M::AftermathToGraveyard, "gx-core::control::cast::origin"),
    (M::ConvokeAsReduction, "gx-core::control::cast"),
    (M::DelveAsReduction, "gx-core::control::cast"),
    (M::GiftPromiseUnread, "gx-core::facts"),
    (M::DeclinedGiftKeepsTarget, "gx-core::control::cast"),
    (M::GiftNotCarried, "gx-state::event"),
    (M::DeathtouchSticks, "gx-core::control::sba"),
    (M::FlyingReadOnTheBlocker, "gx-core::control::combat"),
    (M::HasteOnlyForTapCosts, "gx-core::control::combat"),
    (M::LifelinkMissesCombatToPlayers, "gx-core::act"),
    (M::DoubleStrikeReadAsFirstStrike, "gx-core::control::combat"),
    (M::TrampleExcessLost, "gx-core::control::combat"),
    (M::HorsemanshipReadOnTheBlocker, "gx-core::control::combat"),
    (M::IntimidateReadOnTheBlocker, "gx-core::control::combat"),
    (M::SkulkReadOnTheBlocker, "gx-core::control::combat"),
    (M::ConvokeIgnored, "gx-core::control::cast"),
];
