//! `gx-scenario::run::engine::mutant::cr_702b`: wrong engines for the
//! evasion keywords of the 702 band (CR 702.111, 702.118). Each reads the
//! card table wrongly: the def's keyword bit is dropped from its layer-0
//! face (read by `keyword::dropped_keywords`). A fixture, never a game.

use super::Mutation;
use gx_view::chars::kw;

group! {
    Cr702b;
    /// The card table drops menace: it is no evasion ability (CR 702.111a, 702.111c).
    MenaceNotEvasion,
    /// The card table drops skulk: it is no evasion ability (CR 702.118a, 702.118c).
    SkulkNotEvasion,
    /// The card table drops devoid: the face keeps its colours (CR 702.114a, 604.3).
    DevoidIgnored,
    /// The card table drops split second (CR 702.61, 702.61a, 702.61b, 702.61c).
    SplitSecondIgnored,
    /// The card table drops changeling (CR 702.73, 702.73a).
    ChangelingIgnored,
    /// The card table drops exalted (CR 702.83, 702.83a, 702.83b, 506.5).
    ExaltedIgnored,
    /// The card table drops flanking (CR 702.25, 702.25a, 702.25b).
    FlankingIgnored,
    /// The card table drops ward (CR 702.21, 702.21a).
    WardIgnored,
    /// Granted ward static parts drop their ward cost byte (CR 702.21a).
    GrantedWardIgnored,
    /// The card table drops hexproof-from (CR 702.11d, 702.11e, 702.11f, 702.11g).
    HexproofFromIgnored,
    /// The card table drops protection from everything (CR 702.16j).
    ProtectionEverythingIgnored,
    /// The card table's fortify ability has instant timing (CR 702.67a).
    FortifyAnyTime,
    /// The card table's fortify ability drops the land test and allows targeting a creature (CR 702.67a, 301.6).
    FortifyTargetsCreature,
    /// The card table's outlast ability has instant timing (CR 702.107a).
    OutlastAnyTime,
}

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[
    (M::MenaceNotEvasion, &["702.111", "702.111a", "702.111c"]),
    (M::SkulkNotEvasion, &["702.118", "702.118a", "702.118c"]),
    (M::DevoidIgnored, &["702.114", "702.114a"]),
    (
        M::SplitSecondIgnored,
        &["702.61", "702.61a", "702.61b", "702.61c"],
    ),
    (M::ChangelingIgnored, &["702.73", "702.73a"]),
    (M::ExaltedIgnored, &["702.83", "702.83a", "702.83b", "506.5"]),
    (M::FlankingIgnored, &["702.25", "702.25a", "702.25b"]),
    (M::WardIgnored, &["702.21", "702.21a"]),
    (
        M::HexproofFromIgnored,
        &["702.11d", "702.11e", "702.11f", "702.11g"],
    ),
    (M::ProtectionEverythingIgnored, &["702.16j"]),
    (M::FortifyAnyTime, &["702.67a"]),
    (M::FortifyTargetsCreature, &["702.67a", "301.6"]),
    (M::OutlastAnyTime, &["702.107a"]),
];

/// This group's claim-scoped wrong engines, each with its CR ids and the
/// scenario file stems it must kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::GrantedWardIgnored,
    &["702.21a"],
    &["ward-respects-layer-six-timestamps-and-removal"],
)];

/// The module each declared wrong engine breaks (`Mutation::homes`).
pub const HOMES: &[(M, &str)] = &[
    // Fortify timing check dropped (`program::attach`).
    (M::FortifyAnyTime, "gx-core::control::activate"),
    // Fortify land-only host check dropped (`program::attach`).
    (M::FortifyTargetsCreature, "gx-core::control::activate"),
    (M::FortifyTargetsCreature, "gx-core::exec"),
];

impl Mutation {
    /// The keyword bits the card table drops under this mutation.
    pub(in crate::run::engine) fn cr702b_keywords(self) -> u64 {
        match self {
            Mutation::MenaceNotEvasion => kw::MENACE,
            Mutation::SkulkNotEvasion => kw::SKULK,
            Mutation::DevoidIgnored => kw::DEVOID,
            Mutation::SplitSecondIgnored => kw::SPLIT_SECOND,
            Mutation::ChangelingIgnored => kw::CHANGELING,
            Mutation::ExaltedIgnored => kw::EXALTED,
            Mutation::FlankingIgnored => kw::FLANKING,
            Mutation::WardIgnored => kw::WARD,
            Mutation::HexproofFromIgnored => kw::HEXPROOF_FROM,
            _ => 0,
        }
    }
}
