// group: AnyNumberLower + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::any_number_lower`: wrong lowerings of
//! "any number of target" words on real cards (Part of #5754), behind
//! `gx_front::toggle::on("name")`.

group! {
    AnyNumberLower;
    /// A kicked branch's "any number of target" word keeps only one target
    /// (wrong, CR 702.33d, 601.2c).
    KickedAnyNumberKeepsOne,
}

const KICKED: &str = "a-real-kicked-spell-gives-any-number-of-creatures-indestructible";

pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped: CR ids and the scenario stems each must kill on `[expect]`.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (M::KickedAnyNumberKeepsOne, &["702.33d"], &[KICKED]),
];

pub const HOMES: &[(M, &str)] = &[
    (M::KickedAnyNumberKeepsOne, "gx-front::lower::kicker_branch"),
];

/// The toggle name a wrong lowering turns on in `gx_front::toggle`.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::KickedAnyNumberKeepsOne => "kicked-any-number-keeps-one",
    }
}
