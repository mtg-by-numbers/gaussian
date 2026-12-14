// group: EngSharesName + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_shares_name`: the engine point of a
//! filter that keeps the objects with the name of an earlier target (CR 201.2a,
//! 115.3). A variant is a one-line wrong branch in `gx-core` behind
//! `gx_state::mutant::on("name")`; `CoreEngine` turns the `POINTS` name on for
//! each engine call (docs/hld/16-scenarios.md, "Engine points"). Compiled in a
//! debug build only.

group! {
    EngSharesName;
    /// The context holds no name for any earlier target, so a name filter
    /// matches no other object (wrong, CR 201.2a).
    SharesNameUnread,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[(M::SharesNameUnread, "shares-name-unread")];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::SharesNameUnread,
    &["609.1"],
    &["a-real-destroy-with-the-same-name-takes-every-copy-of-the-target"],
)];

/// The module each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[(M::SharesNameUnread, "gx-core::filter_cx::targets::fill_names")];
