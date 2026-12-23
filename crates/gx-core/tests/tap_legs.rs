//! The tap cost legs through `activatable` and `step` (CR 602.2b, 702.122a,
//! 302.6): how many untapped permanents the first needs, and how much power
//! the second sums. Every run is armed: zero allocations.

gx_alloc::install!();

use gx_compile::layout::types::{ARTIFACT, CREATURE};
use gx_core::control::activate;
use gx_core::control::choose;
use gx_core::control::game::{self, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::legal::{self, class, code};
use gx_prog::filter::{Atom, Filter, atom, cmp};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Ability, Leg, Spell, Timing, leg};
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::journal::{FullLog, FullLogError, FullMark, NoJournal};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::{Face, Part, Program, Static};
use gx_view::repl_index::{ReplDef, class as rclass, filter as rfilter, routine};

type St = n4::Store;
type Dv = n4::Derived;
type J = NoJournal;

/// Card 1: the source, an artifact creature whose ability taps three of its
/// controller's permanents.
const TAPPER: u16 = 1;
/// Card 2: the source of a tap-for-total-power leg (CR 702.122a).
const HULL: u16 = 2;
/// Card 3: a 2/2 creature.
const OX: u16 = 3;
/// Card 4: a -1/1 creature, whose power lowers a total (CR 107.1b).
const WITHERER: u16 = 4;
/// Card 5: a 0/3 creature, a candidate that adds no power.
const SHELL: u16 = 5;
/// Card 6: vanilla filler for libraries.
const FILLER: u16 = 6;
/// Card 7: a 2/2 creature a `class::CANT` replacement keeps untapped (CR 101.2).
const LOCK: u16 = 7;

/// "This permanent can't become tapped" as a replacement on its own tap.
const CANT_TAP_REPL: [ReplDef; 1] = [ReplDef {
    kind: K::Tap,
    zq: 0,
    qualifier: 0,
    class: rclass::CANT,
    flags: 0,
    routine: routine::code(routine::DROP, 0),
    affected: rfilter::SELF,
    source: rfilter::ANY,
}];

const R_TAP_THREE: u16 = 100;
const R_TAP_THREE_AND_SELF: u16 = 103;
const R_TAP_TWO_OTHERS: u16 = 101;
const R_CREW_THREE: u16 = 102;

const DECK: [u16; 20] = [FILLER; 20];

/// CR 602.2b: three untapped permanents the activator controls.
const LEG_TAP_THREE: [Leg; 1] = [Leg {
    kind: leg::TAP_UNTAPPED,
    n: 3,
    filter: Filter::ANY,
}];
/// The same, with the filter's `SOURCE` atom excluding the source (CR 109.2).
const LEG_TAP_TWO_OTHERS: [Leg; 1] = [Leg {
    kind: leg::TAP_UNTAPPED,
    n: 2,
    filter: Filter {
        atoms: [
            Atom {
                kind: atom::SOURCE,
                cmp: cmp::NE,
                value: 1,
                clauses: 0,
            },
            Atom {
                kind: 0,
                cmp: 0,
                value: 0,
                clauses: 0,
            },
            Atom {
                kind: 0,
                cmp: 0,
                value: 0,
                clauses: 0,
            },
            Atom {
                kind: 0,
                cmp: 0,
                value: 0,
                clauses: 0,
            },
        ],
        atoms_n: 1,
        ..Filter::ANY
    },
}];
/// CR 702.122a: creatures other than the source, total power 3 or more.
const LEG_CREW_THREE: [Leg; 1] = [Leg {
    kind: leg::TAP_POWER,
    n: 3,
    filter: Filter::ANY,
}];

struct Book {
    gain1: [Op; 3],
}

impl Book {
    fn new() -> Self {
        let mut gain1 = [Op::ZERO; 3];
        assemble("GAIN_LIFE ctx.controller, #1\nRET", &mut gain1).unwrap();
        Self { gain1 }
    }

