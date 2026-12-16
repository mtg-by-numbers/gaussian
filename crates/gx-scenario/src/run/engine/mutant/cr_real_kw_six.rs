// group: CrRealKwSix + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::cr_real_kw_six`: a wrong engine of its
//! own for the riot, encore, foretell, cleave, squad and backup ids shown on a
//! real card (#4823). Each is an engine point behind `gx_state::mutant::on`
//! (`POINTS`) or a compile toggle (`toggle`). Debug builds only.

group! {
    CrRealKwSix;
    /// Riot offers no counter-or-haste choice (wrong, CR 702.136).
    RiotEntryEmpty,
    /// Encore leaves its card in the graveyard instead of exiling it (wrong,
    /// CR 702.141).
    EncoreKeepsCard,
    /// Foretelling a card costs {1}, not {2} (wrong, CR 702.143).
    ForetellCostsOne,
    /// A cleaved spell keeps the text in square brackets (wrong, CR 702.148).
    CleaveKeepsText,
    /// The cleave cost is {0} (wrong, CR 702.148a).
    CleaveCostFree,
    /// Squad makes twice as many token copies as it was paid (wrong, CR
    /// 702.157).
    SquadCopiesDoubled,
    /// Backup's granted abilities never wear off (wrong, CR 702.165).
    BackupGrantLasts,
    /// Granted graveyard encore ignores its card filter (wrong, CR 113.10).
    EncoreGrantIgnoresFilter,
    /// Granted graveyard encore costs {0} instead of the card's mana cost (wrong, CR 202.1a).
    EncoreGrantFree,
    /// Granted graveyard encore leaves the card in the graveyard (wrong, CR 702.141a).
    EncoreGrantKeepsCard,
    /// Granted graveyard encore grants encore to opponents' graveyards too (wrong, CR 702.141a).
    EncoreGrantAnySeat,
}

const RIOT: &str = "a-real-riot-creature-enters-with-a-counter-or-haste";
const ENCORE: &str = "a-real-encore-card-activated-after-combat-makes-tokens-that-are-sacrificed";
const FORETELL: &str = "a-real-foretell-card-is-exiled-face-down-for-two";
const CLEAVE_SORCERY: &str = "a-real-cleave-sorcery-without-targets-widens-its-destroy-effect";
const CLEAVE_TARGET: &str = "a-real-cleave-spell-changes-its-target-filter-when-cleaved";
const SQUAD: &str = "a-real-squad-creature-paid-twice-makes-two-token-copies";
const BACKUP: &str = "a-real-backup-creature-grows-and-arms-another-creature";
const ENCORE_GRANT: &str =
    "a-real-encore-grant-gives-graveyard-artifact-creatures-encore-for-their-mana-cost";

/// The `gx_state::mutant::on` name each engine-point variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::ForetellCostsOne, "foretell-costs-one"),
    (M::EncoreGrantIgnoresFilter, "encore-grant-ignores-filter"),
    (M::EncoreGrantFree, "encore-grant-free"),
    (M::EncoreGrantKeepsCard, "encore-grant-keeps-card"),
    (M::EncoreGrantAnySeat, "encore-grant-any-seat"),
];

/// No row is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Each wrong engine, its one CR id and the scenario stems it must fail on an
/// `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (M::RiotEntryEmpty, &["702.136"], &[RIOT]),
    (M::EncoreKeepsCard, &["702.141"], &[ENCORE]),
    (M::ForetellCostsOne, &["702.143"], &[FORETELL]),
    (M::CleaveKeepsText, &["702.148"], &[CLEAVE_SORCERY]),
    (M::CleaveCostFree, &["702.148a"], &[CLEAVE_SORCERY, CLEAVE_TARGET]),
    (M::SquadCopiesDoubled, &["702.157"], &[SQUAD]),
    (M::BackupGrantLasts, &["702.165"], &[BACKUP]),
    (M::EncoreGrantIgnoresFilter, &["113.10a"], &[ENCORE_GRANT]),
    (M::EncoreGrantFree, &["202.1a"], &[ENCORE_GRANT]),
    (M::EncoreGrantKeepsCard, &["702.141a"], &[ENCORE_GRANT]),
    (M::EncoreGrantAnySeat, &["702.141a"], &[ENCORE_GRANT]),
];

/// The module each wrong engine breaks (the rule-map Home column).
pub const HOMES: &[(M, &str)] = &[
    (M::RiotEntryEmpty, "gx-front::lower::mech::kw3"),
    (M::EncoreKeepsCard, "gx-compile::mech::encore"),
    (M::ForetellCostsOne, "gx-core::control::special"),
    (M::CleaveKeepsText, "gx-front::lower::kicker_branch"),
    (M::CleaveCostFree, "gx-front::lower::kicker_branch"),
    (M::SquadCopiesDoubled, "gx-front::lower::mech::kw2"),
    (M::BackupGrantLasts, "gx-front::lower::backup"),
    (M::EncoreGrantIgnoresFilter, "gx-core::control::activate::encore_grant"),
    (M::EncoreGrantFree, "gx-core::control::activate::encore_grant"),
    (M::EncoreGrantKeepsCard, "gx-core::control::activate::encore_grant"),
    (M::EncoreGrantAnySeat, "gx-core::control::activate::encore_grant"),
];

/// The compile toggle a wrong compile of this group turns on.
pub const fn toggle(m: M) -> Option<&'static str> {
    match m {
        M::RiotEntryEmpty => Some("riot-entry-empty"),
        M::EncoreKeepsCard => Some("encore-keeps-card"),
        M::CleaveKeepsText => Some("cleave-keeps-text"),
        M::CleaveCostFree => Some("cleave-cost-free"),
        M::SquadCopiesDoubled => Some("squad-copies-doubled"),
        M::BackupGrantLasts => Some("backup-grant-lasts"),
        M::ForetellCostsOne
        | M::EncoreGrantIgnoresFilter
        | M::EncoreGrantFree
        | M::EncoreGrantKeepsCard
        | M::EncoreGrantAnySeat => None,
    }
}
