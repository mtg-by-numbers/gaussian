// group: Cr702RealA + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::cr_702_real_a`: a wrong engine of its own
//! for keyword ids that real compiled cards already show (#4823). The first two
//! are one-line wrong branches in `gx-core::control::cast` behind
//! `gx_state::mutant::on("name")` (`CoreEngine` turns the `POINTS` name on for
//! each engine call); the rest are wrong lowerings behind `toggle::on("name")`
//! ([`toggle`] names it). Compiled in a debug build only.

group! {
    Cr702RealA;
    /// Paying entwine is free: the additional cost is never charged (wrong,
    /// CR 702.42a).
    EntwineUnpaid,
    /// An entwined spell follows only the first of its modes (wrong, CR
    /// 702.42b).
    EntwineOneMode,
    /// Modular creatures enter with no +1/+1 counters (wrong, CR 702.43a).
    ModularEntersBare,
    /// Bushido gives the +N bonus to power only (wrong, CR 702.45a).
    BushidoPowerOnly,
    /// A soulshift return exiles the card instead of putting it into its
    /// owner's hand (wrong, CR 702.46a).
    SoulshiftToExile,
    /// A bloodthirst permanent enters with one counter, whatever N, though an opponent was
    /// dealt damage (wrong, CR 702.54a).
    BloodthirstOneCounter,
}

/// The `gx_state::mutant::on` name each engine point turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::EntwineUnpaid, "entwine-unpaid"),
    (M::EntwineOneMode, "entwine-one-mode"),
];

/// The toggle name a wrong lowering turns on in `gx_front::toggle` (`None` for
/// an engine point).
pub const fn toggle(m: M) -> Option<&'static str> {
    match m {
        M::ModularEntersBare => Some("modular-enters-bare"),
        M::BushidoPowerOnly => Some("bushido-power-only"),
        M::SoulshiftToExile => Some("soulshift-to-exile"),
        M::BloodthirstOneCounter => Some("bloodthirst-one-counter"),
        _ => None,
    }
}

/// No wrong engine is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped: CR ids and the scenario stems each must kill on an `[expect]`
/// fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::EntwineUnpaid,
        &["702.42a"],
        &["a-real-entwine-spell-runs-both-modes-when-entwined"],
    ),
    (
        M::EntwineOneMode,
        &["702.42b"],
        &["a-real-entwine-spell-runs-both-modes-when-entwined"],
    ),
    (
        M::ModularEntersBare,
        &["702.43"],
        &["a-real-modular-creature-moves-its-counters-when-it-dies"],
    ),
    (
        M::BushidoPowerOnly,
        &["702.45"],
        &["a-real-bushido-creature-grows-when-it-blocks"],
    ),
    (
        M::SoulshiftToExile,
        &["702.46"],
        &["a-dying-soulshift-creature-returns-a-spirit-card"],
    ),
    (
        M::BloodthirstOneCounter,
        &["702.54", "702.54a"],
        &[
            "a-real-bloodthirst-creature-enters-with-counters-after-an-opponent-is-damaged",
            "a-real-creature-gives-bloodthirst-to-the-other-colourless-creatures-of-its-side",
            "a-real-devoid-creature-and-a-colourless-token-enter-with-the-bloodthirst-they-are-given",
            "a-real-spell-that-gained-bloodthirst-asks-for-the-damage-as-its-creature-enters",
        ],
    ),
];

/// The module each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::EntwineUnpaid, "gx-core::control::cast"),
    (M::EntwineOneMode, "gx-core::control::cast"),
    (M::ModularEntersBare, "gx-front::lower::mech::kw3::kw4"),
    (M::BushidoPowerOnly, "gx-front::lower::mech::kw3::bushido"),
    (M::SoulshiftToExile, "gx-front::lower::mech::kw2"),
    (M::BloodthirstOneCounter, "gx-front::lower::mech::kw3::bloodthirst"),
];
