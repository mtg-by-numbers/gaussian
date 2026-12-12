//! A face-down permanent's public characteristics reach every seat's view
//! (CR 708.2, 708.5): an opponent reads the face-down 2/2 creature, as the
//! effects that apply to it modify it, and never its card or anything of its
//! hidden face; its controller still knows the card. A card face down in
//! exile (CR 406.3) has no public characteristics and stays unread.
//! Hand-built store and program, no card data.

gx_alloc::install!();

use gx_encode::encoder::Out;
use gx_encode::registry::Registry;
use gx_encode::view::{Board, Object, Place, SeatView};
use gx_state::event::{Event, EventKind as K, emit};
use gx_state::journal::NoJournal;
use gx_state::scratch::n4::Scratch;
use gx_state::store::n4;
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::{Face, Filter, Op, Part, Program, Static, face_down, layer, zone_bit};
use gx_view::chars::{self, kw};
use gx_view::derive::Buffer;
use gx_view::sba_cand::ty;
use gx_view::seat_view;

type St = n4::Store;
type Dv = n4::Derived;
const N: usize = n4::N;

/// The hidden card: a 5/4 red flier with mana value 6, a characteristic-
/// defining ability that makes it 9/9 and a static that gives it trample.
const MORPH: u16 = 7;
/// A face-up enchantment: creatures get +1/+1 (a public effect).
const ANTHEM: u16 = 8;
/// A card exiled face down (CR 406.3).
const EXILED: u16 = 9;

const RED: u8 = 1 << 3;
/// The colourless bit of `chars::colours` (CR 105.2c): no W U B R G bit.
const COLOURLESS: u8 = 1 << 5;
const MORPH_STATICS: [Static; 2] = [
    Static {
        routine: 200,
        parts: 1,
        zones: zone_bit::ALL,
    },
    Static {
        routine: 201,
        parts: 1,
        zones: 0,
    },
];
const ANTHEM_STATICS: [Static; 1] = [Static {
    routine: 202,
    parts: 1,
    zones: 0,
}];

const fn part(layer: u8, op: Op, arg: u64, pt: i16, filter: Filter) -> Part {
    Part {
        ext: 0,
        layer,
        op,
        arg,
        p: pt,
        t: pt,
        from_regs: false,
        cda: false,
        filter,
    }
}

struct Prog;

impl Program for Prog {
    fn face(&self, card: u16, _: u8) -> Face {
        match card {
            MORPH | EXILED => Face {
                types: ty::CREATURE,
                colours: RED,
                keywords: kw::FLYING,
                power: 5,
                toughness: 4,
                name: u32::from(card),
                mana_value: 6,
                ..Face::default()
            },
            _ => Face {
                types: ty::ENCHANTMENT,
                name: u32::from(card),
                mana_value: 3,
                ..Face::default()
            },
        }
    }
    fn statics(&self, card: u16, _: u8) -> &[Static] {
        match card {
            MORPH => &MORPH_STATICS,
            ANTHEM => &ANTHEM_STATICS,
            _ => &[],
        }
    }
    fn part(&self, routine: u16, i: u8) -> Option<Part> {
        let all = Filter {
            types_any: ty::CREATURE,
            ..Filter::default()
        };
        Some(match (routine, i) {
            (200, 0) => Part {
                cda: true,
                ..part(layer::L7A, Op::SetPt, 0, 9, Filter::SELF)
            },
            (201, 0) => part(layer::L6, Op::AddKeywords, kw::TRAMPLE, 0, Filter::SELF),
            (202, 0) => part(layer::L7C, Op::ModPt, 0, 1, all),
            _ => return None,
        })
    }
}

struct World {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
}

