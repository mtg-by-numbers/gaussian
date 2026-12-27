//! `gx-prog::filter::host_ref`: the object the ability's source is attached to,
//! or last was (CR 301.5, 303.4, 608.2h), as a filter reads it
//! ([`atom::HOST_REF`](super::atom::HOST_REF)): the object itself (value 0) and
//! a creature type it shares with the candidate (value 1; CR 205.3m); and the
//! object a trigger's event is about, as a creature type it shares with the
//! candidate (value 2; CR 603.2, 608.2h); and the source itself (value 4; CR 205.3m, 608.2h).

use super::{ALL_CREATURE_SUBTYPE, Candidate, FilterCx, ObjectSubtypes};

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
}

impl HostRef {
    /// No host.
    pub const EMPTY: Self = Self {
        obj: 0,
        creature_types: [0; super::OBJECT_SUBTYPE_CELLS],
        name: 0,
    };

    /// Whether atom `value` holds for candidate `c` (before the atom's own `EQ`/`NE`).
    pub(super) fn holds(&self, value: i16, c: &Candidate) -> bool {
        if self.obj == 0 {
            return false;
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
}

/// Whether atom `a` of a filter holds for `c` in `cx`.
pub(super) fn eval(value: i16, c: &Candidate, cx: &FilterCx) -> (i16, i16) {
    let of = match value {
        SHARES_EVENT_CREATURE_TYPE | SHARES_EVENT_NAME => &cx.event_ref,
        SHARES_SOURCE_CREATURE_TYPE => &cx.source_ref,
        _ => &cx.host,
    };
    (i16::from(of.holds(value, c)), 1)
}
