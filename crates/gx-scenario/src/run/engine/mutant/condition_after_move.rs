// group: ConditionAfterMove + SCOPED + POINTS + HOMES
//! `gx-scenario::run::engine::mutant::condition_after_move`: the wrong engines
//! of a cast whose payment needs a mana ability with an activation condition
//! that the card's move to the stack changes (CR 601.2a, 601.2g, 602.5b): from
//! the graveyard and from a hand (`gx_core::control::cast::list_help::hold`,
//! #6479, #6492), and only when the move can change what the condition reads
//! (#6575), an adventure cast from exile among them.

group! {
    ConditionAfterMove;
    /// The listing reads every activation condition of the caster's mana
    /// abilities with the card cast still in the graveyard, so a cast whose
    /// payment needs a mana ability the card's move to the stack turns off is
    /// listed (wrong, CR 601.2a, 602.5b).
    ListingReadsConditionInYard,
    /// The listing reads every activation condition of the caster's mana
    /// abilities with the card cast still in the hand, so a cast whose payment
    /// needs a mana ability the card's move to the stack turns off is listed
    /// (wrong, CR 601.2a, 601.2g).
    ListingReadsConditionInHand,
    /// The listing takes the filter of a condition or a cost leg to read no
    /// characteristic, so a hand cast whose payment needs a mana ability that
    /// counts creatures by a power the hand sets is not tested with its card on
    /// the stack, and is listed (wrong, CR 601.2a, 601.2g).
    ConditionFieldsUnread,
    /// The listing takes the predicate of a mana ability's branch (two mana
    /// instead of one while some creature has power 4 or more) to read nothing
    /// the move of a card being cast changes, so a hand cast whose payment
    /// needs the branch a power the hand sets turns on is not tested with its
    /// card on the stack once another ability's condition was read, and is
    /// listed (wrong, CR 601.2a, 601.2g).
    ManaBranchUnnoted,
    /// The listing takes a mana amount counted from the board (one green for
    /// each creature with power 4 or more) to read nothing the move of a card
    /// being cast changes, so a hand cast whose payment needs the count a
    /// power the hand sets raises is not tested with its card on the stack
    /// once another ability's condition was read, and is listed (wrong, CR
    /// 601.2a, 601.2g).
    ManaCountUnnoted,
    /// The listing takes a count of the cards in exile its activator owns to
    /// read nothing the move of a card being cast changes, so a cast from an
    /// adventure whose payment needs the mana ability that count turns on is
    /// not tested with its card on the stack, and is listed (wrong, CR 601.2a,
    /// 601.2g, 716.3d).
    ExileCountUnnoted,
    /// The listing takes the timing test of a mana ability activated only as
    /// a sorcery to read nothing the move of a card being cast changes, so a
    /// hand cast whose payment needs that ability while the stack is empty is
    /// not tested with its card on the stack, and is listed (wrong, CR 601.2a,
    /// 601.2g, 602.5d).
    SorceryTimingUnnoted,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (
        M::ListingReadsConditionInYard,
        "listing-reads-condition-in-yard",
    ),
    (
        M::ListingReadsConditionInHand,
        "listing-reads-condition-in-hand",
    ),
    (M::ConditionFieldsUnread, "condition-fields-unread"),
    (M::ManaBranchUnnoted, "mana-branch-unnoted"),
    (M::ManaCountUnnoted, "mana-count-unnoted"),
    (M::ExileCountUnnoted, "exile-count-unnoted"),
    (M::SorceryTimingUnnoted, "sorcery-timing-unnoted"),
];

pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped mutations: CR ids and the scenario stems that must fail on it.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::ListingReadsConditionInYard,
        &["601.2g"],
        &["a-real-escape-cast-is-listed-for-the-mana-it-has-with-the-card-on-the-stack"],
    ),
    (
        M::ListingReadsConditionInHand,
        &["601.2g"],
        &[
            "a-real-hand-cast-is-listed-for-the-mana-it-has-with-the-card-on-the-stack",
            "a-real-hand-cast-is-listed-for-a-power-condition-with-the-card-on-the-stack",
            "a-real-hand-cast-is-listed-for-a-mana-branch-with-the-card-on-the-stack",
            "a-real-hand-cast-is-listed-for-a-counted-mana-amount-with-the-card-on-the-stack",
            "a-cast-from-an-adventure-is-listed-for-the-mana-it-has-with-the-card-on-the-stack",
            "a-hand-cast-is-listed-for-a-sorcery-speed-mana-ability-with-the-card-on-the-stack",
        ],
    ),
    (
        M::ConditionFieldsUnread,
        &["601.2g"],
        &["a-real-hand-cast-is-listed-for-a-power-condition-with-the-card-on-the-stack"],
    ),
    (
        M::ManaBranchUnnoted,
        &["601.2g"],
        &["a-real-hand-cast-is-listed-for-a-mana-branch-with-the-card-on-the-stack"],
    ),
    (
        M::ManaCountUnnoted,
        &["601.2g"],
        &["a-real-hand-cast-is-listed-for-a-counted-mana-amount-with-the-card-on-the-stack"],
    ),
    (
        M::ExileCountUnnoted,
        &["601.2g"],
        &["a-cast-from-an-adventure-is-listed-for-the-mana-it-has-with-the-card-on-the-stack"],
    ),
    (
        M::SorceryTimingUnnoted,
        &["601.2g"],
        &["a-hand-cast-is-listed-for-a-sorcery-speed-mana-ability-with-the-card-on-the-stack"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (
        M::ListingReadsConditionInYard,
        "gx-core::control::cast::list_help::hold",
    ),
    (
        M::ListingReadsConditionInHand,
        "gx-core::control::cast::list_help::hold",
    ),
    (
        M::ConditionFieldsUnread,
        "gx-core::control::activate::costs::requires",
    ),
    (
        M::ManaBranchUnnoted,
        "gx-core::control::activate::potential::branch::cond",
    ),
    (
        M::ManaCountUnnoted,
        "gx-core::control::activate::potential::branch::cond",
    ),
    (
        M::ExileCountUnnoted,
        "gx-core::control::activate::costs::requires",
    ),
    (
        M::SorceryTimingUnnoted,
        "gx-core::control::activate::targets",
    ),
];
