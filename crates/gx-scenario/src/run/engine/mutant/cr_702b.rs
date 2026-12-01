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
}

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[
    (M::MenaceNotEvasion, &["702.111", "702.111a", "702.111c"]),
    (M::SkulkNotEvasion, &["702.118", "702.118a", "702.118c"]),
    (M::DevoidIgnored, &["702.114", "702.114a"]),
];

impl Mutation {
    /// The keyword bits the card table drops under this mutation.
    pub(in crate::run::engine) fn cr702b_keywords(self) -> u64 {
        match self {
            Mutation::MenaceNotEvasion => kw::MENACE,
            Mutation::SkulkNotEvasion => kw::SKULK,
            Mutation::DevoidIgnored => kw::DEVOID,
            _ => 0,
        }
    }
}
