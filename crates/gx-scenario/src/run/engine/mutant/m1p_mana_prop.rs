// group: M1pManaProp + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::m1p_mana_prop`: the wrong engines of mana that pays only a spell
//! with a property (CR 106.6, 105.2, 702.114), each a branch behind `gx_state::mutant::on` in
//! `gx-core::control::admit::prop` (docs/hld/16-scenarios.md, "Engine points"). Debug builds only.

group! {
    M1pManaProp;
    /// A colourless-only unit pays a coloured spell (wrong, CR 105.2c). Point `mana-prop-colourless-pays-coloured`.
    ColourlessManaPaysColoured,
    /// A multicoloured-only unit pays any spell (wrong, CR 105.2b). Point `mana-prop-multicoloured-pays-any`.
    MulticolouredManaPaysAny,
    /// A devoid-only unit pays any spell (wrong, CR 702.114a). Point `mana-prop-devoid-pays-any`.
    DevoidManaPaysAny,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::ColourlessManaPaysColoured, "mana-prop-colourless-pays-coloured"),
    (M::MulticolouredManaPaysAny, "mana-prop-multicoloured-pays-any"),
    (M::DevoidManaPaysAny, "mana-prop-devoid-pays-any"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::ColourlessManaPaysColoured,
        &["106.6"],
        &["mana-for-colourless-spells-pays-a-colourless-spell-only"],
    ),
    (
        M::MulticolouredManaPaysAny,
        &["106.6"],
        &["mana-for-multicoloured-spells-pays-a-multicoloured-spell-only"],
    ),
    (
        M::DevoidManaPaysAny,
        &["106.6"],
        &["mana-for-devoid-spells-pays-a-devoid-spell-only"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::ColourlessManaPaysColoured, "gx-core::control::admit"),
    (M::MulticolouredManaPaysAny, "gx-core::control::admit"),
    (M::DevoidManaPaysAny, "gx-core::control::admit"),
];