impl World {
    /// Seat 1's MORPH (slot 0) and ANTHEM (slot 1) on the battlefield, and
    /// seat 1's EXILED (slot 2) face down in exile, known to seat 1 only.
    fn new() -> Self {
        let mut w = World {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
        };
        let bf = zone::battlefield(N);
        for (slot, card, z) in [(0, MORPH, bf), (1, ANTHEM, bf), (2, EXILED, zone::exile(N))] {
            let ev = Event::zone_move(0, slot, pack_dest(z, Pos::Bottom), Cause::Create)
                .with_b(u32::from(card) | 1 << 24);
            w.em(ev);
        }
        let s = &mut w.g.slots[2];
        s.status |= status::FACE_DOWN;
        s.known = 1 << 1;
        w
    }
    fn em(&mut self, ev: Event) {
        emit::<NoJournal, (), St>(&mut self.g, &mut self.d, &mut (), &ev, &[]).expect("emit");
    }
    /// Turns MORPH face down with profile `profile` (CR 708.2a, 701.58a).
    fn turn_down(&mut self, profile: u8) {
        let o = self.g.obj(0).expect("live").to_u32();
        self.em(Event::new(K::TurnFaceDown, 0).with_a(o).with_cause(profile));
    }
    /// Every listed object of `seat`'s view, `chars` pulled current.
    fn objects(&mut self, seat: u8) -> Vec<Object> {
        *self.d = Dv::ZERO;
        chars::pull(&*self.g, &mut *self.d, &Prog, &mut *self.x).expect("chars");
        let v = SeatView::new(Board::new(&mut *self.g, Some(self.d.view())), seat);
        v.objects().collect()
    }
}

/// The view's characteristic fields of `o`.
fn stats(o: &Object) -> (u16, u64, u8, i16, i16, u8) {
    (
        o.types,
        o.keywords,
        o.colours,
        o.power,
        o.toughness,
        o.mana_value,
    )
}

/// The negative control: face up, every seat reads the whole card, its CDA
/// and its own static included (10/10 flying trample, red, mana value 6).
#[test]
fn a_face_up_permanent_shows_its_card_to_every_seat() {
    let mut w = World::new();
    for seat in [0u8, 1] {
        let o = w.objects(seat)[0];
        assert!(o.known && o.card == MORPH, "seat {seat}");
        assert_eq!(
            stats(&o),
            (ty::CREATURE, kw::FLYING | kw::TRAMPLE, RED, 10, 10, 6),
            "seat {seat} reads the face-up card"
        );
    }
}

/// CR 708.2a, 708.5: an opponent reads seat 1's face-down permanent as a
/// 2/2 colourless creature with no keyword or mana value, plus the anthem's
/// public +1/+1: 3/3. Its card stays unknown, and nothing of the hidden face
/// (flying, red, 5/4, mana value 6, the 9/9 CDA, the trample static) leaks.
/// Its controller knows the card and reads the same characteristics.
#[test]
fn a_face_down_permanent_shows_its_public_characteristics() {
    let mut w = World::new();
    w.turn_down(face_down::PLAIN);
    let public = (ty::CREATURE, 0, COLOURLESS, 3, 3, 0);
    for seat in [0u8, 2, 3] {
        let o = w.objects(seat)[0];
        assert_eq!(o.place, Place::Battlefield);
        assert!(!o.known, "seat {seat} does not know the face-down card");
        assert_eq!(o.card, seat_view::UNKNOWN_CARD, "seat {seat}");
        assert!(!o.commander);
        assert_ne!(o.status & status::FACE_DOWN, 0, "face down is public");
        assert_eq!(stats(&o), public, "seat {seat} reads the face-down 2/2");
    }
    let own = w.objects(1)[0];
    assert!(own.known, "the controller may look at it (CR 708.5)");
    assert_eq!(own.card, MORPH);
    assert_eq!(stats(&own), public, "what it is, face down");
}

/// CR 701.58a: a cloaked permanent's ward {2} is one of its listed
/// characteristics, so an opponent reads it.
#[test]
fn a_cloaked_permanent_shows_its_ward() {
    let mut w = World::new();
    w.turn_down(face_down::CLOAK);
    let o = w.objects(0)[0];
    assert!(!o.known);
    assert_eq!(o.card, seat_view::UNKNOWN_CARD);
    assert_eq!(stats(&o), (ty::CREATURE, kw::WARD, COLOURLESS, 3, 3, 0));
}

/// CR 406.3: a card face down in exile has no public characteristics; an
/// opponent reads nothing of it, while its owner, who may look, reads its
/// card.
#[test]
fn a_card_face_down_in_exile_stays_unread() {
    let mut w = World::new();
    let o = w.objects(0)[2];
    assert_eq!(o.place, Place::Exile);
    assert!(!o.known);
    assert_eq!(o.card, seat_view::UNKNOWN_CARD);
    assert_eq!(stats(&o), (0, 0, 0, 0, 0, 0));
    let own = w.objects(1)[2];
    assert!(own.known && own.card == EXILED);
}

