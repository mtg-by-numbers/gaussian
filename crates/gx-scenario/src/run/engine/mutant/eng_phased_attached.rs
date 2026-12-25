// group: EngPhasedAttached + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_phased_attached`: the engine points of what phases out
//! and in with a permanent: every attachment, at any depth and in any number (CR 702.26g).

group! {
    EngPhasedAttached;
    /// What is attached to an attachment stays in as that phases out (CR 702.26g).
    OutOneLevel,
    /// What is attached to an attachment stays out as that phases in (CR 702.26g).
    InOneLevel,
    /// No more than 16 attachments phase out with a permanent (CR 702.26g).
    OutSixteen,
    /// No more than 8 attachments phase in with a permanent (CR 702.26g).
    InEight,
}

const NESTED: &str = "a-real-aura-on-an-equipment-phases-out-and-in-with-the-equipped-creature";
const NINE: &str = "nine-real-auras-phase-out-and-in-with-their-creature";
const SEVENTEEN: &str = "seventeen-real-auras-phase-out-and-in-with-their-creature";
const UNTAP: &str =
    "a-real-creature-with-phasing-takes-everything-attached-through-its-untap-steps";
const DEEP: &str = "attachments-at-any-depth-phase-with-the-permanent-each-is-attached-to";

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// The `gx_state::mutant::on` name each engine point turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::OutOneLevel, "phasing-out-one-level"),
    (M::InOneLevel, "phasing-in-one-level"),
    (M::OutSixteen, "phasing-out-sixteen-attachments"),
    (M::InEight, "phasing-in-eight-attachments"),
];

/// Claim-scoped: CR ids and the scenarios each must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (M::OutOneLevel, &["702.26g"], &[NESTED, UNTAP, DEEP]),
    (M::InOneLevel, &["702.26g"], &[NESTED, UNTAP, DEEP]),
    (M::OutSixteen, &["702.26g"], &[SEVENTEEN]),
    (M::InEight, &["702.26g"], &[NINE, SEVENTEEN, UNTAP]),
];

/// The module each breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::OutOneLevel, "gx-core::control::phasing"),
    (M::InOneLevel, "gx-core::control::phasing"),
    (M::OutSixteen, "gx-core::control::phasing"),
    (M::InEight, "gx-core::control::phasing"),
];
