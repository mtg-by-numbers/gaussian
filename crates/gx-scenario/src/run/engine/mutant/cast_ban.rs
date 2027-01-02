// group: CastBan + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::cast_ban`: the wrong engines of a permanent that says a
//! player can't cast some spells (CR 101.2, 601.3, 601.3a). A variant is a one-line wrong branch
//! behind `gx_state::mutant::on("name")` in `gx-core::control::cast::ban` (docs/hld/16-scenarios.md,
//! "Engine points"). Debug builds only.

group! {
    CastBan;
    /// The priority listing offers a banned cast (wrong, CR 601.3).
    BannedCastListed,
    /// A cast during a resolution is not asked about the ban (wrong, CR 101.2, 608.2g).
    ResolutionIgnoresCastBan,
    /// A card that can't be cast is suspended (wrong, CR 702.62a).
    SuspendIgnoresCastBan,
    /// The choice of X does not ask about the ban (wrong, CR 601.3a).
    BannedXIsOffered,
    /// X is paid once for the ban and once more for the target (wrong, CR 601.2b).
    XPaidForEachBound,
    /// An X spell that has to escape is priced as a plain cast from the hand (wrong, CR 601.3a).
    EscapePricedAsPlainCast,
    /// X counts as 0 at every alternative cost (wrong, CR 107.3a).
    AlternativeCostXBannedAsZero,
    /// The ban binds every player (wrong, CR 101.2).
    CastBanBindsEveryone,
    /// A spell with X is judged at X = 0 only (wrong, CR 601.3a, 202.3e).
    CastBanReadsXAsZero,
    /// A face-down cast is judged by the printed card (wrong, CR 708.4).
    CastBanReadsPrinted,
    /// A ban on the chosen name or colour does not read what was chosen for its permanent
    /// (wrong, CR 607.2d).
    CastBanReadsNoChoice,
    /// A ban on spells with {X} finds none (wrong, CR 107.3).
    CastBanReadsNoXSymbol,
    /// Who may cast spells only when they could cast a sorcery casts them at any time (wrong, CR 307.5).
    SorceryTimeBanUnread,
    /// The same player casts them in the whole of their own turn (wrong, CR 307.5).
    SorceryTimeIsTheWholeTurn,
    /// A ban on the name of the exiled card reads one name of a split card (wrong, CR 709.4a).
    CastBanReadsOneName,
    /// A ban on the name of the exiled card reads every card in exile (wrong, CR 607.2a).
    CastBanNamesAllExile,
    /// A ban on opponents who attacked you or your planeswalkers bans any attacker (wrong, CR 508.1).
    AttackedDefendersBansAnyAttacker,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::BannedCastListed, "cast-ban-not-listed"),
    (M::ResolutionIgnoresCastBan, "cast-ban-spares-a-resolution"),
    (M::SuspendIgnoresCastBan, "cast-ban-spares-suspend"),
    (M::BannedXIsOffered, "cast-ban-bounds-no-x"),
    (M::XPaidForEachBound, "x-paid-for-each-bound"),
    (M::EscapePricedAsPlainCast, "cast-ban-prices-a-plain-cast"),
    (
        M::AlternativeCostXBannedAsZero,
        "cast-ban-zeroes-the-x-of-an-alternative-cost",
    ),
    (M::CastBanBindsEveryone, "cast-ban-binds-everyone"),
    (M::CastBanReadsXAsZero, "cast-ban-reads-x-as-zero"),
    (M::CastBanReadsPrinted, "cast-ban-reads-printed"),
    (M::CastBanReadsNoChoice, "cast-ban-reads-no-choice"),
    (M::CastBanReadsNoXSymbol, "cast-ban-reads-no-x-symbol"),
    (M::SorceryTimeBanUnread, "sorcery-time-ban-unread"),
    (M::SorceryTimeIsTheWholeTurn, "sorcery-time-is-the-whole-turn"),
    (M::CastBanReadsOneName, "cast-ban-reads-one-name"),
    (M::CastBanNamesAllExile, "cast-ban-names-all-exile"),
    (M::AttackedDefendersBansAnyAttacker, "attacked-defenders-bans-any-attacker"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::BannedCastListed,
        &["601.3", "101.2"],
        &[
            "a-real-ban-on-cheap-spells-binds-the-opponents-only",
            "a-real-ban-on-creature-spells-ends-when-its-permanent-leaves",
            "a-real-ban-on-noncreature-spells-ends-while-its-permanent-has-no-abilities",
            "a-real-ban-covers-casts-from-the-graveyard-and-the-command-zone",
            "a-real-ban-covers-the-top-card-another-permanent-lets-be-cast",
            "a-real-ban-on-cheap-spells-covers-a-commander-whatever-its-tax",
            "a-real-ban-on-the-exiled-cards-name-binds-the-opponents-and-spares-its-adventure",
            "a-real-ban-on-the-exiled-cards-name-ends-as-the-card-leaves-exile",
            "a-real-ban-on-even-mana-values-leaves-odd-ones-and-the-x-that-makes-one",
        ],
    ),
    (
        M::ResolutionIgnoresCastBan,
        &["702.62a", "702.85a"],
        &[
            "a-real-cascade-does-not-offer-a-spell-its-caster-cannot-cast",
            "a-real-suspended-creature-its-owner-cannot-cast-stays-in-exile",
        ],
    ),
    (
        M::SuspendIgnoresCastBan,
        &["702.62a"],
        &["a-real-creature-card-is-not-suspended-while-its-owner-cannot-cast-it"],
    ),
    (
        M::BannedXIsOffered,
        &["601.3a"],
        &[
            "a-real-ban-on-cheap-spells-lets-an-x-spell-escape-it-by-its-x",
            "a-real-ban-on-cheap-spells-refuses-an-x-spell-without-enough-targets",
            "a-real-ban-on-even-mana-values-leaves-odd-ones-and-the-x-that-makes-one",
        ],
    ),
    (
        M::XPaidForEachBound,
        &["601.3a"],
        &["a-real-ban-on-cheap-spells-and-a-target-are-met-by-one-x"],
    ),
    (
        M::EscapePricedAsPlainCast,
        &["601.3a"],
        &["a-real-ban-on-cheap-spells-reads-the-x-of-an-alternative-cost"],
    ),
    (
        M::AlternativeCostXBannedAsZero,
        &["601.3a"],
        &["a-real-ban-on-cheap-spells-reads-the-x-of-an-alternative-cost"],
    ),
    (
        M::CastBanBindsEveryone,
        &["601.3"],
        &[
            "a-real-ban-on-cheap-spells-binds-the-opponents-only",
            "a-real-ban-on-the-exiled-cards-name-binds-the-opponents-and-spares-its-adventure",
            "a-real-ban-on-even-mana-values-leaves-odd-ones-and-the-x-that-makes-one",
        ],
    ),
    (
        M::CastBanReadsXAsZero,
        &["601.3a"],
        &[
            "a-real-ban-on-cheap-spells-lets-an-x-spell-escape-it-by-its-x",
            "a-real-ban-on-even-mana-values-leaves-odd-ones-and-the-x-that-makes-one",
        ],
    ),
    (
        M::CastBanReadsPrinted,
        &["708.4", "601.3"],
        &[
            "a-real-ban-on-cheap-spells-covers-a-dear-card-cast-face-down",
            "a-real-ban-on-blue-creature-spells-does-not-cover-a-face-down-cast",
            "a-real-ban-on-a-chosen-name-leaves-a-face-down-cast",
        ],
    ),
    (
        M::CastBanReadsOneName,
        &["601.3"],
        &["a-real-ban-on-an-exiled-split-spell-covers-both-names-until-the-card-is-back"],
    ),
    (
        M::CastBanNamesAllExile,
        &["607.2a"],
        &["a-real-ban-on-the-exiled-cards-name-finds-none-when-a-token-was-exiled"],
    ),
    (
        M::CastBanReadsNoChoice,
        &["601.3", "607.2"],
        &[
            "a-real-ban-on-a-chosen-name-binds-every-player",
            "two-real-bans-on-chosen-names-each-read-their-own",
            "a-real-ban-on-one-half-of-a-split-card-leaves-the-other-half",
            "a-real-ban-on-a-chosen-colour-binds-the-opponents",
        ],
    ),
    (
        M::CastBanReadsNoXSymbol,
        &["601.3"],
        &["a-real-ban-on-spells-with-x-holds-whatever-x-is"],
    ),
    (
        M::SorceryTimeBanUnread,
        &["307.5", "601.3"],
        &[
            "a-real-creature-keeps-opponents-to-the-time-of-a-sorcery",
            "a-real-ban-on-casting-out-of-time-stops-the-spell-of-a-cascade",
        ],
    ),
    (
        M::SorceryTimeIsTheWholeTurn,
        &["307.5"],
        &["a-real-creature-keeps-opponents-to-the-time-of-a-sorcery"],
    ),
    (
        M::AttackedDefendersBansAnyAttacker,
        &["508.1"],
        &["a-real-glyph-bars-casting-after-attacking-you-or-your-planeswalker"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::BannedCastListed, "gx-core::control::cast"),
    (M::ResolutionIgnoresCastBan, "gx-core::control::cast"),
    (M::SuspendIgnoresCastBan, "gx-core::control::cast"),
    (M::BannedXIsOffered, "gx-core::control::cast"),
    (M::XPaidForEachBound, "gx-core::control::cast"),
    (M::EscapePricedAsPlainCast, "gx-core::control::cast"),
    (M::AlternativeCostXBannedAsZero, "gx-core::control::cast"),
    (M::CastBanBindsEveryone, "gx-core::control::cast"),
    (M::CastBanReadsXAsZero, "gx-core::control::cast"),
    (M::CastBanReadsPrinted, "gx-core::control::cast"),
    (M::CastBanReadsNoChoice, "gx-core::control::cast"),
    (M::CastBanReadsNoXSymbol, "gx-core::control::cast"),
    (M::SorceryTimeBanUnread, "gx-core::control::cast"),
    (M::SorceryTimeIsTheWholeTurn, "gx-core::control::cast"),
    (M::CastBanReadsOneName, "gx-core::control::cast"),
    (M::CastBanNamesAllExile, "gx-core::control::cast"),
    (M::AttackedDefendersBansAnyAttacker, "gx-core::trigger::cond::some_player"),
];
