//! A ramp spell from card text, proved on real cards (w10-library; CR 701.23,
//! 701.24a, 400.6, 614.1d): a card is chosen by its shape (never by name),
//! lowered, compiled (`gx-compile::routine::library`), linked into the
//! program and played through the engine under the armed checking allocator
//! (zero allocations). Prints counts only. Skips, saying so, when the
//! release is absent.
//!
//! - "search your library for a basic land card, put it onto the
//!   battlefield tapped, then shuffle": the caster is asked once, among the
//!   lands of its library; the land enters tapped (no `Tap`), the library
//!   shrinks by one, and nothing else enters.

gx_alloc::install!();

use gx_bench::real::RealBook;
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::legal::{self, arg_of, class, class_of};
use gx_front::ir::ability::Ability;
use gx_front::ir::effect::Effect;
use gx_front::ir::filter::{CardType, Filter, PlayerRef, PlayerSet, Supertype};
use gx_front::ir::library::{Chosen, Dest, Library};
use gx_front::lower::{self, Lowered};
use gx_front::ogram;
use gx_state::event::{EmitStore, Event};
use gx_state::journal::NoJournal;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef as Ref, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};

type St = n4::Store;
type Dv = n4::Derived;
type J = NoJournal;

struct World {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    book: RealBook,
}

