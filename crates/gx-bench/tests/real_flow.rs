//! Conditions, "you may" and intervening "if" from card text, proved on real
//! cards (w7-flow; CR 608.2c, 608.2d, 603.4): each card is chosen by its
//! shape (never by name), lowered, compiled (`gx-compile::routine::flow`),
//! linked into the program with its trigger-time condition
//! (`RealBook::trigger_cond`) and played through the engine under the armed
//! checking allocator (zero allocations). Prints counts only. Skips, saying
//! so, when the release is absent.
//!
//! - a creature with "when this enters, you may ...": the controller is
//!   asked inside the trigger's resolution; yes performs the step, no skips
//!   it (CR 608.2d);
//! - a spell "if you control a creature with power N or greater, gain A
//!   life; otherwise gain B": each branch, by the board (CR 608.2c);
//! - "at the beginning of your upkeep, if you control N or more lands":
//!   with N - 1 lands it does not trigger, with N it does (CR 603.4).

gx_alloc::install!();

use core::mem::offset_of;

use gx_bench::real::RealBook;
use gx_core::control::kind::Topic;
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::legal::{self, arg_of, class, class_of};
use gx_front::ir::ability::{Ability, Step, TriggerEvent};
use gx_front::ir::effect::Effect;
use gx_front::ir::filter::{CardType, Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Prop, Zone};
use gx_front::ir::flow::Cond;
use gx_front::ir::value::{Cmp, Value};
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
    fn active(&mut self) -> u8 {
        self.g.regions().header.seat_fields[offset_of!(SeatHeader, active)]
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

/// Every leaf of a filter's `AllOf` nesting.
fn leaves(f: &Filter, out: &mut Vec<Filter>) {
    match f {
        Filter::AllOf(v) => v.iter().for_each(|x| leaves(x, out)),
        x => out.push(x.clone()),
    }
}

/// What a "you may" step measures for its controller: (life, hand, library)
/// change when it is performed.
fn step_delta(e: &Effect) -> Option<(i32, i32, i32)> {
    let you = PlayerSet::One(PlayerRef::You);
    match e {
        Effect::GainLife(p, Value::Fixed(n)) if *p == you => Some((*n, 0, 0)),
        Effect::Draw(p, Value::Fixed(n)) if *p == you => Some((0, *n, -*n)),
        Effect::Mill(p, Value::Fixed(n)) if *p == you => Some((0, 0, -*n)),
        _ => None,
    }
}

/// A creature whose one ability past keywords is "when this enters, you
/// may <step>", the step one of [`step_delta`]'s.
fn enters_may(l: &Lowered) -> Option<(i32, i32, i32)> {
    let mut rest = l
        .card
        .abilities
        .iter()
        .filter(|a| !matches!(a, Ability::Keyword(_)));
    let (
        Some(Ability::Triggered {
            event: TriggerEvent::ZoneChange { to, objects, .. },
            body,
        }),
        None,
    ) = (rest.next(), rest.next())
    else {
        return None;
    };
    let mut fs = Vec::new();
    leaves(objects, &mut fs);
    let this = fs.contains(&Filter::SameObject(ObjRef::Source));
    let [Effect::May(steps)] = body.effects.as_slice() else {
        return None;
    };
    let [one] = steps.as_slice() else {
        return None;
    };
    let ok = *to == Zone::Battlefield && this && body.targets.is_empty();
    (ok && l.card.is(CardType::Creature) && compiles(l))
        .then(|| step_delta(one))
        .flatten()
}

/// Casts the "enters, you may" creature, answers its question with `yes`;
/// returns the (life, hand, library) change across the question and the
/// questions posed.
fn play_may(pool: &[Lowered], card: &Lowered, yes: bool) -> ((i32, i32, i32), u32) {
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
    let (mut asked, mut at_ask) = (0u32, (0, 0, 0));
    let mut end = (0, 0, 0);
    w.settle(o, |w, q| {
        asked += 1;
        assert_eq!(q.seat, me, "the controller decides (CR 608.2d)");
        at_ask = (w.life(me), w.hand(me) as i32, w.library(me) as i32);
        u16::from(yes)
    });
    end.0 = w.life(me) - at_ask.0;
    end.1 = w.hand(me) as i32 - at_ask.1;
    end.2 = w.library(me) as i32 - at_ask.2;
    assert_eq!(armed.disarm(), 0);
    (end, asked)
}

fn by_id<'a>(pool: &'a [Lowered], id: &str) -> &'a Lowered {
    pool.iter()
        .find(|l| l.oracle_id == id)
        .unwrap_or_else(|| panic!("pinned card {id} lowers"))
}