    fn by_routine(&self, routine: u16) -> Option<Ability<'_>> {
        let mk = |costs| Ability {
            any_player: false,
            cost: [0; 8],
            tap: routine == R_TAP_THREE_AND_SELF,
            mana: false,
            effect: Spell {
                ops: &self.gain1,
                consts: &[],
                timing: Timing::Instant,
                routine,
                regs: 1,
                ..Spell::EMPTY
            },
            costs,
            identity: 0,
            zone: 0,
        };
        match routine {
            R_TAP_THREE => Some(mk(&LEG_TAP_THREE)),
            R_TAP_TWO_OTHERS => Some(mk(&LEG_TAP_TWO_OTHERS)),
            R_TAP_THREE_AND_SELF => Some(mk(&LEG_TAP_THREE)),
            R_CREW_THREE => Some(mk(&LEG_CREW_THREE)),
            _ => None,
        }
    }
}

impl Program for Book {
    fn face(&self, card: u16, _: u8) -> Face {
        match card {
            TAPPER => Face {
                types: ARTIFACT | CREATURE,
                power: 0,
                toughness: 4,
                ..Face::default()
            },
            HULL => Face {
                types: ARTIFACT | CREATURE,
                power: 9,
                toughness: 9,
                ..Face::default()
            },
            OX => Face {
                types: CREATURE,
                power: 2,
                toughness: 2,
                ..Face::default()
            },
            SHELL => Face {
                types: CREATURE,
                power: 0,
                toughness: 3,
                ..Face::default()
            },
            WITHERER => Face {
                types: CREATURE,
                power: -1,
                toughness: 1,
                ..Face::default()
            },
            LOCK => Face {
                types: CREATURE,
                power: 2,
                toughness: 2,
                ..Face::default()
            },
            _ => Face::default(),
        }
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }
    fn part(&self, _: u16, _: u8) -> Option<Part> {
        None
    }
    fn has_repl_defs(&self) -> bool {
        true
    }
    fn repl_defs(&self, card: u16, _: u8) -> &[ReplDef] {
        if card == LOCK { &CANT_TAP_REPL } else { &[] }
    }
    fn spell(&self, _: u16, _: u8) -> Option<Spell<'_>> {
        None
    }
    fn spell_by_routine(&self, _: u16) -> Option<Spell<'_>> {
        None
    }
    fn ability(&self, card: u16, _: u8, i: u8) -> Option<Ability<'_>> {
        let r = match (card, i) {
            (TAPPER, 0) => R_TAP_THREE,
            (TAPPER, 1) => R_TAP_TWO_OTHERS,
            (TAPPER, 2) => R_TAP_THREE_AND_SELF,
            (HULL, 0) => R_CREW_THREE,
            _ => return None,
        };
        self.by_routine(r)
    }
    fn ability_by_routine(&self, routine: u16) -> Option<Ability<'_>> {
        self.by_routine(routine)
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
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    book: Book,
}