/// The rows every registered seat encoder writes of `seat`'s view of `w`.
fn rows(w: &mut World, seat: u8) -> Vec<(&'static str, Vec<i32>, Vec<u16>)> {
    *w.d = Dv::ZERO;
    chars::pull(&*w.g, &mut *w.d, &Prog, &mut *w.x).expect("chars");
    let v = SeatView::new(Board::new(&mut *w.g, Some(w.d.view())), seat);
    let reg = Registry::builtin();
    let mut out = Vec::new();
    for e in reg.list() {
        let s = e.schema();
        let e = reg.resolve_seat(s.name, s.hash()).expect("a seat encoder");
        let (mut cells, mut rows) = (vec![0; s.cells()], vec![0; s.blocks.len()]);
        let mut o = Out {
            cells: &mut cells,
            rows: &mut rows,
        };
        e.encode(&v, &mut o).expect("encodes");
        out.push((s.name, cells, rows));
    }
    out
}

/// CR 406.3: a card of seat 1 exiled face down for seat 2 to look at and play
/// (the rows `IMPULSE_EXILE` stages). In two games that differ in that card
/// alone, every row of every encoder is equal at its owner's seat and at the two
/// others, and not at seat 2, which reads the card.
#[test]
fn a_card_one_seat_may_look_at_changes_no_other_seats_rows() {
    let game = |card: u16| {
        let mut w = World::new();
        let lib = pack_dest(zone::library(1), Pos::Top);
        w.em(Event::zone_move(0, 3, lib, Cause::Create).with_b(u32::from(card) | 1 << 24));
        let o = w.g.obj(3).expect("live").to_u32();
        w.em(Event::zone_move(0, o, pack_dest(zone::exile(N), Pos::Top), Cause::Effect));
        let o = w.g.obj(3).expect("live").to_u32();
        w.em(Event::new(K::TurnFaceDown, 0).with_a(o));
        w.em(Event::new(K::Conceal, 0).with_a(o).with_b(1 << 1));
        w.em(Event::new(K::LookAt, 0).with_a(o).with_b(1 << 2));
        w
    };
    let (mut a, mut b) = (game(MORPH), game(ANTHEM));
    for seat in 0..4u8 {
        let (x, y) = (rows(&mut a, seat), rows(&mut b, seat));
        assert!(x.len() >= 3, "every built-in encoder");
        // This view has no card facts, so `rows/4` names no card by its key: the
        // one seat's rows differ in some encoder, every other's in none.
        let same = x.iter().zip(&y).filter(|(x, y)| x == y).count();
        assert_eq!(same == x.len(), seat != 2, "seat {seat}");
        let seen = a.objects(seat).into_iter().filter(|o| o.place == Place::Exile);
        let cards: Vec<u16> = seen.map(|o| o.card).collect();
        assert_eq!(cards.contains(&MORPH), seat == 2, "seat {seat}: {cards:?}");
    }
}

/// CR 708.4: a spell cast face down is on the stack with the characteristics
/// of its profile, and those are public there too: an opponent reads a
/// creature spell with no mana value, and not the card, which only its
/// controller knows (CR 708.5). The negative control: face up, the spell is
/// known to every seat and reads as its card (mana value 6).
#[test]
fn a_face_down_spell_on_the_stack_shows_its_public_characteristics() {
    for down in [false, true] {
        let mut w = World::new();
        let hand = pack_dest(zone::hand(1), Pos::Bottom);
        w.em(Event::zone_move(0, 3, hand, Cause::Create).with_b(u32::from(MORPH) | 1 << 24));
        let o = w.g.obj(3).expect("live").to_u32();
        w.em(Event::new(K::PushSpell, 1).with_a(o).with_seat(1));
        let s = &mut w.g.slots[3];
        assert_eq!(s.zone, zone::stack(N));
        if down {
            s.known = 1 << 1;
            s.status |= status::FACE_DOWN;
        } else {
            s.known = 0b1111;
        }
        let mv = if down { 0 } else { 6 };
        for seat in [0u8, 1, 2] {
            let spell = |w: &mut World| {
                let all = w.objects(seat);
                all.into_iter()
                    .find(|o| o.place == Place::Stack)
                    .expect("the spell is listed")
            };
            let o = spell(&mut w);
            assert_eq!(o.known, !down || seat == 1, "seat {seat}, down {down}");
            if !o.known {
                assert_eq!(o.card, seat_view::UNKNOWN_CARD, "seat {seat}");
            }
            assert_eq!(o.types, ty::CREATURE, "seat {seat}, down {down}");
            assert_eq!(o.mana_value, mv, "seat {seat}, down {down}");
            assert_eq!(o.keywords != 0, !down, "seat {seat}, down {down}");
        }
    }
}
