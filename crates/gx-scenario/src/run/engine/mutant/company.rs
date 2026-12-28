// group: Company + HOMES + SCOPED + POINTS
//! Engine points: who may attack or block together (CR 506.5, 508.1c, 508.1d, 509.1b), behind
//! `gx_state::mutant::on("name")` in a debug build (docs/hld/16-scenarios.md, "Engine points").

group! {
    Company;
    /// "Can't attack alone" and "no more than two creatures can attack" are not read (wrong, CR 508.1c).
    CompanyUnread,
    /// A creature is company for itself (wrong, CR 506.5).
    CountsItselfAsCompany,
    /// Any creature is the company it needs (wrong, CR 508.1c).
    AnyKindIsCompany,
    /// One creature more than the limit may be declared (wrong, CR 508.1c, 509.1b).
    LimitOfCreaturesOneMore,
    /// A requirement to attack does not count beside such a rule (wrong, CR 508.1d).
    RequirementsBesideCompanyUnread,
    /// The blockers of every defending player are company (wrong, CR 802.4b).
    BlockersOfEveryPlayerAreCompany,
    /// A declaration whose company cannot be paid is offered again for ever (wrong, CR 734.1).
    TakenBackForEver,
    /// A check on who blocks together takes the place of one on who attacks (wrong, CR 508.1c).
    CompanyOfBothRoles,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::CompanyUnread, "company-unread"),
    (M::TakenBackForEver, "company-taken-back-for-ever"),
    (M::CompanyOfBothRoles, "company-of-both-roles"),
    (M::CountsItselfAsCompany, "company-counts-itself"),
    (M::AnyKindIsCompany, "company-of-any-kind"),
    (M::LimitOfCreaturesOneMore, "company-limit-one-more"),
    (M::RequirementsBesideCompanyUnread, "company-requirements-unread"),
    (M::BlockersOfEveryPlayerAreCompany, "company-of-every-player"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenarios each must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::CompanyUnread,
        &["506.5", "508.1c"],
        &[
            "a-real-creature-that-cannot-attack-alone-attacks-with-another",
            "a-real-creature-that-cannot-attack-alone-stays-home-though-it-must-attack",
            "a-real-creature-that-can-only-attack-alone-attacks-alone",
            "a-declaration-that-lacks-the-mana-for-its-company-starts-again",
            "the-tax-on-both-real-creatures-is-paid-and-both-attack",
            "the-tax-on-both-real-creatures-is-paid-or-neither-attacks",
            "a-real-creature-without-its-counter-may-not-attack-alone",
        ],
    ),
    (
        M::CountsItselfAsCompany,
        &["506.5", "508.1c"],
        &[
            "a-real-creature-that-cannot-attack-alone-attacks-with-another",
            "a-real-creature-needs-two-others-to-attack-with-it",
        ],
    ),
    (
        M::AnyKindIsCompany,
        &["508.1c"],
        &[
            "a-real-creature-needs-a-stronger-one-to-attack-with-it",
            "a-real-creature-needs-a-creature-of-two-colours-to-attack-with-it",
        ],
    ),
    (
        M::LimitOfCreaturesOneMore,
        &["506.5", "508.1d", "509.1b", "509.1c"],
        &[
            "three-real-creatures-that-must-attack-under-a-limit-of-two",
            "a-real-creature-that-can-only-attack-alone-keeps-the-others-home",
            "no-more-than-two-real-creatures-block-for-each-player",
            "a-limit-on-blockers-and-an-attacker-that-all-must-block",
        ],
    ),
    (
        M::RequirementsBesideCompanyUnread,
        &["508.1d"],
        &[
            "a-real-creature-that-must-attack-and-cannot-alone-brings-another",
            "three-real-creatures-that-must-attack-under-a-limit-of-two",
        ],
    ),
    (
        M::BlockersOfEveryPlayerAreCompany,
        &["802.4b"],
        &["a-real-creature-that-cannot-block-alone-counts-only-its-own-players-blockers"],
    ),
    (
        M::TakenBackForEver,
        &["508.1c"],
        &[
            "a-declaration-that-lacks-the-mana-for-its-company-starts-again",
            "a-second-combat-counts-declarations-taken-back-anew",
        ],
    ),
    (
        M::CompanyOfBothRoles,
        &["508.1c"],
        &["sixteen-real-creatures-that-cannot-attack-alone-leave-a-limit-of-one-in-force"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::CompanyUnread, "gx-core::control::combat"),
    (M::TakenBackForEver, "gx-core::control::combat"),
    (M::CompanyOfBothRoles, "gx-core::control::combat"),
    (M::CountsItselfAsCompany, "gx-core::control::combat"),
    (M::AnyKindIsCompany, "gx-core::control::combat"),
    (M::LimitOfCreaturesOneMore, "gx-core::control::combat"),
    (M::RequirementsBesideCompanyUnread, "gx-core::control::combat"),
    (M::BlockersOfEveryPlayerAreCompany, "gx-core::control::combat"),
];
