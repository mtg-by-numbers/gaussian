//! A static that grants a triggered ability, on a real card (CR 113.10,
//! 613.1f, 113.7, 603.3a): an Aura whose enchanted creature "has 'whenever
//! this creature attacks, you draw a card'". The card is chosen by its shape
//! (an `Attacks` row compiled from a layer-6 grant, no printed trigger of its
//! own), compiled into the real-card program and played through the engine.
//!
//! - the program serves the granted row by its routine only: past
//!   `Row::own_triggers` the printed-trigger lookup answers none;
//! - the Aura sits under one seat and enchants a creature of another: when
//!   that creature attacks, the trigger's source is the creature and its
//!   controller the creature's controller (CR 603.3a), so the creature's
//!   controller draws and the Aura's does not.
//!
//! Skips, saying so, when the release is absent.

gx_alloc::install!();

use gx_bench::real::{RealBook, TRIGGERS};
use gx_compile::layout::Row;
use gx_compile::statics::Op;
use gx_core::control::game::{self, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::legal::{class, class_of};
use gx_front::ir::filter::CardType;
use gx_front::lower::{self, Lowered};
use gx_front::ogram;
use gx_prog::spell::On;
use gx_state::event::{Event, EventKind};
use gx_state::journal::NoJournal;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef as Ref, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::Program;

type St = n4::Store;
type Dv = n4::Derived;
type J = NoJournal;

/// The pinned Aura: enchanted creature gets a bonus and has "whenever this
/// creature attacks, you draw a card" (no printed trigger of its own).
const AURA: &str = "b4cf61e5-b2b7-4fb9-addf-db84dec49681";
/// The pinned vanilla creature: no abilities.
const VANILLA: &str = "0056e07b-416b-487e-9e6c-3697db402dd4";

struct W {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    book: RealBook,
    next: u16,
}

impl W {
    /// A four-seat game at its first priority decision.
    fn new(book: RealBook) -> W {
        let mut w = W {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            book,
            next: 400,
        };
        w.g.set_rng(&Xoshiro256::from_seed(7));
        let ids = w.book.len() as u16;
        let deck: Vec<u16> = (0..40).map(|i| 1 + (i % ids)).collect();
        let decks: [&[u16]; 4] = [&deck; 4];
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
        let o = w.step();
        w.until(o, |_, d| d.kind == DecisionKind::Priority);
        w
    }
    fn with<R>(&mut self, f: impl FnOnce(&mut Ctx<'_, '_, J, (), St, StoreRng>) -> R) -> R {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut log = ();
        let mut cx =
            Ctx::<J, (), St, StoreRng>::new(&mut *self.g, &mut *self.d, &mut log, &mut env);
        f(&mut cx)
    }
    fn step(&mut self) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        step::<J, (), St, StoreRng>(&mut self.g, &mut self.d, &mut (), &mut env).unwrap()
    }
    fn apply(&mut self, d: &Decision, i: u16) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        apply::<J, (), St, StoreRng>(&mut self.g, &mut self.d, &mut (), &mut env, d.tag, i).unwrap()
    }
    /// Answers entry 0 until `stop` holds at a decision (returned).
    fn until(
        &mut self,
        mut o: Outcome,
        mut stop: impl FnMut(&mut W, &Decision) -> bool,
    ) -> Outcome {
        for _ in 0..2000 {
            let Outcome::Decision(d) = o else {
                return o;
            };
            if stop(self, &d) {
                return o;
            }
            o = self.apply(&d, 0);
        }
        panic!("no stop");
    }
    fn code(&mut self, d: &Decision, i: u16) -> u32 {
        self.with(|cx| {
            let f = cx.frame(d.frame).unwrap();
            gx_core::legal::nth(cx, f, d.kind, u32::from(i)).unwrap()
        })
    }
    fn entry(&mut self, d: &Decision, f: impl Fn(u32) -> bool) -> Option<u16> {
        (0..d.count).find(|&i| f(self.code(d, i)))
    }
    fn active(&mut self) -> u8 {
        gx_core::control::step::active(&mut *self.g)
    }
    fn hand(&self, s: u8) -> u32 {
        self.g.zones[zone::hand(usize::from(s)) as usize].len.into()
    }
    /// Puts card `card` onto the battlefield under `owner`, not summoning sick.
    fn create(&mut self, card: u16, owner: u8) -> Ref {
        let slot = self.next;
        self.next += 1;
        let r = self.with(|cx| {
            let b = cx.batch().unwrap();
            let ev = Event::zone_move(
                b,
                u32::from(slot),
                pack_dest(zone::battlefield(n4::N), Pos::Bottom),
                Cause::Create,
            )
            .with_b(u32::from(card) | u32::from(owner) << 24);
            cx.emit_with(&ev, &[]).unwrap()
        });
        self.g.slots[usize::from(r.slot)].set_controller(owner);
        self.g.slots[usize::from(r.slot)].status &= !status::SICK;
        r
    }
    /// Attaches `a` to `host` (CR 701.3a).
    fn attach(&mut self, a: Ref, host: Ref) {
        self.with(|cx| {
            let ev = Event::new(EventKind::Attach, 0)
                .with_a(a.to_u32())
                .with_b(host.to_u32());
            cx.emit(&ev).unwrap();
        });
    }
}