impl World {
    fn new() -> Self {
        let mut w = Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            book: Book::new(),
        };
        w.g.set_rng(&Xoshiro256::from_seed(7));
        let decks: [&[u16]; 2] = [&DECK; 2];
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
        w
    }

    fn with<R>(&mut self, f: impl FnOnce(&mut Ctx<'_, '_, J, dyn FullLog, St, StoreRng>) -> R) -> R {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut log = NoLog;
        let mut cx =
            Ctx::<J, dyn FullLog, St, StoreRng>::new(&mut *self.g, &mut *self.d, &mut log, &mut env);
        f(&mut cx)
    }

    fn put(&mut self, seat: u8, z: u8, card: u16) -> ObjRef {
        let slot = (0..self.g.slots.len())
            .find(|&i| zone::bit(&self.g.free, i))
            .unwrap() as u16;
        let ev = Event::new(K::ZoneMove, 0)
            .with_a(u32::from(slot))
            .with_b(u32::from(card) | (u32::from(seat) << 24))
            .with_c(pack_dest(z, Pos::Top))
            .with_cause(Cause::Create as u8);
        gx_state::event::emit::<J, _, _>(&mut *self.g, &mut *self.d, &mut NoLog, &ev, &[]).unwrap()
    }

    fn tap(&mut self, o: ObjRef) {
        gx_state::event::emit::<J, _, _>(
            &mut *self.g,
            &mut *self.d,
            &mut NoLog,
            &Event::tap(0, o.to_u32()),
            &[],
        )
        .unwrap();
    }

    fn untap(&mut self, o: ObjRef) {
        gx_state::event::emit::<J, _, _>(
            &mut *self.g,
            &mut *self.d,
            &mut NoLog,
            &Event::untap(0, o.to_u32()),
            &[],
        )
        .unwrap();
    }

    fn phase_out(&mut self, o: ObjRef) {
        self.phase(K::PhaseOut, o);
    }

    fn phase_in(&mut self, o: ObjRef) {
        self.phase(K::PhaseIn, o);
    }

    fn phase(&mut self, kind: K, o: ObjRef) {
        let ev = Event::new(kind, 0).with_a(o.to_u32());
        gx_state::event::emit::<J, _, _>(&mut *self.g, &mut *self.d, &mut NoLog, &ev, &[]).unwrap();
    }

    fn step(&mut self) -> Decision {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        match step::<J, dyn FullLog, St, StoreRng>(&mut self.g, &mut self.d, &mut NoLog, &mut env)
            .unwrap()
        {
            Outcome::Decision(dec) => dec,
            other => panic!("expected decision, got {other:?}"),
        }
    }

    fn apply_idx(&mut self, dec: &Decision, idx: u16) -> Decision {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        match apply::<J, dyn FullLog, St, StoreRng>(
            &mut self.g,
            &mut self.d,
            &mut NoLog,
            &mut env,
            dec.tag,
            idx,
        )
        .unwrap()
        {
            Outcome::Decision(next) => next,
            other => panic!("expected decision, got {other:?}"),
        }
    }

    fn code_of(&mut self, dec: &Decision, idx: u16) -> u32 {
        let posing = dec.frame;
        let kind = dec.kind;
        self.with(|cx| {
            let f = cx.frame(posing).unwrap();
            legal::nth(cx, f, kind, u32::from(idx)).unwrap()
        })
    }

    fn has_code(&mut self, dec: &Decision, want: u32) -> bool {
        (0..dec.count).any(|i| self.code_of(dec, i) == want)
    }

    fn apply_code(&mut self, dec: &Decision, want: u32) -> Decision {
        let idx = (0..dec.count)
            .find(|&i| self.code_of(dec, i) == want)
            .unwrap_or_else(|| panic!("action {want:#x} not offered"));
        self.apply_idx(dec, idx)
    }

    fn pass_both(&mut self, dec: Decision) -> Decision {
        let d1 = self.apply_code(&dec, code(class::PASS, 0));
        self.apply_code(&d1, code(class::PASS, 0))
    }

    fn pass_to(&mut self, mut dec: Decision, seat: u8, want_step: u8) -> Decision {
        for _ in 0..400 {
            if dec.kind == DecisionKind::Priority
                && dec.seat == seat
                && self.g.turn_plan.active == seat
                && self.g.turn_plan.cursor == want_step
            {
                return dec;
            }
            dec = self.apply_idx(&dec, 0);
        }
        panic!("never reached seat {seat} step {want_step}");
    }

    fn act_code(o: ObjRef, idx: u8) -> u32 {
        code(class::ACTIVATE, activate::operand(o.slot, idx))
    }

    fn offered(&mut self, o: ObjRef, i: u8) -> bool {
        self.with(|cx| activate::activatable(cx, 0, o.slot, i, false))
    }
}

