//! `gx-prog::again`: an ability that makes another ability trigger an
//! additional time (CR 603.2d), or not at all (CR 603.2, 101.2), read by `gx-core::trigger::again`.

use crate::filter::Filter;
use crate::spell::On;

/// The event an extra trigger is limited to: the compiled trigger row's shape
/// (event, seat relation, object relation, filter), tested as a trigger row
/// is, with the permanent's controller as "you".
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Cause {
    /// The zone change (or other event) the cause names.
    pub on: On,
    /// The `spell::seat` relation the event's player must have.
    pub seat: u8,
    /// The `spell::this` relation the event's object must have.
    pub this: u8,
    /// What the event's object must also be.
    pub filter: Filter,
}

/// One "triggers an additional time" row (CR 603.2d).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Again {
    /// What the triggering ability's source must be, its controller included
    /// (read with this permanent's controller as "you").
    pub sources: Filter,
    /// The event the extra trigger needs; `None`: any trigger of those sources.
    pub cause: Option<Cause>,
    /// A test of the extra-trigger permanent itself ("as long as this is
    /// equipped"), read when the trigger is put on the stack; `None`: always.
    pub when: Option<Filter>,
    /// The id of the seat designation the permanent's controller must have, read then too
    /// ("as long as you have an enduring story", CR 611.3a, 702.195b); `None`: none.
    pub seat: Option<u8>,
    /// The word the permanent must have been given as it entered, read then too, for a row that word
    /// precedes (CR 607.2m, 614.12b); `None`: none.
    pub word: Option<u8>,
    /// The abilities do not trigger for that event (CR 603.2, 101.2) instead of once more.
    pub never: bool,
    /// Granted to the permanent this permanent is attached to (CR 603.2d, 613.1f): reads the
    /// attached permanent's controller as `you` and stops when it loses abilities, is face down, or
    /// is phased out.
    pub granted: bool,
}
