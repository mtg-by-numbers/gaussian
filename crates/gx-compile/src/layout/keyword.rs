//! The signature keyword mask of a keyword, for [`super::compile`].

use gx_ir::keyword::Keyword;
use gx_prog::op::d02_ir_program_filters::signature_keywords as kw;

/// The signature keyword mask of a keyword.
pub fn keyword_bit(k: Keyword) -> u64 {
    use Keyword as K;
    match k {
        K::Flying => kw::FLYING,
        K::Reach => kw::REACH,
        K::FirstStrike => kw::FIRST_STRIKE,
        K::DoubleStrike => kw::DOUBLE_STRIKE,
        K::Deathtouch => kw::DEATHTOUCH,
        K::Lifelink => kw::LIFELINK,
        K::Trample => kw::TRAMPLE,
        K::Vigilance => kw::VIGILANCE,
        K::Haste => kw::HASTE,
        K::Menace => kw::MENACE,
        K::Defender => kw::DEFENDER,
        K::Indestructible => kw::INDESTRUCTIBLE,
        K::Infect => kw::INFECT,
        K::Wither => kw::WITHER,
        K::Fear => kw::FEAR,
        K::Intimidate => kw::INTIMIDATE,
        K::Shadow => kw::SHADOW,
        K::Horsemanship => kw::HORSEMANSHIP,
        K::Skulk => kw::SKULK,
        K::Decayed => kw::DECAYED,
        K::Flash => kw::FLASH,
        K::Hexproof => kw::HEXPROOF,
        K::Shroud => kw::SHROUD,
        K::Exalted => kw::EXALTED,
        K::Flanking => kw::FLANKING,
        K::Phasing => kw::PHASING,
        K::SplitSecond => kw::SPLIT_SECOND,
        k => crate::mech::bit(k),
    }
}

/// Where a granted protection's colours ride in an `AddKeywords` part's
/// argument: bits 48 to 55, a W U B R G mask (CR 702.16a). Equal to
/// `gx_view::chars::PROTECTION_ARG`.
pub const PROTECTION_ARG: u32 = 48;

/// Where a granted landwalk's mask/variant byte rides in an `AddKeywords`
/// part's argument: bits 48 to 55 (CR 702.14a, 702.14b, 613.1f). Equal to
/// `gx_view::chars::LANDWALK_ARG`.
pub const LANDWALK_ARG: u32 = 48;

/// The `AddKeywords` argument that grants keyword `k` (CR 613.1f): its
/// signature bit, for protection from colours the colours at
/// [`PROTECTION_ARG`] (CR 702.16a), and for landwalk its basic mask /
/// non-basic variant byte at [`LANDWALK_ARG`] (CR 702.14a).
pub fn granted_bits(k: Keyword) -> u64 {
    match k {
        Keyword::Protection(_) if crate::toggle::on("granted-protection-colourless") => {
            keyword_bit(k)
        }
        Keyword::Protection(m) => keyword_bit(k) | u64::from(m) << PROTECTION_ARG,
        Keyword::Landwalk(0) => 0,
        Keyword::Landwalk(m) => keyword_bit(k) | u64::from(m) << LANDWALK_ARG,
        k => keyword_bit(k),
    }
}
