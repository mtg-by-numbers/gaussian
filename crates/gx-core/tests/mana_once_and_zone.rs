//! Shared `ONCE_PER_TURN` across split mana-ability rows and battlefield-only
//! permanent-type ability mana restrictions (CR 106.6, 109.2, 602.2b, 602.5b,
//! 605.1a, 702.29a). Every run is armed: zero allocations.

gx_alloc::install!();

use gx_compile::cycling::{CYCLING, HAND};
use gx_compile::layout::types::ARTIFACT;
use gx_core::control::activate;
use gx_core::control::game::{self, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::legal::{self, class, code};
use gx_prog::filter::Filter;
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Ability, Leg, Spell, Timing, leg, mana_bit};
use gx_state::event::{Event, EventKind as K, mana as unit};
use gx_state::journal::{FullLog, FullLogError, FullMark, NoJournal};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Part, Program, Static};

type St = n4::Store;
type Dv = n4::Derived;
type J = NoJournal;

const PRISM: u16 = 1;
const CYCLER: u16 = 2;
const IDOL: u16 = 3;
const ROCK: u16 = 4;
const ART_ROCK: u16 = 5;
const ANY_AB_ROCK: u16 = 6;
const FILLER: u16 = 7;

const R_PRISM_R: u16 = 100;
const R_PRISM_U: u16 = 101;
/// Routine 0 checks that a shared key `0x8000` never collides with routine 0.
const R_INDEP: u16 = 0;
const R_CYCLE: u16 = 102;
const R_IDOL: u16 = 103;
const R_ROCK: u16 = 104;
const R_ART_MANA: u16 = 105;
const R_ANY_AB_MANA: u16 = 106;

const DECK: [u16; 20] = [FILLER; 20];
const LEG_SHARED: [Leg; 1] = [Leg {
    kind: leg::ONCE_PER_TURN,
    n: 0x8000,
    filter: Filter::ANY,
}];
const LEG_UNSPLIT: [Leg; 1] = [Leg {
    kind: leg::ONCE_PER_TURN,
    n: 1,
    filter: Filter::ANY,
}];
const LEG_DISCARD: [Leg; 1] = [Leg {
    kind: leg::DISCARD,
    n: 1,
    filter: Filter::ANY,
}];

struct Book {
    add: [Op; 3],
    gain: [Op; 3],
    draw: [Op; 3],
    w: [[u32; 1]; 5],
}

impl Book {
    fn new() -> Self {
        let asm = |src| {
            let mut ops = [Op::ZERO; 3];
            assemble(src, &mut ops).unwrap();
            ops
        };
        let mw = |c, ty, n| [unit::word(unit::key(c, ty, unit::GENERIC), n)];
        Self {
            add: asm("ADD_MANA ctx.controller, k0\nRET"),
            gain: asm("GAIN_LIFE ctx.controller, #1\nRET"),
            draw: asm("DRAW ctx.controller, #1\nRET"),
            w: [mw(0, 3, 1), mw(0, 1, 1), mw(0, 5, 2), mw(3, 5, 1), mw(1, 5, 1)],
        }
    }

    fn by_routine(&self, routine: u16) -> Option<Ability<'_>> {
        let g1 = [0, 0, 0, 0, 0, 0, 0, 1];
        let m = mana_bit(false, true, false, false);
        let mk = |cost, tap, mana, ops, consts, costs, zone| Ability {
            any_player: false,
            cost,
            tap,
            mana,
            effect: Spell {
                ops,
                consts,
                timing: Timing::Instant,
                routine,
                regs: 1,
                ..Spell::EMPTY
            },
            costs,
            identity: 0,
            zone,
        };
        match routine {
            R_PRISM_R => Some(mk(g1, false, m, &self.add, &self.w[0], &LEG_SHARED, 0)),
            R_PRISM_U => Some(mk(g1, false, m, &self.add, &self.w[1], &LEG_SHARED, 0)),
            R_INDEP => Some(mk([0; 8], false, false, &self.gain, &[], &LEG_UNSPLIT, 0)),
            R_CYCLE => Some(mk(g1, false, false, &self.draw, &[], &LEG_DISCARD, HAND | CYCLING)),
            R_IDOL => Some(mk(g1, false, false, &self.gain, &[], &[], 0)),
            R_ROCK => Some(mk([0; 8], true, m, &self.add, &self.w[2], &[], 0)),
            R_ART_MANA => Some(mk([0; 8], true, m, &self.add, &self.w[3], &[], 0)),
            R_ANY_AB_MANA => Some(mk([0; 8], true, m, &self.add, &self.w[4], &[], 0)),
            _ => None,
        }
    }
}

