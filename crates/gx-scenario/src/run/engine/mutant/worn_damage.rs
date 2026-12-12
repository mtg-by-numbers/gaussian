// group: WornDamage + HOMES + SCOPED + POINTS
//! Engine points: the attachment state of the source of combat damage, read as
//! the damage is dealt (CR 303.4, 700.9, 510.2), behind
//! `gx_state::mutant::on("name")` in a debug build (docs/hld/16-scenarios.md,
//! "Engine points").

group! {
    WornDamage;
    /// The source's attachment state is read from every object's attachments,
    /// so a bare creature is enchanted when any creature is (CR 303.4).
    WornDamageAnyCreature,
    /// An Aura of any controller makes the source modified, not only one its
    /// own controller controls (CR 700.9).
    ModifiedByAnyAura,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::WornDamageAnyCreature, "worn-damage-any-creature"),
    (M::ModifiedByAnyAura, "modified-by-any-aura"),
];

/// No engine point is rule-wide.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenarios each must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::WornDamageAnyCreature,
        &["700.9"],
        &[
            "an-enchanted-creature-you-control-drawing-on-combat-damage-counts-only-the-hit-that-wears-the-aura",
            "an-opponents-aura-makes-the-creature-enchanted-for-the-draw",
            "an-enchanted-trampler-that-dies-in-the-damage-step-still-draws-for-the-hit-on-the-player",
        ],
    ),
    (
        M::ModifiedByAnyAura,
        &["700.9"],
        &["a-modified-creature-with-only-an-opponents-aura-is-not-modified"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::WornDamageAnyCreature, "gx-core::trigger::dmgtrig"),
    (M::ModifiedByAnyAura, "gx-core::trigger::dmgtrig"),
];
