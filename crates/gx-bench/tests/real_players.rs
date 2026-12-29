//! "For each player" and "each opponent" instructions through the whole pipeline (w11-players;
//! CR 608.2c, 101.4, 102.3, 800.4a): an invented spell with a `ForEachPlayer` body is compiled
//! (`gx-compile::routine::players`), linked and played through the engine under the armed
//! checking allocator (zero allocations), with real basic lands to pay for it. The cards of the
//! pinned release that lower to the loop are counted by shape (never by name); none compiles
//! yet, so the loop's proof is the invented spells. Prints counts only. Skips, saying so, when
//! the release is absent.
//!
//! - "Stub Levy": each opponent loses 2 life and its controller gains 2 for each opponent;
//! - "Stub Round": each player draws a card;
//! - "Stub Keen": each player with less than 100 life gains 3, the life read through the bound
//!   player.

gx_alloc::install!();

use core::mem::offset_of;

use gx_bench::real::RealBook;
use gx_core::control::kind::Topic;
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::legal::{self, arg_of, class, class_of};
use gx_front::ir::ability::Ability;
use gx_front::ir::arith::Expr;
use gx_front::ir::cost::ManaCost;
use gx_front::ir::effect::{Body, Effect};
use gx_front::ir::filter::{CardType, PlayerRef, PlayerSet};
use gx_front::ir::players::{ForEach, Seats};
use gx_front::ir::value::Value;
use gx_front::lower::{self, Lowered};
use gx_front::ogram;
use gx_state::event::{EmitStore, Event};
use gx_state::journal::NoJournal;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::d13_multiplayer::SeatHeader;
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
    fn library(&self, s: u8) -> u32 {
        self.g.zones[zone::library(usize::from(s)) as usize]
            .len
            .into()
    }
    fn life(&self, s: u8) -> i32 {
        self.g.seats[usize::from(s)].life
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
    /// From `d`, the first priority decision of `s`'s turn.
    fn play_to_turn_of(&mut self, mut d: Decision, s: u8) -> Decision {
        for _ in 0..4000 {
            if self.active() == s && d.kind == DecisionKind::Priority {
                return d;
            }
            let at = self.plain(&d);
            d = decision(self.apply(&d, at));
        }
        panic!("seat {s}'s turn never came");
    }
    fn active(&mut self) -> u8 {
        self.g.regions().header.seat_fields[offset_of!(SeatHeader, active)]
    }
    /// Plays from `o` until the stack is empty at a priority decision; each
    /// yes-or-no question posed meanwhile goes to `ask` for its entry.
    fn settle(&mut self, mut o: Outcome, mut ask: impl FnMut(&mut Self, &Decision) -> u16) {
        for _ in 0..200 {
            let d = decision(o);
            if d.kind == DecisionKind::Priority && self.stack_len() == 0 {
                return;
            }
            let at = if d.topic == Topic::YesNo {
                ask(self, &d)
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

fn you() -> PlayerSet {
    PlayerSet::One(PlayerRef::You)
}

fn bound() -> PlayerSet {
    PlayerSet::One(PlayerRef::Bound(0))
}

fn each(seats: Seats, body: Vec<Effect>) -> Effect {
    Effect::ForEachPlayer(Box::new(ForEach {
        binding: 0,
        seats,
        body,
    }))
}

/// An invented instant costing {1} with these effects.
fn instant(effects: Vec<Effect>) -> Lowered {
    Lowered {
        oracle_id: "stub".into(),
        name: "stub".into(),
        kinds: Default::default(),
        card: gx_front::ir::card::Card {
            lights: 0,
            stickers: None,
            types: vec![CardType::Instant],
            supertypes: vec![],
            subtypes: vec![],
            cost: Some(ManaCost {
                generic: 1,
                ..ManaCost::default()
            }),
            pt: None,
            abilities: vec![Ability::Spell(Body {
                targets: vec![],
                effects,
                ..Default::default()
            })],
            paragraphs: Vec::new(),
        },
        ..Default::default()
    }
}

type Totals = [(i32, i32, i32); 4];

/// Casts `card` (card id 1) from the first seat that offers it with ten lands each and returns that
/// seat and what each seat's (life, hand, library) changed by across its resolution.
fn play(pool: &[Lowered], card: &Lowered) -> (u8, Totals) {
    let mut w = World::new(RealBook::of(&with_lands(pool, &[card])).unwrap());
    let armed = gx_alloc::check::arm();
    let d = w.first_priority();
    for s in 0..4u8 {
        w.lands(s, 2, 10);
        w.put(s, 1, zone::hand(usize::from(s)));
    }
    let (d, at) = w.until_cast(d);
    let me = d.seat;
    let o = w.apply(&d, at);
    let now = |w: &World| -> Totals {
        core::array::from_fn(|s| {
            let s = s as u8;
            (w.life(s), w.hand(s) as i32, w.library(s) as i32)
        })
    };
    let before = now(&w);
    w.settle(o, |_, _| 0);
    let after = now(&w);
    assert_eq!(armed.disarm(), 0);
    let delta = core::array::from_fn(|s| {
        (
            after[s].0 - before[s].0,
            after[s].1 - before[s].1,
            after[s].2 - before[s].2,
        )
    });
    (me, delta)
}

/// CR 102.2, 608.2c: "each opponent loses 2 life and you gain 2 for each opponent": three seats
/// lose 2, the controller gains 6.
#[test]
fn a_levy_compiles_and_runs() {
    let Some(pool) = pool() else {
        println!("real_players: SKIP: {}", ogram::ABSENT);
        return;
    };
    let gain = Value::Expr(Box::new(Expr::Mul(
        Value::Fixed(2),
        Value::Expr(Box::new(Expr::Players(PlayerSet::Opponents(
            PlayerRef::You,
        )))),
    )));
    let levy = instant(vec![
        each(
            Seats::Opponents,
            vec![Effect::LoseLife(bound(), Value::Fixed(2))],
        ),
        Effect::GainLife(you(), gain),
    ]);
    assert!(compiles(&levy), "the loop compiles");
    let (me, got) = play(&pool, &levy);
    for (s, g) in got.iter().enumerate() {
        let want = if s == usize::from(me) { 6 } else { -2 };
        assert_eq!(g.0, want, "seat {s}'s life");
    }
    println!("real_players: levy proved");
}

/// CR 608.2c, 101.4: "each player draws a card": all four seats, the controller's included.
#[test]
fn a_round_draws_at_every_seat() {
    let Some(pool) = pool() else {
        println!("real_players: SKIP: {}", ogram::ABSENT);
        return;
    };
    let round = instant(vec![each(
        Seats::All,
        vec![Effect::Draw(bound(), Value::Fixed(1))],
    )]);
    assert!(compiles(&round));
    let (me, got) = play(&pool, &round);
    for (s, g) in got.iter().enumerate() {
        // The caster's card left its hand when the spell was cast, before the measure.
        assert_eq!((g.1, g.2), (1, -1), "seat {s} (caster {me}) drew one card");
    }
    println!("real_players: round proved");
}

/// A condition and a number read the bound player (CR 608.2c): "each player with less than 100
/// life gains 3 life", the test an `If` in the loop's body.
#[test]
fn the_bound_player_is_read_through_numbers_and_conditions() {
    let Some(pool) = pool() else {
        println!("real_players: SKIP: {}", ogram::ABSENT);
        return;
    };
    let life = Value::Expr(Box::new(Expr::Life(PlayerRef::Bound(0))));
    let keen = instant(vec![each(
        Seats::All,
        vec![Effect::If {
            cond: gx_front::ir::flow::Cond::Compare(
                life,
                gx_front::ir::value::Cmp::Lt,
                Value::Fixed(100),
            ),
            then: vec![Effect::GainLife(bound(), Value::Fixed(3))],
            otherwise: vec![],
        }],
    )]);
    assert!(compiles(&keen));
    let (_, got) = play(&pool, &keen);
    assert_eq!(got.map(|g| g.0), [3; 4], "each seat gained 3");
    println!("real_players: keen proved");
}

/// A creature whose one ability is "{T}: for each player, deal damage to it equal to half its
/// life, rounded down", the amount read through the bound player (CR 608.2c, 107.1a).
fn half_life(l: &Lowered) -> bool {
    use gx_front::ir::arith::Round;
    use gx_front::ir::cost::CostPart;
    use gx_front::ir::effect::Recipient;
    let [Ability::Activated { cost, body: b, .. }] = l.card.abilities.as_slice() else {
        return false;
    };
    let [Effect::ForEachPlayer(x)] = b.effects.as_slice() else {
        return false;
    };
    let k = x.binding;
    let half = Value::Expr(Box::new(Expr::Div(
        Value::Expr(Box::new(Expr::Life(PlayerRef::Bound(k)))),
        Value::Fixed(2),
        Round::Down,
    )));
    let [Effect::Damage { to, amount }] = x.body.as_slice() else {
        return false;
    };
    l.card.is(CardType::Creature)
        && cost.parts == [CostPart::Tap]
        && x.seats == Seats::All
        && *to == Recipient::Players(PlayerSet::One(PlayerRef::Bound(k)))
        && *amount == half
        && compiles(l)
}

/// CR 608.2c, 107.1a, 102.1: the creature's ability, activated once it has been under its
/// controller's control since the turn began, deals half of each seat's life, the controller's
/// included.
#[test]
fn a_real_half_life_ability_reads_each_seat() {
    let Some(pool) = pool() else {
        println!("real_players: SKIP: {}", ogram::ABSENT);
        return;
    };
    const CARD: &str = "b68e965a-96f4-447a-99be-35dbd27846e9";
    let card = pool
        .iter()
        .find(|l| l.oracle_id == CARD)
        .expect("pinned half-life creature lowers");
    assert!(half_life(card), "pinned half-life creature compiles");
    let mut w = World::new(RealBook::of(&with_lands(&pool, &[card])).unwrap());
    let armed = gx_alloc::check::arm();
    let d = w.first_priority();
    let owner = (w.active() + 1) % 4;
    w.put(owner, 1, zone::battlefield(4));
    let d = w.play_to_turn_of(d, owner);
    let (l, n) = w.list(&d);
    let at = l[..n]
        .iter()
        .position(|&c| class_of(c) == class::ACTIVATE)
        .expect("the ability is offered");
    let before: [i32; 4] = core::array::from_fn(|s| w.life(s as u8));
    let o = w.apply(&d, at as u16);
    w.settle(o, |_, _| 0);
    let after: [i32; 4] = core::array::from_fn(|s| w.life(s as u8));
    assert_eq!(armed.disarm(), 0);
    for (b, a) in before.iter().zip(&after) {
        assert_eq!(*a, b - b / 2, "half of {b} is lost");
    }
    println!("real_players: half life proved");
}

/// The cards of the release that lower to the loop, and how many of them compile: counts only.
#[test]
fn the_release_cards_with_the_loop_are_counted() {
    let Some(pool) = pool() else {
        println!("real_players: SKIP: {}", ogram::ABSENT);
        return;
    };
    fn has_loop(es: &[Effect]) -> bool {
        es.iter().any(|e| matches!(e, Effect::ForEachPlayer(_)))
    }
    let with: Vec<&Lowered> = pool
        .iter()
        .filter(|l| {
            l.card.abilities.iter().any(|a| match a {
                Ability::Spell(b) | Ability::Triggered { body: b, .. } => has_loop(&b.effects),
                Ability::Activated { body: b, .. } => has_loop(&b.effects),
                _ => false,
            })
        })
        .collect();
    let compiled = with.iter().filter(|l| compiles(l)).count();
    println!("real_players: lowered {} compiled {compiled}", with.len());
}
