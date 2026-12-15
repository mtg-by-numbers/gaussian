//! Edge `ObservationMemory` (`BeliefPins`) and `Redeal::world_of_pinned`:
//! guaranteed opponent hand cards without duplication, clearing on leaving or
//! shuffle, library top/bottom pins, stale-pin fallback, derived consistency,
//! and zero allocation on the hot path.

gx_alloc::install!();

use gx_search::determinise::{BeliefPins, ObservationMemory, Redeal, world_seed};
use gx_search::seat::root::{Lists, SeatRoot};
use gx_state::event::{Event, emit};
use gx_state::journal::NoJournal;
use gx_state::scratch::n4::Scratch;
use gx_state::store::d06_layers::ChEntry;
use gx_state::store::n4::{Derived as Dv, Store as St};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Part, Program, Static};
use gx_view::chars;
use gx_view::derive::{self, Buffer, ViewId};

const IDX: [u8; 256] = zone::header_index(4);

struct Prog;
impl Program for Prog {
    fn face(&self, card: u16, _: u8) -> Face {
        Face { power: card as i16, toughness: 2, name: u32::from(card), ..Face::default() }
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] { &[] }
    fn part(&self, _: u16, _: u8) -> Option<Part> { None }
}

fn pull(g: &St, d: &mut Dv, w: &mut Scratch) {
    for v in [ViewId::TrigIndex, ViewId::ReplIndex, ViewId::SbaCand] {
        derive::pull(g, d, &Prog, w, v).unwrap();
    }
}

fn make_root(w: &mut Scratch) -> SeatRoot {
    let (mut g, mut d, mut slot) = (Box::new(St::EMPTY), Box::new(Dv::ZERO), 0u32);
    let mut put = |z: u8, owner: u8, card: u16| {
        let ev = Event::zone_move(0, slot, pack_dest(z, Pos::Bottom), Cause::Create)
            .with_b(u32::from(card) | u32::from(owner) << 24);
        emit::<NoJournal, (), St>(&mut g, &mut d, &mut (), &ev, &[]).unwrap();
        slot += 1;
    };
    for c in 1..=10u16 {
        put(if c <= 8 { zone::library(0) } else { zone::hand(0) }, 0, c);
    }
    let s1 = [42, 43, 43, 50, 51, 52, 53, 54, 55, 56, 57, 58, 59, 60, 61];
    for (i, c) in s1.into_iter().enumerate() {
        put(if i < 12 { zone::library(1) } else { zone::hand(1) }, 1, c);
    }
    pull(&g, &mut d, w);
    let mut sr = SeatRoot::new();
    sr.of((&g, &d), 0, Lists::Exact, &Prog, w).unwrap();
    sr
}

fn seg(g: &St, z: u8) -> &[u16] {
    zone::segment(&g.order, &g.zones, &IDX, z)
}

#[test]
fn pinned_opponent_hand_guaranteed_and_clears_on_leave_or_shuffle() {
    let (mut w, mut re) = (Box::new(Scratch::ZERO), Redeal::new());
    let sr = make_root(&mut w);
    let (mut wg, mut wd) = (Box::new(St::EMPTY), Box::new(Dv::ZERO));
    let want = [42, 43, 43, 50, 51, 52, 53, 54, 55, 56, 57, 58, 59, 60, 61];
    let cards = |g: &St, z: u8| -> Vec<u16> {
        seg(g, z).iter().map(|&s| g.slots[usize::from(s)].card).collect()
    };

    let mut pins: BeliefPins = ObservationMemory::new();
    pins.observe_hand_card(1, 42);
    pins.observe_hand_card(1, 43);
    let mut pos42 = [false; 3];
    for i in 0..32u32 {
        re.world_of_pinned(&sr, &mut wg, &mut wd, 0, world_seed(7, i), &pins).unwrap();
        let (hand, lib) = (cards(&wg, zone::hand(1)), cards(&wg, zone::library(1)));
        pos42[hand.iter().position(|&c| c == 42).expect("42 pinned")] = true;
        assert!(hand.contains(&43));
        let mut all = [hand, lib].concat();
        all.sort_unstable();
        assert_eq!(all, want);
    }
    assert!(pos42.iter().filter(|&&h| h).count() >= 2);

    pins.on_card_seen_leaving(1, 42);
    let mut freed = (0u32, 0u32);
    for i in 0..32u32 {
        re.world_of_pinned(&sr, &mut wg, &mut wd, 0, world_seed(19, i), &pins).unwrap();
        let hand = cards(&wg, zone::hand(1));
        assert!(hand.contains(&43));
        freed.0 += u32::from(!hand.contains(&42));
    }
    pins.on_shuffle(1);
    assert!(pins.is_empty());
    let (mut ug, mut ud) = (Box::new(St::EMPTY), Box::new(Dv::ZERO));
    for i in 0..32u32 {
        let ws = world_seed(31, i);
        re.world_of_pinned(&sr, &mut wg, &mut wd, 0, ws, &pins).unwrap();
        re.world_of(&sr, &mut ug, &mut ud, 0, ws).unwrap();
        assert_eq!(cards(&wg, zone::hand(1)), cards(&ug, zone::hand(1)));
        freed.1 += u32::from(!cards(&wg, zone::hand(1)).contains(&43));
    }
    assert!(freed.0 > 0 && freed.1 > 0);
}

#[test]
fn library_pins_stale_fallback_derived_and_zero_alloc() {
    let (mut w, mut re) = (Box::new(Scratch::ZERO), Redeal::new());
    let sr = make_root(&mut w);
    let (mut wg, mut wd, mut pins) = (Box::new(St::EMPTY), Box::new(Dv::ZERO), ObservationMemory::new());

    let armed = gx_alloc::check::arm();
    pins.observe_library_top(0, 0, 5);
    pins.observe_library_top(0, 1, 7);
    pins.observe_library_bottom(0, 0, 2);
    pins.observe_hand_card(1, 999);
    for _ in 0..4 {
        pins.observe_hand_card(1, 42);
    }
    for i in 0..16u32 {
        re.world_of_pinned(&sr, &mut wg, &mut wd, 0, world_seed(99, i), &pins).unwrap();
        let (l0, h1) = (seg(&wg, zone::library(0)), seg(&wg, zone::hand(1)));
        let c = |s: u16| wg.slots[usize::from(s)].card;
        assert_eq!((c(l0[0]), c(l0[1]), c(l0[l0.len() - 1])), (5, 7, 2));
        assert_eq!(h1.iter().filter(|&&s| c(s) == 42).count(), 1);
        assert_eq!(h1.iter().filter(|&&s| c(s) == 999).count(), 0);
    }
    pins.on_library_draw(0);
    re.world_of_pinned(&sr, &mut wg, &mut wd, 0, world_seed(99, 17), &pins).unwrap();
    assert_eq!(wg.slots[usize::from(seg(&wg, zone::library(0))[0])].card, 7);
    pins.on_library_shuffle(0);
    assert!(pins.has_pins(1) && !pins.has_pins(0));
    assert_eq!(armed.disarm(), 0, "hot path must not allocate");

    pull(&wg, &mut wd, &mut w);
    let mut fresh = Box::new(Dv::ZERO);
    pull(&wg, &mut fresh, &mut w);
    let (va, vb) = (wd.view(), fresh.view());
    for s in 0..128 {
        let mut a = chars::get(&va, s).unwrap_or(ChEntry::ZERO);
        let mut b = chars::get(&vb, s).unwrap_or(ChEntry::ZERO);
        (a.r#gen, a.changed, b.r#gen, b.changed) = (0, 0, 0, 0);
        assert_eq!(a, b);
    }
}
