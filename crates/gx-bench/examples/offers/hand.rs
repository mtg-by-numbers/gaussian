//! The hand-made first position: a board of two invented creatures in a
//! two-seat game, in which the listed activation of one cannot be paid.
//! The creature `ACT` has "{1}, {T}, tap an untapped creature you control:
//! gain 1 life"; `SPAWN` has "Sacrifice this creature: add {G}". The only way
//! to make the `{1}` sacrifices `SPAWN`, and then the only creature left is
//! `ACT` itself, tapped by its own `{T}` (CR 107.5, 601.2h, 602.2b): no
//! candidate for the tap leg. A listed activation here is a dead end.
//!
//! `Hand::under` is the first position of `--under` (#5170): `SRC` has "{T}, tap an untapped
//! creature you control: add {G}" beside a creature `HELP`, and the hand holds `SPELL`, whose
//! cost is {G}. The cast is payable (tap `HELP` for the cost, then `SRC` for {G}).

use gx_core::control::game::{self, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::legal;
use gx_prog::filter::{self as pf, Filter};
use gx_prog::op::{assemble, d02_ir_program_filters::Op};
use gx_prog::spell::{Ability, GENERIC, Leg, Spell, Timing, leg, mana_bit};
use gx_state::event::{Event, EventKind as K, mana};
use gx_state::journal::NoJournal;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::n4;
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::{Face, Program};

use super::Arena;

type St = n4::Store;
type Dv = n4::Derived;

const FILLER: u16 = 1;
const ACT: u16 = 2;
const SPAWN: u16 = 3;
const SRC: u16 = 4;
const HELP: u16 = 5;
const SPELL: u16 = 6;
const FILTER: u16 = 7;
const BASIC: u16 = 8;
const SAC: u16 = 9;
const UB: [u32; 2] = [
    mana::word(mana::key(0, 1, mana::GENERIC), 1),
    mana::word(mana::key(0, 2, mana::GENERIC), 1),
];
const GREEN: [u32; 1] = [mana::word(mana::key(0, 4, mana::GENERIC), 1)];
const SAC_OTHER: [Leg; 1] = [creature_leg(leg::SACRIFICE_OTHER)];
const TAP_CREATURE: [Leg; 1] = [creature_leg(leg::TAP_UNTAPPED)];
const SAC_SELF: [Leg; 1] = [creature_leg(leg::SACRIFICE_SELF)];

const fn creature_leg(kind: u8) -> Leg {
    let mut f = Filter::ANY;
    if kind == leg::TAP_UNTAPPED || kind == leg::SACRIFICE_OTHER {
        let m = (gx_compile::layout::types::CREATURE as u128) << pf::sig::TYPES;
        (
            f.clauses[0].mask,
            f.clauses[0].want,
            f.clauses[0].patch,
            f.n,
        ) = (m, m, pf::patch::NONE, 1);
    }
    Leg {
        kind,
        n: if kind == leg::SACRIFICE_SELF { 0 } else { 1 },
        filter: f,
    }
}

/// The invented program (`ops`: add mana, gain life; each ends in `RET`).
struct Book([Op; 2], [Op; 3], bool, [Op; 3]);

impl Program for Book {
    fn face(&self, card: u16, _: u8) -> Face {
        let mut f = Face::default();
        if matches!(card, ACT | SPAWN | SRC | HELP | FILTER | BASIC | SAC) {
            (f.types, f.power, f.toughness) = (gx_compile::layout::types::CREATURE, 1, 1);
        }
        f
    }
    fn spell(&self, card: u16, _: u8) -> Option<Spell<'_>> {
        if card != SPELL {
            return None;
        }
        Some(Spell {
            cost: if self.2 {
                [0, 1, 1, 0, 0, 0, 0, 0]
            } else {
                [0, 0, 0, 0, 1, 0, 0, 0]
            },
            timing: Timing::Instant,
            ops: &self.1,
            regs: 1,
            routine: 100 + SPELL,
            ..Spell::EMPTY
        })
    }
    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        self.spell(r.checked_sub(100)?, 0)
    }
    fn ability(&self, card: u16, _: u8, i: u8) -> Option<Ability<'_>> {
        let mut a = Ability::default();
        match (card, i) {
            (ACT, 0) => {
                (a.tap, a.cost[GENERIC], a.costs) = (true, 1, &TAP_CREATURE);
                (a.effect.ops, a.effect.regs, a.effect.timing) = (&self.1, 1, Timing::Instant);
            }
            (SPAWN, 0) => {
                (a.mana, a.costs) = (mana_bit(false, true, false, false), &SAC_SELF);
                (a.effect.ops, a.effect.consts) = (&self.0, &GREEN);
            }
            (SRC, 0) => {
                (a.tap, a.mana, a.costs) =
                    (true, mana_bit(false, true, false, false), &TAP_CREATURE);
                (a.effect.ops, a.effect.consts) = (&self.0, &GREEN);
            }
            (FILTER, 0) => {
                (a.tap, a.cost[GENERIC]) = (true, 1);
                a.mana = mana_bit(false, true, false, false);
                (a.effect.ops, a.effect.consts) = (&self.3, &UB);
            }
            (SAC, 0) => {
                (a.mana, a.costs) = (mana_bit(false, true, false, false), &SAC_OTHER);
                (a.effect.ops, a.effect.consts) = (&self.0, &GREEN);
            }
            (BASIC, 0) => {
                (a.tap, a.mana) = (true, mana_bit(false, true, false, false));
                (a.effect.ops, a.effect.consts) = (&self.0, &GREEN);
            }
            _ => return None,
        }
        a.effect.routine = 100 + card;
        Some(a)
    }
    fn ability_by_routine(&self, r: u16) -> Option<Ability<'_>> {
        self.ability(r.checked_sub(100)?, 0, 0)
    }
}

