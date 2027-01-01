//! `gx-prog::filter::host_ref`: the object the ability's source is attached to,
//! or last was (CR 301.5, 303.4, 608.2h), as a filter reads it
//! ([`atom::HOST_REF`](super::atom::HOST_REF)): the object itself (value 0) and
//! a creature type it shares with the candidate (value 1; CR 205.3m); and the
//! object a trigger's event is about, as a creature type it shares with the
//! candidate (value 2; CR 603.2, 608.2h); and the source itself (value 4; CR 205.3m, 608.2h).
//! From [`SHARES`] on a value is a property ([`share`]) times a reference ([`of`]): the candidate
//! has that property in common with that object.

use super::{ALL_CREATURE_SUBTYPE, Candidate, FilterCx, ObjectSubtypes, atom, sig};

/// [`atom::HOST_REF`](super::atom::HOST_REF) value: the candidate is the host.
pub const IS_HOST: i16 = 0;
/// [`atom::HOST_REF`](super::atom::HOST_REF) value: the candidate shares a creature type with the host.
pub const SHARES_CREATURE_TYPE: i16 = 1;

/// [`atom::HOST_REF`](super::atom::HOST_REF) value: the candidate shares a creature type with the
/// object the triggering event is about ([`FilterCx::event_ref`]).
pub const SHARES_EVENT_CREATURE_TYPE: i16 = 2;
/// [`atom::HOST_REF`](super::atom::HOST_REF) value: the candidate is attached to the host (CR 303.4, 301.5).
pub const ATTACHED_TO_HOST: i16 = 3;

/// [`atom::HOST_REF`](super::atom::HOST_REF) value: the candidate shares a creature type with the
/// ability's source, now or as it last existed ([`FilterCx::source_ref`]; CR 205.3m, 608.2h).
pub const SHARES_SOURCE_CREATURE_TYPE: i16 = 4;

/// [`atom::HOST_REF`](super::atom::HOST_REF) value: the candidate has the same name as the
/// object the triggering event is about ([`FilterCx::event_ref`]; CR 201.2a, 603.2, 608.2h).
pub const SHARES_EVENT_NAME: i16 = 5;

/// [`atom::HOST_REF`](super::atom::HOST_REF) value: the candidate shares a property with some object
/// of the filter's set ([`operand::kind::SET`](super::operand::kind::SET); CR 109.3, 201.2a), as
/// the site that fills [`Candidate::worn`] found.
pub const SHARES_SET: i16 = 6;

/// The first [`atom::HOST_REF`](super::atom::HOST_REF) value made by [`shares`]; 7 to 63 are unused.
pub const SHARES: i16 = 64;

/// What two objects have in common ([`shares`]).
pub mod share {
    /// A colour (CR 105.2).
    pub const COLOUR: u8 = 0;
    /// A card type (CR 205.2a).
    pub const CARD_TYPE: u8 = 1;
    /// A name (CR 201.2a).
    pub const NAME: u8 = 2;
    /// A creature type (CR 205.3m).
    pub const CREATURE_TYPE: u8 = 3;
    /// A land type (CR 205.3i); of a set alone.
    pub const LAND_TYPE: u8 = 4;
    /// A permanent type (CR 110.4).
    pub const PERMANENT_TYPE: u8 = 5;
    /// Is the very same object (CR 400.7, 608.2c).
    pub const IDENTITY: u8 = 6;
}

/// The object a value of [`shares`] compares with, as [`FilterCx::event_ref`] holds it.
pub mod of {
    /// The object the triggering event is about (CR 603.2, 608.2h).
    pub const EVENT: u8 = 0;
    /// The ability's own source, now or as it last existed (CR 105.2, 608.2h).
    pub const SOURCE: u8 = 1;
    /// The object routine register `of - REGISTER` holds (CR 608.2c).
    pub const REGISTER: u8 = 8;
}

/// The value "shares `property` with the object `of`".
/// Compiled for a routine's own instructions alone, whose filters are tested as they run: no layer or
/// index keeps a set by one.
#[must_use]
pub const fn shares(property: u8, of: u8) -> i16 {
    SHARES + property as i16 + of as i16 * 8
}

