//! `gx-compile::filter::family`: "that has convoke" (CR 702.51a), the
//! [`atom::FAMILY`](gx_prog::filter::atom::FAMILY) atom: a fact of the face the
//! candidate has, read from the program where the engine fills it. The atom
//! shares the printed kinds' need bit ([`needs::PRINTED`]), so a site that
//! fills one fills the other; anywhere else (a static's scope, a cost, a
//! blocking rule) it refuses `engine:keyword family site` rather than answer
//! no for an object it never asked about.

use gx_ir::filter::{Designation, Filter, KeywordFamily};
use gx_prog::filter::{atom, needs};

/// The [`atom::family`] bit of a keyword family.
pub(super) const fn bit(f: KeywordFamily) -> u8 {
    match f {
        KeywordFamily::Convoke => atom::family::CONVOKE,
        KeywordFamily::Flashback => atom::family::FLASHBACK,
        KeywordFamily::Unearth => atom::family::UNEARTH,
        KeywordFamily::Morph => atom::family::MORPH,
        KeywordFamily::Suspend => atom::family::SUSPEND,
        KeywordFamily::HasX => atom::family::HAS_X,
        KeywordFamily::Adventure => atom::family::ADVENTURE,
        KeywordFamily::Kicker => atom::family::KICKER,
    }
}

/// The [`atom::fact`] number of the stored fact `f` asks for.
pub(super) const fn fact(f: &Filter) -> i16 {
    use atom::fact;
    match f {
        Filter::Designated(Designation::Monstrous) => fact::MONSTROUS,
        Filter::Designated(Designation::Renowned) => fact::RENOWNED,
        Filter::Designated(Designation::Suspected) => fact::SUSPECTED,
        Filter::Designated(Designation::Prepared) => fact::PREPARED,
        Filter::Designated(Designation::PaidOption) => fact::PAID_OPTION,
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

/// The refusal of "kicked" where the object may be a permanent. The kicker is read from the
/// face the object has, and a permanent that was cast with another option paid can be a copy
/// of a face with a kicker, or the reverse (CR 702.33d, 707.2). A spell has its own face.
pub const KICKED_SITE: &str = "engine:kicked permanent";

/// The refusal of a family atom at a site that does not fill it.
pub(super) const SITE: &str = "engine:keyword family site";
