//! The per-turn class of engine link marks (D-ARCH1): a mark in
//! `marks::link::PER_TURN` ends when any turn begins, while an engine mark of
//! a permanent (an exerted permanent's `EXERT_LINK`, CR 701.43a) outlives the
//! turn. Design: docs/hld/01-store-identity-zones.md#facts-word and
//! docs/hld/05-cast-resolve.md#linked-ability-record.

gx_alloc::install!();

use gx_compile::layout::types::CREATURE;
use gx_core::control::game::{self, Setup};
use gx_core::control::{Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::marks::link;
use gx_state::event::{EmitStore, Event, EventKind as K, emit, next_batch};
use gx_state::journal::{FullLog, FullLogError, FullMark, NoJournal};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};

type St = n4::Store;
type Dv = n4::Derived;
type J = NoJournal;

const BRUTE: u16 = 1;
const DECK: [u16; 20] = [BRUTE; 20];

/// A per-turn mark, inside `marks::link::PER_TURN` and equal to no registered id.
const PER_TURN_MARK: u16 = 0x7E01;

struct Book;

impl gx_view::ce::part::Program for Book {
    fn face(&self, card: u16, _face: u8) -> gx_view::ce::part::Face {
        let mut f = gx_view::ce::part::Face {
            name: u32::from(card),
            ..Default::default()
        };
        f.types = CREATURE;
        (f.power, f.toughness) = (2, 2);
        f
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
            book: Book,
        };
        w.g.set_rng(&Xoshiro256::from_seed(0x5455_524E_434C_4153));
        let decks: [&[u16]; 2] = [&DECK; 2];
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &w.book, &mut *w.x);
        let mut log = NoLog;
        let mut cx = gx_core::control::Ctx::<J, dyn FullLog, St, StoreRng>::new(
            &mut *w.g, &mut *w.d, &mut log, &mut env,
        );
        game::start(
            &mut cx,
            &Setup {
                decks: &decks,
                life: 20,
                format: 0,
            },
        )
        .unwrap();
        w
    }

    fn put(&mut self, seat: u8, z: u8, card: u16) -> ObjRef {
        let slot = (0..self.g.slots.len())
            .find(|&i| zone::bit(&self.g.free, i))
            .unwrap() as u16;
        let ev = Event::new(K::ZoneMove, 0)
            .with_a(u32::from(slot))
            .with_b(u32::from(card) | (u32::from(seat) << 24))
            .with_c(pack_dest(z, Pos::Top))
            .with_cause(Cause::Create as u8);
        emit::<J, _, _>(&mut *self.g, &mut *self.d, &mut NoLog, &ev, &[]).unwrap()
    }

    /// One `LinkSet` of `link` on `owner`, the way the engine writes a mark.
    fn mark(&mut self, owner: u32, link: u16) {
        let b = next_batch(&mut *self.g).unwrap();
        let ev = Event::new(K::LinkSet, b)
            .with_a(owner)
            .with_b(u32::from(link));
        emit::<J, _, _>(&mut *self.g, &mut *self.d, &mut NoLog, &ev, &[]).unwrap();
    }

    fn live_links(&mut self) -> Vec<(u32, u16, u16)> {
        let r = self.g.regions();
        gx_core::marks::used_rows(r.links_free, r.links.len())
            .filter_map(|i| r.links.get(i).map(|rec| (rec.owner, rec.link, rec.value)))
            .collect()
    }

    fn step(&mut self) -> Decision {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        match step::<J, dyn FullLog, St, StoreRng>(&mut self.g, &mut self.d, &mut NoLog, &mut env)
            .unwrap()
        {
            Outcome::Decision(dec) => dec,
            other => panic!("expected decision, got {other:?}"),
        }
    }

    fn apply_idx(&mut self, dec: &Decision, idx: u16) -> Decision {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        match apply::<J, dyn FullLog, St, StoreRng>(
            &mut self.g,
            &mut self.d,
            &mut NoLog,
            &mut env,
            dec.tag,
            idx,
        )
        .unwrap()
        {
            Outcome::Decision(next) => next,
            other => panic!("expected decision, got {other:?}"),
        }
    }

    fn pass_to(&mut self, mut dec: Decision, seat: u8, want_step: u8) -> Decision {
        for _ in 0..400 {
            if dec.kind == DecisionKind::Priority
                && dec.seat == seat
                && self.g.turn_plan.active == seat
                && self.g.turn_plan.cursor == want_step
            {
                return dec;
            }
            dec = self.apply_idx(&dec, 0);
        }
        panic!("never reached seat {seat} step {want_step}");
    }

    fn pass_next_turn(&mut self, mut dec: Decision, seat: u8, want_step: u8) -> Decision {
        let t0 = self.g.turn_plan.turn_no;
        for _ in 0..800 {
            if dec.kind == DecisionKind::Priority
                && dec.seat == seat
                && self.g.turn_plan.active == seat
                && self.g.turn_plan.cursor == want_step
                && self.g.turn_plan.turn_no > t0
            {
                return dec;
            }
            dec = self.apply_idx(&dec, 0);
        }
        panic!("never reached next turn seat {seat} step {want_step}");
    }
}

/// A `PER_TURN` mark is freed when the next turn begins; an `ENGINE` mark of a
/// live permanent is not (D-ARCH1, the placement rule's links-pool row).
#[test]
fn a_per_turn_mark_ends_when_any_turn_begins() {
    let mut w = World::new();
    let bf = zone::battlefield(2);
    let turn_marked = w.put(0, bf, BRUTE);
    let permanent = w.put(0, bf, BRUTE);

    let mut dec = w.step();
    dec = w.pass_to(dec, 0, gx_core::control::step::id::MAIN1);

    let guard = gx_alloc::check::arm();
    w.mark(turn_marked.to_u32(), PER_TURN_MARK);
    w.mark(permanent.to_u32(), 0x7F43);
    drop(guard);
    assert!(link::is_per_turn(PER_TURN_MARK));
    assert!(!link::is_per_turn(0x7F43));
    let mut before = w.live_links();
    before.sort_unstable();
    assert_eq!(
        before,
        vec![
            (turn_marked.to_u32(), PER_TURN_MARK, 0),
            (permanent.to_u32(), 0x7F43, 0)
        ]
    );

    // Seat 1's first main phase is the first decision of the next turn.
    let _dec = w.pass_next_turn(dec, 1, gx_core::control::step::id::MAIN1);

    let after = w.live_links();
    assert_eq!(
        after,
        vec![(permanent.to_u32(), 0x7F43, 0)],
        "the per-turn row is gone and the exerted permanent's mark stays"
    );
}

/// The per-turn class is range membership, so any value inside it ends at the
/// turn boundary, and the two marks above it (the once-each-turn key and the
/// loyalty id) are not per-turn marks.
#[test]
fn the_per_turn_class_is_a_range_not_a_list() {
    assert!(link::is_per_turn(link::PER_TURN.0));
    assert!(link::is_per_turn(link::PER_TURN.1));
    assert!(!link::is_per_turn(link::PER_TURN.0 - 1));
    assert!(!link::is_per_turn(link::PER_TURN.1 + 1));
    assert!(!link::is_per_turn(link::ACT_LIMIT_BIT));
    assert!(!link::is_per_turn(link::ACT_LIMIT_BIT | 1));
    assert!(!link::is_per_turn(link::LOYALTY));
}