impl World {
    /// Four seats, each library 60 cards cycling the program's card ids,
    /// paid automatically.
    fn new(book: RealBook) -> Self {
        let mut w = Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            book,
        };
        w.g.set_rng(&Xoshiro256::from_seed(17));
        let ids = w.book.len() as u16;
        let deck: Vec<u16> = (0..60).map(|i| 1 + (i % ids)).collect();
        let decks: [&[u16]; 4] = [&deck; 4];
        w.with(|cx| {
            gx_core::control::game::start_with(
                cx,
                &gx_core::control::game::Setup {
                    decks: &decks,
                    life: 20,
                    format: 0,
                },
                gx_core::control::game::Options { autopay: true },
            )
            .unwrap();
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
    /// `n` lands (card ids from `from`, cycling five) onto seat `s`'s
    /// battlefield.
    fn lands(&mut self, s: u8, from: u16, n: usize) {
        for i in 0..n {
            self.put(s, from + (i % 5) as u16, zone::battlefield(4));
        }
    }
    /// The slots of the battlefield (no allocation: a fixed array and a count).
    fn battlefield(&mut self) -> ([u16; 128], usize) {
        let r = self.g.regions();
        let seg = zone::segment(r.order, r.zones, r.index, zone::battlefield(4));
        let mut out = [0u16; 128];
        let n = seg.len().min(128);
        out[..n].copy_from_slice(&seg[..n]);
        (out, n)
    }
    fn stack_len(&self) -> u32 {
        self.g.zones[zone::stack(4) as usize].len.into()
    }
    fn library(&self, s: u8) -> u32 {
        self.g.zones[zone::library(usize::from(s)) as usize]
            .len
            .into()
    }
    /// The entry this harness answers a decision with: keep a hand, declare
    /// no attacker or blocker, `DONE` in a mana window, else the first.
    fn plain(&mut self, d: &Decision) -> u16 {
        let (l, n) = self.list(d);
        let find = |c: u8| l[..n].iter().position(|&x| class_of(x) == c);
        let at = match d.kind {
            DecisionKind::Mulligan => find(class::KEEP),
            DecisionKind::DeclareAttackers | DecisionKind::DeclareBlockers => find(class::DONE),
            DecisionKind::Choose => find(class::DONE),
            _ => None,
        };
        at.unwrap_or(0) as u16
    }
    /// Steps to the first priority decision; `setup` runs there.
    fn first_priority(&mut self) -> Decision {
        let mut o = self.step();
        for _ in 0..200 {
            let Outcome::Decision(d) = o else {
                panic!("{o:?}")
            };
            if d.kind == DecisionKind::Priority {
                return d;
            }
            let at = self.plain(&d);
            o = self.apply(&d, at);
        }
        panic!("no priority");
    }
    /// From `d`, the first priority decision that offers to cast card 1.
    fn until_cast(&mut self, mut d: Decision) -> (Decision, u16) {
        for _ in 0..4000 {
            if d.kind == DecisionKind::Priority {
                let (l, n) = self.list(&d);
                let cast = l[..n].iter().position(|&c| {
                    class_of(c) == class::CAST
                        && self.g.slots[usize::from(gx_core::control::cast::split(arg_of(c)).0)]
                            .card
                            == 1
                });
                if let Some(i) = cast {
                    return (d, i as u16);
                }
            }
            let at = self.plain(&d);
            d = decision(self.apply(&d, at));
        }
        panic!("the spell is never offered");
    }
    /// Plays from `o` until the stack is empty at a priority decision; a
    /// choice posed meanwhile (the search's) picks its first candidate.
    fn settle(&mut self, mut o: Outcome) -> u32 {
        let mut asked = 0;
        for _ in 0..200 {
            let d = decision(o);
            if d.kind == DecisionKind::Priority && self.stack_len() == 0 {
                return asked;
            }
            let at = if d.kind == DecisionKind::Choose {
                asked += 1;
                let (l, n) = self.list(&d);
                assert!(n > 1, "candidates and DONE are listed");
                assert_eq!(class_of(l[0]), class::CHOOSE);
                0
            } else {
                self.plain(&d)
            };
            o = self.apply(&d, at);
        }
        panic!("the stack never emptied");
    }
}

fn decision(o: Outcome) -> Decision {
    match o {
        Outcome::Decision(d) => d,
        other => panic!("{other:?}"),
    }
}

fn pool() -> Option<Vec<Lowered>> {
    let dir = ogram::default_dir()?;
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    Some(lower::cached(&rel).expect("the faces decode"))
}

fn compiles(l: &Lowered) -> bool {
    gx_compile::layout::compile(&l.card, &gx_compile::filter::Subtypes::default()).is_ok()
}

/// `cards`, then one basic land of each type (CR 305.6), ids after them.
fn with_lands<'a>(pool: &'a [Lowered], cards: &[&'a Lowered]) -> Vec<&'a Lowered> {
    let mut v = cards.to_vec();
    for name in ["Plains", "Island", "Swamp", "Mountain", "Forest"] {
        let land = pool.iter().find(|l| {
            l.card.is(CardType::Land)
                && l.card.supertypes == [gx_front::ir::filter::Supertype::Basic]
                && l.card.subtypes == [name]
                && compiles(l)
        });
        v.push(land.expect("a basic land of each type"));
    }
    v
}

/// A spell whose whole body is "search for up to one card, put it onto the
/// battlefield tapped, shuffle": a ramp spell.
fn ramp(l: &Lowered) -> bool {
    let [Ability::Spell(b)] = l.card.abilities.as_slice() else {
        return false;
    };
    let [Effect::Library(s), Effect::Library(p), Effect::Library(h)] = b.effects.as_slice() else {
        return false;
    };
    let (
        Library::Search {
            max: 1,
            exact: false,
            filter,
            ..
        },
        Library::Put {
            from: Chosen::Selected(0),
            to: Dest::Battlefield,
            tapped: true,
            controller: PlayerRef::You,
        },
        Library::Shuffle(PlayerSet::One(PlayerRef::You)),
    ) = (&**s, &**p, &**h)
    else {
        return false;
    };
    // "A basic land card" (not a snow one, which the test's library lacks).
    let basic_land = Filter::AllOf(vec![
        Filter::Supertype(Supertype::Basic),
        Filter::Type(CardType::Land),
    ]);
    if *filter != basic_land {
        return false;
    }
    b.targets.is_empty() && !l.card.is(CardType::Land) && compiles(l)
}

/// CR 701.23a, 614.1d: the ramp spell resolves in a four-seat game; its
/// caster picks a land of its library, which enters tapped.
#[test]
fn a_ramp_spell_puts_a_land_onto_the_battlefield_tapped() {
    let Some(pool) = pool() else {
        println!("real_library: SKIP: {}", ogram::ABSENT);
        return;
    };
    const RAMP: &str = "8539f295-5d58-4436-a73a-b9277c4c7795";
    let spell = pool
        .iter()
        .find(|l| l.oracle_id == RAMP)
        .expect("pinned ramp spell lowers");
    assert!(ramp(spell), "pinned ramp spell compiles");
    let mut w = World::new(RealBook::of(&with_lands(&pool, &[spell])).unwrap());
    let armed = gx_alloc::check::arm();
    let d = w.first_priority();
    for s in 0..4u8 {
        w.lands(s, 2, 10);
        w.put(s, 1, zone::hand(usize::from(s)));
    }
    let (d, at) = w.until_cast(d);
    let me = d.seat;
    let before = w.battlefield();
    let lib = w.library(me);
    let o = w.apply(&d, at);
    let asked = w.settle(o);
    assert_eq!(asked, 1, "the caster is asked once");
    // The spell itself leaves for the graveyard; one land entered.
    let (now, n) = w.battlefield();
    let mut entered = 0;
    for &slot in &now[..n] {
        if before.0[..before.1].contains(&slot) {
            continue;
        }
        let sl = &w.g.slots[usize::from(slot)];
        assert!(sl.card >= 2, "only a land entered");
        assert!(sl.status & status::TAPPED != 0, "it entered tapped");
        assert_eq!(usize::from(sl.owner()), usize::from(me));
        entered += 1;
    }
    assert_eq!(entered, 1, "exactly one land entered");
    assert_eq!(w.library(me), lib - 1, "one card left the library");
    assert_eq!(armed.disarm(), 0);
    println!("real_library: ramp spell proved");
}
