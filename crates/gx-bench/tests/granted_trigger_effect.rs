//! A resolving effect that grants a triggered ability until end of turn, on a
//! real card (CR 113.10, 611.2a, 514.2, 603.10a, 603.3a): an instant whose
//! target creature gains "when this creature dies, return it to its owner's
//! hand". The card is cited by Oracle id, lowered, compiled into the real-card
//! program and played through the engine. Skips, saying so, when the release
//! is absent.
//!
//! - cast on one creature, then every seat's creature dies the same turn: only
//!   the target's trigger fires (look-back, CR 603.10a) and its card returns
//!   to its owner's hand;
//! - after the turn ends (cleanup, CR 514.2) the same death triggers nothing.

gx_alloc::install!();

use gx_bench::real::RealBook;
use gx_compile::layout::Row;
use gx_compile::statics::Op;
use gx_core::control::game::{self, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::legal::{self, arg_of, class, class_of};
use gx_front::ir::filter::CardType;
use gx_front::lower::{self, Lowered};
use gx_front::ogram;
use gx_prog::spell::On;
use gx_state::event::{EmitStore, Event};
use gx_state::journal::NoJournal;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef as Ref, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::derive::PullCx;

type St = n4::Store;
type Dv = n4::Derived;
type J = NoJournal;

/// The pinned instant: target creature gains a dies trigger until end of turn.
const SPELL: &str = "c35540ad-9ab1-4be9-b97d-603813394a26";
/// The pinned vanilla creature: no abilities.
const CREATURE: &str = "0056e07b-416b-487e-9e6c-3697db402dd4";

struct World {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    book: RealBook,
}

impl World {
    /// Four seats, paid automatically (05 "Automatic payment").
    fn new(book: RealBook) -> Self {
        let mut w = Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            book,
        };
        w.g.set_rng(&Xoshiro256::from_seed(5));
        let ids = w.book.len() as u16;
        let deck: Vec<u16> = (0..40).map(|i| 1 + (i % ids)).collect();
        let decks: [&[u16]; 4] = [&deck; 4];
        w.with(|cx| {
            let setup = Setup {
                decks: &decks,
                life: 20,
                format: 0,
            };
            game::start_with(cx, &setup, game::Options { autopay: true }).unwrap();
        });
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
    /// The posing frame's legal list.
    fn list(&mut self, d: &Decision) -> ([u32; 256], usize) {
        let mut out = [0u32; 256];
        let n = self.with(|cx| {
            let f = cx.frame(d.frame).unwrap();
            let mut sink = legal::Sink::all(&mut out);
            legal::enumerate(cx, f, d.kind, &mut sink);
            sink.count() as usize
        });
        (out, n.min(256).min(u32::from(d.count) as usize))
    }
    /// Moves the first card `card` of seat `s`'s library to zone `to`.
    fn put(&mut self, s: u8, card: u16, to: u8) -> Ref {
        self.with(|cx| {
            let r = cx.g.regions();
            let slot = *zone::segment(r.order, r.zones, r.index, zone::library(usize::from(s)))
                .iter()
                .find(|&&x| r.slots[x as usize].card == card)
                .expect("the card is in the library");
            let o = Ref {
                slot,
                incarnation: r.slots[slot as usize].incarnation,
            };
            let b = cx.batch().unwrap();
            let dest = pack_dest(to, Pos::Top);
            cx.emit_with(&Event::zone_move(b, o.to_u32(), dest, Cause::Effect), &[])
                .unwrap()
        })
    }
    /// Two of each land (card ids from 3) onto the battlefield, every seat.
    fn lands(&mut self) {
        for s in 0..4u8 {
            for id in 3..=self.book.len() as u16 {
                for _ in 0..2 {
                    self.put(s, id, zone::battlefield(4));
                }
            }
        }
    }
    /// Steps to the first priority decision listing a cast action.
    fn until_cast(&mut self, setup: impl FnOnce(&mut Self)) -> (Decision, [u32; 256], usize) {
        let mut setup = Some(setup);
        let mut o = self.step();
        for _ in 0..4000 {
            let Outcome::Decision(d) = o else {
                panic!("{o:?}")
            };
            let (l, n) = self.list(&d);
            let find = |c: u8| l[..n].iter().position(|&x| class_of(x) == c);
            let at = match d.kind {
                DecisionKind::Mulligan => find(class::KEEP).unwrap_or(0),
                DecisionKind::DeclareAttackers | DecisionKind::DeclareBlockers => {
                    find(class::DONE).unwrap_or(0)
                }
                DecisionKind::Priority => {
                    if let Some(f) = setup.take() {
                        f(self);
                    }
                    let (l, n) = self.list(&d);
                    if l[..n].iter().any(|&c| class_of(c) == class::CAST) {
                        return (d, l, n);
                    }
                    0
                }
                _ => 0,
            };
            o = self.apply(&d, at as u16);
        }
        panic!("no cast offered");
    }
    /// Answers `d` with `i`, then passes every priority until the stack is
    /// empty.
    fn resolve(&mut self, d: &Decision, i: u16) {
        let mut o = self.apply(d, i);
        for _ in 0..64 {
            let Outcome::Decision(d) = o else {
                panic!("{o:?}")
            };
            let (l, n) = self.list(&d);
            if d.kind == DecisionKind::Priority && self.g.zones[zone::stack(4) as usize].len == 0 {
                return;
            }
            let at = l[..n]
                .iter()
                .position(|&c| class_of(c) == class::DONE)
                .unwrap_or(0);
            o = self.apply(&d, at as u16);
        }
        panic!("the stack never emptied");
    }
    /// Live effect records (06 "Records").
    fn records(&self) -> usize {
        let n = self.g.ce.len();
        (0..n)
            .filter(|&k| self.g.ce_free[k / 32] & (1 << (k % 32)) == 0)
            .count()
    }
    /// Passes every decision until no effect record is live (CR 514.2).
    fn past_cleanup(&mut self) {
        let mut o = self.step();
        for _ in 0..4000 {
            if self.records() == 0 {
                return;
            }
            let Outcome::Decision(d) = o else {
                panic!("{o:?}")
            };
            let (l, n) = self.list(&d);
            let at = l[..n]
                .iter()
                .position(|&c| class_of(c) == class::DONE || class_of(c) == class::KEEP)
                .unwrap_or(0);
            o = self.apply(&d, at as u16);
        }
        panic!("the effect never ended");
    }
    /// Copies of card `card` in the zone `z`.
    fn count(&mut self, z: u8, card: u16) -> usize {
        let r = self.g.regions();
        zone::segment(r.order, r.zones, r.index, z)
            .iter()
            .filter(|&&x| r.slots[x as usize].card == card)
            .count()
    }
    /// Copies of `card` in every seat's graveyard and every seat's hand.
    fn totals(&mut self, card: u16) -> (usize, usize) {
        let gy = (0..4).map(|s| self.count(zone::graveyard(s), card)).sum();
        let hand = (0..4).map(|s| self.count(zone::hand(s), card)).sum();
        (gy, hand)
    }
    /// Every creature in `mine` dies (CR 700.4), then the game runs until
    /// the stack is empty at a priority decision.
    fn kill_all(&mut self, mine: &[(u8, Ref)]) {
        for &(s, o) in mine {
            let dest = pack_dest(zone::graveyard(usize::from(s)), Pos::Top);
            let ev = Event::zone_move(0, o.to_u32(), dest, Cause::Destroy);
            let mut pcx = PullCx::new(&self.book, &mut *self.x);
            gx_core::act::act::<J, (), St>(
                &mut self.g,
                &mut self.d,
                &mut (),
                &mut pcx,
                &[ev],
                &[],
                &[],
            )
            .expect("act");
        }
        let mut o = self.step();
        let mut seen = false;
        // A trigger that fires is put on the stack at the next priority; when
        // none does, a few passes run out the budget.
        for _ in 0..8 {
            let Outcome::Decision(d) = o else {
                panic!("{o:?}")
            };
            let stack = self.g.zones[zone::stack(4) as usize].len;
            eprintln!(
                "DBG {:?} stack={stack} seat={} n={}",
                d.kind, d.seat, d.count
            );
            seen |= stack > 0;
            if d.kind == DecisionKind::Priority && stack == 0 && seen {
                return;
            }
            let (l, n) = self.list(&d);
            let at = l[..n]
                .iter()
                .position(|&c| class_of(c) == class::DONE)
                .unwrap_or(0);
            o = self.apply(&d, at as u16);
        }
    }
}

fn compiled(l: &Lowered) -> Option<Row> {
    gx_compile::layout::compile(&l.card, &gx_compile::filter::Subtypes::default()).ok()
}

fn pool() -> Option<Vec<Lowered>> {
    let Some(dir) = ogram::default_dir() else {
        println!("granted_trigger_effect: SKIP: {}", ogram::ABSENT);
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

/// The spell, the creature, then one basic land of each colour (ids from 3).
fn book(pool: &[Lowered]) -> RealBook {
    let mut v = vec![by_id(pool, SPELL), by_id(pool, CREATURE)];
    for name in ["Plains", "Island", "Swamp", "Mountain", "Forest"] {
        let land = pool.iter().find(|l| {
            l.card.is(CardType::Land)
                && l.card.supertypes == [gx_front::ir::filter::Supertype::Basic]
                && l.card.subtypes == [name]
                && compiled(l).is_some()
        });
        v.push(land.expect("a basic land of each type"));
    }
    RealBook::of(&v).expect("the cards compile")
}

/// Casts card 1 (the spell) on a creature of each seat; returns the creatures.
fn cast(w: &mut World) -> Vec<(u8, Ref)> {
    let mut mine = Vec::with_capacity(4);
    let (mut d, mut l, mut ln) = w.until_cast(|w| {
        w.lands();
        for s in 0..4u8 {
            mine.push((s, w.put(s, 2, zone::battlefield(4))));
            w.put(s, 1, zone::hand(usize::from(s)));
        }
    });
    for _ in 0..200 {
        let at = l[..ln].iter().position(|&c| {
            class_of(c) == class::CAST
                && w.g.slots[usize::from(gx_core::control::cast::split(arg_of(c)).0)].card == 1
        });
        if let Some(at) = at {
            w.resolve(&d, at as u16);
            return mine;
        }
        let pass = l[..ln]
            .iter()
            .position(|&c| class_of(c) == class::PASS)
            .unwrap_or(0);
        w.apply(&d, pass as u16);
        (d, l, ln) = w.until_cast(|_| {});
    }
    panic!("the spell is never castable");
}

/// CR 113.10: the effect's grant is a row past the printed triggers, named by
/// a `GrantTrigger` part of the spell's effect table.
#[test]
fn the_effect_names_a_granted_row() {
    let Some(pool) = pool() else { return };
    let row = compiled(by_id(&pool, SPELL)).expect("the instant compiles");
    assert_eq!(row.own_triggers, 0);
    assert_eq!(row.triggers.len(), 1);
    assert_eq!(row.triggers[0].on, On::Die);
    assert!(
        row.effects
            .spell
            .iter()
            .flatten()
            .any(|p| p.op == Op::GrantTrigger(0))
    );
}

/// CR 611.2a, 603.10a, 603.3a: the target gains the trigger; when it and the
/// other seats' creatures die the same turn, one trigger fires and its card
/// returns to its owner's hand.
#[test]
fn the_granted_trigger_fires_that_turn() {
    let Some(pool) = pool() else { return };
    let mut w = World::new(book(&pool));
    let mine = cast(&mut w);
    assert_eq!(w.records(), 1, "one effect record");
    let (gy, hand) = w.totals(2);
    w.kill_all(&mine);
    let (gy2, hand2) = w.totals(2);
    assert_eq!((gy2 - gy, hand2 - hand), (3, 1), "one returned to a hand");
}

/// CR 514.2: after the turn's cleanup the grant is gone, so the same deaths
/// trigger nothing.
#[test]
fn the_granted_trigger_is_gone_after_cleanup() {
    let Some(pool) = pool() else { return };
    let mut w = World::new(book(&pool));
    let mine = cast(&mut w);
    w.past_cleanup();
    let (gy, hand) = w.totals(2);
    w.kill_all(&mine);
    let (gy2, hand2) = w.totals(2);
    assert_eq!((gy2 - gy, hand2 - hand), (4, 0), "nothing returned");
}