impl Program for Book {
    fn face(&self, _: u16, _: u8) -> Face {
        Face { types: ARTIFACT, ..Face::default() }
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] { &[] }
    fn part(&self, _: u16, _: u8) -> Option<Part> { None }
    fn ability(&self, card: u16, _: u8, i: u8) -> Option<Ability<'_>> {
        let r = match (card, i) {
            (PRISM, 0) => R_PRISM_R,
            (PRISM, 1) => R_PRISM_U,
            (PRISM, 2) => R_INDEP,
            (CYCLER, 0) => R_CYCLE,
            (IDOL, 0) => R_IDOL,
            (ROCK, 0) => R_ROCK,
            (ART_ROCK, 0) => R_ART_MANA,
            (ANY_AB_ROCK, 0) => R_ANY_AB_MANA,
            _ => return None,
        };
        self.by_routine(r)
    }
    fn ability_by_routine(&self, routine: u16) -> Option<Ability<'_>> { self.by_routine(routine) }
    fn has_restricted_mana(&self) -> bool { true }
    fn has_hand_abilities(&self) -> bool { true }
    fn hand_abilities(&self, card: u16, _: u8) -> u8 { u8::from(card == CYCLER) }
}

struct NoLog;
impl FullLog for NoLog {
    fn append(&mut self, _: &Event) {}
    fn mark(&self) -> FullMark { FullMark::ZERO }
    fn check(&self, _: FullMark) -> Result<(), FullLogError> { Ok(()) }
    fn restore(&mut self, _: FullMark) -> Result<(), FullLogError> { Ok(()) }
}

struct World {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    book: Book,
}

