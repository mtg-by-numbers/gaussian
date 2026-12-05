//! Backup on a real card (CR 702.165a-d, 611.2a, 611.2c, 514.2, 603.3a): a creature
//! with Backup 1 and, below it, flying and "whenever this creature attacks, put
//! target creature card from your graveyard onto the battlefield". The card is cited
//! by Oracle id, lowered, compiled into the real-card program and played through the
//! engine; its enter event goes through `gx_core::act::act`, so the trigger is
//! scanned. Skips, saying so, when the release is absent.
//!
//! - the Backup creature targets itself: it gets the counter and no grant (702.165a,
//!   "if that's another creature");
//! - it targets another creature: that creature gets the counter and flying this turn
//!   and, attacking, its granted trigger returns a creature card from its controller's
//!   graveyard; after cleanup the grant is gone (611.2a, 514.2);
//! - 702.165d: the Backup creature leaves the battlefield with its trigger on the
//!   stack; the grant is the same.

gx_alloc::install!();

use gx_bench::real::RealBook;
use gx_core::control::game::{self, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::legal::{self, class, class_of, operand};
use gx_front::ir::ability::Ability;
use gx_front::ir::filter::CardType;
use gx_front::lower::{self, Lowered};
use gx_front::ogram;
use gx_state::event::{EmitStore, Event};
use gx_state::journal::NoJournal;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef as Ref, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::chars;
use gx_view::derive::{Buffer, PullCx, ViewId};

type St = n4::Store;
type Dv = n4::Derived;
type J = NoJournal;

/// Backup 1, flying and the attack trigger below it.
const BACKUP: &str = "d6c7d7a6-2d38-4c06-ab83-bee9cc18de52";

struct W {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    book: RealBook,
}

impl W {
    /// Four seats, 40 cards each cycling the book's ids from 1; at the first
    /// priority decision.
    fn new(book: RealBook) -> W {
        let mut w = W {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            book,
        };
        w.g.set_rng(&Xoshiro256::from_seed(7));
        let ids = w.book.len() as u16;
        let deck: Vec<u16> = (0..40).map(|i| 1 + (i % ids)).collect();
        let decks: [&[u16]; 4] = [&deck; 4];
        w.with(|cx| {
            let setup = Setup {
                decks: &decks,
                life: 20,
                format: 0,
            };
            game::start(cx, &setup).unwrap();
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
        for _ in 0..4000 {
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
            legal::nth(cx, f, d.kind, u32::from(i)).unwrap()
        })
    }
    fn entry(&mut self, d: &Decision, f: impl Fn(u32) -> bool) -> Option<u16> {
        (0..d.count).find(|&i| f(self.code(d, i)))
    }
    fn active(&mut self) -> u8 {
        gx_core::control::step::active(&mut *self.g)
    }
    fn stack(&self) -> u32 {
        self.g.zones[zone::stack(4) as usize].len.into()
    }
    /// The first card `card` of seat `s`'s library.
    fn lib(&mut self, s: u8, card: u16) -> Ref {
        let r = self.g.regions();
        let slot = *zone::segment(r.order, r.zones, r.index, zone::library(usize::from(s)))
            .iter()
            .find(|&&x| r.slots[x as usize].card == card)
            .expect("the card is in the library");
        Ref {
            slot,
            incarnation: r.slots[slot as usize].incarnation,
        }
    }
    /// Moves `o` to zone `to` through `act`, so its triggers are scanned.
    fn go(&mut self, o: Ref, to: u8, cause: Cause) {
        let ev = Event::zone_move(0, o.to_u32(), pack_dest(to, Pos::Top), cause);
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
    /// A card `card` of seat `s` onto the battlefield, not summoning sick.
    fn ready(&mut self, s: u8, card: u16) -> Ref {
        let o = self.lib(s, card);
        self.go(o, zone::battlefield(4), Cause::Effect);
        let o = Ref {
            slot: o.slot,
            incarnation: self.g.slots[usize::from(o.slot)].incarnation,
        };
        self.g.slots[usize::from(o.slot)].status &= !status::SICK;
        o
    }
    /// Power, keywords of `o` after the layers.
    fn chars(&mut self, o: Ref) -> (i16, u64) {
        self.with(|cx| {
            cx.pull(ViewId::Chars).unwrap();
            let v = cx.d.view();
            let s = usize::from(o.slot);
            let e = chars::get(&v, s).unwrap();
            (chars::power(&v, s).unwrap(), chars::keywords(&e))
        })
    }
    fn records(&self) -> usize {
        let n = self.g.ce.len();
        (0..n)
            .filter(|&k| self.g.ce_free[k / 32] & (1 << (k % 32)) == 0)
            .count()
    }
    fn count(&mut self, z: u8, card: u16) -> usize {
        let r = self.g.regions();
        zone::segment(r.order, r.zones, r.index, z)
            .iter()
            .filter(|&&x| r.slots[x as usize].card == card)
            .count()
    }
    /// Passes (entry 0 or DONE) until the stack holds the trigger at a
    /// priority decision, choosing `target` for it when asked.
    fn put_on_stack(&mut self, target: Ref) {
        let mut o = self.step();
        for _ in 0..40 {
            let Outcome::Decision(d) = o else {
                panic!("{o:?}")
            };
            if d.kind == DecisionKind::Priority && self.stack() > 0 {
                return;
            }
            let at = self
                .entry(&d, |c| {
                    class_of(c) == class::CHOOSE
                        && operand::target(legal::arg_of(c)) == operand::Ref::Object(target.slot)
                })
                .unwrap_or(0);
            o = self.apply(&d, at);
        }
        panic!("the trigger never reached the stack");
    }
    /// Passes priority until the stack is empty again.
    fn resolve(&mut self) {
        let mut o = self.step();
        for _ in 0..40 {
            let Outcome::Decision(d) = o else {
                panic!("{o:?}")
            };
            if d.kind == DecisionKind::Priority && self.stack() == 0 {
                return;
            }
            o = self.apply(&d, 0);
        }
        panic!("the stack never emptied");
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
            let at = self
                .entry(&d, |c| matches!(class_of(c), class::DONE | class::KEEP))
                .unwrap_or(0);
            o = self.apply(&d, at);
        }
        panic!("the effect never ended");
    }
}

fn pool() -> Option<Vec<Lowered>> {
    let Some(dir) = ogram::default_dir() else {
        println!("backup: SKIP: {}", ogram::ABSENT);
        return None;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    Some(lower::cached(&rel).expect("the faces decode"))
}

fn compiles(l: &Lowered) -> bool {
    gx_compile::layout::compile(&l.card, &gx_compile::filter::Subtypes::default()).is_ok()
}

/// A vanilla creature with power at least 1 whose mana value is at most its
/// power: a bearer for the granted trigger, and the card it returns.
fn bearer(pool: &[Lowered]) -> &Lowered {
    pool.iter()
        .find(|l| {
            l.card.is(CardType::Creature)
                && l.card.abilities.is_empty()
                && l.card.types.len() == 1
                && l.card.pt.is_some_and(|p| p.0 >= 1 && p.1 > 0)
                && l.card.cost.as_ref().is_some_and(|c| {
                    c.flex.is_empty()
                        && c.x == 0
                        && i16::from(c.value()) <= l.card.pt.map_or(0, |p| p.0)
                })
                && compiles(l)
        })
        .expect("a vanilla creature")
}

/// The book: the Backup creature (card 1) and the bearer (card 2); the flying
/// bit.
fn book(pool: &[Lowered]) -> (RealBook, u64) {
    let b = pool
        .iter()
        .find(|l| l.oracle_id == BACKUP)
        .expect("the Backup card lowers");
    let fly = b
        .card
        .abilities
        .iter()
        .find_map(|a| match a {
            Ability::Keyword(k) => Some(gx_compile::layout::keyword_bit(k.clone())),
            _ => None,
        })
        .expect("its printed keyword");
    (
        RealBook::of(&[b, bearer(pool)]).expect("the cards compile"),
        fly,
    )
}

/// The active seat's Backup creature entering with another creature on the
/// battlefield; `put_on_stack` picks `pick` of (backup, other) for its target.
fn setup(w: &mut W) -> (u8, Ref, Ref) {
    let a = w.active();
    let other = w.ready(a, 2);
    // The card the granted trigger can return.
    let dead = w.lib(a, 2);
    w.go(dead, zone::graveyard(usize::from(a)), Cause::Destroy);
    let backup = w.lib(a, 1);
    w.go(backup, zone::battlefield(4), Cause::Effect);
    let backup = Ref {
        slot: backup.slot,
        incarnation: w.g.slots[usize::from(backup.slot)].incarnation,
    };
    (a, backup, other)
}

/// CR 702.165a: Backup on itself puts the counter on it and grants nothing.
#[test]
fn backup_on_itself_gives_the_counter_and_no_grant() {
    let Some(pool) = pool() else { return };
    let (book, fly) = book(&pool);
    let mut w = W::new(book);
    let (_, backup, _) = setup(&mut w);
    let (p0, k0) = w.chars(backup);
    assert_eq!(k0 & fly, fly, "it has its own flying");
    w.put_on_stack(backup);
    w.resolve();
    let (p1, k1) = w.chars(backup);
    assert_eq!(p1, p0 + 1, "the +1/+1 counter");
    assert_eq!(k1, k0, "no grant: its own keywords only");
    assert_eq!(w.records(), 0, "no continuous effect was made");
}

/// CR 702.165a, 611.2a, 514.2, 603.3a: on another creature the counter and the
/// keyword; its attack trigger returns a card from its controller's graveyard;
/// after cleanup the grant is gone.
#[test]
fn backup_on_another_creature_grants_until_end_of_turn() {
    let Some(pool) = pool() else { return };
    let (book, fly) = book(&pool);
    let mut w = W::new(book);
    let (a, backup, other) = setup(&mut w);
    let (p0, k0) = w.chars(other);
    assert_eq!(k0 & fly, 0, "no flying before");
    w.put_on_stack(other);
    w.resolve();
    let (p1, k1) = w.chars(other);
    assert_eq!(p1, p0 + 1, "the +1/+1 counter");
    assert_eq!(k1 & fly, fly, "flying this turn");
    assert_eq!(w.records(), 1, "one continuous effect (611.2c)");
    let _ = backup;
    // Attacking, the other creature's granted trigger returns the dead card.
    let (gy, bf) = (
        w.count(zone::graveyard(usize::from(a)), 2),
        w.count(zone::battlefield(4), 2),
    );
    let o = w.step();
    let Outcome::Decision(d) = w.until(o, |_, d| d.kind == DecisionKind::DeclareAttackers) else {
        panic!("no attack declaration")
    };
    let at = w
        .entry(&d, |c| {
            class_of(c) == class::ATTACK && (c >> 12) & 0xFFF == u32::from(other.slot)
        })
        .expect("the attack is offered");
    let o = w.apply(&d, at);
    let Outcome::Decision(d) = o else {
        panic!("{o:?}")
    };
    let o = w.apply(&d, d.count - 1);
    w.until(o, |w, d| {
        d.kind == DecisionKind::DeclareBlockers || w.count(zone::graveyard(usize::from(a)), 2) < gy
    });
    assert_eq!(w.count(zone::graveyard(usize::from(a)), 2), gy - 1);
    assert_eq!(w.count(zone::battlefield(4), 2), bf + 1);
    w.past_cleanup();
    let (p2, k2) = w.chars(other);
    assert_eq!(p2, p1, "the counter stays");
    assert_eq!(k2 & fly, 0, "the grant is gone at cleanup");
}

/// CR 702.165d, 611.2c: the Backup creature leaves the battlefield with its
/// trigger on the stack; the target still gets the counter and the grant.
#[test]
fn the_grant_is_fixed_when_the_trigger_is_put_on_the_stack() {
    let Some(pool) = pool() else { return };
    let (book, fly) = book(&pool);
    let mut w = W::new(book);
    let (a, backup, other) = setup(&mut w);
    let (p0, _) = w.chars(other);
    w.put_on_stack(other);
    w.go(backup, zone::graveyard(usize::from(a)), Cause::Destroy);
    w.resolve();
    let (p1, k1) = w.chars(other);
    assert_eq!(p1, p0 + 1, "the +1/+1 counter");
    assert_eq!(k1 & fly, fly, "flying this turn");
}
