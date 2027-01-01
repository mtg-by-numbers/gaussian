// group: Cr101712Points + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::cr_101_712_points`: engine points for
//! the rules of artifacts and Equipment (CR 301), of double-faced cards
//! (CR 712), of choices made in turn order (CR 101) and of permanents
//! (CR 110) that only a store-rewriting wrong engine still proved (#6230).
//! Each variant turns on one `gx_state::mutant` point, a wrong branch where
//! the rule is carried out. A variant that replaces a fixture of the same
//! mistake keeps that fixture's name and rows. Compiled in a debug build
//! only.

group! {
    Cr101712Points;
    /// A resolving artifact spell that is no creature goes to its owner's
    /// graveyard (CR 301.2).
    ArtifactSpellDies,
    /// An Equipment attached illegally goes to the graveyard, as an illegal
    /// Aura does (CR 301.5, 301.5c).
    EquipmentFalls,
    /// "Equipped" or "enchanted" reaches a host only from an Aura's or an
    /// Equipment's source (CR 301.5f).
    AttachedNeedsAttachKind,
    /// A noncreature artifact has the power and toughness it prints
    /// (CR 301.7a).
    NoncreatureArtifactHasSize,
    /// An effect reads the power of a permanent that is no creature now
    /// (CR 208.3, 608.2h).
    NoncreatureSizeRead,
    /// The mana a permanent could make by its own power is counted from the
    /// size it had as a creature (CR 208.3, 605.3a broken in the listing).
    ManaPotentialKeepsPower,
    /// A permanent that becomes a creature has a 0/0 printed size, not the
    /// one it prints (CR 301.7b).
    VehicleSizeZero,
    /// An artifact that is a creature keeps its printed size against an effect that sets another, so
    /// a Vehicle made a 3/3 creature is not one (CR 301.7b: other effects may modify the size).
    VehicleSizeStaysPrinted,
    /// Any card with a second face, double-faced or not, enters the
    /// battlefield transformed when put there transformed (CR 712.11a).
    PutTransformedIgnoresLayout,
    /// A card with a spell back face put onto the battlefield transformed
    /// from any zone goes to its owner's graveyard (CR 712.11b).
    SpellBackFaceLeavesItsZone,
    /// A modal double-faced card played as its back land enters front face
    /// up (CR 712.9).
    MdfcBackLandEntersFront,
    /// A spell cast transformed enters the battlefield front face up
    /// (CR 712.8a).
    TransformedSpellEntersFront,
    /// A transformed permanent shows its front face (CR 712.6d).
    TransformedShowsFrontFace,
    /// A double-faced card's back face reads as its front face (CR 712.6).
    BackFaceReadsFront,
    /// A face-down double-faced permanent shows its own face (CR 712.12).
    FaceDownDfcShowsFace,
    /// A face-down double-faced permanent transforms (CR 712.12a).
    FaceDownTurns,
    /// A creature that must attack may attack though it can't (CR 101.2).
    CantYieldsToRequirement,
    /// A departed seat acts: it draws, takes counters and gets mana
    /// (CR 101.3).
    DepartedSeatActs,
    /// An every-seat choice asks the first seat alone (CR 101.4a).
    ApnapOneSeat,
    /// A later seat is shown none of the round's earlier picks (CR 101.4b).
    EarlierPicksHidden,
    /// A player isn't told what was picked before in a loop over the players (CR 101.4b).
    LoopPicksUntold,
    /// A pick that stays face down is named to the players after it (CR 101.4b).
    FaceDownPickNamed,
    /// More than one vote for the same object or word is told as one (CR 101.4b, 701.38).
    VotesToldAsOne,
    /// A seat's first two object choices land in each other's register
    /// (CR 101.4c).
    ChoicesSwapped,
    /// The round a seat's pick raises starts at that seat, not the active
    /// one (CR 101.4d).
    RaisedChoiceAfterPicker,
    /// The mulligan bottoms are asked from the seat after the starting seat
    /// (CR 101.4e).
    StartChoiceAskedLate,
    /// A permanent's layer-0 controller is its owner (CR 110.2b).
    ControllerSeedsFromOwner,
    /// A resolved effect's record is not applied: only the printed
    /// characteristics and statics are read (CR 110.3, 112.3).
    EffectsNotApplied,
    /// A resolving permanent spell goes to its owner's graveyard (CR 110.4,
    /// 110.4b, 608.3).
    PermanentSpellLost,
    /// The view does not see a tapped status (CR 110.5).
    TappedStatusUnseen,
    /// The view does not see a face-down status in signatures (CR 708.2).
    FaceDownStatusUnseen,
    /// A token copy takes its original's tapped status (CR 110.5a).
    CopyKeepsStatus,
    /// A resolving permanent spell enters tapped (CR 110.5b).
    EntersTapped,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::ArtifactSpellDies, "artifact-spell-to-graveyard"),
    (M::EquipmentFalls, "illegal-equipment-to-graveyard"),
    (M::AttachedNeedsAttachKind, "attached-needs-attach-kind"),
    (M::NoncreatureArtifactHasSize, "noncreature-artifact-has-size"),
    (M::NoncreatureSizeRead, "noncreature-size-read"),
    (M::ManaPotentialKeepsPower, "mana-potential-keeps-power"),
    (M::VehicleSizeZero, "vehicle-size-zero"),
    (M::VehicleSizeStaysPrinted, "vehicle-size-stays-printed"),
    (M::PutTransformedIgnoresLayout, "put-transformed-any-layout"),
    (M::SpellBackFaceLeavesItsZone, "spell-back-face-leaves-its-zone"),
    (M::MdfcBackLandEntersFront, "modal-land-enters-front"),
    (M::TransformedSpellEntersFront, "transformed-spell-enters-front"),
    (M::TransformedShowsFrontFace, "transformed-shows-front-face"),
    (M::BackFaceReadsFront, "back-face-reads-front"),
    (M::FaceDownDfcShowsFace, "face-down-dfc-shows-face"),
    (M::FaceDownTurns, "face-down-transforms"),
    (M::CantYieldsToRequirement, "cant-yields-to-requirement"),
    (M::DepartedSeatActs, "departed-seat-acts"),
    (M::ApnapOneSeat, "apnap-one-seat"),
    (M::EarlierPicksHidden, "earlier-picks-hidden"),
    (M::LoopPicksUntold, "loop-picks-untold"),
    (M::FaceDownPickNamed, "face-down-pick-named"),
    (M::VotesToldAsOne, "votes-told-as-one"),
    (M::ChoicesSwapped, "choices-swapped"),
    (M::RaisedChoiceAfterPicker, "raised-choice-after-picker"),
    (M::StartChoiceAskedLate, "start-choice-asked-late"),
    (M::ControllerSeedsFromOwner, "controller-seeds-from-owner"),
    (M::EffectsNotApplied, "effects-not-applied"),
    (M::PermanentSpellLost, "permanent-spell-lost"),
    (M::TappedStatusUnseen, "tapped-status-unseen"),
    (M::FaceDownStatusUnseen, "face-down-status-unseen"),
    (M::CopyKeepsStatus, "copy-keeps-status"),
    (M::EntersTapped, "permanent-enters-tapped"),
];

