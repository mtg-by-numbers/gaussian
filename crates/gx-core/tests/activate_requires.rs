//! "Activate only if you control ..." (`leg::REQUIRES_CONTROL`, CR 602.1b,
//! 602.5) through `step` and `apply`: the leg keeps an ability from being
//! offered while its activator controls too few permanents that pass its
//! filter, counts the source unless the filter says "another", and the cost
//! stage passes it by even when a leg paid before it broke the condition.
//! An ability with no leg is offered as before (its `costs` are empty, one
//! compare in `activate::ready`). Every run is armed: zero allocations.

gx_alloc::install!();

use gx_compile::layout::types::{ARTIFACT, CREATURE};
use gx_core::control::activate;
use gx_core::control::game::{self, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::legal::{self, class, code};
use gx_prog::filter::{Atom, Clause, Filter, atom, cmp};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Ability, Leg, Spell, Timing, leg};
use gx_state::event::{Event, EventKind as K};
use gx_state::journal::{FullLog, FullLogError, FullMark, NoJournal};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Part, Program, Static};

type St = n4::Store;
type Dv = n4::Derived;
type J = NoJournal;

/// Artifact: ability 0 gains 1 life, only if its controller controls a
/// creature with power 4 or greater; ability 1 gains 2 life, unrestricted.
const WELL: u16 = 1;
/// Artifact: sacrifice a creature, then only if you control a creature:
/// gain 5 life (the restriction comes after the leg that breaks it).
const ALTAR: u16 = 2;
/// A 4/4 creature: ability 0 gains 1 life only if you control a creature
/// with power 4 or greater (itself counts); ability 1 the same with
/// "another" (it does not).
const WARDEN: u16 = 3;
/// A 4/4 creature.
const BEAST: u16 = 4;
/// A 3/3 creature.
const CUB: u16 = 5;
/// Library filler.
const FILLER: u16 = 6;

const R_GATED: u16 = 100;
const R_FREE: u16 = 101;
const R_ALTAR: u16 = 102;
const R_SELF: u16 = 103;
const R_OTHER: u16 = 104;

const DECK: [u16; 20] = [FILLER; 20];

/// A creature filter, with `power >= 4` when `big`, and "another" (the
/// `SOURCE` atom, `NE`) when `other`.
fn creature(big: bool, other: bool) -> Filter {
    let mut f = Filter::ANY;
    let ty = u128::from(CREATURE) << gx_prog::filter::sig::TYPES;
    f.clauses[0] = Clause {
        mask: ty,
        want: ty,
        ..Clause::default()
    };
    f.n = 1;
    let mut push = |kind, c, value| {
        f.atoms[usize::from(f.atoms_n)] = Atom {
            kind,
            cmp: c,
            value,
            clauses: 1,
        };
        f.atoms_n += 1;
    };
    if big {
        push(atom::POWER, cmp::GE, 4);
    }
    if other {
        push(atom::SOURCE, cmp::NE, 1);
    }
    f.with_reads()
}

fn requires(filter: Filter) -> Leg {
    Leg {
        kind: leg::REQUIRES_CONTROL,
        n: 1,
        filter,
    }
}

struct Book {
    gain1: [Op; 3],
    gain2: [Op; 3],
    gain5: [Op; 3],
    gated: [Leg; 1],
    altar: [Leg; 2],
    other: [Leg; 1],
}

impl Book {
    fn new() -> Self {
        let mut gain1 = [Op::ZERO; 3];
        assemble("GAIN_LIFE ctx.controller, #1\nRET", &mut gain1).unwrap();
        let mut gain2 = [Op::ZERO; 3];
        assemble("GAIN_LIFE ctx.controller, #2\nRET", &mut gain2).unwrap();
        let mut gain5 = [Op::ZERO; 3];
        assemble("GAIN_LIFE ctx.controller, #5\nRET", &mut gain5).unwrap();
        let any = creature(false, false);
        Self {
            gain1,
            gain2,
            gain5,
            gated: [requires(creature(true, false))],
            altar: [
                Leg {
                    kind: leg::SACRIFICE,
                    n: 1,
                    filter: any,
                },
                requires(any),
            ],
            other: [requires(creature(true, true))],
        }
    }

