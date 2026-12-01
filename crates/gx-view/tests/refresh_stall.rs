//! A stalled `sba_cand` refresh (09 "Failure modes", "Refresh"; REVIEW
//! F15; CR 704.5a, 704.5j): when the object refresh stops on a full legend
//! table (a capacity stall), the seat dirty bits it had gathered are still
//! set, so the next refresh re-tests the seat and still finds the loss. A
//! refresh that took them first would lose the 704.5a candidate for good.

gx_alloc::install!();

use gx_state::event::{EmitDerived, Event, emit, facet};
use gx_state::journal::NoJournal;
use gx_state::store::n4;
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Part, Program, Static};
use gx_view::derive::{DeriveError, ViewId};
use gx_view::sba_cand::{self, SeatCheck, obj};
use std::sync::Mutex;

type St = n4::Store;
type Dv = n4::Derived;
const N: usize = n4::N;

static SCRATCH: Mutex<gx_state::scratch::n4::Scratch> =
    Mutex::new(gx_state::scratch::n4::Scratch::ZERO);

/// Card `c` is a legendary 2/2 creature named `c`.
struct Legends;

impl Program for Legends {
    fn face(&self, card: u16, _: u8) -> Face {
        Face {
            types: 1 << 3,
            supertypes: 1 << 1,
            power: 2,
            toughness: 2,
            name: u32::from(card),
            ..Face::default()
        }
    }
    fn subtype_types(&self, _: u16) -> u16 {
        0
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }
    fn part(&self, _: u16, _: u8) -> Option<Part> {
        None
    }
}

fn em(g: &mut St, d: &mut Dv, ev: Event) {
    emit::<NoJournal, (), St>(g, d, &mut (), &ev, &[]).unwrap();
}

/// A legendary creature named `card` on the battlefield under seat 0.
fn legend(g: &mut St, d: &mut Dv, slot: u32, card: u16) {
    let to = pack_dest(zone::battlefield(N), Pos::Bottom);
    em(
        g,
        d,
        Event::zone_move(0, slot, to, Cause::Create).with_b(u32::from(card)),
    );
}

fn pull(g: &St, d: &mut Dv) -> Result<u32, DeriveError> {
    let mut x = SCRATCH.lock().unwrap_or_else(|e| e.into_inner());
    sba_cand::pull(g, d, &Legends, &mut *x).map(|c| c.summary())
}

/// A table of 80 legend groups holds 80 names under one controller; the 81st
/// distinct name stalls the refresh with `Capacity`. The seat that lost
/// meanwhile (life 0, CR 704.5a) keeps its dirty `LIFE` bit through the
/// stall, and once a legend leaves, the next refresh lists the seat, and
/// the legend rule's pair (704.5j) too.
#[test]
fn a_stalled_refresh_leaves_the_seat_dirty_bits() {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    for s in 0..N {
        em(&mut g, &mut d, Event::gain_life(0, s as u8, 20, 0));
    }
    assert_eq!(pull(&g, &mut d), Ok(0), "nothing to do yet");
    let cap = n4::S / 8;
    // `cap` distinct names, and the first once more: a legend-rule pair.
    for k in 0..cap {
        legend(&mut g, &mut d, k as u32, 1 + k as u16);
    }
    legend(&mut g, &mut d, cap as u32, 1);
    // One name too many for the table.
    legend(&mut g, &mut d, cap as u32 + 1, cap as u16 + 1);
    em(&mut g, &mut d, Event::lose_life(0, 2, 20, 0));
    assert_ne!(d.regions().dirty_seat(2) & facet::LIFE, 0);
    let armed = gx_alloc::check::arm();
    let r = pull(&g, &mut d);
    assert_eq!(armed.disarm(), 0);
    assert_eq!(r, Err(DeriveError::Capacity(ViewId::SbaCand)), "a stall");
    assert_ne!(
        d.regions().dirty_seat(2) & facet::LIFE,
        0,
        "the stalled refresh left the seat's dirty bits (F15)"
    );
    // The overflowing legend leaves: the table fits again.
    let gone = pack_dest(zone::graveyard(0), Pos::Top);
    let extra = g.zone_slots(zone::battlefield(N)).len() as u32 - 1;
    let slot = g.zone_slots(zone::battlefield(N))[extra as usize];
    let o = g.obj(slot).unwrap().to_u32();
    em(&mut g, &mut d, Event::zone_move(0, o, gone, Cause::Destroy));
    let armed = gx_alloc::check::arm();
    let r = pull(&g, &mut d);
    assert_eq!(armed.disarm(), 0);
    let summary = r.expect("fits again");
    assert_ne!(summary & SeatCheck::Life.summary_bit(), 0, "704.5a found");
    let mut x = SCRATCH.lock().unwrap_or_else(|e| e.into_inner());
    let c = sba_cand::pull(&*g, &mut *d, &Legends, &mut *x).unwrap();
    assert_eq!(c.seats(SeatCheck::Life), 1 << 2);
    let pair: u32 = c.slots(obj::LEGEND).iter().map(|b| b.count_ones()).sum();
    assert_eq!(pair, 2, "704.5j: both legends named alike");
}