/// CR 602.2b: a leg that taps three permanents needs three untapped ones it
/// controls, the source counting itself; a tapped or phased-out permanent is
/// no candidate, and a permanent an opponent controls never pays.
#[test]
fn untapped_permanents_pay_the_tap_leg() {
    let mut w = World::new();
    let bf = zone::battlefield(4);
    let tapper = w.put(0, bf, TAPPER);
    let one = w.put(0, bf, OX);
    let _dec = w.step();

    let guard = gx_alloc::check::arm();
    assert!(
        !w.offered(tapper, 0),
        "the source and one other are short of three"
    );

    let two = w.put(0, bf, OX);
    assert!(w.offered(tapper, 0), "three untapped permanents pay it");

    // A tapped permanent cannot pay (CR 602.2b).
    w.tap(one);
    assert!(!w.offered(tapper, 0), "a tapped permanent pays nothing");
    w.untap(one);
    assert!(w.offered(tapper, 0));

    // A phased-out one cannot either (CR 702.26b).
    w.phase_out(two);
    assert!(!w.offered(tapper, 0), "a phased-out permanent pays nothing");
    w.phase_in(two);
    assert!(w.offered(tapper, 0));

    // Only permanents its own activator controls pay: a third permanent an
    // opponent controls leaves two candidates.
    w.phase_out(two);
    let _theirs = w.put(1, bf, OX);
    assert!(
        !w.offered(tapper, 0),
        "an opponent's permanent does not pay"
    );
    drop(guard);
}

/// CR 602.2b, 109.2: a filter whose `SOURCE` atom says "another" takes the
/// source out of the candidates, so two others are needed beside it.
#[test]
fn another_filter_excludes_the_source() {
    let mut w = World::new();
    let bf = zone::battlefield(4);
    let tapper = w.put(0, bf, TAPPER);
    let _dec = w.step();

    let guard = gx_alloc::check::arm();
    assert!(
        !w.offered(tapper, 1),
        "the source alone is short of two others"
    );
    let _one = w.put(0, bf, OX);
    assert!(!w.offered(tapper, 1), "one other is short of two");
    let _two = w.put(0, bf, OX);
    assert!(w.offered(tapper, 1), "two others pay it");
    drop(guard);
}

/// CR 107.5, 601.2h: an ability whose own `{T}` taps the source cannot count
/// it for a tap leg as well, so the two others left are not three.
#[test]
fn the_sources_own_tap_pays_no_tap_leg() {
    let mut w = World::new();
    let bf = zone::battlefield(4);
    let tapper = w.put(0, bf, TAPPER);
    let _dec = w.step();

    let guard = gx_alloc::check::arm();
    let _one = w.put(0, bf, OX);
    let _two = w.put(0, bf, OX);
    assert!(w.offered(tapper, 0), "three untapped permanents pay it");
    assert!(
        !w.offered(tapper, 2),
        "the source is tapped by its own tap first"
    );
    drop(guard);
}

/// CR 702.122a, 613.4c: the leg sums the layer-7 powers of the creatures it
/// may tap, the source never a candidate; a tapped or phased-out creature adds
/// nothing, and a negative power pays no part of a subset the activator may
/// leave out (CR 107.1b).
#[test]
fn total_power_pays_the_crew_leg() {
    let mut w = World::new();
    let bf = zone::battlefield(4);
    let hull = w.put(0, bf, HULL);
    let _dec = w.step();

    let guard = gx_alloc::check::arm();
    // The 9/9 source is no candidate, whatever its own power.
    assert!(!w.offered(hull, 0), "the source is never a candidate");

    let one = w.put(0, bf, OX);
    assert!(!w.offered(hull, 0), "one 2/2 is short of 3");

    let two = w.put(0, bf, OX);
    assert!(w.offered(hull, 0), "two 2/2 creatures reach 3");

    // A tapped creature adds nothing.
    w.tap(one);
    assert!(!w.offered(hull, 0), "a tapped 2/2 adds no power");
    w.untap(one);

    // A phased-out one adds nothing either (CR 702.26b).
    w.phase_out(two);
    assert!(!w.offered(hull, 0), "a phased-out 2/2 adds no power");
    w.phase_in(two);

    // CR 702.122a: the activator picks the subset, so a negative power is
    // simply left out (CR 107.1b). Two 2/2s reach 3 whatever -1/1s stand
    // beside them.
    let _witherer = w.put(0, bf, WITHERER);
    assert!(w.offered(hull, 0), "the two 2/2s still reach 3");
    let _other = w.put(0, bf, WITHERER);
    assert!(
        w.offered(hull, 0),
        "the -1/1s are no part of the subset that pays"
    );
    drop(guard);
}

