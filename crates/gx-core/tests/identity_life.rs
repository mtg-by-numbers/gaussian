//! A cost that pays life equal to the number of colours in the activator's
//! commanders' colour identity (`leg::LIFE_IDENTITY`, CR 903.4, 119.4)
//! through the public activation test: a seat with no commander is never
//! offered the ability (CR 903.4f), a seat whose life is below the number of
//! colours is not, and a colourless commander pays 0, not nothing. A
//! four-seat Commander scenario cannot put a seat at 1 life or leave a seat
//! without a commander, so these cases live here.

gx_alloc::install!();

use gx_compile::layout::types::ARTIFACT;
use gx_core::control::activate;
use gx_core::control::game::{self, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::legal::{self, class, code};
use gx_prog::filter::Filter;
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Ability, Leg, Spell, Timing, leg};
use gx_state::event::{Event, EventKind as K, designation, emit};
use gx_state::journal::{FullLog, FullLogError, FullMark, NoJournal};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Part, Program, Static};

type St = n4::Store;
type Dv = n4::Derived;
type J = NoJournal;

/// A land with one activated ability: pay life equal to the colours in the
/// activator's commanders' identity.
const TENT: u16 = 1;
/// Library filler.
const FILLER: u16 = 2;
const ROUTINE: u16 = 50;

const DECK: [u16; 20] = [FILLER; 20];

struct Book {
    ops: [Op; 4],
    cost: [Leg; 1],
}

impl Book {
    fn new() -> Self {
        let mut ops = [Op::ZERO; 4];
        assemble("RET", &mut ops).unwrap();
        Self {
            ops,
            cost: [Leg {
                kind: leg::LIFE_IDENTITY,
                n: 0,
                filter: Filter::ANY,
            }],
        }
    }

    fn ability(&self) -> Ability<'_> {
        Ability {
            any_player: false,
            cost: [0; 8],
            tap: false,
            mana: false,
            effect: Spell {
                ops: &self.ops,
                consts: &[],
                timing: Timing::Instant,
                routine: ROUTINE,
                regs: 1,
                ..Spell::EMPTY
            },
            costs: &self.cost,
            identity: 0,
            zone: 0,
        }
    }
}

impl Program for Book {
    fn face(&self, card: u16, _: u8) -> Face {
        Face {
            types: if card == TENT { ARTIFACT } else { 0 },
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
        (card == TENT && i == 0).then(|| self.ability())
    }
    fn ability_by_routine(&self, routine: u16) -> Option<Ability<'_>> {
        (routine == ROUTINE).then(|| self.ability())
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

struct W {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    book: Book,
    next: u16,
}

impl W {
    fn new() -> Self {
        let mut w = Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            book: Book::new(),
            next: 500,
        };
        w.g.set_rng(&Xoshiro256::from_seed(7));
        let decks: [&[u16]; 2] = [&DECK; 2];
        w.with(|cx| {
            game::start(
                cx,
                &Setup {
                    decks: &decks,
                    life: 40,
                    format: 0,
                },
            )
            .unwrap();
        });
        // Begin the turn so the store's header and views are those of play.
        w
    }

    fn step(&mut self) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        step::<J, dyn FullLog, St, StoreRng>(&mut self.g, &mut self.d, &mut NoLog, &mut env).unwrap()
    }

    fn with<R>(&mut self, f: impl FnOnce(&mut Ctx<'_, '_, J, dyn FullLog, St, StoreRng>) -> R) -> R {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut log = NoLog;
        let mut cx =
            Ctx::<J, dyn FullLog, St, StoreRng>::new(&mut *self.g, &mut *self.d, &mut log, &mut env);
        f(&mut cx)
    }

    fn em(&mut self, ev: Event) -> ObjRef {
        emit::<J, dyn FullLog, St>(&mut *self.g, &mut *self.d, &mut NoLog, &ev, &[]).unwrap()
    }

    /// [`W::commander`] with colour bits `identity` (WUBRG): the marker makes
    /// its owner a seat with a commander, the bits its identity (CR 903.4).
    fn commander(&mut self, seat: u8, identity: u8) -> ObjRef {
        let slot = self.next;
        self.next += 1;
        let ev = Event::zone_move(
            0,
            u32::from(slot),
            pack_dest(zone::command(4), Pos::Top),
            Cause::Create,
        )
        .with_b(u32::from(FILLER) | u32::from(seat) << 24);
        let r = self.em(ev);
        self.g.slots[r.slot as usize].set_controller(seat);
        let mark = Event::new(K::Designate, 0)
            .with_a(r.to_u32())
            .with_c(u32::from(designation::COMMANDER) | 1 << 8 | u32::from(identity) << 16);
        self.em(mark);
        r
    }

    /// Puts a `TENT` owned and controlled by `seat` on the battlefield.
    fn tent(&mut self, seat: u8) -> ObjRef {
        let slot = self.next;
        self.next += 1;
        let ev = Event::zone_move(
            0,
            u32::from(slot),
            pack_dest(zone::battlefield(4), Pos::Top),
            Cause::Create,
        )
        .with_b(u32::from(TENT) | u32::from(seat) << 24);
        self.em(ev)
    }

    fn set_life(&mut self, seat: usize, life: i32) {
        self.g.seats[seat].life = life;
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

    fn has(&mut self, dec: &Decision, o: ObjRef) -> bool {
        self.find_code(dec, code(class::ACTIVATE, activate::operand(o.slot, 0)))
            .is_some()
    }

    /// Seat 0's first main phase, every earlier decision answered with 0
    /// (no attack and no block).
    fn main1(&mut self) -> Decision {
        let mut dec = match self.step() {
            Outcome::Decision(d) => d,
            other => panic!("expected decision, got {other:?}"),
        };
        for _ in 0..400 {
            if dec.kind == DecisionKind::Priority
                && dec.seat == 0
                && self.g.turn_plan.active == 0
                && self.g.turn_plan.cursor == gx_core::control::step::id::MAIN1
            {
                return dec;
            }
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
}

/// CR 903.4f: a seat with no commander has no colour identity, so the
/// quantity its cost names is undefined and the ability is never offered.
#[test]
fn a_seat_without_a_commander_is_not_offered_the_ability() {
    let mut w = W::new();
    let tent = w.tent(0);
    let dec = w.main1();
    assert!(!w.has(&dec, tent));
}

/// CR 903.4, 119.4: a two-colour commander's cost is 2 life, so a seat at 1
/// life cannot begin the activation and one at 2 can.
#[test]
fn a_two_colour_identity_needs_two_life() {
    let mut w = W::new();
    w.commander(0, 0b00011);
    let tent = w.tent(0);
    w.set_life(0, 1);
    let dec = w.main1();
    assert!(!w.has(&dec, tent), "1 life cannot pay 2");

    let mut w = W::new();
    w.commander(0, 0b00011);
    let tent = w.tent(0);
    w.set_life(0, 2);
    let dec = w.main1();
    assert!(w.has(&dec, tent), "2 life pays 2");
}

/// CR 903.4f: a colourless commander has an identity (zero colours), so its
/// cost pays 0 rather than being unpayable, even at 0 life (119.4b).
#[test]
fn a_colourless_commander_pays_zero() {
    let mut w = W::new();
    w.commander(0, 0);
    let tent = w.tent(0);
    let dec = w.main1();
    assert!(w.has(&dec, tent));
    w.set_life(0, 0);
    assert!(w.has(&dec, tent), "0 life still pays 0");
}
