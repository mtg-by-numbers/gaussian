//! The `ORDER` index of a pending trigger among its source's (`canon.rs`
//! grain rule 6; CR 603.3b, 603.2). Split out of `canon_decisions.rs` to keep
//! that file inside its line budget.

/// One pending trigger of a trigger order: its source's ref, its place among
/// the source's triggers and its event key ([`event_key`]).
pub(crate) type TrigRow = (u16, u8, u32);

/// An event key: the seat the event names plus one (0 for none) above the ref
/// of the object it names (0 for none), so keys sort seat first.
pub(crate) const fn event_key(seat_plus_one: u8, obj_ref: u16) -> u32 {
    ((seat_plus_one as u32) << 16) | obj_ref as u32
}

/// The `ORDER` index `x` of row `i`: how many rows of its source sort before
/// it by (place, event key, row).
pub(crate) fn order_index(rows: &[TrigRow], i: usize) -> u16 {
    let (r, place, subj) = rows[i];
    rows.iter()
        .enumerate()
        .filter(|&(j, x)| x.0 == r && (x.1, x.2, j) < (place, subj, i))
        .count() as u16
}

use gx_state::event::EmitStore;
use gx_state::store::ObjRef;
use gx_view::ce::part::Program;

impl<P: Program> crate::canon_adapter::CanonSession<'_, P> {
    /// Pending `row`'s event key: the seat its event names (`reserve` byte 0,
    /// seat plus one: the player, or the controller its object had) and the
    /// canonical ref of its `subject` object, 0 for either it lacks.
    pub(crate) fn pending_event_key(&mut self, row: u32) -> u32 {
        let (seat, subject) = {
            let r = EmitStore::regions(self.g);
            match r.pending.get(row as usize) {
                Some(p) => (p.reserve as u8, ObjRef::from_u32(p.subject)),
                None => return 0,
            }
        };
        event_key(seat, self.refs.ref_of_objref(self.g, subject).unwrap_or(0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two instances of one printed ability of one source (one per creature
    /// that died in one event) listed with the higher ref first: the lower
    /// ref is `x = 0`, whatever the list order. The same source's other
    /// ability (place 2) follows both, and another source counts from 0.
    #[test]
    fn instances_of_one_ability_index_by_event_object_ref() {
        let rows: [TrigRow; 4] = [(7, 1, 0x30), (7, 1, 0x20), (7, 2, 0x10), (9, 1, 0x40)];
        let x: Vec<u16> = (0..rows.len()).map(|i| order_index(&rows, i)).collect();
        assert_eq!(x, [1, 0, 2, 0]);
    }

    /// Equal event-object refs: the event (list) order breaks the tie.
    #[test]
    fn equal_event_object_refs_keep_list_order() {
        let rows: [TrigRow; 2] = [(7, 1, 0x20), (7, 1, 0x20)];
        assert_eq!(order_index(&rows, 0), 0);
        assert_eq!(order_index(&rows, 1), 1);
    }

    /// The seat the event names comes before the object's ref: seat 1's
    /// creature (ref 0x10) dying beside seat 0's (ref 0x90) is `x = 1`.
    #[test]
    fn instances_index_by_seat_before_object_ref() {
        let rows: [TrigRow; 2] = [(7, 1, event_key(2, 0x10)), (7, 1, event_key(1, 0x90))];
        assert_eq!(order_index(&rows, 0), 1);
        assert_eq!(order_index(&rows, 1), 0);
    }
}
