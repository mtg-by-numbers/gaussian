//! Payments an instruction makes, proved on a real card (w11-pay; CR 118.12,
//! 608.2c, 601.2g, 601.2h): the card is chosen by its shape (never by name),
//! lowered (`gx-front::lower::pay`), compiled (`gx-compile::routine::pay`),
//! linked into the program with its cost entry (`RealBook::cost_ability`)
//! and played through the engine under the armed checking allocator (zero
//! allocations). Prints counts only. Skips, saying so, when the release is
//! absent.
//!
//! - a creature with "when this enters, you may pay [mana]; if you do,
//!   [step]": the controller is asked as the trigger resolves; yes pays
//!   from the pool's sources and performs the step, no does neither
//!   (CR 118.12, 608.2c).

gx_alloc::install!();

use gx_bench::real::RealBook;
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::legal::{self, arg_of, class, class_of};
use gx_front::ir::ability::{Ability, TriggerEvent};
use gx_front::ir::cost::CostPart;
use gx_front::ir::effect::Effect;
use gx_front::ir::filter::{CardType, Filter, ObjRef, PlayerRef, PlayerSet, Zone};
use gx_front::ir::flow::Cond;
use gx_front::ir::value::Value;
use gx_front::lower::{self, Lowered};
use gx_front::ogram;
use gx_state::event::{EmitStore, Event};
use gx_state::journal::NoJournal;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef as Ref, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::Program;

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
    /// (life, hand, library, battlefield permanents) of seat `s`.
    fn measure(&self, s: u8) -> (i32, i32, i32, i32) {
        let perms = (0..self.g.slots.len())
            .filter(|&i| {
                let sl = &self.g.slots[i];
                sl.zone == zone::battlefield(4) && sl.owner() == s
            })
            .count();
        (
            self.life(s),
            self.hand(s) as i32,
            self.library(s) as i32,
            perms as i32,
        )
    }
    /// Permanents of seat `s` that are tapped.
    fn tapped(&self, s: u8) -> u32 {
        let r = &self.g;
        (0..r.slots.len())
            .filter(|&i| {
                let sl = &r.slots[i];
                sl.zone == zone::battlefield(4)
                    && sl.owner() == s
                    && sl.status & gx_state::zone::status::TAPPED != 0
            })
            .count() as u32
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
    /// Whether `d` is a payment's question: optional leading ready mana
    /// abilities (`class::MANA`, CR 605.3a) then no and yes (`CHOOSE | 0`,
    /// `CHOOSE | 1`), or a discard's pick list: a pick per card in hand, then
    /// `DONE` to decline.
    fn is_question(&mut self, d: &Decision) -> bool {
        let (l, n) = self.list(d);
        d.kind == DecisionKind::Choose
            && ((n >= 2
                && l[n - 2] == legal::code(class::CHOOSE, 0)
                && l[n - 1] == legal::code(class::CHOOSE, 1)
                && l[..n - 2].iter().all(|&x| class_of(x) == class::MANA))
                || (n >= 2
                    && class_of(l[n - 1]) == class::DONE
                    && l[..n - 1].iter().all(|&x| class_of(x) == class::CHOOSE)))
    }
    /// Plays from `o` until the stack is empty at a priority decision; each
    /// payment question posed meanwhile goes to `ask` for its entry.
    fn settle(&mut self, mut o: Outcome, mut ask: impl FnMut(&mut Self, &Decision) -> u16) {
        for _ in 0..200 {
            let d = decision(o);
            if d.kind == DecisionKind::Priority && self.stack_len() == 0 {
                return;
            }
            let at = if self.is_question(&d) {
                let (l, n) = self.list(&d);
                // A pick list reads "yes" as the first pick, "no" as `DONE` (last).
                let pick_list = class_of(l[n - 1]) == class::DONE;
                let a = ask(self, &d);
                if pick_list {
                    (n as u16 - 1) * (1 - a)
                } else {
                    (n as u16 - 2) + a
                }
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

/// What a step measures for its controller: the (life, hand, library,
/// permanents) change when it is performed.
fn step_delta(e: &Effect) -> Option<(i32, i32, i32, i32)> {
    let you = PlayerSet::One(PlayerRef::You);
    match e {
        Effect::GainLife(p, Value::Fixed(n)) if *p == you => Some((*n, 0, 0, 0)),
        Effect::Draw(p, Value::Fixed(n)) if *p == you => Some((0, *n, -*n, 0)),
        Effect::Mill(p, Value::Fixed(n)) if *p == you => Some((0, 0, -*n, 0)),
        Effect::CreateTokens(t) if t.who == PlayerRef::You && t.count == Value::Fixed(1) => {
            Some((0, 0, 0, 1))
        }
        _ => None,
    }
}

/// What is paid.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Paid {
    /// Generic mana of this value.
    Mana(u8),
    /// One card discarded.
    Discard,
}

/// "When this enters, you may pay <cost>; if you do, <step>": the cost and
/// the step's change, for a permanent one of whose abilities that is.
fn enters_pay(l: &Lowered, must: bool) -> Option<(Paid, (i32, i32, i32, i32))> {
    l.card
        .abilities
        .iter()
        .find_map(|a| enters_pay_one(l, a, must))
}

/// [`enters_pay`] for one ability (`must`: the payment is not optional).
fn enters_pay_one(l: &Lowered, a: &Ability, must: bool) -> Option<(Paid, (i32, i32, i32, i32))> {
    let Ability::Triggered {
        event: TriggerEvent::ZoneChange { to, objects, .. },
        body,
    } = a
    else {
        return None;
    };
    let mut fs = Vec::new();
    leaves(objects, &mut fs);
    let this = fs.contains(&Filter::SameObject(ObjRef::Source));
    let [
        pay,
        Effect::If {
            cond: Cond::Paid(0),
            then,
            otherwise,
        },
    ] = body.effects.as_slice()
    else {
        return None;
    };
    let p = match (pay, must) {
        (Effect::Pay(p), false) | (Effect::PayMust(p), true) => p,
        _ => return None,
    };
    let paid = match p.cost.parts.as_slice() {
        [CostPart::Mana(m)] if m.x == 0 && m.pips == [0; 6] => Paid::Mana(m.generic),
        [
            CostPart::Discard {
                count: 1,
                filter: Filter::Any,
                random: false,
            },
        ] => Paid::Discard,
        _ => return None,
    };
    let [one] = then.as_slice() else {
        return None;
    };
    let ok = *to == Zone::Battlefield
        && this
        && body.targets.is_empty()
        && otherwise.is_empty()
        && !l.card.is(CardType::Land)
        && compiles(l);
    ok.then(|| step_delta(one).map(|d| (paid, d))).flatten()
}

/// What `card` does when it enters and its controller answers the payment's
/// question with `yes`: the (life, hand, library, permanents) change across
/// the question, the lands tapped by it and the questions posed. Armed.
fn play_pay(pool: &[Lowered], card: &Lowered, yes: bool) -> ((i32, i32, i32, i32), u32, u32) {
    let mut w = World::new(RealBook::of(&with_lands(pool, &[card])).unwrap());
    let armed = gx_alloc::check::arm();
    let d = w.first_priority();
    for s in 0..4u8 {
        w.lands(s, 2, 10);
        w.put(s, 1, zone::hand(usize::from(s)));
        // A second card, so a discard has one to pick after the cast.
        w.put(s, 1, zone::hand(usize::from(s)));
    }
    let (d, at) = w.until_cast(d);
    let me = d.seat;
    let o = w.apply(&d, at);
    let (mut asked, mut at_ask, mut tapped_ask) = (0u32, (0, 0, 0, 0), 0u32);
    w.settle(o, |w, q| {
        asked += 1;
        assert_eq!(q.seat, me, "the controller decides (CR 118.12)");
        at_ask = w.measure(me);
        tapped_ask = w.tapped(me);
        u16::from(yes)
    });
    let now = w.measure(me);
    let end = (
        now.0 - at_ask.0,
        now.1 - at_ask.1,
        now.2 - at_ask.2,
        now.3 - at_ask.3,
    );
    let tapped = w.tapped(me) - tapped_ask;
    assert_eq!(armed.disarm(), 0);
    (end, tapped, asked)
}

/// CR 118.12, 608.2c: an enters trigger's optional payment is asked of its
/// controller as it resolves; yes pays and performs the step, no does neither.
/// One card of each cost, chosen by shape.
#[test]
fn an_enters_trigger_asks_for_its_payment() {
    const CASES: &[(&str, Paid)] = &[
        ("1fc8b186-bb74-4fe1-a2da-e8ce3074f988", Paid::Mana(1)),
        ("004f82f0-74cc-4bc7-ab22-ab1a5247bc29", Paid::Discard),
    ];
    let Some(pool) = pool() else {
        println!("real_pay: SKIP: {}", ogram::ABSENT);
        return;
    };
    for &(id, want) in CASES {
        let card = pool
            .iter()
            .find(|l| l.oracle_id == id)
            .unwrap_or_else(|| panic!("pinned card {id} lowers"));
        let (paid, d) = enters_pay(card, false).expect("pinned enters-pay card compiles");
        assert!(
            matches!(
                (paid, want),
                (Paid::Mana(_), Paid::Mana(_)) | (Paid::Discard, Paid::Discard)
            ),
            "pinned card {id} payment kind"
        );
        // The step's change; a discard also leaves the hand.
        let hand = i32::from(paid == Paid::Discard);
        let yes_delta = (d.0, d.1 - hand, d.2, d.3);
        let (yes, tapped, asked) = play_pay(&pool, card, true);
        assert_eq!(asked, 1, "one question");
        assert_eq!(yes, yes_delta, "yes: the cost and the step");
        let cost = match paid {
            Paid::Mana(n) => u32::from(n),
            Paid::Discard => 0,
        };
        assert_eq!(tapped, cost, "yes: the mana is paid");
        let (no, tapped, asked) = play_pay(&pool, card, false);
        assert_eq!(asked, 1);
        assert_eq!(no, (0, 0, 0, 0), "no: nothing");
        assert_eq!(tapped, 0, "no: nothing is paid");
        println!("real_pay: enters pay proved, {paid:?}, step {d:?}");
    }
}

/// Whether `l` is "when this enters, you may discard a creature card; if you
/// don't, exile this" (the "unless you pay" shape, CR 118.12): a payment read
/// as `Cond::Not(Cond::Paid(0))`, in a creature that compiles.
fn enters_unless_discard(l: &Lowered) -> bool {
    l.card.abilities.iter().any(|a| {
        let Ability::Triggered {
            event: TriggerEvent::ZoneChange { to, objects, .. },
            body,
        } = a
        else {
            return false;
        };
        let mut fs = Vec::new();
        leaves(objects, &mut fs);
        let [
            Effect::Pay(p),
            Effect::If {
                cond: Cond::Not(n),
                then,
                otherwise,
            },
        ] = body.effects.as_slice()
        else {
            return false;
        };
        matches!(
            p.cost.parts.as_slice(),
            [CostPart::Discard {
                count: 1,
                filter: Filter::Type(CardType::Creature),
                random: false
            }]
        ) && **n == Cond::Paid(0)
            && matches!(then.as_slice(), [Effect::Move(..)])
            && otherwise.is_empty()
            && *to == Zone::Battlefield
            && fs.contains(&Filter::SameObject(ObjRef::Source))
            && body.targets.is_empty()
            && l.card.is(CardType::Creature)
            && compiles(l)
    })
}

/// What `card` does when it enters with a second copy in hand to discard and
/// its controller answers the payment's question with `yes`: the (life, hand,
/// library, permanents) change across the question and the questions posed.
fn play_unless(pool: &[Lowered], card: &Lowered, yes: bool) -> ((i32, i32, i32, i32), u32) {
    let mut w = World::new(RealBook::of(&with_lands(pool, &[card])).unwrap());
    let d = w.first_priority();
    for s in 0..4u8 {
        w.lands(s, 2, 10);
        w.put(s, 1, zone::hand(usize::from(s)));
        w.put(s, 1, zone::hand(usize::from(s)));
    }
    let (d, at) = w.until_cast(d);
    let me = d.seat;
    let o = w.apply(&d, at);
    let (mut asked, mut at_ask) = (0u32, (0, 0, 0, 0));
    w.settle(o, |w, q| {
        asked += 1;
        assert_eq!(q.seat, me, "the controller decides (CR 118.12)");
        at_ask = w.measure(me);
        u16::from(yes)
    });
    let now = w.measure(me);
    let end = (
        now.0 - at_ask.0,
        now.1 - at_ask.1,
        now.2 - at_ask.2,
        now.3 - at_ask.3,
    );
    (end, asked)
}

/// CR 118.12, 608.2c: an "unless you pay" payment (the ask carries
/// `PAY_UNLESS`) still has its cost entry (`RealBook::cost_ability`), so it is
/// asked as the trigger resolves. Yes discards the other copy and keeps the
/// permanent; no exiles it. A card chosen by shape.
#[test]
fn an_unless_payment_is_asked_and_has_its_cost_entry() {
    let Some(pool) = pool() else {
        println!("real_pay: SKIP: {}", ogram::ABSENT);
        return;
    };
    let card = pool
        .iter()
        .find(|l| enters_unless_discard(l))
        .expect("an enters-unless-discard creature compiles");
    let (yes, asked) = play_unless(&pool, card, true);
    assert_eq!(asked, 1, "the unless payment is asked");
    assert_eq!((yes.1, yes.3), (-1, 0), "yes: a card is discarded");
    let (no, asked) = play_unless(&pool, card, false);
    assert_eq!(asked, 1);
    assert_eq!((no.1, no.3), (0, -1), "no: the permanent is exiled");
    println!("real_pay: unless payment proved, {}", card.oracle_id);
}

/// Whether `l` has a triggered ability whose body is a must payment then a
/// step on `Cond::Paid(0)` (CR 118.12), and no other payment: a card that
/// compiles, chosen by shape.
fn must_pay_trigger(l: &Lowered) -> bool {
    let pays = |a: &Ability| format!("{a:?}").matches("Pay").count();
    l.card.abilities.iter().map(pays).sum::<usize>() == 2
        && l.card.abilities.iter().any(|a| {
            let Ability::Triggered { body, .. } = a else {
                return false;
            };
            matches!(
                body.effects.as_slice(),
                [
                    Effect::PayMust(_),
                    Effect::If {
                        cond: Cond::Paid(0),
                        ..
                    }
                ]
            )
        })
        && compiles(l)
}

/// CR 118.12, 118.1: a payment that is not optional (`Effect::PayMust`) has
/// its cost entry too, so the engine finds the cost it pays and `Cond::Paid`
/// can say it was paid. `RealBook::cost_ability` answers the key of the
/// resolving trigger (`TRIGGERS + card * 8 + i`, payment 0); a card chosen by
/// shape.
#[test]
fn a_must_payment_has_its_cost_entry() {
    let Some(pool) = pool() else {
        println!("real_pay: SKIP: {}", ogram::ABSENT);
        return;
    };
    let card = pool
        .iter()
        .find(|l| must_pay_trigger(l))
        .expect("a must-pay trigger card compiles");
    let book = RealBook::of(&with_lands(&pool, &[card])).unwrap();
    let n = book.row(1).expect("the card's row").triggers.len();
    let entries = (0..n as u16)
        .filter(|i| {
            book.cost_ability(gx_bench::real::TRIGGERS + 8 + i)
                .is_some()
        })
        .count();
    assert_eq!(entries, 1, "the must payment has one cost entry");
    println!("real_pay: must payment entry proved, {}", card.oracle_id);
}