/// CR 702.122a, 107.1b: the leg is payable when the powers of *some* subset
/// reach N, which is the sum of the positive powers. Two 2/2s beside two
/// -1/1s pay a total of 3: the activator taps the 2/2s and leaves the
/// witherers untapped.
#[test]
fn a_subset_of_the_positive_powers_pays_the_leg() {
    let mut w = World::new();
    let bf = zone::battlefield(4);
    let hull = w.put(0, bf, HULL);
    let _a = w.put(0, bf, WITHERER);
    let _b = w.put(0, bf, WITHERER);
    let _dec = w.step();

    let guard = gx_alloc::check::arm();
    assert!(!w.offered(hull, 0), "two -1/1s alone are short of 3");
    let _one = w.put(0, bf, OX);
    assert!(!w.offered(hull, 0), "one 2/2 is short of 3");
    let _two = w.put(0, bf, OX);
    assert!(
        w.offered(hull, 0),
        "the two 2/2s are a subset whose total is 4"
    );
    drop(guard);
}

/// CR 702.122a, 107.1b: the running total is a signed count of the powers
/// tapped so far, not a floor at zero. Picking -1/1, -1/1, 2/2, 2/2 leaves a
/// true total of 2, so `DONE` is not offered at 3 until a third 2/2 lands.
#[test]
fn the_running_total_keeps_its_sign() {
    let mut w = World::new();
    let bf = zone::battlefield(4);
    let hull = w.put(0, bf, HULL);
    let one = w.put(0, bf, OX);
    let two = w.put(0, bf, OX);
    let three = w.put(0, bf, OX);
    let low1 = w.put(0, bf, WITHERER);
    let low2 = w.put(0, bf, WITHERER);
    let mut dec = w.step();
    dec = w.pass_to(dec, 0, gx_core::control::step::id::MAIN1);

    let guard = gx_alloc::check::arm();
    dec = w.apply_code(&dec, World::act_code(hull, 0));
    for o in [low1, low2, one, two] {
        dec = w.apply_code(&dec, code(class::CHOOSE, u32::from(o.slot) + 16));
    }
    assert!(
        !w.has_code(&dec, code(class::DONE, 0)),
        "-1 -1 + 2 + 2 is 2, one short of 3"
    );
    dec = w.apply_code(&dec, code(class::CHOOSE, u32::from(three.slot) + 16));
    let _dec = w.pass_both(dec);
    assert_eq!(
        w.g.seats[0].life, 21,
        "the leg paid, so the ability resolved"
    );
    drop(guard);
}

