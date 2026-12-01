//! A player discards cards, proved on real cards (w11-discard; CR 701.9a,
//! 701.9b): each card is chosen by its shape (never by name), lowered,
//! compiled (`gx-compile::routine::discard`) and played through the engine
//! under the armed checking allocator (zero allocations). Prints counts only.
//! Skips, saying so, when the release is absent.
//!
//! - a spell "target player discards N cards": the target (not the caster) is
//!   posed a choice of exactly N cards of its own hand, and discards them;
//! - a spell "each opponent discards N cards": each opponent chooses in turn,
//!   the caster is never asked.

gx_alloc::install!();

use gx_bench::real::RealBook;
use gx_core::control::kind::Topic;
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::legal::{self, arg_of, class, class_of};
use gx_front::ir::ability::Ability;
use gx_front::ir::discard::Discard;
use gx_front::ir::effect::Effect;
use gx_front::ir::filter::{CardType, PlayerRef, PlayerSet};
use gx_front::ir::value::Value;
use gx_front::lower::{self, Lowered};
use gx_front::ogram;
use gx_state::event::{EmitStore, Event};
use gx_state::journal::NoJournal;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef as Ref, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};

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
    fn stack_len(&self) -> u32 {
        self.g.zones[zone::stack(4) as usize].len.into()
    }
    fn hand(&self, s: u8) -> u32 {
        self.g.zones[zone::hand(usize::from(s)) as usize].len.into()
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

/// A spell whose one effect is "<players> discard N cards": (players, N, targets).
fn discard_spell(l: &Lowered) -> Option<(PlayerSet, u32, usize)> {
    let [Ability::Spell(b)] = l.card.abilities.as_slice() else {
        return None;
    };
    let [Effect::Discard(d)] = b.effects.as_slice() else {
        return None;
    };
    let Discard::Cards {
        players,
        count: Value::Fixed(n),
        random: false,
    } = &**d
    else {
        return None;
    };
    let ok = (l.card.is(CardType::Instant) || l.card.is(CardType::Sorcery)) && compiles(l);
    let n = u32::try_from(*n).ok()?;
    ok.then_some((*players, n, b.targets.len()))
}

/// Casts `card` from seat 0..3's turn; returns (the caster, the seats asked
/// a `Choose`, each seat's hand before and after the cast resolved).
fn play(pool: &[Lowered], card: &Lowered) -> (u8, [u8; 8], [u32; 4], [u32; 4]) {
    let mut w = World::new(RealBook::of(&with_lands(pool, &[card])).unwrap());
    let armed = gx_alloc::check::arm();
    let d = w.first_priority();
    for s in 0..4u8 {
        w.lands(s, 2, 10);
        for _ in 0..4 {
            w.put(s, 1, zone::hand(usize::from(s)));
        }
    }
    let (d, at) = w.until_cast(d);
    let me = d.seat;
    // The card cast leaves its hand first.
    let mut o = w.apply(&d, at);
    let before: [u32; 4] = std::array::from_fn(|s| w.hand(s as u8));
    let mut asked = [u8::MAX; 8];
    let mut n_asked = 0;
    for _ in 0..400 {
        let q = decision(o);
        if q.kind == DecisionKind::Priority && w.stack_len() == 0 {
            break;
        }
        let i = if q.topic == Topic::Target {
            // A target other than the caster.
            let (l, n) = w.list(&q);
            l[..n]
                .iter()
                .position(|&c| arg_of(c) as u8 != me && arg_of(c) < 4)
                .unwrap_or(0) as u16
        } else {
            if q.kind == DecisionKind::Choose {
                if let Some(a) = asked.get_mut(n_asked) {
                    *a = q.seat;
                }
                n_asked += 1;
            }
            w.plain(&q)
        };
        o = w.apply(&q, i);
    }
    let after: [u32; 4] = std::array::from_fn(|s| w.hand(s as u8));
    assert_eq!(armed.disarm(), 0);
    assert!(n_asked <= asked.len());
    (me, asked, before, after)
}

fn by_id<'a>(pool: &'a [Lowered], id: &str) -> &'a Lowered {
    pool.iter()
        .find(|l| l.oracle_id == id)
        .unwrap_or_else(|| panic!("pinned card {id} lowers"))
}

/// CR 701.9b: "target player discards N cards": the target, not the caster,
/// chooses N cards of its own hand; the caster's hand is untouched.
#[test]
fn the_target_player_chooses_what_it_discards() {
    const CARD: &str = "ad44cf74-b717-48fb-9fa2-77512024d76a";
    let Some(pool) = pool() else {
        println!("real_discard: SKIP: {}", ogram::ABSENT);
        return;
    };
    let me = PlayerSet::One(PlayerRef::Target(0));
    let card = by_id(&pool, CARD);
    let (p, n, t) = discard_spell(card).expect("pinned target-discard spell compiles");
    assert!(p == me && t == 1 && n >= 1, "pinned card shape");
    let (caster, asked, before, after) = play(&pool, card);
    let asked: Vec<u8> = asked.into_iter().filter(|&a| a != u8::MAX).collect();
    // One decision per card picked, all of them the target's.
    assert_eq!(asked.len() as u32, n, "N picks: {asked:?}");
    assert!(!asked.contains(&caster), "the caster is not asked");
    let t = asked[0];
    assert!(asked.iter().all(|&a| a == t), "one chooser: {asked:?}");
    assert_eq!(after[usize::from(t)], before[usize::from(t)] - n);
    for s in (0..4).filter(|&s| s != t as usize) {
        assert_eq!(after[s], before[s], "seat {s} keeps its hand");
    }
    println!("real_discard: target player discards {n}: proved");
}

/// CR 701.9b, 101.4: "each opponent discards N cards": each opponent chooses
/// its own cards in turn; the caster is never asked.
#[test]
fn each_opponent_chooses_what_it_discards() {
    const CARD: &str = "8386f43f-8106-415c-a9a6-7fd3f5b060f3";
    let Some(pool) = pool() else {
        println!("real_discard: SKIP: {}", ogram::ABSENT);
        return;
    };
    let opps = PlayerSet::Opponents(PlayerRef::You);
    let card = by_id(&pool, CARD);
    let (p, n, t) = discard_spell(card).expect("pinned opponents-discard spell compiles");
    assert!(p == opps && t == 0 && n >= 1, "pinned card shape");
    let (caster, asked, before, after) = play(&pool, card);
    let asked: Vec<u8> = asked.into_iter().filter(|&a| a != u8::MAX).collect();
    assert_eq!(
        asked.len() as u32,
        3 * n,
        "each opponent picks N: {asked:?}"
    );
    assert!(!asked.contains(&caster));
    for s in (0..4u8).filter(|&s| s != caster) {
        assert_eq!(asked.iter().filter(|&&a| a == s).count() as u32, n);
    }
    for s in 0..4usize {
        let lost = if s == usize::from(caster) { 0 } else { n };
        assert_eq!(after[s], before[s] - lost, "seat {s}");
    }
    println!("real_discard: each opponent discards {n}: proved");
}
