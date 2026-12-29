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
        K::Banding => kw::BANDING,
        // Wrong compile: the keywords carry no bit (disguise's own wrong
        // compile is in `mech::bit`).
        K::Morph(_)
        | K::Megamorph(_)
        | K::Unearth(_)
        | K::Madness(_)
        | K::Dredge(_)
        | K::Suspend(..)
        | K::Foretell(_)
        | K::Kicker
        | K::Prowess
        | K::Cascade
        | K::CumulativeUpkeep
            if crate::toggle::on("keyword-bits-unset") =>
        {
            0
        }
        K::Morph(_) | K::Megamorph(_) => kw::MORPH,
        K::Unearth(_) => kw::UNEARTH,
        K::Madness(_) => kw::MADNESS,
        K::Suspend(..) => kw::SUSPEND,
        K::Foretell(_) => kw::FORETELL,
        K::Kicker => kw::KICKER,
        K::Prowess => kw::PROWESS,
        K::Cascade => kw::CASCADE,
        K::CumulativeUpkeep => kw::CUMULATIVE_UPKEEP,
        k => crate::mech::bit(k),
    }
}

/// Where a granted protection's colours ride in an `AddKeywords` part's
/// argument: bits 48 to 55, a W U B R G mask (CR 702.16a). Equal to
/// `gx_view::chars::PROTECTION_ARG`.
pub const PROTECTION_ARG: u32 = 48;
/// Where a granted ward's compact cost code sits in the granted-keyword argument, as
/// `gx_view::chars::WARD_ARG`.
pub const WARD_ARG: u32 = 56;
/// The high half of a granted ward's code whose cost is life, the amount in the low half:
/// `gx_view::chars::WARD_LIFE`.
pub const WARD_LIFE: u8 = 0x80;

/// Where a granted toxic's value `N` (`1..=255`) sits in an `AddKeywords`
/// part's argument: bits 56 to 63, equal to `gx_view::chars::TOXIC_ARG`
/// (CR 702.164a-b, 613.1f).
pub const TOXIC_ARG: u32 = 56;

/// Where a granted landwalk's mask/variant byte rides in an `AddKeywords`
/// part's argument: bits 48 to 55 (CR 702.14a, 702.14b, 613.1f). Equal to
/// `gx_view::chars::LANDWALK_ARG`.
pub const LANDWALK_ARG: u32 = 48;

/// Where a granted "hexproof from" keeps its colour byte: `gx_view::chars::HEXPROOF_ARG`.
pub const HEXPROOF_ARG: u32 = 48;

/// Where it keeps a card type instead, its bit number plus one: `gx_view::chars::HEXPROOF_TYPE_ARG`.
pub const HEXPROOF_TYPE_ARG: u32 = 56;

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
        // CR 702.21a, 613.1f: a granted ward carries its compact cost code in `arg` (the
        // layer-6 reader ors it onto the ward base); a cost with no compact form grants none.
        Keyword::Ward(_) if crate::toggle::on("granted-ward-no-cost") => keyword_bit(k),
        Keyword::Ward(m) => ward_code(&m).map_or(0, |c| keyword_bit(k) | u64::from(c) << WARD_ARG),
        // CR 702.21a, 119.4: a life cost of 1 to 15 is the codes no mana cost has.
        Keyword::WardLife(n @ 1..=15) => keyword_bit(k) | u64::from(WARD_LIFE | n) << WARD_ARG,
        Keyword::WardLife(_) | Keyword::WardCost(_) => 0,
        Keyword::Landwalk(0) => 0,
        Keyword::Landwalk(m) => keyword_bit(k) | u64::from(m) << LANDWALK_ARG,
        // CR 702.11d, 613.1f: a granted "hexproof from" carries its colour byte; one card type has
        // a byte of its own; a quality of several, or of both, grants nothing.
        Keyword::HexproofFrom(ref f) => match crate::mech::hexproof_masks(f) {
            Some((colours, 0)) => keyword_bit(k.clone()) | u64::from(colours) << HEXPROOF_ARG,
            Some((0, types)) if types.is_power_of_two() => {
                keyword_bit(k.clone()) | u64::from(types.trailing_zeros() + 1) << HEXPROOF_TYPE_ARG
            }
            _ => 0,
        },
        // CR 702.164a-b, 613.1f: a granted toxic carries its value `N` in
        // `TOXIC_ARG` so `layer6::toxic_total` sums every grant; `0` refuses.
        Keyword::Toxic(0) => 0,
        Keyword::Toxic(_) if crate::toggle::on("granted-toxic-no-value") => keyword_bit(k),
        Keyword::Toxic(n) => keyword_bit(k) | u64::from(n) << TOXIC_ARG,
        k => keyword_bit(k),
    }
}

/// The signature bit of a keyword the IR carries as a casting record
/// (flashback, convoke, affinity; CR 702.34a, 702.51a, 702.41a). `0` for any
/// other ability. Kicker, prowess, cascade and cumulative upkeep are not read
/// from a shape: the front end lowers a printed one with a [`Keyword`]
/// marker, which [`keyword_bit`] maps (CR 702.108b: only the keyword counts).
pub fn ability_bit(a: &gx_ir::ability::Ability) -> u64 {
    use gx_ir::ability::Ability;
    use gx_ir::casting::Casting as C;
    if crate::toggle::on("keyword-bits-unset") {
        return 0;
    }
    let Ability::Casting(c) = a else { return 0 };
    let mut c = &**c;
    while let C::If(_, inner) = c {
        c = inner;
    }
    match c {
        C::Flashback(_) => kw::FLASHBACK,
        C::Convoke => kw::CONVOKE,
        C::Affinity(_) | C::AffinitySubtype(_) => kw::AFFINITY,
        _ => 0,
    }
}

/// The compact ward code of a mana cost (`gx-core`'s `encode_ward`, the form that needs no
/// table): generic mana up to 15 and at most one other pip of one; `None` for any other cost.
fn ward_code(m: &gx_ir::cost::ManaCost) -> Option<u8> {
    use gx_prog::spell::GENERIC;
    if m.x > 0 || !m.flex.is_empty() {
        return None;
    }
    let pips = crate::layout::pips(m);
    let generic = pips.get(GENERIC).copied().filter(|&g| g <= 15)?;
    let mut lanes = pips
        .iter()
        .take(GENERIC)
        .enumerate()
        .filter(|&(_, &n)| n > 0);
    let extra = match (lanes.next(), lanes.next()) {
        (None, _) => 0,
        (Some((i, &1)), None) => i as u8 + 1,
        _ => return None,
    };
    (generic > 0 || extra > 0).then_some(generic | extra << 4)
}