/// CR 101.2, 602.2b, 614.17c: a `class::CANT` replacement that keeps a
/// permanent from becoming tapped makes its tap no tap at all, so it is no
/// candidate for a tap leg and its power pays no part of a crew leg.
#[test]
fn a_permanent_that_cannot_become_tapped_pays_no_tap_leg() {
    // The three-permanent leg: the source, a 2/2 and the locked permanent are
    // two candidates, not three (CR 602.2b).
    let mut w = World::new();
    let bf = zone::battlefield(4);
    let tapper = w.put(0, bf, TAPPER);
    let _one = w.put(0, bf, OX);
    let _lock = w.put(0, bf, LOCK);

    let guard = gx_alloc::check::arm();
    assert!(
        !w.offered(tapper, 0),
        "the locked permanent cannot be one of the three"
    );
    drop(guard);

    // The crew leg: a locked 2/2 could not pay, so its power adds nothing and
    // it is never listed; two unlocked 2/2s still reach 3.
    let mut w = World::new();
    let bf = zone::battlefield(4);
    let hull = w.put(0, bf, HULL);
    let _one = w.put(0, bf, OX);
    let lock = w.put(0, bf, LOCK);

    let guard = gx_alloc::check::arm();
    assert!(!w.offered(hull, 0), "the locked 2/2's power pays no crew");
    let _two = w.put(0, bf, OX);
    assert!(w.offered(hull, 0), "two crewerable 2/2s reach 3");
    let d = w.step();
    let dec = w.pass_to(d, 0, gx_core::control::step::id::MAIN1);
    let ask = w.apply_code(&dec, World::act_code(hull, 0));
    assert_eq!(
        ask.kind,
        DecisionKind::Choose,
        "the leg asks for a creature"
    );
    assert!(
        !w.has_code(&ask, code(class::CHOOSE, u32::from(lock.slot) + 16)),
        "a permanent that cannot become tapped is no candidate (CR 614.17c)"
    );
    drop(guard);
}

/// CR 702.122a, 601.2h, 302.6: a pick names a creature and taps nothing, the
/// total counts as it goes, and once N is reached `DONE` is offered beside
/// every creature still left to tap; `DONE` taps every pick in one batch.
#[test]
fn picks_tap_nothing_and_done_taps_every_pick_at_once() {
    let mut w = World::new();
    let bf = zone::battlefield(4);
    let hull = w.put(0, bf, HULL);
    let one = w.put(0, bf, OX);
    let two = w.put(0, bf, OX);
    let shell = w.put(0, bf, SHELL);
    let mut dec = w.step();
    dec = w.pass_to(dec, 0, gx_core::control::step::id::MAIN1);

    let guard = gx_alloc::check::arm();
    let tapped = |w: &World, o: ObjRef| w.g.slots[o.slot as usize].status & status::TAPPED != 0;
    let min = |w: &mut World, d: &Decision| {
        let r = w.g.regions();
        choose::bounds(r.frames, r.control.used, d.frame, 9).unwrap().0
    };
    assert!(w.has_code(&dec, World::act_code(hull, 0)));
    dec = w.apply_code(&dec, World::act_code(hull, 0));
    assert_eq!(dec.kind, DecisionKind::Choose, "asks a creature");
    let done = code(class::DONE, 0);
    assert!(!w.has_code(&dec, done), "nothing is met yet");
    assert_eq!(min(&mut w, &dec), 1, "the floor is power: a pick is owed");
    dec = w.apply_code(&dec, code(class::CHOOSE, u32::from(one.slot) + 16));
    assert!(!tapped(&w, one), "a pick taps nothing (601.2h)");
    assert!(!w.has_code(&dec, done), "2 is short of 3");
    assert_eq!(min(&mut w, &dec), 1, "2 is short of 3: one more pick");
    dec = w.apply_code(&dec, code(class::CHOOSE, u32::from(two.slot) + 16));
    assert!(!tapped(&w, one) && !tapped(&w, two), "still nothing tapped");
    assert!(w.has_code(&dec, done), "4 reaches 3");
    assert_eq!(min(&mut w, &dec), 0, "DONE is listed: no pick is owed");
    assert!(
        w.has_code(&dec, code(class::CHOOSE, u32::from(shell.slot) + 16)),
        "tapping more is the activator's choice"
    );
    dec = w.apply_code(&dec, done);
    assert!(tapped(&w, one) && tapped(&w, two), "DONE taps every pick");
    assert!(!tapped(&w, shell), "DONE taps nothing more");
    let _dec = w.pass_both(dec);
    assert_eq!(w.g.seats[0].life, 21);
    drop(guard);
}

