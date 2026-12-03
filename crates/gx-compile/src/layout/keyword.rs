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
        K::Flash => kw::FLASH,
        K::Hexproof => kw::HEXPROOF,
        K::Shroud => kw::SHROUD,
        K::Exalted => kw::EXALTED,
        K::Flanking => kw::FLANKING,
        k => crate::mech::bit(k),
    }
}
