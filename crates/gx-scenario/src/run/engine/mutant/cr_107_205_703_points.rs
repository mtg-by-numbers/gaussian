// group: Cr107205703Points + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::cr_107_205_703_points`: engine points
//! for numbers and symbols (CR 107), the type line (CR 205) and the
//! turn-based actions (CR 703) that only a store-rewriting or card-rewriting
//! wrong engine still proved (#6230). Each variant turns on one
//! `gx_state::mutant` point, a wrong branch where the rule is carried out. A
//! variant that replaces a fixture of the same mistake keeps that fixture's
//! name and rows. Compiled in a debug build only.

group! {
    Cr107205703Points;
    /// A quotient an effect computes rounds up, so 7 divided by 2 is 4
    /// (CR 107.1a).
    QuotientRoundsUp,
    /// A spell's announced X is taken as 0, so the spell is cast for its
    /// printed cost and reads 0 wherever it asks for X (CR 107.3b).
    XAnnouncementReadAsZero,
    /// An effect that reads X reads 0 (CR 107.3i).
    XReadsZero,
    /// An activated cost's `{X}` is dropped: nothing is announced, X is 0
    /// and nothing is paid for it (CR 107.3k).
    ActivatedXDropped,
    /// An entering permanent's X reads 0, not the X it was cast with
    /// (CR 107.3m).
    EnterXReadsZero,
    /// A `{Q}` cost asks for and pays nothing: an untapped source is offered
    /// the ability and a tapped one stays tapped (CR 107.6).
    UntapCostDropped,
    /// A mode written again as a repeat is never offered: the mode is chosen
    /// once (CR 107.18).
    RepeatedModeRunsOnce,
    /// Mana of a colour cannot pay a generic symbol (CR 107.4b).
    ColourNotGeneric,
    /// Mana of any type pays `{C}` (CR 107.4c).
    ColourPaysColourless,
    /// The untap step untaps nothing (CR 703.4c, 703.1).
    UntapStepLost,
    /// The untap step untaps the permanents of the seat after the active
    /// seat, not the active seat's own (CR 703.4c).
    UntapNextSeat,
    /// The active seat's permanents untap before phasing, so a permanent
    /// that phases in stays tapped (CR 703.4a).
    UntapBeforePhaseIn,
    /// A player who may choose not to untap a permanent is not asked: it untaps (CR 502.3).
    UntapChoiceNotAsked,
    /// The choice of what stays tapped offers a permanent that does not untap anyway (CR 502.3).
    UntapChoiceOfTheLocked,
    /// The untap step gives priority (CR 703.2).
    UntapGivesPriority,
    /// The draw step draws nothing (CR 703.4d).
    DrawStepLost,
    /// The cleanup discards down to one card over the maximum hand size
    /// (CR 703.4n).
    HandSizeOffByOne,
    /// The cleanup removes no marked damage (CR 703.4p).
    DamageKept,
    /// Unspent mana stays in the pools as a step ends (CR 703.4q).
    ManaKeptAcrossSteps,
    /// No attackers are declared as the declare attackers step begins
    /// (CR 703.4i).
    AttackersNotDeclared,
    /// No blockers are declared as the declare blockers step begins
    /// (CR 703.4j).
    BlockersNotDeclared,
    /// Combat damage is dealt one creature at a time, attackers first: a
    /// blocker their damage destroys deals none (CR 703.4m).
    DamageInSequence,
    /// An effect that sets a card type or subtype adds it to the ones the
    /// object had instead of replacing them (CR 205.1a).
    TypeSetAdds,
    /// An effect that adds a card type replaces the types the object had
    /// (CR 205.1b).
    TypeAddReplaces,
    /// A counted set that excludes several card types excludes only the
    /// first (CR 205.2).
    CountNegatedTypesFirstOnly,
    /// Only the first card type of a face counts, so an object with two card
    /// types is read as either alone (CR 205.2a, 205.2b, 205.2c, 300.1,
    /// 300.2a).
    FirstTypeOnly,
    /// A face's printed subtypes are not read (CR 205.3a).
    FaceSubtypesDropped,
    /// A subtype's kind is never checked against the object's card types
    /// (CR 205.3c, 205.3d).
    SubtypeKindsUnread,
    /// No card is legendary: the supertype is never read and the legend rule
    /// never applies (CR 205.4a, 205.4b, 205.4d).
    LegendsDemoted,
    /// A legendary instant or sorcery can be cast without controlling a
    /// legendary creature or planeswalker (CR 205.4e).
    LegendarySpellsUnrestricted,
    /// No card is snow (CR 205.4g).
    SnowsDemoted,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::QuotientRoundsUp, "quotient-rounds-up"),
    (M::XAnnouncementReadAsZero, "x-announcement-read-as-zero"),
    (M::XReadsZero, "x-reads-zero"),
    (M::ActivatedXDropped, "activated-x-dropped"),
    (M::EnterXReadsZero, "enter-x-reads-zero"),
    (M::UntapCostDropped, "untap-cost-dropped"),
    (M::RepeatedModeRunsOnce, "repeated-mode-runs-once"),
    (M::ColourNotGeneric, "colour-not-generic"),
    (M::ColourPaysColourless, "colour-pays-colourless"),
    (M::UntapStepLost, "untap-step-lost"),
    (M::UntapNextSeat, "untap-next-seat"),
    (M::UntapBeforePhaseIn, "untap-before-phase-in"),
    (M::UntapChoiceNotAsked, "untap-choice-not-asked"),
    (M::UntapChoiceOfTheLocked, "untap-choice-of-the-locked"),
    (M::UntapGivesPriority, "untap-gives-priority"),
    (M::DrawStepLost, "draw-step-lost"),
    (M::HandSizeOffByOne, "hand-size-off-by-one"),
    (M::DamageKept, "damage-kept"),
    (M::ManaKeptAcrossSteps, "mana-kept-across-steps"),
    (M::AttackersNotDeclared, "attackers-not-declared"),
    (M::BlockersNotDeclared, "blockers-not-declared"),
    (M::DamageInSequence, "damage-in-sequence"),
    (M::TypeSetAdds, "type-set-read-as-add"),
    (M::TypeAddReplaces, "type-add-replaces"),
    (M::CountNegatedTypesFirstOnly, "count-negated-types-first-only"),
    (M::FirstTypeOnly, "face-first-type-only"),
    (M::FaceSubtypesDropped, "face-subtypes-dropped"),
    (M::SubtypeKindsUnread, "subtype-kinds-unread"),
    (M::LegendsDemoted, "legends-demoted"),
    (M::LegendarySpellsUnrestricted, "legendary-spells-unrestricted"),
    (M::SnowsDemoted, "snows-demoted"),
];

