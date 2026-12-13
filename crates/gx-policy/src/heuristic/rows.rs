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

/// The objects a snapshot caches inline. The battlefield is listed first
/// (before the stack, exile, command, the graveyards and the hand), so a board
/// of up to [`CAP`] permanents is served wholly from the array; a larger
/// battlefield falls back to the view in [`Rows::get`] and [`Rows::iter`] so
/// neither the blocker scan nor the declared-power sum drops a permanent.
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
    /// A rule makes it assign combat damage by its toughness (CR 510.1c).
    pub by_toughness: bool,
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
            by_toughness: o.by_toughness,
        }
    }
}

/// The first [`CAP`] listed objects, filled by one pass of
/// [`SeatView::objects`], plus an overflow flag when any battlefield permanent
/// sits at `at >= CAP`.
pub(super) struct Rows<'v, 'a> {
    v: &'v SeatView<'a>,
    rows: [Option<Row>; CAP],
    overflow: bool,
}

impl<'v, 'a> Rows<'v, 'a> {
    /// One pass over the seat's objects.
    pub(super) fn new(v: &'v SeatView<'a>) -> Self {
        let mut rows = [None; CAP];
        let mut overflow = false;
        for o in v.objects() {
            if let Some(cell) = rows.get_mut(usize::from(o.at)) {
                *cell = Some(Row::of(&o));
            } else if o.place == Place::Battlefield {
                overflow = true;
            }
        }
        Rows { v, rows, overflow }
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

    /// The rows the snapshot holds, followed by any overflow battlefield rows
    /// at `at >= CAP`, in list order.
    pub(super) fn iter(&self) -> impl Iterator<Item = Row> + '_ {
        let tail = self.overflow.then(|| {
            self.v
                .objects()
                .filter(|o| o.place == Place::Battlefield && usize::from(o.at) >= CAP)
                .map(|o| Row::of(&o))
        });
        self.rows
            .iter()
            .flatten()
            .copied()
            .chain(tail.into_iter().flatten())
    }
}
