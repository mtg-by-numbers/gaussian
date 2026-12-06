//! #470: clearing a seat's commander pending-return bit (`Undesignate` of
//! `CMDR_RETURN`, CR 704.6d, 903.9a) and recording `SbaChecked` (CR 704.5b)
//! write bytes only `sba_cand` reads, so `chars`, `repl_index` and `trig_index`
//! stay fresh and only `sba_cand` goes stale.

gx_alloc::install!();

use gx_state::event::{Event, EventKind as K, designation, emit};
use gx_state::journal::NoJournal;
use gx_state::scratch::n4::Scratch;
use gx_state::store::n4::{Derived as Dv, Store as St};
use gx_view::ce::part::{Face, Part, Program, Static};
use gx_view::derive::{self, Buffer, ViewId};

struct Empty;

impl Program for Empty {
    fn face(&self, _card: u16, _face: u8) -> Face {
        Face::default()
    }
    fn statics(&self, _card: u16, _face: u8) -> &[Static] {
        &[]
    }
    fn part(&self, _routine: u16, _part: u8) -> Option<Part> {
        None
    }
}

const VIEWS: [ViewId; 4] = [
    ViewId::Chars,
    ViewId::ReplIndex,
    ViewId::TrigIndex,
    ViewId::SbaCand,
];

fn put(g: &mut St, d: &mut Dv, ev: &Event) {
    emit::<NoJournal, (), St>(g, d, &mut (), ev, &[]).expect("emit");
}

fn all_fresh(g: &St, d: &mut Dv, w: &mut Scratch) {
    for v in VIEWS {
        derive::pull(g, d, &Empty, w, v).expect("pull");
    }
    for v in VIEWS {
        assert!(derive::is_fresh(&d.parts().dr, v), "{v:?} fresh after pull");
    }
}

#[test]
fn the_sba_bookkeeping_rows_stale_only_sba_cand() {
    let (mut g, mut d, mut w) = (
        Box::new(St::EMPTY),
        Box::new(Dv::ZERO),
        Box::new(Scratch::ZERO),
    );
    // Seat 0 draws from an empty library: its drew-from-empty flag is set.
    put(&mut g, &mut d, &Event::draw(0, 0, 0));
    all_fresh(&g, &mut d, &mut w);
    let undo = Event::new(K::Undesignate, 0)
        .with_seat(0)
        .with_c(u32::from(designation::CMDR_RETURN) | 1 << 8);
    put(&mut g, &mut d, &undo);
    put(&mut g, &mut d, &Event::new(K::SbaChecked, 0).with_a(1));
    for v in [ViewId::Chars, ViewId::ReplIndex, ViewId::TrigIndex] {
        assert!(derive::is_fresh(&d.parts().dr, v), "{v:?} stays fresh");
    }
    assert!(!derive::is_fresh(&d.parts().dr, ViewId::SbaCand));
}
