//! Protection from a mana value (CR 702.16a, 702.16b): a face whose protection byte
//! carries `PROTECTION_FILTERED` is protected from the sources its printed filter
//! matches, here "mana value 3 or less". Invented cards only. Every engine call runs
//! armed with zero allocations.

gx_alloc::install!();

use gx_compile::layout::types::CREATURE;
use gx_core::control::game::{self, Setup};
use gx_core::control::{Ctx, Env, StoreRng};
use gx_core::target;
use gx_prog::filter::{Atom, Filter, atom, cmp};
use gx_prog::spell::{Spell, Target};
use gx_state::event::Event;
use gx_state::journal::{FullLog, FullLogError, FullMark, NoJournal};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Part, Program, Static};
use gx_view::chars::{PROTECTION_FILTERED, kw};

type St = n4::Store;
type Dv = n4::Derived;
type J = NoJournal;

const KNIGHT: u16 = 9;
const SMALL: u16 = 10;
const BIG: u16 = 11;
/// "Target creature".
const CREATURE_SPEC: Target = Target::plain(1 << 2, CREATURE, false);

struct Book {
    /// "Mana value 3 or less".
    filter: [Filter; 1],
}

impl Book {
    fn new() -> Self {
        let mut f = Filter::ANY;
        f.atoms[0] = Atom {
            kind: atom::MANA_VALUE,
            cmp: cmp::LE,
            value: 3,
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
            protection: if knight { PROTECTION_FILTERED } else { 0 },
            mana_value: match card {
                SMALL => 2,
                BIG => 4,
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
}

/// Whether `source`'s ability may target `knight` (the caster is seat 1).
fn may_target(w: &mut World, knight: ObjRef, source: ObjRef) -> bool {
    w.with(|cx| {
        target::legal(cx, &CREATURE_SPEC, knight.to_u32(), (1, source.to_u32()), 0).unwrap()
    })
}

/// CR 702.16b: protection from mana value 3 or less forbids a 2-drop source and
/// allows a 4-drop.
#[test]
fn protection_from_a_mana_value_reads_the_source() {
    let mut w = World::new();
    let armed = gx_alloc::check::arm();
    let knight = w.put(300, KNIGHT, 0);
    let small = w.put(301, SMALL, 1);
    let big = w.put(302, BIG, 1);
    assert!(!may_target(&mut w, knight, small));
    assert!(may_target(&mut w, knight, big));
    assert_eq!(armed.disarm(), 0);
}

/// CR 702.16a: a face without the filtered bit reads no filter, whatever the
/// program serves.
#[test]
fn a_face_without_the_filtered_bit_is_unprotected() {
    let mut w = World::new();
    let armed = gx_alloc::check::arm();
    let plain = w.put(300, SMALL, 0);
    let small = w.put(301, SMALL, 1);
    assert!(may_target(&mut w, plain, small));
    assert_eq!(armed.disarm(), 0);
}
