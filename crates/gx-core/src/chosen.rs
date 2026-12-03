//! `gx-core::chosen`: the creature type or colour an entering permanent's
//! controller chose for it (CR 614.1c, 614.12, 607.2, 205.3m, 105.1).
//!
//! "As this enters, choose a creature type" is a replacement effect that
//! applies before the permanent enters (614.1c, 614.12), so the choice
//! exists from the moment it is on the battlefield; the abilities that read
//! "the chosen type" are linked to it (607.2). The choice is posed while the
//! move is proposed (`crate::act::entering`, `crate::control::replace`'s
//! entry stage) and written as one links-pool row naming the object the move
//! makes, beside the exert mark (`crate::control::combat::require::EXERT_LINK`):
//! link [`CHOSEN_TYPE_LINK`] holding the subtype id, or [`CHOSEN_COLOUR_LINK`]
//! holding the colour index (`colour::WHITE` to `colour::GREEN`).
//!
//! The row names the object, so it goes with it: a new object is a new
//! permanent with no choice (CR 400.7), and the links sweep frees the row
//! when the object leaves. The reserved ids are ARCH1-b's; after M1 the
//! chosen colour moves to the facts word (D-ARCH1) while the chosen type
//! stays a link (16 bits).
//!
//! Cost: [`chosen_type`] and [`chosen_colour`] return `None` in O(1) when no
//! link row is live, else one pass over the live rows.

use gx_state::event::EmitStore;
use gx_state::store::ObjRef;
use gx_state::store::d05_cast_resolve::LinkedAbilityRecord;

/// `LinkSet` link id on an entering permanent holding its chosen creature
/// type (a subtype id; CR 614.1c, 205.3m).
pub const CHOSEN_TYPE_LINK: u16 = 0x7F46;

/// `LinkSet` link id on an entering permanent holding its chosen colour (an
/// index W U B R G; CR 614.1c, 105.1).
pub const CHOSEN_COLOUR_LINK: u16 = 0x7F47;

/// The value a staged mark row holds until the controller answers: no stage
/// after the answer reads it, and no subtype id or colour is past
/// [`MARK_NONE`].
pub const MARK_PENDING: u16 = 0xFFFF;

/// A value past every subtype id and colour: the mark of a choice that was
/// never made (its controller left the game, CR 800.4a), which
/// [`chosen_type`] and [`chosen_colour`] read as no choice.
pub const MARK_NONE: u16 = 0xFFFE;

/// The five colours, in the order a colour choice lists them (CR 105.1).
pub mod colour {
    /// White (CR 105.1).
    pub const WHITE: u8 = 0;
    /// Blue.
    pub const BLUE: u8 = 1;
    /// Black.
    pub const BLACK: u8 = 2;
    /// Red.
    pub const RED: u8 = 3;
    /// Green.
    pub const GREEN: u8 = 4;
    /// How many colours a colour choice offers.
    pub const COUNT: u8 = 5;

    /// The colour word of index `i` (`W U B R G`), for a report.
    pub const fn word(i: u8) -> Option<char> {
        Some(match i {
            WHITE => 'W',
            BLUE => 'U',
            BLACK => 'B',
            RED => 'R',
            GREEN => 'G',
            _ => return None,
        })
    }

    /// The colour index of the word `w` (`W U B R G`).
    pub fn index(w: &str) -> Option<u8> {
        Some(match w {
            "W" => WHITE,
            "U" => BLUE,
            "B" => BLACK,
            "R" => RED,
            "G" => GREEN,
            _ => return None,
        })
    }
}

/// The object in `slot` (`usize`) is an `ObjRef` of its slot and current
/// incarnation (CR 400.7: the mark of the object that is there now).
fn obj_of<G: EmitStore + ?Sized>(g: &mut G, slot: usize) -> Option<u32> {
    let r = g.regions();
    r.slots.get(slot).map(|s| {
        ObjRef {
            slot: slot as u16,
            incarnation: s.incarnation,
        }
        .to_u32()
    })
}

/// The value of the live link row of `obj` with `link`, if it has one.
fn mark<G: EmitStore + ?Sized>(g: &mut G, obj: u32, link: u16) -> Option<u16> {
    let r = g.regions();
    if crate::control::step::none_used(r.links_free, r.links.len()) {
        return None;
    }
    r.links.iter().enumerate().find_map(|(i, rec)| {
        let free = r
            .links_free
            .get(i / 32)
            .is_some_and(|w| w & (1 << (i % 32)) != 0);
        (!free && rec.owner == obj && rec.link == link).then_some(rec.value)
    })
}

/// The creature type the permanent in `slot` had chosen as it entered
/// (a subtype id; CR 614.1c, 614.12, 205.3m), or `None` when it chose none.
pub fn chosen_type<G: EmitStore + ?Sized>(g: &mut G, slot: usize) -> Option<u16> {
    let obj = obj_of(g, slot)?;
    mark(g, obj, CHOSEN_TYPE_LINK).filter(|&v| v < MARK_NONE && v != 0)
}

/// The colour the permanent in `slot` had chosen as it entered (a
/// [`colour`] index; CR 614.1c, 614.12, 105.1), or `None` when it chose none.
pub fn chosen_colour<G: EmitStore + ?Sized>(g: &mut G, slot: usize) -> Option<u8> {
    let obj = obj_of(g, slot)?;
    mark(g, obj, CHOSEN_COLOUR_LINK)
        .filter(|&v| v < MARK_NONE)
        .and_then(|v| u8::try_from(v).ok())
        .filter(|&v| v < colour::COUNT)
}

/// Whether live link record `rec` is a mark of ours (CR 614.1c).
pub const fn is_mark_record(rec: &LinkedAbilityRecord) -> bool {
    rec.link == CHOSEN_TYPE_LINK || rec.link == CHOSEN_COLOUR_LINK
}
