// group: CopyRunWord + SCOPED + POINTS + HOMES
//! `gx-scenario::run::engine::mutant::copy_run_word`: the wrong engine of a copy's new
//! targets over a run word past eight places (CR 707.10, 707.10c, 601.2c;
//! `gx_core::control::cast::run`, #6457).

group! {
    CopyRunWord;
    /// New targets for a copy read its run as a cast would: an "X target" copy reaches
    /// none of its picks, and an "any number" copy walks its unchosen entries and offers
    /// `DONE` past the picks it holds (CR 707.10c).
    CopyRunPicksUnread,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[(M::CopyRunPicksUnread, "copy-run-picks-unread")];

pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped mutations: CR ids and the scenario stems that must fail on it.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::CopyRunPicksUnread,
    &["707.10c"],
    &[
        "a-real-copy-of-a-nine-target-run-spell-takes-new-targets",
        "a-real-copy-of-an-x-target-spell-takes-new-targets-past-eight",
    ],
)];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[(M::CopyRunPicksUnread, "gx-core::control::cast::run")];
