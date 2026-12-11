//! CR 702.178a-b, 702.179a, 702.179e: `static_cond::MAX_SPEED` (battlefield +
//! graveyard) and `obj::START_ENGINES` SBA candidate incremental updates.

gx_alloc::install!();

use gx_compile::layout::types::CREATURE;
use gx_state::event::{Event, EventKind as K, designation, emit};
use gx_state::journal::NoJournal;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4::{Derived as Dv, N, Store as St}};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Filter, Op, Part, Program, Rel, Static, layer, static_cond, zone_bit};
use gx_view::{chars, derive::Buffer, sba_cand::{self, obj}};

const R_STAT: [Static; 2] = [Static { routine: 1, parts: 0, zones: 0 }, Static { routine: 2, parts: 1, zones: 0 }];
const Y_STAT: [Static; 1] = [Static { routine: 3, parts: 1, zones: zone_bit::GRAVEYARD }];

struct Prog;
impl Program for Prog {
    fn face(&self, c: u16, _: u8) -> Face {
        Face { types: CREATURE, power: 2, toughness: 2, name: u32::from(c), ..Face::default() }
    }
    fn statics(&self, c: u16, _: u8) -> &[Static] {
        match c { 1 => &R_STAT, 2 => &Y_STAT, _ => &[] }
    }
    fn part(&self, r: u16, i: u8) -> Option<Part> {
        let f0 = Filter::default();
        let mk = |p, filter| Part { ext: 0, layer: layer::L7C, op: Op::ModPt, arg: 0, p, t: p, from_regs: false, cda: false, filter };
        match (r, i) {
            (2, 0) => Some(mk(2, Filter { self_only: true, ..f0 })),
            (3, 0) => Some(mk(1, Filter { types_any: CREATURE, ctl: Rel::You, ..f0 })),
            _ => None,
        }
    }
    fn has_static_conds(&self) -> bool { true }
    fn has_dynamic_static_conds(&self) -> bool { true }
    fn static_cond(&self, c: u16, _: u8, i: u8) -> u8 {
        match (c, i) {
            (1, 0) => static_cond::START_YOUR_ENGINES,
            (1, 1) | (2, 0) => static_cond::MAX_SPEED,
            _ => static_cond::NONE,
        }
    }
}

#[test]
fn max_speed_static_and_start_engines_sba_candidates() {
    let (mut g, mut d, mut w) = (Box::new(St::EMPTY), Box::new(Dv::ZERO), Box::new(Scratch::ZERO));
    g.header.seat_fields[0] = 2;
    let em = |g: &mut St, d: &mut Dv, ev: Event| emit::<NoJournal, (), St>(g, d, &mut (), &ev, &[]).unwrap();
    em(&mut g, &mut d, Event::zone_move(0, 0, pack_dest(zone::battlefield(N), Pos::Top), Cause::Create).with_b(1));
    em(&mut g, &mut d, Event::zone_move(0, 1, pack_dest(zone::graveyard(0), Pos::Top), Cause::Create).with_b(2));
    let pull = |g: &St, d: &mut Dv, w: &mut Scratch| -> (bool, (i16, i16)) {
        let on = sba_cand::pull(g, d, &Prog, w).unwrap().summary() & (1 << obj::START_ENGINES) != 0;
        let ch = chars::get(&d.view(), 0).unwrap();
        (on, (ch.power, ch.toughness))
    };
    let spd = |v: u8| Event::new(K::Designate, 0).with_seat(0).with_c(u32::from(designation::SPEED) | (u32::from(v) << 8));

    assert_eq!(pull(&g, &mut d, &mut w), (true, (2, 2)));
    em(&mut g, &mut d, spd(1));
    assert_eq!(pull(&g, &mut d, &mut w), (false, (2, 2)));
    em(&mut g, &mut d, spd(4));
    assert_eq!(pull(&g, &mut d, &mut w), (false, (5, 5)));
    em(&mut g, &mut d, Event::new(K::Undesignate, 0).with_seat(0).with_c(u32::from(designation::SPEED)));
    assert_eq!(pull(&g, &mut d, &mut w), (true, (2, 2)));
    let o = ObjRef { slot: 0, incarnation: g.slots[0].incarnation }.to_u32();
    em(&mut g, &mut d, Event::new(K::PhaseOut, 0).with_a(o));
    assert_eq!(pull(&g, &mut d, &mut w), (false, (2, 2)));
}