/// CR 608.2d, 603.6a: an enters trigger's "you may" is asked of its
/// controller as it resolves; yes performs the step, no skips it.
#[test]
fn an_enters_trigger_asks_its_controller() {
    const CARD: &str = "43ccc568-2509-49b6-99d7-c56900d1565a";
    let Some(pool) = pool() else {
        println!("real_flow: SKIP: {}", ogram::ABSENT);
        return;
    };
    let card = by_id(&pool, CARD);
    let delta = enters_may(card).expect("pinned enters-may creature compiles");
    let (yes, asked) = play_may(&pool, card, true);
    assert_eq!(asked, 1, "one question");
    assert_eq!(yes, delta, "yes: the step");
    let (no, asked) = play_may(&pool, card, false);
    assert_eq!(asked, 1);
    assert_eq!(no, (0, 0, 0), "no: nothing");
    println!("real_flow: enters may proved, step {delta:?}");
}

/// A spell "if you control a creature with power K or greater, gain A life;
/// otherwise gain B": (K, A, B).
fn power_if(l: &Lowered) -> Option<(i16, i32, i32)> {
    let [Ability::Spell(b)] = l.card.abilities.as_slice() else {
        return None;
    };
    let (
        [
            Effect::If {
                cond,
                then,
                otherwise,
            },
        ],
        [],
    ) = (b.effects.as_slice(), b.targets.as_slice())
    else {
        return None;
    };
    let you = PlayerSet::One(PlayerRef::You);
    let ([Effect::GainLife(p, Value::Fixed(a))], [Effect::GainLife(q, Value::Fixed(c))]) =
        (then.as_slice(), otherwise.as_slice())
    else {
        return None;
    };
    let Cond::Compare(Value::Count(s), Cmp::Ge, Value::Fixed(1)) = cond else {
        return None;
    };
    let ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter,
    } = &**s
    else {
        return None;
    };
    let mut fs = Vec::new();
    leaves(filter, &mut fs);
    let mut k = None;
    for f in &fs {
        match f {
            Filter::Permanent | Filter::Type(CardType::Creature) => {}
            Filter::Controller(gx_front::ir::filter::Relation::You) => {}
            Filter::Compare(Prop::Power, Cmp::Ge, Value::Fixed(n)) => k = i16::try_from(*n).ok(),
            _ => return None,
        }
    }
    let ok = *p == you && *q == you && a != c && compiles(l);
    ok.then_some((k?, *a, *c))
}

/// A creature with no abilities and power at least `k`.
fn vanilla(l: &Lowered, k: i16) -> bool {
    l.card.types == [CardType::Creature]
        && l.card.abilities.is_empty()
        && l.card.pt.is_some_and(|(p, t)| p >= k && t > 0)
        && compiles(l)
}

