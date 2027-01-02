//! `gx-compile::filter::family`: "that has convoke" (CR 702.51a), the
//! [`atom::FAMILY`](gx_prog::filter::atom::FAMILY) atom: a fact of the face the
//! candidate has, read from the program where the engine fills it. The atom
//! shares the printed kinds' need bit ([`needs::PRINTED`]), so a site that
//! fills one fills the other; anywhere else (a static's scope, a cost, a
//! blocking rule) it refuses `engine:keyword family site` rather than answer
//! no for an object it never asked about.

use gx_ir::ability::Ability;
use gx_ir::casting::{AltCost, Casting};
use gx_ir::filter::{Designation, Filter, KeywordFamily};
use gx_ir::keyword::Keyword;
use gx_prog::filter::{atom, needs};
use gx_prog::static_cond::zone_bit;

/// The atom that asks for a keyword family, and its bits there. Cycling is a printed ability of a
/// kind ([`atom::printed`]), and so are the kinds of ability an object has now and a face on each
/// side of a card; every other family is an [`atom::family`] bit of the face.
pub(super) const fn asks(f: KeywordFamily) -> (u8, i16) {
    use atom::printed;
    let bit = match f {
        KeywordFamily::Cycling => return (atom::PRINTED, printed::CYCLING as i16),
        KeywordFamily::AnyAbility => return (atom::PRINTED, printed::ANY as i16),
        KeywordFamily::ManaAbility => return (atom::PRINTED, printed::MANA as i16),
        KeywordFamily::Activated => {
            return (
                atom::PRINTED,
                (printed::ACTIVATED | printed::MANA_ACTIVATED) as i16,
            );
        }
        KeywordFamily::ActivatedNotMana => return (atom::PRINTED, printed::ACTIVATED as i16),
        KeywordFamily::DoubleFaced => return (atom::PRINTED, printed::TWO_FACES as i16),
        KeywordFamily::Convoke => atom::family::CONVOKE as u16,
        KeywordFamily::Flashback => atom::family::FLASHBACK as u16,
        KeywordFamily::Unearth => atom::family::UNEARTH as u16,
        KeywordFamily::Morph => atom::family::MORPH as u16,
        KeywordFamily::Suspend => atom::family::SUSPEND as u16,
        KeywordFamily::HasX => atom::family::HAS_X as u16,
        KeywordFamily::Adventure => atom::family::ADVENTURE as u16,
        KeywordFamily::Kicker => atom::family::KICKER as u16,
        KeywordFamily::Warp => atom::family::WARP,
        KeywordFamily::Disturb => atom::family::DISTURB,
        KeywordFamily::Mutate => atom::family::MUTATE,
        KeywordFamily::AnyHexproof => atom::family::ANY_HEXPROOF,
        _ => match word(f) {
            Some(w) => atom::family::WORD | w as u16,
            None => 0,
        },
    };
    (atom::FAMILY, bit as i16)
}

/// The number of the keyword `f` when only a side table names it ([`atom::family::word`]).
pub(crate) const fn word(f: KeywordFamily) -> Option<u8> {
    use atom::family::word as w;
    Some(match f {
        KeywordFamily::DoctorsCompanion => w::DOCTORS_COMPANION,
        KeywordFamily::Partner => w::PARTNER,
        KeywordFamily::Awaken => w::AWAKEN,
        KeywordFamily::Fading => w::FADING,
        KeywordFamily::LevelUp => w::LEVEL_UP,
        KeywordFamily::Modular => w::MODULAR,
        KeywordFamily::Freerunning => w::FREERUNNING,
        KeywordFamily::Rampage => w::RAMPAGE,
        KeywordFamily::Islandwalk => w::ISLANDWALK,
        KeywordFamily::Disguise => w::DISGUISE,
        KeywordFamily::Modal => w::MODAL,
        _ => return None,
    })
}

/// The words the abilities of a face name, a bit for each (`gx_prog::side::WORDS`).
pub(crate) fn words(abilities: &[Ability]) -> u16 {
    let of = |a: &Ability| match a {
        Ability::Keyword(Keyword::Word(f)) => word(*f),
        Ability::Keyword(Keyword::Disguise(_)) => word(KeywordFamily::Disguise),
        Ability::Keyword(Keyword::DoctorsCompanion) => word(KeywordFamily::DoctorsCompanion),
        // CR 702.124n: "partner" means these three and no other partner ability.
        Ability::Keyword(Keyword::Partner | Keyword::PartnerText(_) | Keyword::PartnerWith(_)) => {
            word(KeywordFamily::Partner)
        }
        Ability::Casting(c) => match **c {
            Casting::AltKeyword(AltCost::Freerunning) => word(KeywordFamily::Freerunning),
            _ => None,
        },
        // CR 700.2. Wrong compile (scenario mutant): any spell with a text is modal.
        Ability::Spell(b)
            if crate::layout::parts::in_modes(b) || crate::toggle::on("any-spell-is-modal") =>
        {
            word(KeywordFamily::Modal)
        }
        _ => None,
    };
    abilities.iter().filter_map(of).fold(0, |m, w| m | 1 << w)
}