/// The property and the object of a value of [`shares`], `None` for any other value.
#[must_use]
pub const fn shared(value: i16) -> Option<(u8, u8)> {
    if value < SHARES {
        return None;
    }
    let v = (value - SHARES) as u16;
    Some(((v & 7) as u8, (v >> 3) as u8))
}

/// Whether two objects with creature types `a` and `b` have one in common (CR 205.3m).
#[must_use]
pub fn share_type(a: &ObjectSubtypes, b: &ObjectSubtypes) -> bool {
    let any = |s: &ObjectSubtypes| s.iter().any(|&id| id != 0);
    let all = |s: &ObjectSubtypes| s.contains(&ALL_CREATURE_SUBTYPE);
    // CR 702.73a: an object with every creature type shares one with any object that has a
    // creature type.
    (all(a) && any(b)) || (all(b) && any(a)) || a.iter().any(|&id| id != 0 && b.contains(&id))
}

/// The host as the context holds it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct HostRef {
    /// The host as an object reference (`ObjRef::to_u32`), 0 for none.
    pub obj: u32,
    /// Its creature type ids, empty cells 0, and [`ALL_CREATURE_SUBTYPE`] when it has
    /// every creature type (CR 702.73a). Non-creature subtypes are left out.
    pub creature_types: ObjectSubtypes,
    /// Its name id, 0 for none ([`SHARES_EVENT_NAME`]).
    pub name: u32,
    /// Its low signature word, 0 for none: its colours and card types ([`shares`]).
    pub sig: u32,
}

impl HostRef {
    /// No host.
    pub const EMPTY: Self = Self {
        obj: 0,
        creature_types: [0; super::OBJECT_SUBTYPE_CELLS],
        name: 0,
        sig: 0,
    };

    /// Whether atom `value` holds for candidate `c` (before the atom's own `EQ`/`NE`).
    pub(super) fn holds(&self, value: i16, c: &Candidate) -> bool {
        if self.obj == 0 {
            return false;
        }
        if let Some((property, _)) = shared(value) {
            return self.has_in_common(property, c);
        }
        match value {
            IS_HOST => c.obj == self.obj,
            SHARES_EVENT_NAME => crate::table::name::shares(c.name, self.name),
            ATTACHED_TO_HOST => c.attached_to == self.obj,
            SHARES_CREATURE_TYPE | SHARES_EVENT_CREATURE_TYPE | SHARES_SOURCE_CREATURE_TYPE => {
                share_type(&c.subtypes, &self.creature_types)
            }
            _ => false,
        }
    }

    /// Whether candidate `c` has `property` ([`share`]) in common with the object.
    fn has_in_common(&self, property: u8, c: &Candidate) -> bool {
        let masks =
            |shift: u32, bits: u32| (c.sig >> shift) as u32 & (self.sig >> shift) & bits != 0;
        match property {
            share::COLOUR => masks(sig::COLOURS, atom::SHARED_COLOURS),
            share::CARD_TYPE => masks(sig::TYPES, atom::SHARED_TYPES),
            share::PERMANENT_TYPE => masks(sig::TYPES, atom::PERMANENT_TYPES),
            share::NAME => crate::table::name::shares(c.name, self.name),
            share::CREATURE_TYPE => share_type(&c.subtypes, &self.creature_types),
            share::IDENTITY => c.obj == self.obj,
            _ => false,
        }
    }
}

/// Whether atom `a` of a filter holds for `c` in `cx`.
pub(super) fn eval(value: i16, c: &Candidate, cx: &FilterCx) -> (i16, i16) {
    let of = match value {
        SHARES_EVENT_CREATURE_TYPE | SHARES_EVENT_NAME => &cx.event_ref,
        SHARES_SOURCE_CREATURE_TYPE => &cx.source_ref,
        SHARES_SET => return (i16::from(c.worn & atom::worn::SHARES_SET != 0), 1),
        v if shared(v).is_some_and(|(_, o)| o == of::SOURCE) => &cx.source_ref,
        v if shared(v).is_some() => &cx.event_ref,
        _ => &cx.host,
    };
    (i16::from(of.holds(value, c)), 1)
}
