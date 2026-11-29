//! `gx-ir::keyword`: the typed IR: keywords.
//!
//! The keywords the front end lowers: each has a signature bit (02
//! "Keyword bits") and a rules check that reads it, so expanding it is
//! setting that bit (CR 702; 02 "Keyword expansion").
//!
//! Design: [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

/// A keyword (CR 702) with a signature bit and an engine reader.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Keyword {
    /// 702.9.
    Flying,
    /// 702.17.
    Reach,
    /// 702.7.
    FirstStrike,
    /// 702.4.
    DoubleStrike,
    /// 702.2.
    Deathtouch,
    /// 702.15.
    Lifelink,
    /// 702.19.
    Trample,
    /// 702.20.
    Vigilance,
    /// 702.10.
    Haste,
    /// 702.111.
    Menace,
    /// 702.3.
    Defender,
    /// 702.12.
    Indestructible,
    /// 702.90.
    Infect,
    /// 702.80.
    Wither,
    /// 702.36.
    Fear,
    /// 702.13.
    Intimidate,
    /// 702.28.
    Shadow,
    /// 702.31.
    Horsemanship,
    /// 702.118.
    Skulk,
    /// 702.8.
    Flash,
    /// 702.11.
    Hexproof,
    /// 702.18.
    Shroud,
}

impl Keyword {
    /// The keyword of an oracle-grammar `Keyword::<name>` kind.
    pub fn of(name: &str) -> Option<Self> {
        use Keyword as K;
        Some(match name {
            "Flying" => K::Flying,
            "Reach" => K::Reach,
            "FirstStrike" => K::FirstStrike,
            "DoubleStrike" => K::DoubleStrike,
            "Deathtouch" => K::Deathtouch,
            "Lifelink" => K::Lifelink,
            "Trample" => K::Trample,
            "Vigilance" => K::Vigilance,
            "Haste" => K::Haste,
            "Menace" => K::Menace,
            "Defender" => K::Defender,
            "Indestructible" => K::Indestructible,
            "Infect" => K::Infect,
            "Wither" => K::Wither,
            "Fear" => K::Fear,
            "Intimidate" => K::Intimidate,
            "Shadow" => K::Shadow,
            "Horsemanship" => K::Horsemanship,
            "Skulk" => K::Skulk,
            "Flash" => K::Flash,
            "Hexproof" => K::Hexproof,
            "Shroud" => K::Shroud,
            _ => return None,
        })
    }
}