/// The rule-wide engine points, each with the CR ids whose scenarios must
/// fail on it (a replaced fixture's rows, kept).
pub const ALL: &[(M, &[&str])] = &[
    (M::ArtifactSpellDies, &["301.2"]),
    (M::NoncreatureArtifactHasSize, &["301.7a"]),
    (M::PutTransformedIgnoresLayout, &["712.11a"]),
    (M::MdfcBackLandEntersFront, &["712.9"]),
    (M::TransformedSpellEntersFront, &["712.8a"]),
    (M::TransformedShowsFrontFace, &["712.6d"]),
    (M::BackFaceReadsFront, &["712.6"]),
    (M::FaceDownDfcShowsFace, &["712.12"]),
    (M::FaceDownTurns, &["712.12a"]),
    (M::ApnapOneSeat, &["101.4a"]),
    (M::ChoicesSwapped, &["101.4c"]),
    (M::StartChoiceAskedLate, &["101.4e"]),
    (M::ControllerSeedsFromOwner, &["110.2b"]),
    (M::PermanentSpellLost, &["608.3", "110.4b", "110.4"]),
    (M::CopyKeepsStatus, &["110.5a"]),
    (M::EntersTapped, &["110.5b"]),
];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    // Scoped: the other citers of 208.3 read the size in a filter or on the board.
    (
        M::NoncreatureSizeRead,
        &["208.3"],
        &[
            "a-real-station-counts-no-power-of-a-permanent-that-is-no-creature-now",
            "a-real-creature-that-is-no-creature-now-deals-no-damage-by-its-power",
        ],
    ),
    (
        M::ManaPotentialKeepsPower,
        &["208.3"],
        &["a-real-creature-that-is-no-creature-now-makes-no-mana-by-its-power"],
    ),
    // 301.5c has two halves; this one is the Equipment on a non-creature.
    (
        M::EquipmentFalls,
        &["301.5", "301.5c"],
        &["equipment-cannot-stay-on-a-non-creature"],
    ),
    // Scoped: the other citers' sources are Auras.
    (
        M::AttachedNeedsAttachKind,
        &["301.5f"],
        &["a-static-attached-to-follows-a-non-equipment"],
    ),
    (
        M::VehicleSizeZero,
        &["301.7b"],
        &[
            "a-crewed-vehicle-has-its-printed-size",
            "a-crewed-vehicle-with-a-counted-power-keeps-its-printed-toughness",
        ],
    ),
    (
        M::VehicleSizeStaysPrinted,
        &["301.7b"],
        &["a-real-vehicle-made-a-creature-keeps-its-new-size-when-crewed"],
    ),
    // Scoped: the other citers start on the stack, where the graveyard is
    // right.
    (
        M::SpellBackFaceLeavesItsZone,
        &["712.11b"],
        &["a-double-faced-card-with-a-spell-back-face-stays-when-put-transformed"],
    ),
    // Scoped: every other citer of 101.2 cites another id too, proved by
    // rows of its own (the fixture's row, kept).
    (
        M::CantYieldsToRequirement,
        &["101.2"],
        &["a-cant-beats-a-requirement"],
    ),
    // Scoped: the venture citer sends no departed seat an action.
    (
        M::DepartedSeatActs,
        &["101.3"],
        &["a-departed-seat-draws-nothing-and-gets-no-counters-or-mana"],
    ),
    // Scoped: a sibling scenario of the id fails on these for a reason of
    // its own (the lane 8 fixtures' rows, kept).
    (
        M::EarlierPicksHidden,
        &["101.4b"],
        &[
            "each-seat-sees-the-earlier-seats-picks",
            "the-picks-of-a-hidden-choice-stay-face-down",
            "everything-each-player-chose-is-destroyed-at-one-time",
        ],
    ),
    (
        M::LoopPicksUntold,
        &["101.4b"],
        &[
            "each-player-keeps-one-of-each-kind-they-control-and-sacrifices-the-rest",
            "a-real-counted-sacrifice-shows-the-creatures-chosen-before",
            "a-real-chapter-has-each-opponent-choose-their-own-greatest-value-and-return-them-together",
            "everything-each-player-chose-is-destroyed-at-one-time",
            "a-real-optional-discard-shows-the-cards-chosen-before-face-down",
            "a-real-loss-avoided-in-two-ways-shows-the-picks-of-either-kind-to-the-players-after",
            "a-real-return-from-each-graveyard-shows-the-cards-chosen-before",
            "a-real-offer-of-two-creatures-shows-what-the-players-before-chose",
        ],
    ),
    (
        M::FaceDownPickNamed,
        &["101.4b"],
        &[
            "a-real-optional-discard-shows-the-cards-chosen-before-face-down",
            "a-real-loss-avoided-in-two-ways-shows-the-picks-of-either-kind-to-the-players-after",
        ],
    ),
    (
        M::VotesToldAsOne,
        &["101.4b"],
        &[
            "a-real-vote-for-a-permanent-tells-each-voter-how-many-votes-there-are",
            "a-real-vote-for-a-word-tells-each-voter-how-many-votes-there-are",
        ],
    ),
    (
        M::RaisedChoiceAfterPicker,
        &["101.4d"],
        &["a-choice-that-asks-an-earlier-seat-restarts-the-round"],
    ),
    (
        M::EffectsNotApplied,
        &["110.3", "112.3"],
        &[
            "a-nontoken-permanents-characteristics-are-printed-then-modified",
            "a-noncopy-spell-reads-its-printed-characteristics-as-modified",
        ],
    ),
    // Scoped: the other citer's facts read the store, not the view.
    (
        M::TappedStatusUnseen,
        &["110.5"],
        &["a-counted-pump-counts-untapped-permanents"],
    ),
    // Scoped: tests filters and counts that read sig::STATUS bit FACE_DOWN.
    (
        M::FaceDownStatusUnseen,
        &["708.2"],
        &[
            "a-real-creature-gets-two-two-for-each-face-down-creature-on-battlefield",
            "a-real-static-buffs-face-down-creatures-and-ability-destroys-only-face-down",
            "a-real-trigger-draws-when-a-face-down-creature-enters-and-checks-no-face-down",
        ],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::ArtifactSpellDies, "gx-core::control::resolve"),
    // The illegal-attachment bit the 704.5n check reads, and the attach
    // legality that `gx-core::exec`'s attach op shares (the replaced
    // fixture's two homes).
    (M::EquipmentFalls, "gx-view::sba_cand::attach"),
    (M::EquipmentFalls, "gx-core::exec"),
    // The walk's reading of the compile's attached-to atom.
    (M::AttachedNeedsAttachKind, "gx-view::chars"),
    (M::AttachedNeedsAttachKind, "gx-compile::filter"),
    (M::NoncreatureArtifactHasSize, "gx-view::chars"),
    (M::NoncreatureSizeRead, "gx-view::chars"),
    (M::ManaPotentialKeepsPower, "gx-core::control::activate::potential"),
    (M::VehicleSizeZero, "gx-view::chars"),
    (M::VehicleSizeStaysPrinted, "gx-view::chars"),
    (M::PutTransformedIgnoresLayout, "gx-core::exec"),
    (M::SpellBackFaceLeavesItsZone, "gx-core::exec"),
    (M::MdfcBackLandEntersFront, "gx-core::control::land"),
    (M::TransformedSpellEntersFront, "gx-core::control::resolve"),
    (M::TransformedShowsFrontFace, "gx-view::chars"),
    (M::BackFaceReadsFront, "gx-view::chars"),
    (M::FaceDownDfcShowsFace, "gx-view::chars"),
    (M::FaceDownTurns, "gx-core::exec"),
    (M::CantYieldsToRequirement, "gx-core::control::combat"),
    (M::DepartedSeatActs, "gx-core::exec"),
    (M::ApnapOneSeat, "gx-core::exec"),
    (M::EarlierPicksHidden, "gx-view::seat_view"),
    (M::LoopPicksUntold, "gx-core::exec"),
    (M::FaceDownPickNamed, "gx-view::seat_view"),
    (M::VotesToldAsOne, "gx-view::seat_view"),
    (M::ChoicesSwapped, "gx-core::exec"),
    (M::RaisedChoiceAfterPicker, "gx-core::exec"),
    (M::StartChoiceAskedLate, "gx-core::control::game"),
    (M::ControllerSeedsFromOwner, "gx-view::chars"),
    (M::EffectsNotApplied, "gx-view::chars"),
    (M::PermanentSpellLost, "gx-core::control::resolve"),
    // `status_bits`, which the `chars` seed and patch read.
    (M::TappedStatusUnseen, "gx-view::emblem"),
    (M::FaceDownStatusUnseen, "gx-view::emblem"),
    (M::CopyKeepsStatus, "gx-core::exec"),
    (M::EntersTapped, "gx-core::control::resolve"),
];