    fn by_routine(&self, routine: u16) -> Option<Ability<'_>> {
        let mk = |ops, costs| Ability {
            any_player: false,
            cost: [0; 8],
            tap: false,
            mana: false,
            effect: Spell {
                ops,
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
            R_GATED | R_SELF => Some(mk(&self.gain1, &self.gated)),
            R_FREE => Some(mk(&self.gain2, &[])),
            R_ALTAR => Some(mk(&self.gain5, &self.altar)),
            R_OTHER => Some(mk(&self.gain1, &self.other)),
            _ => None,
        }
    }
}

impl Program for Book {
    fn face(&self, card: u16, _: u8) -> Face {
        let (types, p) = match card {
            WELL | ALTAR => (ARTIFACT, 0),
            WARDEN | BEAST => (CREATURE, 4),
            CUB => (CREATURE, 3),
            _ => (0, 0),
        };
        Face {
            types,
            power: p,
            toughness: p,
            ..Face::default()
        }
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }
    fn part(&self, _: u16, _: u8) -> Option<Part> {
        None
    }
    fn spell(&self, _: u16, _: u8) -> Option<Spell<'_>> {
        None
    }
    fn ability(&self, card: u16, _: u8, i: u8) -> Option<Ability<'_>> {
        let r = match (card, i) {
            (WELL, 0) => R_GATED,
            (WELL, 1) => R_FREE,
            (ALTAR, 0) => R_ALTAR,
            (WARDEN, 0) => R_SELF,
            (WARDEN, 1) => R_OTHER,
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

    /// Puts a new `card` owned by `seat` on the battlefield.
    fn put(&mut self, seat: u8, card: u16) -> ObjRef {
        let slot = (0..self.g.slots.len())
            .find(|&i| zone::bit(&self.g.free, i))
            .unwrap() as u16;
        let ev = Event::new(K::ZoneMove, 0)
            .with_a(u32::from(slot))
            .with_b(u32::from(card) | (u32::from(seat) << 24))
            .with_c(pack_dest(zone::battlefield(4), Pos::Top))
            .with_cause(Cause::Create as u8);
        gx_state::event::emit::<J, _, _>(&mut *self.g, &mut *self.d, &mut NoLog, &ev, &[]).unwrap()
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

    fn find_code(&mut self, dec: &Decision, want: u32) -> Option<u16> {
        let (posing, kind) = (dec.frame, dec.kind);
        (0..dec.count).find(|&i| {
            self.with(|cx| {
                let f = cx.frame(posing).unwrap();
                legal::nth(cx, f, kind, u32::from(i)).unwrap()
            }) == want
        })
    }

    fn has(&mut self, dec: &Decision, o: ObjRef, i: u8) -> bool {
        self.find_code(dec, act(o, i)).is_some()
    }

    fn apply_code(&mut self, dec: &Decision, want: u32) -> Decision {
        let idx = self
            .find_code(dec, want)
            .unwrap_or_else(|| panic!("action {want:#x} not offered"));
        self.apply_idx(dec, idx)
    }

    fn pass_both(&mut self, dec: Decision) -> Decision {
        let d1 = self.apply_code(&dec, code(class::PASS, 0));
        self.apply_code(&d1, code(class::PASS, 0))
    }

    fn main1(&mut self) -> Decision {
        let mut dec = self.step();
        for _ in 0..400 {
            if dec.kind == DecisionKind::Priority
                && dec.seat == 0
                && self.g.turn_plan.active == 0
                && self.g.turn_plan.cursor == gx_core::control::step::id::MAIN1
            {
                return dec;
            }
            // No attack and no block: every creature stays where it is.
            let idx = if matches!(
                dec.kind,
                DecisionKind::DeclareAttackers | DecisionKind::DeclareBlockers
            ) {
                self.find_code(&dec, code(class::DONE, 0))
                    .expect("declaring none is offered")
            } else {
                0
            };
            dec = self.apply_idx(&dec, idx);
        }
        panic!("never reached seat 0's main phase");
    }

    fn life(&self, seat: usize) -> i32 {
        self.g.seats[seat].life
    }
}

fn act(o: ObjRef, i: u8) -> u32 {
    code(class::ACTIVATE, activate::operand(o.slot, i))
}

/// A world with `cards` (owner, card) on the battlefield, at seat 0's first
/// main phase.
fn at_main(cards: &[(u8, u16)]) -> (World, [ObjRef; 4], Decision) {
    let mut w = World::new();
    let mut objs = [ObjRef::from_u32(0); 4];
    for (o, &(seat, card)) in objs.iter_mut().zip(cards) {
        *o = w.put(seat, card);
    }
    let dec = w.main1();
    (w, objs, dec)
}

/// CR 602.1b, 602.5: the gated ability is offered only while its activator
/// controls a creature with power 4 or greater; an opponent's and a smaller
/// one do not count. The unrestricted ability beside it, with no leg, is
/// offered throughout.
#[test]
fn the_restriction_gates_the_offer_on_the_activators_permanents() {
    let (mut w, [well, ..], dec) = at_main(&[(0, WELL), (1, BEAST)]);
    let guard = gx_alloc::check::arm();
    assert!(!w.has(&dec, well, 0), "an opponent's 4/4 does not count");
    assert!(w.has(&dec, well, 1), "no leg: offered");
    drop(guard);

    let (mut w, [well, ..], dec) = at_main(&[(0, WELL), (1, BEAST), (0, CUB)]);
    let guard = gx_alloc::check::arm();
    assert!(!w.has(&dec, well, 0), "a 3/3 is not enough");
    drop(guard);

    let (mut w, [well, ..], dec) = at_main(&[(0, WELL), (1, BEAST), (0, CUB), (0, BEAST)]);
    let guard = gx_alloc::check::arm();
    assert!(w.has(&dec, well, 0), "a 4/4 of its own");
    let life = w.life(0);
    let dec = w.apply_code(&dec, act(well, 0));
    let dec = w.pass_both(dec);
    assert_eq!(w.life(0), life + 1, "the gated ability resolved");
    assert_eq!(dec.kind, DecisionKind::Priority);
    drop(guard);
}

/// CR 602.1b, 602.5, 601.2h: the restriction is checked as the activation
/// begins, never paid. A sacrifice leg paid before it takes the only
/// creature; the cost stage passes the restriction by and the ability
/// resolves. With no creature at all, the ability is not offered.
#[test]
fn the_cost_stage_passes_a_restriction_an_earlier_leg_broke() {
    let (mut w, [altar, ..], dec) = at_main(&[(0, ALTAR)]);
    let guard = gx_alloc::check::arm();
    assert!(!w.has(&dec, altar, 0), "no creature: not offered");
    drop(guard);

    let (mut w, [altar, beast, ..], dec) = at_main(&[(0, ALTAR), (0, BEAST)]);
    let guard = gx_alloc::check::arm();
    assert!(w.has(&dec, altar, 0), "one creature: offered");
    let life = w.life(0);
    let dec = w.apply_code(&dec, act(altar, 0));
    assert_eq!(dec.kind, DecisionKind::Choose, "the sacrifice leg's choice");
    let dec = w.apply_code(&dec, code(class::CHOOSE, u32::from(beast.slot) + 16));
    assert_eq!(
        dec.kind,
        DecisionKind::Priority,
        "activated, not rolled back"
    );
    assert_eq!(
        w.g.slots[usize::from(beast.slot)].zone,
        zone::graveyard(0),
        "sacrificed"
    );
    w.pass_both(dec);
    assert_eq!(w.life(0), life + 5, "resolved");
    drop(guard);
}

/// CR 602.1b, 109.2: a source that passes the filter counts itself, unless
/// the filter says "another" (the `SOURCE` atom).
#[test]
fn the_source_counts_unless_the_filter_says_another() {
    let (mut w, [warden, ..], dec) = at_main(&[(0, WARDEN)]);
    let guard = gx_alloc::check::arm();
    assert!(w.has(&dec, warden, 0), "the 4/4 source counts itself");
    assert!(
        !w.has(&dec, warden, 1),
        "\"another\": the source does not count"
    );
    drop(guard);

    let (mut w, [warden, ..], dec) = at_main(&[(0, WARDEN), (0, BEAST)]);
    let guard = gx_alloc::check::arm();
    assert!(w.has(&dec, warden, 1), "another 4/4");
    drop(guard);
}