/// The refusal of "has cycling" of an object that may be anywhere but in a graveyard. The printed
/// abilities answer it, and those of a card in a hand or of a permanent are not all it has: an
/// effect gives cards in a hand cycling and takes a permanent's abilities (CR 702.29b, 613.1f).
const PRINTED_SITE: &str = "engine:cycling outside a graveyard";

/// Whether a filter of these `fills` is asked whether an object has cycling as it is now, wherever it is. No program
/// gives a card in a hand cycling; one that does has to be read here first.
const fn cycles_now(fills: u16) -> bool {
    use super::fills::{GOING, PERMITTED};
    fills == GOING || fills == PERMITTED
}

/// Refuses what `f` asks of an object's face or abilities where the engine does not fill it: `fills`
/// is what it does fill there (CR 702.51a).
pub(super) fn check(f: &gx_prog::filter::Filter, fills: u16) -> Result<(), super::Refusal> {
    use atom::printed::{CYCLING, REINFORCE, TWO_FACES};
    let asks = |bits: u8| {
        (f.atoms.iter().take(usize::from(f.atoms_n)))
            .any(|a| a.kind == atom::PRINTED && a.value as u8 & bits != 0)
    };
    // The candidate has one bit for the families `k` and `k + 8`.
    let families = f.asked_families();
    if families >> 8 & families != 0 {
        return Err("engine:two keyword families of one bit".into());
    }
    // Nor more than one word, which has kicker's bit.
    let words = f.asked_words();
    if words.count_ones() > 1
        || words != 0 && families & (u16::from(atom::family::KICKER) | 1 << 15) != 0
    {
        return Err("engine:two keyword words of one filter".into());
    }
    let scope = fills & !needs::MARK == super::fills::SCOPE;
    if f.needs & needs::PRINTED & !fills != 0 || scope && families != 0 {
        return Err(SITE.into());
    }
    // CR 208.4b: a watch of the spells cast has the spell's face and no record of its size.
    // Nor has a filter that asks what is attached, whose word of the candidate the size takes.
    if f.reads_base_size() && (fills == super::fills::CAST_WATCH || f.reads_attached()) {
        return Err(SITE.into());
    }
    // A permission's spell is asked for cycling alone.
    let more = f.reads_family() || f.reads_base_size() || asks(!CYCLING);
    if fills == super::fills::PERMITTED && more {
        return Err(SITE.into());
    }
    let lies = f.only_zone(zone_bit::GRAVEYARD);
    if !lies && (asks(REINFORCE) || asks(CYCLING) && !cycles_now(fills)) {
        return Err(PRINTED_SITE.into());
    }
    if asks(TWO_FACES) && fills != super::fills::ROUTINE {
        return Err(SITE.into());
    }
    Ok(())
}

/// The [`atom::fact`] number of the stored fact `f` asks for.
pub(super) const fn fact(f: &Filter) -> i16 {
    use atom::fact;
    match f {
        Filter::Designated(Designation::Monstrous) => fact::MONSTROUS,
        Filter::Designated(Designation::Renowned) => fact::RENOWNED,
        Filter::Designated(Designation::Suspected) => fact::SUSPECTED,
        Filter::Designated(Designation::Prepared) => fact::PREPARED,
        Filter::Designated(Designation::Saddled) => fact::SADDLED,
        Filter::Designated(Designation::PaidOption) => fact::PAID_OPTION,
        Filter::Designated(Designation::Embalmed) => fact::EMBALMED,
        Filter::Designated(Designation::Harnessed) => fact::HARNESSED,
        Filter::Designated(Designation::LeftUnlocked) => fact::LEFT_UNLOCKED,
        Filter::Designated(Designation::RightUnlocked) => fact::RIGHT_UNLOCKED,
        Filter::Alone => fact::ALONE,
        _ => fact::ENTERED,
    }
}

/// The [`needs`] bit a target spec fills for this atom: at choice, at
/// castability and on resolution (`gx-core::target`).
pub(super) const AT_TARGET: u16 = needs::PRINTED;
/// The [`needs`] bit a routine site fills: `FOR_EACH_OBJ`, `COUNT`, a choice
/// and a search read the candidate's face.
pub(super) const AT_ROUTINE: u16 = needs::PRINTED;
/// The [`needs`] bit a trigger's subject filter fills, as the event is seen
/// (CR 603.2, 601.2i): a cast event's spell is on the stack.
pub(super) const AT_TRIGGER: u16 = needs::PRINTED;
/// The [`needs`] bit a trigger's intervening count fills for each object it counts (CR 603.4).
pub(super) const AT_COUNT: u16 = needs::PRINTED;
/// The [`needs`] bit the layer walk fills for a member: its abilities as the layers stand, a word among them, and no
/// family of its face ([`check`]).
pub(super) const AT_SCOPE: u16 = needs::PRINTED;

/// The refusal of "kicked" where the object may be a permanent. The kicker is read from the
/// face the object has, and a permanent that was cast with another option paid can be a copy
/// of a face with a kicker, or the reverse (CR 702.33d, 707.2). A spell has its own face.
pub const KICKED_SITE: &str = "engine:kicked permanent";

/// The refusal of a family atom at a site that does not fill it.
const SITE: &str = "engine:keyword family site";
