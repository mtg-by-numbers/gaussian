//! The zone offset table behind [`SeatView::object_count`] and
//! [`SeatView::object_at`] is built on first read; this guards what it
//! answers. A board with objects in every listed zone (battlefield, stack,
//! exile, command, every graveyard, every hand) is read at every viewing
//! seat and compared with a reference loop over the zones in list order.

gx_alloc::install!();

use gx_encode::view::{Board, Place, SeatView};
use gx_state::event::{Event, emit};
use gx_state::journal::NoJournal;
use gx_state::store::n4;
use gx_state::zone::{self, Cause, Pos, pack_dest};

type St = n4::Store;
type Dv = n4::Derived;
const N: usize = n4::N;

/// Cards put in each zone: (zone, count). Card ids are `zone * 10 + index`.
fn zones() -> Vec<(u8, usize)> {
    let mut z = vec![
        (zone::battlefield(N), 3),
        (zone::stack(N), 1),
        (zone::exile(N), 2),
        (zone::command(N), 1),
    ];
    for s in 0..N {
        z.push((zone::graveyard(s), s + 1));
    }
    for s in 0..N {
        z.push((zone::hand(s), 2 + s % 2));
    }
    z
}

fn count_in(z: u8) -> usize {
    zones()
        .iter()
        .find(|&&(zz, _)| zz == z)
        .map_or(0, |&(_, c)| c)
}

fn card(z: u8, i: usize) -> u32 {
    100 + u32::from(z) * 10 + i as u32
}

fn board() -> (Box<St>, Box<Dv>) {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut slot = 0u32;
    for (z, n) in zones() {
        for i in 0..n {
            let owner = u32::from(z) % N as u32;
            let ev = Event::zone_move(0, slot, pack_dest(z, Pos::Bottom), Cause::Create)
                .with_b(card(z, i) | owner << 24);
            assert!(emit::<NoJournal, (), St>(&mut g, &mut d, &mut (), &ev, &[]).is_ok());
            slot += 1;
        }
    }
    (g, d)
}

/// The listed zones for `seat` in list order: place, relative seat, zone.
fn listed(seat: u8) -> Vec<(Place, Option<u8>, u8)> {
    let mut l = vec![
        (Place::Battlefield, None, zone::battlefield(N)),
        (Place::Stack, None, zone::stack(N)),
        (Place::Exile, None, zone::exile(N)),
        (Place::Command, None, zone::command(N)),
    ];
    for r in 0..N as u8 {
        let abs = (usize::from(seat) + usize::from(r)) % N;
        l.push((Place::Graveyard, Some(r), zone::graveyard(abs)));
    }
    l.push((Place::Hand, Some(0), zone::hand(usize::from(seat))));
    l
}

#[test]
fn every_position_matches_a_reference_loop_over_the_zones() {
    let (mut g, _d) = board();
    for seat in 0..N as u8 {
        let v = SeatView::new(Board::new(&mut *g, None), seat);
        let mut want = Vec::new();
        for (place, zs, z) in listed(seat) {
            for i in 0..count_in(z) {
                want.push((place, zs, card(z, i)));
            }
        }
        assert_eq!(v.object_count(), want.len(), "seat {seat} count");
        let objs: Vec<_> = v.objects().collect();
        assert_eq!(objs.len(), want.len(), "seat {seat} objects");
        for (at, (place, zs, c)) in want.iter().enumerate() {
            for o in [objs[at], v.object_at(at as u16).expect("listed")] {
                assert_eq!(o.at as usize, at, "seat {seat} position");
                assert_eq!(o.place, *place, "seat {seat} place at {at}");
                assert_eq!(o.zone_seat, *zs, "seat {seat} zone seat at {at}");
                if o.known {
                    assert_eq!(u32::from(o.card), *c & 0xffff, "seat {seat} card at {at}");
                }
            }
        }
        assert!(v.object_at(want.len() as u16).is_none());
    }
}