impl World {
    fn new(seed: u64) -> Self {
        let mut w = Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            book: Book::new(),
        };
        w.g.set_rng(&Xoshiro256::from_seed(seed));
        let decks: [&[u16]; 2] = [&DECK; 2];
        w.with(|cx| game::start(cx, &Setup { decks: &decks, life: 20, format: 0 }).unwrap());
        w
    }

    fn with<R>(&mut self, f: impl FnOnce(&mut Ctx<'_, '_, J, NoLog, St, StoreRng>) -> R) -> R {
        let (mut src, mut log) = (StoreRng, NoLog);
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut cx = Ctx::<J, NoLog, St, StoreRng>::new(&mut *self.g, &mut *self.d, &mut log, &mut env);
        f(&mut cx)
    }

    fn put(&mut self, seat: u8, z: u8, card: u16) -> ObjRef {
        let slot = (0..self.g.slots.len()).find(|&i| zone::bit(&self.g.free, i)).unwrap() as u16;
        let ev = Event::new(K::ZoneMove, 0)
            .with_a(u32::from(slot))
            .with_b(u32::from(card) | (u32::from(seat) << 24))
            .with_c(pack_dest(z, Pos::Top))
            .with_cause(Cause::Create as u8);
        gx_state::event::emit::<J, _, _>(&mut *self.g, &mut *self.d, &mut NoLog, &ev, &[]).unwrap()
    }

    fn step(&mut self) -> Decision {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        match step::<J, NoLog, St, StoreRng>(&mut self.g, &mut self.d, &mut NoLog, &mut env).unwrap() {
            Outcome::Decision(d) => d,
            other => panic!("expected decision, got {other:?}"),
        }
    }

    fn apply_idx(&mut self, dec: &Decision, idx: u16) -> Decision {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        match apply::<J, NoLog, St, StoreRng>(&mut self.g, &mut self.d, &mut NoLog, &mut env, dec.tag, idx).unwrap() {
            Outcome::Decision(d) => d,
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

    fn has_code(&mut self, dec: &Decision, want: u32) -> bool { self.find_code(dec, want).is_some() }

    fn apply_code(&mut self, dec: &Decision, want: u32) -> Decision {
        let idx = self.find_code(dec, want).unwrap_or_else(|| panic!("action {want:#x} not offered"));
        self.apply_idx(dec, idx)
    }

    fn pass_to_main1(&mut self, mut dec: Decision, next_turn: bool) -> Decision {
        let t0 = self.g.turn_plan.turn_no;
        for _ in 0..800 {
            if dec.kind == DecisionKind::Priority
                && dec.seat == 0
                && self.g.turn_plan.active == 0
                && self.g.turn_plan.cursor == gx_core::control::step::id::MAIN1
                && (!next_turn || self.g.turn_plan.turn_no > t0)
            {
                return dec;
            }
            dec = self.apply_idx(&dec, 0);
        }
        panic!("never reached seat 0 main1")
    }
}

/// CR 602.5b, 605.1a: activating one colour arm of a split once-each-turn mana
/// ability blocks every other colour arm for the rest of the turn without
/// blocking an independent unsplit once-each-turn ability (even at routine 0),
/// and resets on the next turn.
#[test]
fn split_mana_once_per_turn_blocks_other_colour_arm_same_turn() {
    let mut w = World::new(1);
    let bf = zone::battlefield(4);
    let (prism, rock) = (w.put(0, bf, PRISM), w.put(0, bf, ROCK));
    let dec = w.step();
    let dec = w.pass_to_main1(dec, false);
    let guard = gx_alloc::check::arm();

    let rock_act = code(class::MANA, activate::operand(rock.slot, 0));
    let dec = w.apply_code(&dec, rock_act);
    let red_act = code(class::MANA, activate::operand(prism.slot, 0));
    let blue_act = code(class::MANA, activate::operand(prism.slot, 1));
    let indep_act = code(class::ACTIVATE, activate::operand(prism.slot, 2));
    assert!(w.has_code(&dec, red_act) && w.has_code(&dec, blue_act) && w.has_code(&dec, indep_act));

    let dec2 = w.apply_code(&dec, red_act);
    assert!(!w.has_code(&dec2, red_act), "red arm blocked after use");
    assert!(!w.has_code(&dec2, blue_act), "blue arm blocked by shared ONCE_PER_TURN");
    assert!(w.has_code(&dec2, indep_act), "independent ONCE_PER_TURN at routine 0 stays offered");

    let dec_next = w.pass_to_main1(dec2, true);
    let dec_next = w.apply_code(&dec_next, rock_act);
    assert!(w.has_code(&dec_next, red_act) && w.has_code(&dec_next, blue_act));
    drop(guard);
}

/// CR 106.6, 109.2, 602.2b, 702.29a: mana restricted to "abilities of
/// artifacts" pays an activated ability of an artifact permanent on the
/// battlefield, NOT cycling an artifact card in hand; `Use::Any` mana still
/// pays cycling in hand.
#[test]
fn artifact_ability_mana_rejects_cycling_artifact_card_in_hand() {
    let mut w = World::new(2);
    let (bf, hand) = (zone::battlefield(4), zone::hand(0));
    let (idol, rock_art, cycler) = (w.put(0, bf, IDOL), w.put(0, bf, ART_ROCK), w.put(0, hand, CYCLER));
    let dec = w.step();
    let dec = w.pass_to_main1(dec, false);
    let guard = gx_alloc::check::arm();

    let idol_act = code(class::ACTIVATE, activate::operand(idol.slot, 0));
    let cycle_act = code(class::ACTIVATE, activate::operand(cycler.slot, 0));
    assert!(w.has_code(&dec, idol_act), "potential pays battlefield artifact ability");
    assert!(!w.has_code(&dec, cycle_act), "potential rejects cycling artifact card in hand");

    let dec = w.apply_code(&dec, code(class::MANA, activate::operand(rock_art.slot, 0)));
    assert!(w.has_code(&dec, idol_act), "pooled mana pays battlefield artifact ability");
    assert!(!w.has_code(&dec, cycle_act), "pooled mana rejects cycling artifact card in hand");
    drop(guard);

    let mut w2 = World::new(3);
    let _rock_any = w2.put(0, bf, ANY_AB_ROCK);
    let cycler2 = w2.put(0, hand, CYCLER);
    let dec2 = w2.step();
    let dec2 = w2.pass_to_main1(dec2, false);
    assert!(w2.has_code(&dec2, code(class::ACTIVATE, activate::operand(cycler2.slot, 0))));
}