/// The rule-wide engine points, each with the CR ids whose scenarios must
/// fail on it (a replaced fixture's rows, kept).
pub const ALL: &[(M, &[&str])] = &[
    (M::QuotientRoundsUp, &["107.1a"]),
    (M::XAnnouncementReadAsZero, &["107.3b"]),
    (M::XReadsZero, &["107.3i"]),
    (M::EnterXReadsZero, &["107.3m"]),
    (M::RepeatedModeRunsOnce, &["107.18"]),
    (M::ColourNotGeneric, &["107.4b", "107.4"]),
    (M::ColourPaysColourless, &["107.4c", "107.4"]),
    (M::UntapStepLost, &["703.4c", "703.1"]),
    (M::DrawStepLost, &["703.4d"]),
    (M::HandSizeOffByOne, &["703.4n"]),
    (M::DamageKept, &["703.4p"]),
    (M::ManaKeptAcrossSteps, &["703.4q"]),
    (M::AttackersNotDeclared, &["703.4i"]),
    (M::BlockersNotDeclared, &["703.4j"]),
    (M::DamageInSequence, &["703.4m"]),
    (M::TypeSetAdds, &["205.1a"]),
    (M::TypeAddReplaces, &["205.1b"]),
    (M::FirstTypeOnly, &["205.2a", "205.2b", "205.2c", "300.1", "300.2", "300.2a"]),
    (M::FaceSubtypesDropped, &["205.3a"]),
    (M::SubtypeKindsUnread, &["205.3d", "205.3c"]),
    (M::LegendsDemoted, &["205.4a", "205.4b", "205.4d"]),
    (M::LegendarySpellsUnrestricted, &["205.4e"]),
    (M::SnowsDemoted, &["205.4g"]),
];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (M::ActivatedXDropped, &["107.3k"], &["x-in-an-activated-cost-is-announced-and-paid"]),
    (
        M::UntapCostDropped,
        &["107.6", "302.6"],
        &[
            "an-untap-cost-needs-a-tapped-source",
            "an-untap-cost-is-paid-again-only-after-the-source-taps",
        ],
    ),
    (M::UntapNextSeat, &["703.4c"], &["the-untap-step-untaps-the-active-seats-permanents"]),
    (M::UntapBeforePhaseIn, &["703.4a"], &["a-permanent-phases-in-and-untaps-in-the-same-step"]),
    (
        M::UntapChoiceNotAsked,
        &["502.3"],
        &["a-real-creature-kept-tapped-keeps-its-effect-and-its-stun-counter"],
    ),
    (
        M::UntapChoiceOfTheLocked,
        &["502.3"],
        &["the-choice-of-what-stays-tapped-lists-only-what-would-untap"],
    ),
    (M::UntapGivesPriority, &["703.2"], &["untap-and-cleanup-use-no-stack-and-no-priority"]),
    (
        M::CountNegatedTypesFirstOnly,
        &["205.2"],
        &["a-counted-pump-reads-negated-types-in-a-graveyard"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::QuotientRoundsUp, "gx-core::exec::arith"),
    (M::XAnnouncementReadAsZero, "gx-core::control::cast"),
    (M::XReadsZero, "gx-core::control::resolve"),
    (M::ActivatedXDropped, "gx-core::control::activate"),
    (M::EnterXReadsZero, "gx-core::act::entering"),
    (M::UntapCostDropped, "gx-core::control::activate"),
    (M::RepeatedModeRunsOnce, "gx-core::control::cast"),
    (M::ColourNotGeneric, "gx-core::mana"),
    (M::ColourPaysColourless, "gx-core::mana"),
    (M::UntapStepLost, "gx-core::control::step"),
    (M::UntapNextSeat, "gx-core::control::step"),
    (M::UntapBeforePhaseIn, "gx-core::control::step"),
    (M::UntapChoiceNotAsked, "gx-core::control::step"),
    (M::UntapChoiceOfTheLocked, "gx-core::control::step"),
    (M::UntapGivesPriority, "gx-core::control::step"),
    (M::DrawStepLost, "gx-core::control::step"),
    (M::HandSizeOffByOne, "gx-core::control::step"),
    (M::DamageKept, "gx-core::control::step"),
    (M::ManaKeptAcrossSteps, "gx-core::control::step"),
    (M::AttackersNotDeclared, "gx-core::control::step"),
    (M::BlockersNotDeclared, "gx-core::control::step"),
    (M::DamageInSequence, "gx-core::control::combat"),
    (M::TypeSetAdds, "gx-view::chars"),
    (M::TypeAddReplaces, "gx-view::chars"),
    (M::CountNegatedTypesFirstOnly, "gx-view::chars::scope"),
    (M::FirstTypeOnly, "gx-view::chars"),
    (M::FaceSubtypesDropped, "gx-view::chars"),
    (M::SubtypeKindsUnread, "gx-view::chars"),
    (M::LegendsDemoted, "gx-view::chars"),
    (M::LegendarySpellsUnrestricted, "gx-core::control::cast"),
    (M::SnowsDemoted, "gx-view::chars"),
];
