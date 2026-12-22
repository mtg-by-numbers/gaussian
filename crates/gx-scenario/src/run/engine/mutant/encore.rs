// group: Encore + SCOPED + POINTS + HOMES
//! `gx-scenario::run::engine::mutant::encore`: wrong engines of encore (CR 702.141a).

group! {
    Encore;
    /// A token has no requirement to attack its opponent (wrong, CR 702.141a).
    TokenAttacksAnybody,
    /// Encore makes one token, not one for each opponent (wrong, CR 702.141a).
    OneTokenOnly,
    /// The tokens are never sacrificed (wrong, CR 702.141a).
    TokensStayInPlay,
    /// Each token is paired with the next opponent in the order made, so the
    /// copies a token doubler adds read another seat (wrong, CR 702.141a, 614.1a).
    PairsByPosition,
    /// A token a replacement adds in the batch, which is not a copy, is read as
    /// one: it gets a seat, haste, the requirement and the sacrifice (wrong,
    /// CR 702.141a, 614.1a, 111.1).
    ExtrasAreCopies,
    /// Encore separates copies from extra tokens by name, so a non-copy extra
    /// token sharing the copies' name is read as a copy (wrong, CR 702.141a,
    /// 111.4, 614.1a, 616.1).
    CopiesByName,
    /// Granted encore at the grantee's own mana cost is free (wrong, CR
    /// 702.141a, 602.2b).
    GrantedCostFree,
    /// A static that grants an ability works from its owner's graveyard, not
    /// the battlefield (wrong, CR 113.6).
    GrantingStaticFromYard,
    /// The source's hybrid and Phyrexian symbols are not read (wrong, CR
    /// 107.4e).
    SourceCostFlexUnread,
    /// A token a replacement adds gets no haste, no requirement and no
    /// sacrifice (wrong, CR 702.141a, 614.6).
    AddedTokenLeftOut,
}

const ATTACKS: &str = "a-real-encore-card-makes-a-hasty-token-for-each-opponent-that-must-attack-it";
const DOUBLED: &str =
    "encore-with-a-token-doubler-sends-each-extra-copy-at-its-original-opponent";
const EXTRA: &str =
    "encore-with-an-extra-token-replacement-gives-the-added-token-haste-and-sacrifices-it";
const SAME_NAME: &str =
    "encore-asks-an-opponent-for-an-added-token-sharing-the-copies-name";
const SNACK: &str = "encore-with-an-added-noncreature-token-asks-nothing-and-sacrifices-it";
const SAC: &str = "a-real-encore-card-activated-after-combat-makes-tokens-that-are-sacrificed";
const GRANT: &str = "a-real-static-grants-encore-at-each-cards-own-mana-cost";
const SHORT: &str = "a-real-granted-encore-one-mana-short-is-not-offered";
const ENDS: &str = "a-real-granted-encore-ends-when-its-source-leaves";
const HYBRID: &str = "a-real-granted-encore-announces-the-cards-hybrid-symbol";

pub const POINTS: &[(M, &str)] = &[
    (M::TokenAttacksAnybody, "encore-attacks-anybody"),
    (M::SourceCostFlexUnread, "source-cost-flex-unread"),
];

pub const ALL: &[(M, &[&str])] = &[];

pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (M::TokenAttacksAnybody, &["702.141a"], &[ATTACKS]),
    (M::OneTokenOnly, &["702.141a"], &[ATTACKS]),
    (M::TokensStayInPlay, &["702.141a"], &[SAC]),
    (M::PairsByPosition, &["702.141a", "614.1a"], &[DOUBLED]),
    (M::ExtrasAreCopies, &["702.141a", "614.1a"], &[EXTRA]),
    (
        M::CopiesByName,
        &["702.141a", "111.4", "614.1a", "616.1"],
        &[SAME_NAME],
    ),
    (M::AddedTokenLeftOut, &["702.141a", "614.6"], &[EXTRA, SNACK]),
    (M::GrantedCostFree, &["602.2b"], &[SHORT]),
    (M::GrantedCostFree, &["702.141a"], &[GRANT]),
    (M::GrantingStaticFromYard, &["113.6"], &[ENDS]),
    (M::SourceCostFlexUnread, &["107.4e"], &[HYBRID]),
];

pub const HOMES: &[(M, &str)] = &[
    (M::TokenAttacksAnybody, "gx-core::control::combat::require"),
    (M::OneTokenOnly, "gx-compile::mech::encore"),
    (M::TokensStayInPlay, "gx-compile::mech::encore"),
    (M::PairsByPosition, "gx-compile::mech::encore"),
    (M::ExtrasAreCopies, "gx-compile::mech::encore"),
    (M::CopiesByName, "gx-compile::mech::encore"),
    (M::GrantedCostFree, "gx-compile::mech::encore"),
    (M::AddedTokenLeftOut, "gx-compile::mech::encore"),
    (M::GrantingStaticFromYard, "gx-compile::layout::abilities"),
    (M::SourceCostFlexUnread, "gx-core::control::activate::source_cost"),
];

/// The wrong-compile toggle of a variant (`None` for an engine point).
pub const fn toggle(m: M) -> Option<&'static str> {
    match m {
        M::TokenAttacksAnybody => None,
        M::OneTokenOnly => Some("encore-one-token"),
        M::TokensStayInPlay => Some("encore-tokens-stay"),
        M::PairsByPosition => Some("encore-pairs-by-position"),
        M::ExtrasAreCopies => Some("encore-extras-are-copies"),
        M::CopiesByName => Some("encore-copies-by-name"),
        M::GrantedCostFree => Some("granted-encore-cost-free"),
        M::GrantingStaticFromYard => Some("granting-static-works-from-yard"),
        M::SourceCostFlexUnread => None,
        M::AddedTokenLeftOut => Some("encore-added-token-left-out"),
    }
}
