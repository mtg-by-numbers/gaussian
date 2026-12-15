// group: EngCommanderCasts + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_commander_casts`: the engine points
//! for the times a player cast a commander from the command zone (CR 903.8,
//! 601.2i), each a one-line wrong branch behind `gx_state::mutant::on` (debug
//! builds only; docs/hld/16-scenarios.md, "Engine points").

group! {
    EngCommanderCasts;
    /// A commander cast from any zone adds to the count, not only one cast
    /// from the command zone (CR 903.8).
    HandCastsCounted,
    /// The number read is the commander tax, two for each cast, not the casts
    /// (CR 903.8).
    TaxReadForCasts,
    /// A static that counts the casts is not walked again when a cast is
    /// committed, so it keeps the number of the last walk (CR 601.2i, 611.3a).
    CastsStaticStale,
    /// A cost reduction that counts the casts takes the tax off, two for each
    /// cast, not one (CR 903.8, 601.2f).
    CostReadsTax,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::HandCastsCounted, "commander-casts-count-the-hand"),
    (M::TaxReadForCasts, "commander-casts-read-the-tax"),
    (M::CastsStaticStale, "commander-casts-static-not-rewalked"),
    (M::CostReadsTax, "commander-cost-reads-the-tax"),
];

/// Each engine point is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// The CR ids and scenario stems each engine point must fail.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::HandCastsCounted,
        &["903.8"],
        &["a-commander-cast-from-the-hand-is-not-counted"],
    ),
    (
        M::CostReadsTax,
        &["903.8", "601.2f"],
        &["a-countered-commander-cast-lowers-the-next-spell"],
    ),
    (
        M::TaxReadForCasts,
        &["903.8"],
        &["a-static-reads-the-casts-the-moment-one-is-committed"],
    ),
    (
        M::CastsStaticStale,
        &["903.8"],
        &["a-static-reads-the-casts-the-moment-one-is-committed"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::CostReadsTax, "gx-core::control::cast"),
    (M::HandCastsCounted, "gx-state::event::emit"),
    (M::TaxReadForCasts, "gx-state::event::emit"),
    (M::CastsStaticStale, "gx-view::ce"),
];
