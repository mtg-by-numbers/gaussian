//! Pile base-characteristics lookup in `gx-view::chars` (CR 713.5c, 713.8).

gx_alloc::install!();

use gx_state::event::emit::pile::pack_comp;
use gx_state::event::emit::{LAYER_L1A, RECORD_WORDS, copy_val, dur, face_change, record_to_words};
use gx_state::event::{Event, EventKind as K, emit};
use gx_state::journal::NoJournal;
use gx_state::store::{
    ObjRef,
    d06_layers::{CeRecord, ChEntry},
    n4,
};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Filter, Op, Part, Program, layer};
use gx_view::chars::{self, kw};
use gx_view::derive::Buffer;

type St = n4::Store;
type Dv = n4::Derived;
type Sc = gx_state::scratch::n4::Scratch;

struct MeldProg;

impl Program for MeldProg {
    fn face(&self, card: u16, face: u8) -> Face {
        let mut f = Face::default();
        match (card, face) {
            (1, 0) => (f.types, f.power, f.toughness, f.name, f.mana_value) = (8, 2, 2, 101, 3),
            (2, 0) => (f.types, f.name, f.mana_value) = (1, 102, 2),
            (3, 0) => {
                (f.types, f.supertypes, f.keywords) = (8, 1, kw::FLYING | kw::LIFELINK);
                (f.power, f.toughness, f.name) = (9, 10, 103);
            }
            _ => {}
        }
        f
    }
    fn subtypes(&self, card: u16, face: u8) -> gx_prog::filter::Subtypes {
        if (card, face) == (3, 0) {
            [2, 3, 0, 0]
        } else {
            [0; 4]
        }
    }
    fn part(&self, rt: u16, part: u8) -> Option<Part> {
        let p = Part {
            ext: 0,
            layer: layer::L1A,
            op: Op::Copy,
            arg: 0,
            p: 0,
            t: 0,
            from_regs: false,
            cda: false,
            filter: Filter::SELF,
        };
        (rt == 10 && part == 0).then_some(p)
    }
}

fn em(g: &mut St, d: &mut Dv, ev: Event, p: &[u16]) -> ObjRef {
    emit::<NoJournal, (), St>(g, d, &mut (), &ev, p).unwrap()
}
fn pull(g: &St, d: &mut Dv, sc: &mut Sc, si: u16) -> ChEntry {
    chars::pull(g, d, &MeldProg, sc).unwrap();
    chars::get(&d.view(), usize::from(si)).unwrap()
}

#[test]
fn melded_permanent_chars_copy_and_departure() {
    let (mut g, mut d, mut sc) = (Box::new(St::EMPTY), Box::new(Dv::ZERO), Box::new(Sc::ZERO));
    g.header.seat_fields[0] = 2;
    let dst = pack_dest(zone::battlefield(n4::N), Pos::Bottom);
    let e = Event::zone_move(0, 0, dst, Cause::Create).with_b(1);
    let a = em(&mut g, &mut d, e, &[]);
    let e0 = pull(&g, &mut d, &mut sc, a.slot);
    assert!((e0.name, e0.power, e0.toughness, e0.mana_value) == (101, 2, 2, 3));
    let m = Event::new(K::SetFace, 1).with_a(a.to_u32()).with_c(3);
    let m = m
        .with_b(pack_comp(2, 0, 0, 0))
        .with_cause(face_change::MELD);
    em(&mut g, &mut d, m, &[]);
    let emeld = pull(&g, &mut d, &mut sc, a.slot);
    assert!((emeld.name, emeld.power, emeld.toughness, emeld.mana_value) == (103, 9, 10, 5));
    assert_eq!(chars::keywords(&emeld), kw::FLYING | kw::LIFELINK);
    assert_eq!(chars::subtypes(&MeldProg, &emeld)[..2], [2, 3]);
    // CR 713.5c: copy of melded permanent has combined back face and MV 0.
    let e = Event::zone_move(2, 1, dst, Cause::Create).with_b(1);
    let cl = em(&mut g, &mut d, e, &[]);
    let mut rec = CeRecord::ZERO;
    (rec.src, rec.scope, rec.routine, rec.layer) = (cl.to_u32(), cl.to_u32(), 10, LAYER_L1A);
    (rec.dur_kind, rec.regs) = (dur::END_OF_TURN, copy_val::to_regs(emeld.copy));
    let mut words = [0u16; RECORD_WORDS];
    assert!(record_to_words(&rec, &mut words));
    em(&mut g, &mut d, Event::new(K::CeAdd, 2), &words);
    let ec = pull(&g, &mut d, &mut sc, cl.slot);
    assert!((ec.name, ec.power, ec.toughness, ec.mana_value) == (103, 9, 10, 0));
    // CR 713.8 & 713.5a: leaving battlefield restores both front faces incrementally.
    let gy = zone::graveyard(0);
    let die = Event::zone_move(3, a.to_u32(), pack_dest(gy, Pos::Top), Cause::Destroy);
    em(&mut g, &mut d, die, &[]);
    let seg = zone::segment(&g.order, &g.zones, &n4::ZONE_HEADER_IDX, gy);
    let c0 = pull(&g, &mut d, &mut sc, seg[0]);
    let c1 = pull(&g, &mut d, &mut sc, seg[1]);
    assert!((seg.len(), c0.name, c0.mana_value, c1.name, c1.mana_value) == (2, 101, 3, 102, 2));
}
