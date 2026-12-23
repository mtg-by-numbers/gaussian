//! The potential's per-source readiness cache (05 "Mana potential"; CR
//! 605.1a, 605.3a, 601.2g, 307.5, 602.5d): a source with two cost-free `{T}`
//! mana abilities of different timing reads each one's own answer, not the
//! answer a sorcery-timed sibling left. Invented cards: `MIX_SI` has a
//! sorcery-timed red ability first and an instant green one second,
//! `MIX_IS` the reverse. Every engine run is armed: zero allocations.

gx_alloc::install!();

use gx_core::control::activate::potential;
use gx_core::control::game::{self, Options, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::mana::Supply;
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Ability, GENERIC, Spell, Timing, mana_bit};
use gx_state::event::{Event, mana as unit};
use gx_state::journal::Undo;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::n4;
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::features::Features;
use gx_view::ce::part::{Face, Part, Program, Static};

type St = n4::Store;
type Dv = n4::Derived;
type J = Undo;

const SPELL: u16 = 7;
const MIX_SI: u16 = 64;
const MIX_IS: u16 = 65;
const ROUTINES: u16 = 1000;
const STRIDE: u32 = 48;
/// Red (type 3) and green (type 4).
const RED: u8 = 3;
const GREEN: u8 = 4;

struct Book {
    spell: [Op; 2],
    add: [Op; 3],
    words: [[u32; 1]; 2],
}

impl Book {
    fn new() -> Self {
        let mut spell = [Op::ZERO; 2];
        assemble("RET", &mut spell).unwrap();
        let mut add = [Op::ZERO; 3];
        assemble("ADD_MANA ctx.controller, k0\nRET", &mut add).unwrap();
        let w = |t: u8| [unit::word(unit::key(0, t, unit::GENERIC), 1)];
        Self {
            spell,
            add,
            words: [w(RED), w(GREEN)],
        }
    }
    fn ability_of(&self, card: u16, i: u8) -> Option<Ability<'_>> {
        // (sorcery?, colour index) per ability, in order.
        let (sorcery, c) = match (card, i) {
            (MIX_SI, 0) | (MIX_IS, 1) => (true, 0),
            (MIX_SI, 1) | (MIX_IS, 0) => (false, 1),
            _ => return None,
        };
        Some(Ability {
            any_player: false,
            cost: [0; 8],
            tap: true,
            mana: mana_bit(false, true, false, false),
            effect: Spell {
                ops: &self.add,
                consts: &self.words[c],
                timing: if sorcery {
                    Timing::Sorcery
                } else {
                    Timing::Instant
                },
                routine: ROUTINES + card * 8 + u16::from(i),
                ..Spell::EMPTY
            },
            costs: &[],
            identity: 0,
            zone: 0,
        })
    }
}

impl Program for Book {
    fn face(&self, _: u16, _: u8) -> Face {
        Face::default()
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }
    fn part(&self, _: u16, _: u8) -> Option<Part> {
        None
    }
    fn spell(&self, card: u16, _: u8) -> Option<Spell<'_>> {
        let mut cost = [0u8; 8];
        cost[GENERIC] = 0;
        (card == 1).then_some(Spell {
            cost,
            timing: Timing::Instant,
            ops: &self.spell,
            regs: 1,
            routine: SPELL,
            ..Spell::EMPTY
        })
    }
    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        (r == SPELL).then(|| self.spell(1, 0)).flatten()
    }
    fn ability(&self, card: u16, _: u8, i: u8) -> Option<Ability<'_>> {
        self.ability_of(card, i)
    }
    fn ability_by_routine(&self, r: u16) -> Option<Ability<'_>> {
        let k = r.checked_sub(ROUTINES)?;
        self.ability_of(k / 8, (k % 8) as u8)
    }
    fn features(&self) -> Features {
        Features {
            flex_mana: true,
            ..Features::NONE
        }
    }
}

const DECK: [u16; 20] = [1; 20];

struct World {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    book: Book,
}

impl World {
    fn new(card: u16) -> Self {
        let mut w = Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            book: Book::new(),
        };
        w.g.set_rng(&Xoshiro256::from_seed(3));
        let decks: [&[u16]; 4] = [&DECK; 4];
        w.with(|cx| {
            let setup = Setup {
                decks: &decks,
                life: 20,
                format: 0,
            };
            game::start_with(cx, &setup, Options { autopay: true }).unwrap();
        });
        for s in 0..4u32 {
            let o = w.with(|cx| {
                let b = cx.batch().unwrap();
                let to = pack_dest(zone::battlefield(4), Pos::Bottom);
                let ev = Event::zone_move(b, 300 + STRIDE * s, to, Cause::Create)
                    .with_b(u32::from(card));
                cx.emit_with(&ev, &[]).unwrap()
            });
            w.g.slots[o.slot as usize].set_controller(s as u8);
        }
        w
    }
    fn with<T>(&mut self, f: impl FnOnce(&mut Ctx<'_, '_, J, (), St, StoreRng>) -> T) -> T {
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
    /// The active seat's potential at the first priority decision whose
    /// step is (`main`) or is not a main step, with an empty stack.
    fn potential_at(&mut self, main: bool) -> Supply {
        let mut o = self.step();
        for _ in 0..2000 {
            let Outcome::Decision(d) = o else {
                panic!("{o:?}");
            };
            let c = self.g.turn_plan.cursor;
            let is_main = c == step_id::MAIN1 || c == step_id::MAIN2;
            let a = gx_core::control::step::active(&mut *self.g);
            if d.kind == DecisionKind::Priority && is_main == main && d.seat == a {
                return self.with(|cx| potential(cx, a));
            }
            o = self.apply(&d, 0);
        }
        panic!("no such priority decision");
    }
}

use gx_core::control::step::id as step_id;

fn word(t: u8) -> u32 {
    unit::word(unit::key(0, t, unit::GENERIC), 1)
}

/// Outside a main phase the sorcery-timed ability is not ready (CR 307.5,
/// 602.5d); the instant one, second, is, and its green mana counts.
#[test]
fn instant_second_counts_outside_main() {
    let mut w = World::new(MIX_SI);
    let armed = gx_alloc::check::arm();
    let s = w.potential_at(false);
    assert_eq!(armed.disarm(), 0);
    assert_eq!(s.flex.len, 0);
    assert!(s.cells.contains(&word(GREEN)), "green is in the potential");
    assert!(!s.cells.contains(&word(RED)));
}

/// The reverse order: the instant ability is first, so its green counts.
#[test]
fn instant_first_counts_outside_main() {
    let mut w = World::new(MIX_IS);
    let armed = gx_alloc::check::arm();
    let s = w.potential_at(false);
    assert_eq!(armed.disarm(), 0);
    assert_eq!(s.flex.len, 0);
    assert!(s.cells.contains(&word(GREEN)));
    assert!(!s.cells.contains(&word(RED)));
}

/// In the active seat's main phase with an empty stack both abilities can be activated with
/// priority. Who pays a cost has none, so for a cost only the instant one counts, in either
/// order (CR 602.5d, 605.3a).
#[test]
fn only_the_instant_one_counts_for_a_cost_in_main() {
    for card in [MIX_SI, MIX_IS] {
        let mut w = World::new(card);
        let armed = gx_alloc::check::arm();
        let s = w.potential_at(true);
        assert_eq!(armed.disarm(), 0);
        assert_eq!(s.flex.len, 0, "card {card}");
        assert!(s.cells.contains(&word(GREEN)), "card {card}");
        assert!(!s.cells.contains(&word(RED)), "card {card}");
    }
}
