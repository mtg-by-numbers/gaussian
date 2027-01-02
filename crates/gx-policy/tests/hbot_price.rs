//! What `hbot` taps for a crew cost (CR 702.122a): it stops as soon as the cost
//! is met, and taps the fewest and then the smallest creatures that meet it.
//! Every other answer of the activation is the engine's. Then what `hbot-v3` does
//! otherwise than `hbot` (#8221): each test asks both, so the old answer is held too.
//! Invented cards: card 1 is a vehicle with crew 3, cards 2 to 5 as their constants
//! say, card `BASE + p` a creature of power `p`.

gx_alloc::install!();

use core::mem::offset_of;

use gx_compile::layout::types::{ARTIFACT, CREATURE, LAND};
use gx_core::control::choose::kind as ck;
use gx_core::control::game::{self, Setup};
use gx_core::control::step::id::{MAIN1, MAIN2};
use gx_core::control::{
    Ctx, Decision, DecisionKind, Env, FrameKind, Outcome, StoreRng, Topic, activate, apply, step,
};
use gx_core::legal::{self, class, class_of, code};
use gx_encode::facts::CardFacts;
use gx_policy::{Attach, Hbot, Policy, answer_with_facts};
use gx_prog::filter::{Filter, Subtypes};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Ability, Leg, Spell, Timing, leg};
use gx_state::event::emit::frame;
use gx_state::event::{EmitStore, Event, EventKind, emit};
use gx_state::journal::{FullLog, FullLogError, FullMark, NoJournal};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::d04_control_stack::FrameChoose;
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
/// An artifact: "{0}: return this to its owner's hand".
const RETURNS: u16 = 2;
/// An artifact: "sacrifice a permanent: draw a card".
const FEEDS: u16 = 3;
/// An artifact: "pay four energy: draw a card".
const ENERGY: u16 = 4;
/// A land.
const FIELD: u16 = 5;
/// The ability of each card below [`FIELD`]: its effect and its cost.
const ABILITIES: [(&str, &[Leg]); 5] = [
    ("RET", &[]),
    ("RET", &CREW),
    ("MOVE ctx.self, #2, #0\nRET", &[]),
    ("DRAW ctx.controller, #1\nRET", &[part(leg::SACRIFICE, 1)]),
    (
        "DRAW ctx.controller, #1\nRET",
        &[part(gx_prog::spell_legs::PAY_ENERGY, 4)],
    ),
];
/// The creature types and the colours of the creatures of power 1, 2 and 3.
const KINDS: [(u16, u8); 3] = [(11, 1 << 1), (12, 1 << 3), (12, 1 << 3)];

/// The entry of `card` in [`KINDS`]; nothing for another card.
fn kind_of(card: u16) -> (u16, u8) {
    let i = usize::from(card).checked_sub(usize::from(BASE) + 1);
    i.and_then(|i| KINDS.get(i)).copied().unwrap_or((0, 0))
}

const fn part(kind: u8, n: u16) -> Leg {
    Leg {
        kind,
        n,
        filter: Filter::ANY,
    }
}

/// A creature of power `card - BASE`.
const BASE: u16 = 100;
const CARDS: u16 = BASE + 9;

struct Book([[Op; 2]; 5]);

impl Book {
    fn new() -> Self {
        Self(ABILITIES.map(|(text, _)| {
            let mut ops = [Op::ZERO; 2];
            assemble(text, &mut ops).unwrap();
            ops
        }))
    }
}

