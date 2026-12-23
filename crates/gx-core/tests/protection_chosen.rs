//! Protection from a quality that reads the protected permanent's entry choice
//! (CR 702.16a, 607.2): a face whose protection byte carries
//! `PROTECTION_CHOSEN` reads the choice its own controller made as it entered,
//! here "protection from the colour of your choice". Invented cards only.
//! Every engine call runs armed with zero allocations.

gx_alloc::install!();

use gx_compile::layout::types::CREATURE;
use gx_core::chosen::{CHOSEN_COLOUR_LINK, MARK_NONE};
use gx_core::control::game::{self, Setup};
use gx_core::control::{Ctx, Env, StoreRng};
use gx_core::target;
use gx_prog::filter::{Atom, Filter, atom, cmp};
use gx_prog::spell::{Spell, Target};
use gx_state::event::{Event, EventKind as K};
use gx_state::journal::{FullLog, FullLogError, FullMark, NoJournal};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Part, Program, Static};
use gx_view::chars::{PROTECTION_CHOSEN, PROTECTION_FILTERED, kw};

type St = n4::Store;
type Dv = n4::Derived;
type J = NoJournal;

const KNIGHT: u16 = 9;
const RED_SRC: u16 = 10;
const GREEN_SRC: u16 = 11;
/// Red, in `Face::colours` order (CR 105.1: W U B R G are bits 0 to 4).
const RED: u8 = 1 << 3;
/// Green, the same order.
const GREEN: u8 = 1 << 4;
/// What the knight's controller chose as it entered (CR 105.1: red is 3).
const CHOSE_RED: u16 = 3;
/// "Target creature".
const CREATURE_SPEC: Target = Target::plain(1 << 2, CREATURE, false);

/// The face byte's chosen bit is the compiler's: a program that serves one
/// and a face the compiler builds must agree on it.
const _: () = assert!(gx_compile::mech::PROTECTED_BY_CHOSEN == PROTECTION_CHOSEN);

struct Book {
    /// "Is the colour the source's controller chose" (CR 607.2).
    filter: [Filter; 1],
}

impl Book {
    fn new() -> Self {
        let mut f = Filter::ANY;
        f.atoms[0] = Atom {
            kind: atom::CHOSEN_COLOUR,
            cmp: cmp::EQ,
            value: 1,
            clauses: 0,
        };
        f.atoms_n = 1;
        Self {
            filter: [f.with_reads()],
        }
    }
}

impl Program for Book {
    fn face(&self, card: u16, _: u8) -> Face {
        let knight = card == KNIGHT;
        Face {
            types: CREATURE,
            keywords: if knight { kw::PROTECTION } else { 0 },
            protection: if knight {
                PROTECTION_FILTERED | PROTECTION_CHOSEN
            } else {
                0
            },
            colours: match card {
                RED_SRC => RED,
                GREEN_SRC => GREEN,
                _ => 0,
            },
            power: 2,
            toughness: 2,
            name: 1,
            ..Face::default()
        }
    }
    fn protection_filters(&self, card: u16, _: u8) -> &[Filter] {
        if card == KNIGHT { &self.filter } else { &[] }
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }
    fn part(&self, _: u16, _: u8) -> Option<Part> {
        None
    }
    fn spell(&self, _: u16, _: u8) -> Option<Spell<'_>> {
        None
    }
}

struct NoLog;
impl FullLog for NoLog {
    fn append(&mut self, _: &Event) {}
    fn mark(&self) -> FullMark {
        FullMark::ZERO
    }
    fn check(&self, _: FullMark) -> Result<(), FullLogError> {
        Ok(())
    }
    fn restore(&mut self, _: FullMark) -> Result<(), FullLogError> {
        Ok(())
    }
}

const DECK: [u16; 20] = [1; 20];

struct World {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    book: Book,
}

impl World {
    fn new() -> Self {
        let mut w = Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            book: Book::new(),
        };
        w.g.set_rng(&Xoshiro256::from_seed(3));
        let decks: [&[u16]; 4] = [&DECK; 4];
        w.with(|cx| {
            game::start(
                cx,
                &Setup {
                    decks: &decks,
                    life: 20,
                    format: 0,
                },
            )
            .unwrap();
        });
        w
    }
    fn with<R>(&mut self, f: impl FnOnce(&mut Ctx<'_, '_, J, dyn FullLog, St, StoreRng>) -> R) -> R {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut log = NoLog;
        let mut cx =
            Ctx::<J, dyn FullLog, St, StoreRng>::new(&mut *self.g, &mut *self.d, &mut log, &mut env);
        f(&mut cx)
    }
    fn put(&mut self, slot: u32, card: u16, seat: u8) -> ObjRef {
        let o = self.with(|cx| {
            let b = cx.batch().unwrap();
            let to = pack_dest(zone::battlefield(4), Pos::Bottom);
            let ev = Event::zone_move(b, slot, to, Cause::Create).with_b(u32::from(card));
            cx.emit_with(&ev, &[]).unwrap()
        });
        self.g.slots[o.slot as usize].set_controller(seat);
        o
    }
    /// `o`'s choice of colour `index` (CR 607.2): the one link row the entry
    /// stage writes once its controller answered.
    fn choose_colour(&mut self, o: ObjRef, index: u16) {
        self.with(|cx| {
            let b = cx.batch().unwrap();
            let ev = Event::new(K::LinkSet, b)
                .with_a(o.to_u32())
                .with_b(u32::from(CHOSEN_COLOUR_LINK) | u32::from(index) << 16);
            cx.emit_with(&ev, &[]).unwrap();
        });
    }
}

/// Whether `source`'s ability may target `knight` (the caster is seat 1).
fn may_target(w: &mut World, knight: ObjRef, source: ObjRef) -> bool {
    w.with(|cx| {
        target::legal(cx, &CREATURE_SPEC, knight.to_u32(), (1, source.to_u32()), 0).unwrap()
    })
}

/// CR 702.16b, 607.2: protection from the colour the protected permanent chose
/// forbids targeting by a source of that colour and allows the others.
#[test]
fn protection_from_the_chosen_colour_reads_the_choice() {
    let mut w = World::new();
    let armed = gx_alloc::check::arm();
    let knight = w.put(300, KNIGHT, 0);
    let red = w.put(301, RED_SRC, 1);
    let green = w.put(302, GREEN_SRC, 1);
    w.choose_colour(knight, CHOSE_RED);
    assert!(!may_target(&mut w, knight, red));
    assert!(may_target(&mut w, knight, green));
    assert_eq!(armed.disarm(), 0);
}

/// CR 607.2: a mark of a later object is not this permanent's choice (CR
/// 400.7, 800.4a: a choice never made matches nothing).
#[test]
fn a_mark_that_is_not_a_colour_is_no_choice() {
    let mut w = World::new();
    let armed = gx_alloc::check::arm();
    let knight = w.put(300, KNIGHT, 0);
    let red = w.put(301, RED_SRC, 1);
    w.choose_colour(knight, MARK_NONE);
    assert!(may_target(&mut w, knight, red));
    assert_eq!(armed.disarm(), 0);
}
