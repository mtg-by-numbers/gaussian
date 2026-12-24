// group: OpenCostLife + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::window_life`: the wrong engine of a payment window beside a
//! cost that takes life (#7057). Turns on a cold `gx_state::mutant::on` point in `gx-core`.
//! Compiled in a debug build only.

group! {
    OpenCostLife;
    /// A payment window offers a mana ability that takes the life the cost being paid still
    /// needs, so that cost can no longer be paid (CR 119.4, 601.2h broken).
    WindowLifeNotKept,
    /// That window counts only the life there is, so it leaves out a mana ability that takes
    /// life also when another source can still give the life back (CR 119.3, 601.2g broken).
    GivenLifeUnread,
    /// The payment window of a spell offers a mana ability that takes the life the spell's own
    /// cost still needs (CR 119.4, 601.2g broken).
    CastLifeNotKept,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::WindowLifeNotKept, "window-life-not-kept"),
    (M::GivenLifeUnread, "window-given-life-unread"),
    (M::CastLifeNotKept, "cast-life-not-kept"),
];

/// No engine point is rule-wide: it is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario stems each must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::WindowLifeNotKept,
    &["119.4"],
    &["a-payment-window-keeps-the-life-its-own-cost-takes"],
), (
    M::GivenLifeUnread,
    &["119.4"],
    &["a-payment-window-counts-on-a-source-that-gives-life"],
), (
    M::CastLifeNotKept,
    &["119.4", "601.2g"],
    &[
        "a-spells-payment-window-keeps-the-life-its-own-cost-takes",
        "a-flashback-payment-window-keeps-the-life-its-cost-takes",
        "a-real-spells-payment-window-keeps-the-x-life-it-announced",
        "a-filters-window-inside-a-cast-keeps-the-life-the-cast-takes",
    ],
)];

/// Where each wrong engine's branch lives.
pub const HOMES: &[(M, &str)] = &[(
    M::WindowLifeNotKept,
    "gx-core::control::activate::bar",
), (
    M::GivenLifeUnread,
    "gx-core::control::activate::bar",
), (
    M::CastLifeNotKept,
    "gx-core::control::cast::costs",
)];
