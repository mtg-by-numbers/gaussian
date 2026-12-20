// group: PayWindowEach + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::pay_window_each`: the wrong engine of the
//! payment window's test of a source that gives itself up and adds units each
//! of a colour picked as it resolves (CR 605.3a, 601.2g; #6240).

group! {
    PayWindowEach;
    /// The window's test reads no units from such a source, so it is not
    /// offered though the listing counted it (wrong, CR 605.3a).
    EachUnitSourceUnread,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[(
    M::EachUnitSourceUnread,
    "pay-window-each-unit-source-unread",
)];

pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped: CR ids and the scenario stems each must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::EachUnitSourceUnread,
    &["605.3a"],
    &["a-sacrificed-source-of-two-mana-of-any-colours-is-offered-once-its-cost-is-in-the-pool"],
)];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[(
    M::EachUnitSourceUnread,
    "gx-core::control::activate::sacrifice",
)];
