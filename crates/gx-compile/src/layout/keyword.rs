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
        // Wrong compile: the thirteen keywords carry no bit.
        K::Morph(_)
        | K::Megamorph(_)
        | K::Disguise(_)
        | K::Unearth(_)
        | K::Madness(_)
        | K::Suspend(..)
        | K::Foretell(_)
            if crate::toggle::on("keyword-bits-unset") =>
        {
            0
        }
        K::Morph(_) | K::Megamorph(_) => kw::MORPH,
        K::Disguise(_) => kw::DISGUISE,
        K::Unearth(_) => kw::UNEARTH,
        K::Madness(_) => kw::MADNESS,
        K::Suspend(..) => kw::SUSPEND,
        K::Foretell(_) => kw::FORETELL,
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

/// The signature bit of a keyword the IR carries as an ability's shape
/// rather than as a [`Keyword`]: a casting record (kicker, flashback,
/// convoke, affinity; CR 702.33a, 702.34a, 702.51a, 702.41a) or a trigger
/// the lowering expanded (prowess, cascade, cumulative upkeep; CR 702.108a,
/// 702.85a, 702.24a). `0` for any other ability.
pub fn ability_bit(a: &gx_ir::ability::Ability) -> u64 {
    use gx_ir::ability::{Ability, Step, TriggerEvent};
    use gx_ir::casting::Casting as C;
    use gx_ir::effect::Effect;
    if crate::toggle::on("keyword-bits-unset") {
        return 0;
    }
    match a {
        Ability::Casting(c) => {
            let mut c = &**c;
            while let C::If(_, inner) = c {
                c = inner;
            }
            match c {
                C::Flashback(_) => kw::FLASHBACK,
                C::Kicker(_) | C::Multikicker(_) | C::KickerCost(_) => kw::KICKER,
                C::Convoke => kw::CONVOKE,
                C::Affinity(_) | C::AffinitySubtype(_) => kw::AFFINITY,
                _ => 0,
            }
        }
        Ability::Triggered { event, body } => match event {
            TriggerEvent::Step {
                step: Step::Upkeep, ..
            } if body
                .effects
                .iter()
                .any(|e| matches!(e, Effect::PayPerCounter(..))) =>
            {
                kw::CUMULATIVE_UPKEEP
            }
            TriggerEvent::Cast { spells, .. } => cast_bit(spells, body),
            _ => 0,
        },
        _ => 0,
    }
}

/// The bit of a cast trigger: cascade's own-spell reveal loop, or prowess's
/// "noncreature spell: +1/+1 until end of turn".
fn cast_bit(spells: &gx_ir::filter::Filter, body: &gx_ir::effect::Body) -> u64 {
    use gx_ir::effect::Effect;
    use gx_ir::filter::{CardType, Filter, ObjRef};
    match (spells, body.effects.as_slice()) {
        (Filter::SameObject(ObjRef::Source), [Effect::Library(l)])
            if matches!(**l, gx_ir::library::Library::RevealUntilRest { .. }) =>
        {
            kw::CASCADE
        }
        (Filter::Not(t), [Effect::Continuous(_)])
            if matches!(**t, Filter::Type(CardType::Creature)) =>
        {
            kw::PROWESS
        }
        _ => 0,
    }
}
