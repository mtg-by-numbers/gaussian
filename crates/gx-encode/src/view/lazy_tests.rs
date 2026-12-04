//! The zone offset table is built on first read, not by [`SeatView::new`].

use gx_state::store::n4;

use super::{Board, SeatView};

type St = n4::Store;

impl SeatView<'_> {
    fn offs_built(&self) -> bool {
        self.offs.get().is_some()
    }
}

#[test]
fn a_view_never_read_builds_no_offset_table() {
    let mut g = Box::new(St::EMPTY);
    {
        let v = SeatView::new(Board::new(&mut *g, None), 0);
        assert!(!v.offs_built());
    }
    let v = SeatView::new(Board::new(&mut *g, None), 1);
    assert!(!v.offs_built());
    assert_eq!(v.object_count(), 0);
    assert!(v.offs_built());
}
