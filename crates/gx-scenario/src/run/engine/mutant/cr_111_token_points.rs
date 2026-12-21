// group: Cr111TokenPoints + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::cr_111_token_points`: engine points for
//! the token rules of CR 111 that only a store-rewriting, card-rewriting or
//! verb-refusing wrong engine used to prove (#6230). Each variant turns on one
//! `gx_state::mutant` point, a one-line wrong branch where the rule is carried
//! out: the face a token is made with, the instant-or-sorcery check and the
//! copy of a gone object in `gx-core::exec::faces`, a "can't enter" drop on a
//! creation in `gx-core::replace`, a destroy in `gx-core::exec`, the stranded
//! token guard in `gx-core::act::entering`, the status a token keeps as it
//! moves in `gx-state::zone`, the legend rule's key in
//! `gx-view::sba_cand` and the resolving copy's token bit in `gx-state`. Each
//! takes over the name and rows of the fixture it replaces. Compiled in a
//! debug build only.

group! {
    Cr111TokenPoints;
    /// A token is made with no face: none of the characteristics its effect
    /// defines (CR 111.3).
    FaceIgnored,
    /// A prohibition on entering the battlefield does not stop a token being
    /// created (CR 111.5).
    CantEnterStillCreatesToken,
    /// A token copy of an instant or sorcery card is created on the
    /// battlefield (CR 111.5, 304.4, 307.4).
    SpellCopyTokenCreates,
    /// A token that leaves the battlefield is an ordinary object in its new
    /// zone: it never ceases to exist, and it can come back (CR 111.7).
    TokensStay,
    /// A destroy passes over a token: the token is not the permanent an effect
    /// on permanents affects (CR 111.6).
    TokenNotAffected,
    /// A token that left the battlefield can still move, so it returns to the
    /// battlefield (CR 111.8).
    TokenReturnsAfterLeaving,
    /// A legendary token is not legendary to the legend rule (CR 111.9).
    LegendaryTokenNameLost,
    /// A token copy of an object that no longer exists is made from the card
    /// its slot last held (CR 111.12).
    StaleTokenCopyCreates,
    /// A copy of a permanent spell enters the battlefield as no token
    /// (CR 111.13).
    CopyStaysCard,
    /// A token that leaves the battlefield for a zone other than a graveyard
    /// ceases to exist on the spot, so no leaves-the-battlefield ability hears
    /// it go (CR 111.7, 603.6c, 603.10a). No ledger row: only the
    /// `token-zone` template's cases kill it (`template::SPECS`).
    TokenLeavingCeasesAtOnce,
    /// A token sacrificed to pay a cost ceases to exist on the spot, never put
    /// into a graveyard, so no dies ability hears it go (CR 701.21a, 700.4,
    /// 111.7). No ledger row: only the `token-sac` template's cases kill it
    /// (`template::SPECS`).
    CostSacrificedTokenSkipsDying,
    /// The block check reads no flying on a token: a token flier is blocked
    /// by a creature with neither flying nor reach, and blocks no flier
    /// (CR 111.3, 702.9b). No ledger row: only the `tokens-fly` template's
    /// cases kill it (`template::SPECS`).
    TokenFlyingUnreadInBlocks,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::FaceIgnored, "token-face-unset"),
    (M::CantEnterStillCreatesToken, "token-made-past-cant-enter"),
    (M::SpellCopyTokenCreates, "spell-token-created"),
    (M::TokensStay, "token-left-stays-as-card"),
    (M::TokenNotAffected, "token-not-destroyed"),
    (M::TokenReturnsAfterLeaving, "stranded-token-moves"),
    (M::LegendaryTokenNameLost, "legendary-token-unread"),
    (M::StaleTokenCopyCreates, "gone-token-copy-made"),
    (M::CopyStaysCard, "spell-copy-stays-card"),
    (M::TokenLeavingCeasesAtOnce, "token-leaving-ceases-at-once"),
    (M::CostSacrificedTokenSkipsDying, "cost-sacrificed-token-ceases"),
    (M::TokenFlyingUnreadInBlocks, "token-flying-unread-in-blocks"),
];

/// The rule-wide engine points, each with the CR ids whose scenarios must
/// fail on it (the rows of the fixtures they replace).
pub const ALL: &[(M, &[&str])] = &[
    (M::FaceIgnored, &["111.3"]),
    (M::CantEnterStillCreatesToken, &["111.5"]),
    (M::SpellCopyTokenCreates, &["111.5", "304.4", "307.4"]),
    // Not 704.5d: its scenario's token starts in the graveyard, and the
    // check itself is `cr_704_sba_points::TokenOutsideStays`.
    (M::TokensStay, &["111.7"]),
    (M::TokenNotAffected, &["111.6"]),
    (M::TokenReturnsAfterLeaving, &["111.8"]),
    (M::LegendaryTokenNameLost, &["111.9"]),
    (M::CopyStaysCard, &["111.13"]),
];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::StaleTokenCopyCreates,
    &["111.12"],
    &["a-token-copy-of-a-gone-object-creates-nothing"],
)];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::FaceIgnored, "gx-core::exec::faces"),
    (M::CantEnterStillCreatesToken, "gx-core::replace"),
    (M::SpellCopyTokenCreates, "gx-core::exec::faces"),
    (M::TokensStay, "gx-state::zone"),
    (M::TokenNotAffected, "gx-core::exec"),
    (M::TokenReturnsAfterLeaving, "gx-core::act::entering"),
    (M::LegendaryTokenNameLost, "gx-view::sba_cand"),
    (M::StaleTokenCopyCreates, "gx-core::exec::faces"),
    (M::CopyStaysCard, "gx-state::event::emit"),
    (M::TokenLeavingCeasesAtOnce, "gx-core::trigger"),
    (M::CostSacrificedTokenSkipsDying, "gx-core::control::activate::costs::moved"),
    (M::TokenFlyingUnreadInBlocks, "gx-core::control::combat"),
];
