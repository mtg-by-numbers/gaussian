// group: LeaveExileNext + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::leave_exile_next`: wrong engines and
//! wrong compiles for a created one-shot leave-the-battlefield exile
//! replacement (`Effect::LeaveExileNext`, CR 614.1, 614.5, 614.6). Compiled in
//! a debug build only.

group! {
    LeaveExileNext;
    /// A one-shot (`NextOccurrence`) redirect shield does not apply, so the
    /// departing permanent goes to its original destination (wrong, CR 614.1, 614.6).
    LeaveExileNextIgnored,
    /// `Effect::LeaveExileNext` watches only `ZoneClass::Die`, missing hand,
    /// library and other battlefield departures (wrong, CR 614.1, 614.6).
    NextLeaveExileDiesOnly,
    /// `Effect::LeaveExileNext` uses `filter::ANY` instead of `filter::SELF`,
    /// exiling other departing permanents too (wrong, CR 614.1, 400.7).
    NextLeaveExileAnyObject,
}

/// The `gx_state::mutant::on` name each engine point turns on.
pub const POINTS: &[(M, &str)] = &[(M::LeaveExileNextIgnored, "leave-exile-next-ignored")];

pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped: CR ids and the scenario stems each must kill on an `[expect]`
/// fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::LeaveExileNextIgnored,
        &["614.6"],
        &["a-real-next-leave-replacement-exiles-a-returned-permanent"],
    ),
    (
        M::NextLeaveExileDiesOnly,
        &["614.6"],
        &["a-real-next-leave-replacement-exiles-a-returned-permanent"],
    ),
    (
        M::NextLeaveExileAnyObject,
        &["614.6"],
        &["a-real-next-leave-replacement-exiles-a-returned-permanent"],
    ),
];

/// The module each mutant breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::LeaveExileNextIgnored, "gx-core::replace"),
    (M::NextLeaveExileDiesOnly, "gx-compile::routine::m1p_created"),
    (M::NextLeaveExileAnyObject, "gx-compile::routine::m1p_created"),
];

/// The toggle name a wrong compile turns on in `gx_compile::toggle` (`None` for
/// an engine point).
pub const fn toggle(m: M) -> Option<&'static str> {
    match m {
        M::LeaveExileNextIgnored => None,
        M::NextLeaveExileDiesOnly => Some("leave-exile-next-dies-only"),
        M::NextLeaveExileAnyObject => Some("leave-exile-next-any-object"),
    }
}