/// CR 608.2c: the spell's count condition is tested as it resolves: with
/// only lands, the `otherwise` branch; with a big enough creature, `then`.
#[test]
fn a_spell_with_a_count_if_takes_each_branch() {
    const SPELL: &str = "f70f1f2e-7277-4bc9-b0bb-b44a1da2c62f";
    const BIG: &str = "009a8e38-74d0-4b4a-b8ca-62c9f3183531";
    let Some(pool) = pool() else {
        println!("real_flow: SKIP: {}", ogram::ABSENT);
        return;
    };
    let spell = by_id(&pool, SPELL);
    let (k, a, b) = power_if(spell).expect("pinned count-if spell compiles");
    let big = by_id(&pool, BIG);
    assert!(vanilla(big, k), "pinned vanilla creature compiles");
    for with_big in [false, true] {
        let mut cards = with_lands(&pool, &[spell]);
        cards.push(big);
        let big_id = cards.len() as u16;
        let mut w = World::new(RealBook::of(&cards).unwrap());
        let armed = gx_alloc::check::arm();
        let d = w.first_priority();
        for s in 0..4u8 {
            w.lands(s, 2, 10);
            w.put(s, 1, zone::hand(usize::from(s)));
            if with_big {
                w.put(s, big_id, zone::battlefield(4));
            }
        }
        let (d, at) = w.until_cast(d);
        let me = d.seat;
        let before = w.life(me);
        let o = w.apply(&d, at);
        w.settle(o, |_, _| 0);
        let want = if with_big { a } else { b };
        assert_eq!(
            w.life(me) - before,
            want,
            "a creature of power {k}+: {with_big}"
        );
        assert_eq!(armed.disarm(), 0);
    }
    println!("real_flow: count if proved, power {k}, then {a}, otherwise {b}");
}

/// "At the beginning of your upkeep, if you control N or more lands, ...":
/// N, for a permanent whose one ability that is.
fn upkeep_lands(l: &Lowered) -> Option<i32> {
    let [
        Ability::Triggered {
            event:
                TriggerEvent::Step {
                    step: Step::Upkeep,
                    players,
                },
            body,
        },
    ] = l.card.abilities.as_slice()
    else {
        return None;
    };
    let Some(Effect::Intervening(Cond::Compare(Value::Count(s), Cmp::Ge, Value::Fixed(n)))) =
        body.effects.first()
    else {
        return None;
    };
    let ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter,
    } = &**s
    else {
        return None;
    };
    let mut fs = Vec::new();
    leaves(filter, &mut fs);
    fs.sort();
    let mut want = vec![
        Filter::Permanent,
        Filter::Type(CardType::Land),
        Filter::Controller(gx_front::ir::filter::Relation::You),
    ];
    want.sort();
    let ok = *players == PlayerSet::One(PlayerRef::You)
        && fs == want
        && body.targets.is_empty()
        && !l.card.is(CardType::Land)
        && compiles(l);
    ok.then_some(*n)
}

/// CR 603.4: the intervening "if" is tested when the upkeep begins: with
/// N - 1 lands the ability does not trigger, with N it does.
#[test]
fn an_upkeep_trigger_with_an_intervening_count() {
    const CARD: &str = "b6fb79c3-cd32-4045-8177-e52841eea65b";
    let Some(pool) = pool() else {
        println!("real_flow: SKIP: {}", ogram::ABSENT);
        return;
    };
    let card = by_id(&pool, CARD);
    let n = upkeep_lands(card).expect("pinned upkeep-lands card compiles");
    let n = usize::try_from(n).unwrap();
    for lands in [n - 1, n] {
        let mut w = World::new(RealBook::of(&with_lands(&pool, &[card])).unwrap());
        let armed = gx_alloc::check::arm();
        let d = w.first_priority();
        let me = (w.active() + 1) % 4;
        w.put(me, 1, zone::battlefield(4));
        w.lands(me, 2, lands);
        let d = w.play_to_turn_of(d, me);
        let want = u32::from(lands >= n);
        assert_eq!(w.stack_len(), want, "{lands} lands of {n}");
        assert_eq!(armed.disarm(), 0);
        let _ = d;
    }
    println!("real_flow: intervening land count proved, N = {n}");
}
