// group: Paradigm + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::paradigm`: wrong engines of "paradigm" (CR 702.192a): wrong
//! lowers and compiles ([`toggle`]) and the engine points of the record that remembers the first
//! time ([`POINTS`], debug builds only).

group! {
    Paradigm;
    /// The spell is not exiled, so it goes to the graveyard (wrong, CR 702.192a).
    NotExiled,
    /// The copy costs its mana cost (wrong, CR 702.192a).
    CopyIsPaidFor,
    /// Every spell of the name that resolves makes one more trigger (wrong, CR 702.192a).
    EveryTime,
}

/// The `gx_state::mutant::on` name of each engine point.
pub const POINTS: &[(M, &str)] = &[(M::EveryTime, "paradigm-every-time")];

pub const ALL: &[(M, &[&str])] = &[];

const EACH: &str = "a-real-paradigm-spell-is-exiled-and-its-copy-cast-each-turn";
const TWICE: &str = "a-real-paradigm-spell-resolves-twice-and-triggers-once";
const COPIED: &str = "a-real-copied-paradigm-spell-counts-as-the-first-of-its-name";
const DRAW: &str = "a-real-paradigm-draw-spell-copy-takes-a-target";
const TOKEN: &str = "a-real-paradigm-token-spell-copy-makes-a-second-token";
const RETURN: &str = "a-real-paradigm-return-spell-copy-without-a-target-is-not-cast";
const CASTS: &str = "a-real-paradigm-spell-that-casts-others-is-copied-too";

/// Claim-scoped mutations: CR ids and the scenario stems that must fail on it.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (M::NotExiled, &["702.192a"], &[EACH, DRAW, TOKEN, RETURN, CASTS]),
    (M::CopyIsPaidFor, &["702.192a"], &[EACH, DRAW, TOKEN, RETURN, CASTS]),
    (M::EveryTime, &["702.192a"], &[TWICE, COPIED]),
];

/// The module each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::NotExiled, "gx-front::lower::keyword_act::paradigm"),
    (M::CopyIsPaidFor, "gx-compile::effects::play"),
    (M::EveryTime, "gx-core::exec::delay"),
];

/// The wrong-compile toggle a variant turns on (`None` for an engine point).
pub const fn toggle(m: M) -> Option<&'static str> {
    match m {
        M::NotExiled => Some("paradigm-not-exiled"),
        M::CopyIsPaidFor => Some("paradigm-copy-is-paid-for"),
        M::EveryTime => None,
    }
}
