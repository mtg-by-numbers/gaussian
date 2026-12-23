//! The readers of a player rule that an effect gave a seat for the turn
//! (CR 611.2a, 305.2): a `marks::link::TURN_RULE` row is read by the land play
//! limit with no permanent that carries the rule, and next to one that does.
//! Design: docs/hld/02-ir-program-filters.md ("Player rules").

gx_alloc::install!();

use gx_compile::layout::types::CREATURE;
use gx_core::control::game::{self, Setup};
use gx_core::control::{Ctx, Env, StoreRng, land};
use gx_core::marks::{link, turn_rule};
use gx_prog::player_rule::{PlayerRule, kind};
use gx_state::event::{Event, EventKind as K, emit, next_batch};
use gx_state::journal::{FullLog, FullLogError, FullMark, NoJournal};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};

type St = n4::Store;
type Dv = n4::Derived;
type J = NoJournal;

/// A creature with no rule, and one whose face carries one more land play.
const PLAIN: u16 = 1;
const ACCORD: u16 = 2;
const DECK: [u16; 20] = [PLAIN; 20];

/// A program with player rules only when `rules` is set (then `ACCORD`'s face
/// has one `EXTRA_LANDS`).
struct Book {
    rules: bool,
    accord: [PlayerRule; 1],
}

impl Book {
    fn new(rules: bool) -> Self {
        let accord = PlayerRule {
            kind: kind::EXTRA_LANDS,
            n: 1,
            ..PlayerRule::NONE
        };
        Self {
            rules,
            accord: [accord],
        }
    }
}

impl gx_view::ce::part::Program for Book {
    fn face(&self, card: u16, _face: u8) -> gx_view::ce::part::Face {
        gx_view::ce::part::Face {
            name: u32::from(card),
            types: CREATURE,
            power: 2,
            toughness: 2,
            ..Default::default()
        }
    }
    fn has_player_rules(&self) -> bool {
        true // a turn rule holds the flag too
    }
    fn has_turn_rules(&self) -> bool {
        true
    }
    fn player_rules(&self, card: u16, _face: u8) -> &[PlayerRule] {
        if self.rules && card == ACCORD {
            &self.accord
        } else {
            &[]
        }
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
    fn new(rules: bool) -> Self {
        let mut w = Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            book: Book::new(rules),
        };
        w.g.set_rng(&Xoshiro256::from_seed(0x5455_524E_5255_4C45));
        let decks: [&[u16]; 2] = [&DECK; 2];
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &w.book, &mut *w.x);
        let mut log = NoLog;
        let mut cx = Ctx::<J, dyn FullLog, St, StoreRng>::new(&mut *w.g, &mut *w.d, &mut log, &mut env);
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

    fn put(&mut self, seat: u8, card: u16) -> ObjRef {
        let slot = (0..self.g.slots.len())
            .find(|&i| zone::bit(&self.g.free, i))
            .unwrap() as u32;
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut log = NoLog;
        let mut cx =
            Ctx::<J, dyn FullLog, St, StoreRng>::new(&mut *self.g, &mut *self.d, &mut log, &mut env);
        let b = cx.batch().unwrap();
        let to = pack_dest(zone::battlefield(4), Pos::Bottom);
        let ev = Event::zone_move(b, slot, to, Cause::Create)
            .with_b(u32::from(card) | (u32::from(seat) << 24));
        let o = cx.emit_with(&ev, &[]).unwrap();
        self.g.slots[usize::from(o.slot)].set_controller(seat);
        o
    }

    /// The row `GRANT_RULE` writes: `owner` gave `seat` `n` more land plays.
    fn grant(&mut self, owner: ObjRef, seat: u8, n: u8) {
        let value = turn_rule::pack(seat, kind::EXTRA_LANDS, n);
        let b = next_batch(&mut *self.g).unwrap();
        let ev = Event::new(K::LinkSet, b)
            .with_a(owner.to_u32())
            .with_b(u32::from(link::TURN_RULE) | (u32::from(value) << 16));
        emit::<J, _, _>(&mut *self.g, &mut *self.d, &mut NoLog, &ev, &[]).unwrap();
    }

    fn limit(&mut self, seat: u8) -> u8 {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut log = NoLog;
        let mut cx =
            Ctx::<J, dyn FullLog, St, StoreRng>::new(&mut *self.g, &mut *self.d, &mut log, &mut env);
        land::limit(&mut cx, seat).unwrap()
    }
}

/// A program with no player rule at all still reads the rows: one land, plus
/// one for each grant, for the seat that was given them alone.
#[test]
fn limit_reads_an_effects_rule_when_the_program_has_none() {
    let mut w = World::new(false);
    let (a, b) = (w.put(0, PLAIN), w.put(0, PLAIN));
    assert_eq!(w.limit(0), 1);
    w.grant(a, 0, 1);
    assert_eq!(w.limit(0), 2);
    w.grant(b, 0, 2);
    assert_eq!(w.limit(0), 4, "two grants add up (CR 305.2)");
    assert_eq!(w.limit(1), 1, "the rule is the seat's that was given it");
}

/// The rows add to the rules of the permanents a seat controls; neither
/// replaces the other.
#[test]
fn limit_adds_an_effects_rule_to_a_permanents() {
    let mut w = World::new(true);
    let (plain, _accord) = (w.put(0, PLAIN), w.put(0, ACCORD));
    assert_eq!(w.limit(0), 2, "the permanent's rule alone");
    w.grant(plain, 0, 1);
    assert_eq!(w.limit(0), 3, "the permanent's rule and the grant");
}
