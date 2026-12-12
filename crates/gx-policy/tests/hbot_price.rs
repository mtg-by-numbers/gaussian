//! What `hbot` taps for a crew cost (CR 702.122a): it stops as soon as the cost
//! is met, and taps the fewest and then the smallest creatures that meet it.
//! Every other answer of the activation is the engine's. Invented cards: card 1
//! is a vehicle with crew 3, card `BASE + p` a creature of power `p`.

gx_alloc::install!();

use gx_compile::layout::types::{ARTIFACT, CREATURE};
use gx_core::control::game::{self, Setup};
use gx_core::control::step::id::MAIN1;
use gx_core::control::{
    Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, activate, apply, step,
};
use gx_core::legal::{self, class, code};
use gx_encode::facts::CardFacts;
use gx_policy::{Attach, Hbot, Policy, answer_with_facts};
use gx_prog::filter::Filter;
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Ability, Leg, Spell, Timing, leg};
use gx_state::event::{Event, EventKind, emit};
use gx_state::journal::{FullLog, FullLogError, FullMark, NoJournal};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::{Face, Part, Program, Static};
use gx_view::derive::{Buffer, ViewId};

type J = NoJournal;
type Cx<'a, 'e> = Ctx<'a, 'e, J, NoLog, n4::Store, StoreRng>;

const VEHICLE: u16 = 1;
const ROUTINE: u16 = 7;
const CREW: [Leg; 1] = [Leg {
    kind: leg::TAP_POWER,
    n: 3,
    filter: Filter::ANY,
}];
/// A creature of power `card - BASE`.
const BASE: u16 = 100;
const CARDS: u16 = BASE + 9;

struct Book([Op; 2]);

impl Book {
    fn new() -> Self {
        let mut ops = [Op::ZERO; 2];
        assemble("RET", &mut ops).unwrap();
        Self(ops)
    }
}

impl Program for Book {
    fn face(&self, card: u16, _: u8) -> Face {
        let power = card.saturating_sub(BASE) as i16;
        Face {
            types: if card > BASE { CREATURE } else { ARTIFACT },
            power,
            toughness: power,
            ..Face::default()
        }
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }
    fn part(&self, _: u16, _: u8) -> Option<Part> {
        None
    }
    fn ability(&self, card: u16, _: u8, i: u8) -> Option<Ability<'_>> {
        (card == VEHICLE && i == 0)
            .then(|| self.ability_by_routine(ROUTINE))
            .flatten()
    }
    fn ability_by_routine(&self, routine: u16) -> Option<Ability<'_>> {
        (routine == ROUTINE).then_some(Ability {
            any_player: false,
            cost: [0; 8],
            tap: false,
            mana: false,
            effect: Spell {
                ops: &self.0,
                timing: Timing::Instant,
                routine: ROUTINE,
                regs: 1,
                ..Spell::EMPTY
            },
            costs: &CREW,
            identity: 0,
            zone: 0,
        })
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
    g: Box<n4::Store>,
    d: Box<n4::Derived>,
    x: Box<Scratch>,
    book: Book,
}

impl World {
    fn new() -> Self {
        let mut w = Self {
            g: Box::new(n4::Store::EMPTY),
            d: Box::new(n4::Derived::ZERO),
            x: Box::new(Scratch::ZERO),
            book: Book::new(),
        };
        w.g.set_rng(&Xoshiro256::from_seed(3));
        let decks: [&[u16]; 2] = [&[BASE; 20]; 2];
        let setup = Setup {
            decks: &decks,
            life: 20,
            format: 0,
        };
        w.with(|cx| game::start(cx, &setup).unwrap());
        w
    }

    fn with<R>(&mut self, f: impl FnOnce(&mut Cx<'_, '_>) -> R) -> R {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        f(&mut Ctx::new(
            &mut *self.g,
            &mut *self.d,
            &mut NoLog,
            &mut env,
        ))
    }

    fn put(&mut self, card: u16) -> ObjRef {
        let slot = (0..n4::S).find(|&i| zone::bit(&self.g.free, i)).unwrap() as u32;
        let ev = Event::new(EventKind::ZoneMove, 0)
            .with_a(slot)
            .with_b(u32::from(card))
            .with_c(pack_dest(zone::battlefield(4), Pos::Top))
            .with_cause(Cause::Create as u8);
        emit::<J, _, _>(&mut *self.g, &mut *self.d, &mut NoLog, &ev, &[]).unwrap()
    }