impl Program for Book {
    fn face(&self, card: u16, _: u8) -> Face {
        let power = card.saturating_sub(BASE) as i16;
        Face {
            types: match card {
                FIELD => LAND,
                c if c > BASE => CREATURE,
                _ => ARTIFACT,
            },
            colours: kind_of(card).1,
            power,
            toughness: power,
            ..Face::default()
        }
    }
    fn subtypes(&self, card: u16, _: u8) -> Subtypes {
        let mut out = Subtypes::default();
        out[0] = kind_of(card).0;
        out
    }
    fn subtype_types(&self, _: u16) -> u16 {
        CREATURE
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }
    fn part(&self, _: u16, _: u8) -> Option<Part> {
        None
    }
    fn ability(&self, card: u16, _: u8, i: u8) -> Option<Ability<'_>> {
        (card < FIELD && card != 0 && i == 0)
            .then(|| self.ability_by_routine(ROUTINE + card))
            .flatten()
    }
    fn ability_by_routine(&self, routine: u16) -> Option<Ability<'_>> {
        let i = usize::from(routine.checked_sub(ROUTINE)?);
        Some(Ability {
            any_player: false,
            cost: [0; 8],
            tap: false,
            mana: false,
            effect: Spell {
                ops: self.0.get(i)?,
                timing: Timing::Instant,
                routine,
                regs: 1,
                ..Spell::EMPTY
            },
            costs: ABILITIES[i].1,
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
        self.put_for(0, card)
    }

    fn put_for(&mut self, seat: u32, card: u16) -> ObjRef {
        let slot = (0..n4::S).find(|&i| zone::bit(&self.g.free, i)).unwrap() as u32;
        let ev = Event::new(EventKind::ZoneMove, 0)
            .with_a(slot)
            .with_b(u32::from(card) | seat << 24)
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

    /// Seat 0's priority in step `cursor` of a turn of its own.
    fn until(&mut self, cursor: u8) -> Decision {
        let mut d = self.next(None);
        while !(d.kind == DecisionKind::Priority
            && d.seat == 0
            && self.g.turn_plan.active == 0
            && self.g.turn_plan.cursor == cursor)
        {
            // Nobody attacks, and every other answer is the first listed.
            let done = self.codes(&d).iter().position(|&c| class_of(c) == class::DONE);
            d = self.next(Some((&d, done.unwrap_or(0) as u16)));
        }
        d
    }

    /// What `bot` answers to `d` with `codes`, without an allocation.
    fn ask(&mut self, bot: &mut Hbot, d: &Decision, codes: &[u32]) -> u16 {
        let facts = CardFacts::build(&self.book, CARDS);
        self.with(|cx| cx.pull(ViewId::Chars).unwrap());
        let cx = gx_policy::Ctx {
            seed: 1,
            seat: 0,
            ordinal: 0,
            turn: 1,
        };
        let told = Attach {
            names: &[],
            facts: Some(&facts),
        };
        let (g, view) = (&mut *self.g, Some(self.d.view()));
        let armed = gx_alloc::check::arm();
        let i = answer_with_facts(bot, g, view, d, codes, &cx, told);
        assert_eq!(armed.disarm(), 0, "an answer allocates nothing");
        i
    }

    /// Whether the plain `hbot` and `hbot-v3` activate `source` at `d`, which offers it.
    fn activated(&mut self, d: &Decision, source: ObjRef) -> [bool; 2] {
        let codes = self.codes(d);
        let act = code(class::ACTIVATE, activate::operand(source.slot, 0));
        assert!(codes.contains(&act), "offered");
        [Hbot::new(), Hbot::v3()].map(|mut bot| {
            let i = self.ask(&mut bot, d, &codes);
            codes[usize::from(i)] == act
        })
    }

    fn mark(&mut self, o: ObjRef, bits: u16, on: bool) {
        let s = &mut self.g.slots[usize::from(o.slot)].status;
        *s = if on { *s | bits } else { *s & !bits };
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

/// CR 400.7, 118.3: an ability that only takes its own source away is no free action.
#[test]
fn it_does_not_return_its_own_permanent_for_nothing() {
    let mut w = World::new();
    let source = w.put(RETURNS);
    let d = w.until(MAIN1);
    assert_eq!(w.activated(&d, source), [true, false]);
}

/// CR 602.2b, 107.14: of two abilities that do the same, `hbot` takes the first listed, `hbot-v3`
/// the one that costs less: four energy, not a permanent.
#[test]
fn energy_and_a_permanent_are_not_the_same_price() {
    let mut w = World::new();
    let (feeds, energy) = (w.put(FEEDS), w.put(ENERGY));
    w.g.seats[0].energy = 4;
    let d = w.until(MAIN1);
    assert_eq!(w.activated(&d, feeds), [true, false]);
    assert_eq!(w.activated(&d, energy), [false, true]);
}

/// CR 302.6, 702.122a: a vehicle is crewed before combat, unless it came this turn.
#[test]
fn it_crews_only_where_the_vehicle_can_attack() {
    for (step, sick, want) in [
        (MAIN1, false, [true, true]),
        (MAIN1, true, [true, false]),
        (MAIN2, false, [true, false]),
    ] {
        let mut w = World::new();
        let (vehicle, _) = (w.put(VEHICLE), w.put(BASE + 3));
        let d = w.until(step);
        w.mark(vehicle, status::SICK, sick);
        assert_eq!(w.activated(&d, vehicle), want, "step {step}, sick {sick}");
    }
}

/// CR 601.2h, 701.21a: the sacrifice takes a token before a card, a tapped land before an untapped
/// one and a small creature before a large one; `hbot` takes the first listed.
#[test]
fn it_gives_up_what_it_misses_least() {
    // The cards, the one tapped, the one that is a token, the one given up.
    type Case = (&'static [u16], Option<usize>, Option<usize>, usize);
    let cases: [Case; 4] = [
        (&[FIELD, FIELD, FIELD], Some(1), None, 1),
        (&[BASE + 3, BASE + 1], None, None, 1),
        (&[BASE + 1, BASE + 3], None, Some(1), 1),
        (&[BASE + 3, FIELD], Some(1), None, 1),
    ];
    for (cards, tapped, token, want) in cases {
        let mut w = World::new();
        let all: Vec<ObjRef> = cards.iter().map(|&c| w.put(c)).collect();
        // The source can pay too; as a commander it is the last to go.
        let feeds = w.put(FEEDS);
        w.g.slots[usize::from(feeds.slot)].cmdr |= 1;
        let mut d = w.until(MAIN1);
        for (i, o) in all.iter().enumerate() {
            w.mark(*o, status::TAPPED, tapped == Some(i));
            w.mark(*o, status::TOKEN, token == Some(i));
        }
        let act = code(class::ACTIVATE, activate::operand(feeds.slot, 0));
        let i = w.codes(&d).iter().position(|&c| c == act).expect("offered");
        d = w.next(Some((&d, i as u16)));
        let codes = w.codes(&d);
        let given = |o: ObjRef| code(class::CHOOSE, legal::operand::OBJECT_BASE + o.slot as u32);
        let old = w.ask(&mut Hbot::new(), &d, &codes);
        assert_eq!(old, 0, "{cards:?}: the first listed");
        let new = w.ask(&mut Hbot::v3(), &d, &codes);
        assert_eq!(codes[usize::from(new)], given(all[want]), "{cards:?}");
    }
}

/// CR 614.1c, 205.3m, 105.1: the type and the colour most of its own creatures have, not an
/// opponent's, and the first listed with no creature.
#[test]
fn it_names_what_its_own_creatures_are() {
    let ask = |powers: &[u16], kind: u8, offers: &[u32]| {
        let mut w = World::new();
        for &p in powers {
            w.put(BASE + p);
        }
        for _ in 0..3 {
            w.put_for(1, BASE + 1);
        }
        w.until(MAIN1);
        let r = w.g.regions();
        let size = gx_core::control::choose::size(r.slots.len());
        let at = usize::from(r.control.used);
        let f = r.frames.get_mut(at..at + size).expect("room for a frame");
        f.fill(0);
        f[frame::KIND] = FrameKind::Choose as u8;
        f[frame::SIZE..frame::SIZE + 2].copy_from_slice(&(size as u16).to_le_bytes());
        f[frame::BELOW..frame::BELOW + 2].copy_from_slice(&frame::NONE_BELOW.to_le_bytes());
        f[offset_of!(FrameChoose, ckind)] = kind;
        r.control.used = (at + size) as u16;
        let codes: Vec<u32> = offers.iter().map(|&n| code(class::CHOOSE, n)).collect();
        let d = Decision {
            seat: 0,
            answerer: 0,
            kind: DecisionKind::Choose,
            topic: Topic::Plain,
            frame: at as u16,
            count: codes.len() as u16,
            tag: 0,
        };
        [Hbot::new(), Hbot::v3()].map(|mut b| offers[usize::from(w.ask(&mut b, &d, &codes))])
    };
    let types = [10, 11, 12, 13];
    assert_eq!(ask(&[1, 2, 3], ck::TYPE, &types), [10, 12]);
    assert_eq!(ask(&[1, 1, 2], ck::TYPE, &types), [10, 11]);
    assert_eq!(ask(&[], ck::TYPE, &types), [10, 10]);
    let colours = [0, 1, 2, 3, 4];
    assert_eq!(ask(&[1, 2, 3], ck::COLOUR, &colours), [0, 3]);
    assert_eq!(ask(&[1, 1, 2], ck::COLOUR, &colours), [0, 1]);
}
