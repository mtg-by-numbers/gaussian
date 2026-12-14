// group: XSacrificeCost + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::x_sacrifice_cost`: the wrong engine of a
//! sacrifice of X permanents as a cost (CR 107.3a, 602.2b, 701.21a;
//! docs/hld/16-scenarios.md).

group! {
    XSacrificeCost;
    /// A sacrifice of X permanents sacrifices one, whatever X is (CR 107.3a).
    XSacrificeTakesOne,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[(M::XSacrificeTakesOne, "x-sacrifice-takes-one")];

pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped: CR ids and the scenario stems each must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::XSacrificeTakesOne,
    &["602.2b"],
    &["a-sacrifice-x-cost-sacrifices-as-many-as-the-announced-x"],
)];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[(M::XSacrificeTakesOne, "gx-core::control::activate::xcost")];