fn compiled(l: &Lowered) -> Option<Row> {
    gx_compile::layout::compile(&l.card, &gx_compile::filter::Subtypes::default()).ok()
}

fn pool() -> Option<Vec<Lowered>> {
    let Some(dir) = ogram::default_dir() else {
        println!("granted_trigger: SKIP: {}", ogram::ABSENT);
        return None;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    Some(lower::cached(&rel).expect("the faces decode"))
}

fn by_id<'a>(pool: &'a [Lowered], id: &str) -> &'a Lowered {
    pool.iter()
        .find(|l| l.oracle_id == id)
        .unwrap_or_else(|| panic!("pinned card {id} lowers"))
}

/// The two cards of the book, the Aura (card 1) and the vanilla creature (2).
fn book(pool: &[Lowered]) -> (RealBook, Row) {
    let (aura, plain) = (by_id(pool, AURA), by_id(pool, VANILLA));
    assert!(plain.card.is(CardType::Creature) && plain.card.abilities.is_empty());
    let row = compiled(aura).expect("the Aura compiles");
    (
        RealBook::of(&[aura, plain]).expect("the cards compile"),
        row,
    )
}

/// CR 113.10, 613.1f: the compiled Aura holds the granted row after its own
/// (none), and the program serves it by routine only.
#[test]
fn the_granted_row_is_served_by_routine_only() {
    let Some(pool) = pool() else { return };
    let (book, row) = book(&pool);
    assert_eq!(row.own_triggers, 0, "the Aura prints no trigger");
    assert_eq!(row.triggers.len(), 1);
    assert_eq!(row.triggers[0].on, On::Attacks);
    assert!(
        row.statics
            .iter()
            .flat_map(|s| &s.parts)
            .any(|p| p.op == Op::GrantTrigger(row.own_triggers)),
        "the grant names the row past the printed ones"
    );
    assert!(
        book.trigger(1, 0, row.own_triggers).is_none(),
        "not a printed trigger of the card"
    );
    assert!(
        book.trigger_by_routine(TRIGGERS + 8 + u16::from(row.own_triggers))
            .is_some()
    );
    assert!(book.features().triggers);
}

/// CR 113.7, 603.3a: the Aura's controller is one seat, the enchanted
/// creature's another. The creature attacks: the granted trigger's source is
/// the creature, so its controller (not the Aura's) draws.
#[test]
fn the_granted_trigger_belongs_to_the_creature_it_was_granted_to() {
    let Some(pool) = pool() else { return };
    let play = |with_aura: bool| {
        let (book, _) = book(&pool);
        let mut w = W::new(book);
        let a = w.active();
        let (opp, def) = ((a + 1) % 4, (a + 1) % 4);
        let att = w.create(2, a);
        if with_aura {
            let aura = w.create(1, opp);
            w.attach(aura, att);
        }
        let o = w.step();
        let o = w.until(o, |_, d| d.kind == DecisionKind::DeclareAttackers);
        let Outcome::Decision(d) = o else {
            panic!("{o:?}")
        };
        let base = (w.hand(a), w.hand(opp));
        let want = (u32::from(att.slot) << 12) | u32::from(def);
        let at = w
            .entry(&d, |c| {
                class_of(c) == class::ATTACK && c & 0xFF_FFFF == want
            })
            .expect("the attack is offered");
        let o = w.apply(&d, at);
        let Outcome::Decision(d) = o else {
            panic!("{o:?}")
        };
        let o = w.apply(&d, d.count - 1);
        // The trigger resolves before blockers, so before any combat damage.
        w.until(o, |w, d| {
            d.kind == DecisionKind::DeclareBlockers
                || w.hand(a) > base.0
                || w.g.seats[usize::from(def)].life < 20
        });
        (w.hand(a) - base.0, w.hand(opp) - base.1)
    };
    assert_eq!(play(false), (0, 0), "no grant, no trigger");
    assert_eq!(
        play(true),
        (1, 0),
        "the creature's controller draws, not the Aura's"
    );
}