    fn next(&mut self, answer: Option<(&Decision, u16)>) -> Decision {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let (g, d) = (&mut *self.g, &mut *self.d);
        let o = match answer {
            None => step::<J, _, _, _>(g, d, &mut NoLog, &mut env),
            Some((at, i)) => apply::<J, _, _, _>(g, d, &mut NoLog, &mut env, at.tag, i),
        };
        match o.unwrap() {
            Outcome::Decision(d) => d,
            o => panic!("no decision: {o:?}"),
        }
    }

    fn codes(&mut self, d: &Decision) -> Vec<u32> {
        self.with(|cx| {
            let f = cx.frame(d.frame).unwrap();
            let mut out = vec![0; usize::from(d.count)];
            legal::enumerate(cx, f, d.kind, &mut legal::Sink::all(&mut out));
            out
        })
    }
}

/// Seat 0 activates crew 3 in its first main phase with creatures of `powers`
/// on its side, of which the ones in `sick` came this turn; `hbot` answers the
/// cost. The positions of the creatures it tapped, and its decisions.
fn crew(powers: &[u16], sick: &[usize], with_facts: bool) -> (Vec<usize>, u32) {
    let mut w = World::new();
    let vehicle = w.put(VEHICLE);
    let crew: Vec<ObjRef> = powers.iter().map(|&p| w.put(BASE + p)).collect();
    let mut d = w.next(None);
    while !(d.kind == DecisionKind::Priority && d.seat == 0 && w.g.turn_plan.cursor == MAIN1) {
        d = w.next(Some((&d, 0)));
    }
    for (i, o) in crew.iter().enumerate() {
        let s = &mut w.g.slots[usize::from(o.slot)].status;
        *s = if sick.contains(&i) {
            *s | status::SICK
        } else {
            *s & !status::SICK
        };
    }
    let act = code(class::ACTIVATE, activate::operand(vehicle.slot, 0));
    let i = w.codes(&d).iter().position(|&c| c == act).expect("offered");
    d = w.next(Some((&d, i as u16)));
    let facts = CardFacts::build(&w.book, CARDS);
    let mut bot = Hbot::new();
    bot.reset(1, 0);
    let mut asked = 0;
    while d.kind == DecisionKind::Choose {
        let codes = w.codes(&d);
        w.with(|cx| cx.pull(ViewId::Chars).unwrap());
        let cx = gx_policy::Ctx {
            seed: 1,
            seat: 0,
            ordinal: asked,
            turn: 1,
        };
        let told = Attach {
            names: &[],
            facts: with_facts.then_some(&facts),
        };
        let (g, view) = (&mut *w.g, Some(w.d.view()));
        let i = answer_with_facts(&mut bot, g, view, &d, &codes, &cx, told);
        d = w.next(Some((&d, i)));
        asked += 1;
    }
    let tapped = |o: &ObjRef| w.g.slots[usize::from(o.slot)].status & status::TAPPED != 0;
    let tapped = (0..crew.len()).filter(|&i| tapped(&crew[i])).collect();
    (tapped, asked)
}

/// CR 702.122a: the fewest creatures, the smallest that will do, one that came
/// this turn between equals, and nothing after the cost is met.
#[test]
fn a_crew_cost_takes_no_more_creatures_than_it_needs() {
    // Powers, which came this turn, the creatures tapped.
    type Case = (&'static [u16], &'static [usize], &'static [usize]);
    let cases: [Case; 8] = [
        (&[3, 3, 3, 3], &[], &[0]),
        (&[5, 4, 3, 4], &[], &[2]),
        (&[1, 1, 1, 5], &[], &[3]),
        (&[2, 2, 2, 2], &[], &[0, 1]),
        (&[1, 2, 1, 1], &[], &[0, 1]),
        (&[1, 1, 1, 1, 1], &[], &[0, 1, 2]),
        (&[3, 3, 3], &[1], &[1]),
        (&[4, 3, 2], &[0, 2], &[1]),
    ];
    for (powers, sick, want) in cases {
        let (tapped, asked) = crew(powers, sick, true);
        assert_eq!(tapped, want, "powers {powers:?}, sick {sick:?}");
        // One decision a creature, and one to stop while others are left.
        let stop = u32::from(want.len() < powers.len());
        assert_eq!(asked, want.len() as u32 + stop, "powers {powers:?}");
    }
}

/// Without the printed facts the missing power is not known: the listed order
/// decides, and the cost is still not overpaid by a further creature.
#[test]
fn without_facts_it_still_stops_when_the_cost_is_met() {
    assert_eq!(crew(&[2, 2, 2, 2], &[], false).0, [0, 1]);
}
