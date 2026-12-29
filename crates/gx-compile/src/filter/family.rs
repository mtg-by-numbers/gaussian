//! `gx-compile::filter::family`: "that has convoke" (CR 702.51a), the
//! [`atom::FAMILY`](gx_prog::filter::atom::FAMILY) atom: a fact of the face the
//! candidate has, read from the program where the engine fills it. The atom
//! shares the printed kinds' need bit ([`needs::PRINTED`]), so a site that
//! fills one fills the other; anywhere else (a static's scope, a cost, a
//! blocking rule) it refuses `engine:keyword family site` rather than answer
//! no for an object it never asked about.

use gx_ir::filter::{Designation, Filter, KeywordFamily};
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
    };
    (atom::FAMILY, bit as i16)
}

/// The refusal of "has cycling" of an object that may be anywhere but in a graveyard. The printed
/// abilities answer it, and those of a card in a hand or of a permanent are not all it has: an
/// effect gives cards in a hand cycling and takes a permanent's abilities (CR 702.29b, 613.1f).
const PRINTED_SITE: &str = "engine:cycling outside a graveyard";

/// The refusal of "double-faced" of a permanent. A token has two faces or one by what it was made
/// from (CR 707.8a), which the site does not read.
const TWO_FACES_SITE: &str = "engine:double-faced permanent";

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
    let scope = fills & !needs::MARK == super::fills::SCOPE;
    if f.needs & needs::PRINTED & !fills != 0 || scope && f.reads_family() {
        return Err(SITE.into());
    }
    // CR 208.4b: a watch of the spells cast has the spell's face and no record of its size.
    // Nor has a filter that asks what is attached, whose word of the candidate the size takes.
    if f.reads_base_size() && (fills == super::fills::CAST_WATCH || f.reads_attached()) {
        return Err(SITE.into());
    }
    if asks(CYCLING | REINFORCE) && !f.only_zone(zone_bit::GRAVEYARD) {
        return Err(PRINTED_SITE.into());
    }
    if asks(TWO_FACES) && (fills != super::fills::ROUTINE || f.only_zone(zone_bit::BATTLEFIELD)) {
        return Err(TWO_FACES_SITE.into());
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
/// The [`needs`] bit the layer walk fills for a member: its abilities as the layers stand, and no
/// family of its face ([`check`]).
pub(super) const AT_SCOPE: u16 = needs::PRINTED;

/// The refusal of "kicked" where the object may be a permanent. The kicker is read from the
/// face the object has, and a permanent that was cast with another option paid can be a copy
/// of a face with a kicker, or the reverse (CR 702.33d, 707.2). A spell has its own face.
pub const KICKED_SITE: &str = "engine:kicked permanent";

/// The refusal of a family atom at a site that does not fill it.
const SITE: &str = "engine:keyword family site";