/// CR 702.122a, 107.1b: the creatures tapped are one set whose total power is
/// N or more, so the leg never lists a creature whose negative power would
/// leave every completion short of N. With a -1/1 tapped first, the two 2/2s
/// reach 3 exactly: the second -1/1 is no pick, at any point of the leg.
#[test]
fn a_pick_that_leaves_the_total_short_is_not_listed() {
    let mut w = World::new();
    let bf = zone::battlefield(4);
    let hull = w.put(0, bf, HULL);
    let [one, two] = [OX; 2].map(|c| w.put(0, bf, c));
    let [low1, low2] = [WITHERER; 2].map(|c| w.put(0, bf, c));
    let mut dec = w.step();
    dec = w.pass_to(dec, 0, gx_core::control::step::id::MAIN1);

    let guard = gx_alloc::check::arm();
    let pick = |o: ObjRef| code(class::CHOOSE, u32::from(o.slot) + 16);
    dec = w.apply_code(&dec, World::act_code(hull, 0));
    // 2 + 2 is 4, so either -1/1 may still be tapped, but not both.
    assert_eq!(dec.count, 4, "4 - 1 still reaches 3");
    dec = w.apply_code(&dec, pick(low1));
    assert!(!w.has_code(&dec, pick(low2)), "-1 - 1 + 2 + 2 is 2");
    assert_eq!(dec.count, 2, "the two 2/2s and nothing else");
    dec = w.apply_code(&dec, pick(one));
    assert!(w.has_code(&dec, pick(two)));
    assert_eq!(dec.count, 1, "1 is short of 3, so no DONE either");
    // At 3 the only creature left would lower the total: the leg is paid
    // with no further decision (CR 601.2h).
    dec = w.apply_code(&dec, pick(two));
    assert_eq!(dec.kind, DecisionKind::Priority, "the leg ended paid");
    let _dec = w.pass_both(dec);
    assert_eq!(w.g.seats[0].life, 21, "the ability resolved");
    drop(guard);
}

/// CR 702.122a, 601.2h, 734.1: a seat that answers every cost decision with
/// its first entry pays the leg. The leg used to list the second -1/1 beside
/// `DONE` at a total of exactly 3; tapping it left 2 with no creature left,
/// the activation rolled back to its mark, and the same priority decision
/// was posed again over the same store, for ever.
#[test]
fn first_entry_answers_pay_the_leg_and_never_roll_it_back() {
    let mut w = World::new();
    let bf = zone::battlefield(4);
    let hull = w.put(0, bf, HULL);
    // Slot order is the list order: the 2/2s are the first entries.
    let [one, two] = [OX; 2].map(|c| w.put(0, bf, c));
    let [low1, low2] = [WITHERER; 2].map(|c| w.put(0, bf, c));
    let mut dec = w.step();
    dec = w.pass_to(dec, 0, gx_core::control::step::id::MAIN1);

    let guard = gx_alloc::check::arm();
    dec = w.apply_code(&dec, World::act_code(hull, 0));
    let mut asked = 0;
    while dec.kind == DecisionKind::Choose && asked < 4 {
        asked += 1;
        dec = w.apply_idx(&dec, 0);
    }
    assert_eq!(asked, 3, "2 + 2 - 1 is 3, and the last -1/1 is no pick");
    let tapped = |w: &World, o: ObjRef| w.g.slots[o.slot as usize].status & status::TAPPED != 0;
    assert!([one, two, low1].iter().all(|&o| tapped(&w, o)), "paid");
    assert!(!tapped(&w, low2), "the second -1/1 was never tapped");
    let _dec = w.pass_both(dec);
    assert_eq!(w.g.seats[0].life, 21, "the ability resolved");
    drop(guard);
}
