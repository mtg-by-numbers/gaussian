//! One snapshot of the listed objects, for the `heuristic` baseline's combat
//! rules (CR 508, 509).
//!
//! Design: `docs/hld/00-overview.md` (module map row `gx-policy`).
//!
//! [`super::object`] reads the one object an action names
//! ([`SeatView::object_at`]), so a rule that reads one object per option pays
//! that read per option. [`Rows`] walks the list once, keyed by
//! [`Object::at`], and every lookup after that is an array read.
//! It is a plain array, so nothing allocates.

use gx_encode::SeatView;
use gx_encode::view::{Named, Object, Place};

use super::object;

/// The objects a snapshot covers. The battlefield is listed first (before the
/// stack, exile, command, the graveyards and the hand), so a board of up to
/// [`CAP`] permanents is covered whole; a larger battlefield is read from the
/// view by [`Rows::get`], but the blocker scan and the declared-power sum see
/// only the first [`CAP`] rows.
pub(super) const CAP: usize = 64;

/// The facts a combat rule reads, copied out of one [`Object`].
#[derive(Clone, Copy, Debug)]
pub(super) struct Row {
    /// Its zone.
    pub place: Place,
    /// Its controller, relative to the viewer.
    pub controller: u8,
    /// Its public status bits.
    pub status: u16,
    /// Its marked damage.
    pub damage: u16,
    /// Its card types after layer 4.
    pub types: u16,
    /// Its power after layer 7.
    pub power: i16,
    /// Its toughness after layer 7.
    pub toughness: i16,
}

impl Row {
    /// The row of `o`.
    fn of(o: &Object) -> Row {
        Row {
            place: o.place,
            controller: o.controller,
            status: o.status,
            damage: o.damage,
            types: o.types,
            power: o.power,
            toughness: o.toughness,
        }
    }
}

/// The first [`CAP`] listed objects, filled by one pass of
/// [`SeatView::objects`].
pub(super) struct Rows<'v, 'a> {
    v: &'v SeatView<'a>,
    rows: [Option<Row>; CAP],
}

impl<'v, 'a> Rows<'v, 'a> {
    /// One pass over the seat's objects.
    pub(super) fn new(v: &'v SeatView<'a>) -> Self {
        let mut rows = [None; CAP];
        for o in v.objects() {
            if let Some(cell) = rows.get_mut(usize::from(o.at)) {
                *cell = Some(Row::of(&o));
            }
        }
        Rows { v, rows }
    }

    /// The row at list position `at`: from the snapshot, else read from the
    /// view (an object past [`CAP`], or one the snapshot does not hold).
    pub(super) fn get(&self, at: u16) -> Option<Row> {
        self.rows
            .get(usize::from(at))
            .copied()
            .flatten()
            .or_else(|| object(self.v, Named::Object(at)).map(|o| Row::of(&o)))
    }

    /// The rows the snapshot holds, in list order.
    pub(super) fn iter(&self) -> impl Iterator<Item = Row> + '_ {
        self.rows.iter().flatten().copied()
    }
}