/// The two-seat game with the board put in by hand.
pub struct Hand {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    book: Book,
}

impl Hand {
    /// The game at the first priority decision (seat 1, the first active seat), with `ACT` and
    /// `SPAWN` on seat 1's battlefield, neither summoning sick.
    pub fn start() -> (Self, Decision) {
        Self::with(&[ACT, SPAWN], &[], false)
    }

    /// The first position of `--under`: see the module's text.
    pub fn under() -> (Self, Decision) {
        Self::with(&[SRC, HELP], &[SPELL], false)
    }

    /// The sacrifice position of `--under`: `SAC` has "Sacrifice another creature: add {G}"
    /// beside `HELP`, and `SPELL` costs {G}.
    pub fn sac() -> (Self, Decision) {
        Self::with(&[SAC, HELP], &[SPELL], false)
    }

    /// The filter position of `--under`: `FILTER` has "{1}, {T}: add {U}{B}", `BASIC` has
    /// "{T}: add {G}", and `SPELL` costs {U}{B}: payable only through `BASIC`, then `FILTER`.
    pub fn filter() -> (Self, Decision) {
        Self::with(&[FILTER, BASIC], &[SPELL], true)
    }

    /// The game at its first priority decision with `board` on seat 1's battlefield, neither
    /// summoning sick, and `hand` in its hand.
    fn with(board: &[u16], hand: &[u16], filter: bool) -> (Self, Decision) {
        let (mut add, mut gain) = ([Op::ZERO; 2], [Op::ZERO; 3]);
        assemble("ADD_MANA ctx.controller, k0\nRET", &mut add).unwrap();
        let mut two = [Op::ZERO; 3];
        assemble(
            "ADD_MANA ctx.controller, k0\nADD_MANA ctx.controller, k1\nRET",
            &mut two,
        )
        .unwrap();
        assemble("GAIN_LIFE ctx.controller, #1\nRET", &mut gain).unwrap();
        let mut h = Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            book: Book(add, gain, filter, two),
        };
        h.g.set_rng(&Xoshiro256::from_seed(7));
        let decks: [&[u16]; 2] = [&[FILLER; 20]; 2];
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &h.book, &mut *h.x);
        let mut log = ();
        let mut cx =
            Ctx::<NoJournal, (), St, StoreRng>::new(&mut h.g, &mut h.d, &mut log, &mut env);
        game::start(
            &mut cx,
            &Setup {
                decks: &decks,
                life: 20,
                format: 0,
            },
        )
        .unwrap();
        for (card, to) in board
            .iter()
            .map(|&c| (c, zone::battlefield(4)))
            .chain(hand.iter().map(|&c| (c, zone::hand(1))))
        {
            let slot = (0..cx.g.slots.len())
                .find(|&i| zone::bit(&cx.g.free, i))
                .unwrap();
            let ev = Event::new(K::ZoneMove, 0)
                .with_a(slot as u32)
                .with_b(u32::from(card) | 1 << 24)
                .with_c(pack_dest(to, Pos::Top))
                .with_cause(Cause::Create as u8);
            let o = cx.emit_with(&ev, &[]).unwrap();
            cx.g.slots[usize::from(o.slot)].status &= !status::SICK;
        }
        let mut o =
            step::<NoJournal, (), St, StoreRng>(&mut h.g, &mut h.d, &mut (), &mut env).unwrap();
        loop {
            let Outcome::Decision(d) = o else {
                panic!("{o:?}")
            };
            if d.kind == DecisionKind::Priority {
                return (h, d);
            }
            o = apply::<NoJournal, (), St, StoreRng>(
                &mut h.g,
                &mut h.d,
                &mut (),
                &mut env,
                d.tag,
                0,
            )
            .unwrap();
        }
    }
}

impl Arena for Hand {
    fn restore(&mut self, from: &Self) {
        *self.g = *from.g;
        *self.d = *from.d;
    }
    fn list(&mut self, d: &Decision) -> Vec<u32> {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut log = ();
        let mut cx =
            Ctx::<NoJournal, (), St, StoreRng>::new(&mut self.g, &mut self.d, &mut log, &mut env);
        let Some(f) = cx.frame(d.frame) else {
            return vec![];
        };
        let mut out = vec![0; usize::from(d.count)];
        legal::enumerate(&mut cx, f, d.kind, &mut legal::Sink::all(&mut out));
        out
    }
    fn flooded(&mut self, d: &Decision) -> Vec<u32> {
        super::under::flood(&self.g, &self.d, &self.book, d)
    }
    fn answer(&mut self, d: &Decision, i: u16) -> Result<Outcome, String> {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        apply::<NoJournal, (), St, StoreRng>(&mut self.g, &mut self.d, &mut (), &mut env, d.tag, i)
            .map_err(|e| format!("{e:?}"))
    }
    fn same(&self, other: &Self) -> bool {
        *self.g == *other.g
    }
    fn card(&self, slot: u16) -> u16 {
        self.g.slots[usize::from(slot)].card
    }
    fn board(&self) -> String {
        let bf = self.g.zone_slots(zone::battlefield(4));
        let one = |&s: &u16| {
            let sl = &self.g.slots[usize::from(s)];
            format!(
                "{}{}",
                sl.card,
                if sl.status & status::TAPPED != 0 {
                    "T"
                } else {
                    ""
                }
            )
        };
        format!(
            "battlefield {}",
            bf.iter().map(one).collect::<Vec<_>>().join(" ")
        )
    }
}
