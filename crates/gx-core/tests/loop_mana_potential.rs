//! A mana ability whose `ADD_MANA` sits inside a seat or object loop adds
//! nothing to a seat's potential mana (CR 605.3a, 601.2g, 106.1): the loop
//! may run zero times, so its mana is not guaranteed.
//!
//! - A free `{T}` ability `FOR_EACH_SEAT r0, #opponents; ADD_MANA {W}; NEXT;
//!   RET` leaves the potential empty, and a `{W}` spell is not listed.
//! - Guard: the same `ADD_MANA {W}` with no loop is counted, and the `{W}`
//!   spell is listed.
//!
//! The harness is a cut-down copy of `conditional_mana_potential.rs`. Every
//! potential scan is armed: zero allocations.

gx_alloc::install!();

use gx_core::control::activate::potential;
use gx_core::control::game::{self, Options, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::legal::operand::{self, Action};
use gx_core::mana::Supply;
use gx_prog::filter::seats;
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Ability, Pips, Spell, Timing, mana_bit};
use gx_state::event::{Event, mana as unit};
use gx_state::journal::Undo;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::n4;
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::{Face, Part, Program, Static};

type St = n4::Store;
type Dv = n4::Derived;
type J = Undo;

/// Invented stand-in card ids.
const FILLER: u16 = 1;
const SPELL_W: u16 = 2;
/// Invented artifact "Round Stone": `{T}`: for each opponent, add `{W}`.
const LOOP_STONE: u16 = 10;
/// Invented artifact "Plain Stone": `{T}`: add `{W}`.
const PLAIN_STONE: u16 = 11;

const ROUTINES: u16 = 1000;
const DECK: [u16; 20] = [FILLER; 20];
/// `{W}`.
const COST_W: Pips = [1, 0, 0, 0, 0, 0, 0, 0];

struct Book {
    spell_ops: [Op; 2],
    loop_ops: [Op; 5],
    plain_ops: [Op; 3],
    consts: [u32; 1],
}

impl Book {
    fn new() -> Self {
        let mut spell_ops = [Op::ZERO; 2];
        assemble("RET", &mut spell_ops).unwrap();
        let mut loop_ops = [Op::ZERO; 5];
        assemble(
            &format!(
                "FOR_EACH_SEAT r0, #{}, #3\nADD_MANA ctx.controller, k0\nNEXT #0\nRET",
                seats::OPPONENTS
            ),
            &mut loop_ops,
        )
        .unwrap();
        let mut plain_ops = [Op::ZERO; 3];
        assemble("ADD_MANA ctx.controller, k0\nRET", &mut plain_ops).unwrap();
        Self {
            spell_ops,
            loop_ops,
            plain_ops,
            consts: [unit::word(unit::key(0, 0, unit::GENERIC), 1)],
        }
    }

    fn ability_of(&self, card: u16, i: u8) -> Option<Ability<'_>> {
        let ops: &[Op] = match (card, i) {
            (LOOP_STONE, 0) => &self.loop_ops,
            (PLAIN_STONE, 0) => &self.plain_ops,
            _ => return None,
        };
        Some(Ability {
            any_player: false,
            cost: [0; 8],
            tap: true,
            mana: mana_bit(false, true, false, false),
            effect: Spell {
                ops,
                consts: &self.consts,
                regs: 1,
                routine: ROUTINES + card * 8,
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
        (card == SPELL_W).then_some(Spell {
            cost: COST_W,
            timing: Timing::Instant,
            ops: &self.spell_ops,
            regs: 1,
            routine: card,
            ..Spell::EMPTY
        })
    }
    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        self.spell(r, 0)
    }
    fn ability(&self, card: u16, _: u8, i: u8) -> Option<Ability<'_>> {
        self.ability_of(card, i)
    }
    fn ability_by_routine(&self, r: u16) -> Option<Ability<'_>> {
        let k = r.checked_sub(ROUTINES)?;
        self.ability_of(k / 8, (k % 8) as u8)
    }
}

struct World {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    book: Book,
    next_slot: u32,
}

impl World {
    /// A game with `source` on seat 0's battlefield and a `{W}` spell in
    /// seat 0's hand; returns the spell's slot.
    fn new(source: u16) -> (Self, u16) {
        let mut w = Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            book: Book::new(),
            next_slot: 300,
        };
        w.g.set_rng(&Xoshiro256::from_seed(7));
        let decks: [&[u16]; 4] = [&DECK; 4];
        w.with(|cx| {
            let setup = Setup {
                decks: &decks,
                life: 20,
                format: 0,
            };
            game::start_with(cx, &setup, Options { autopay: false }).unwrap();
        });
        let o = w.create(source, zone::battlefield(4));
        w.g.slots[o.slot as usize].set_controller(0);
        w.g.slots[o.slot as usize].status &= !status::SICK;
        let spell = w.create(SPELL_W, zone::hand(0)).slot;
        (w, spell)
    }

    fn create(&mut self, card: u16, z: u8) -> gx_state::store::ObjRef {
        let id = self.next_slot;
        self.next_slot += 1;
        self.with(|cx| {
            let b = cx.batch().unwrap();
            let to = pack_dest(z, Pos::Bottom);
            let ev = Event::zone_move(b, id, to, Cause::Create).with_b(u32::from(card));
            cx.emit_with(&ev, &[]).unwrap()
        })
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

    fn until_priority(&mut self, seat: u8) -> Decision {
        let mut o = self.step();
        for _ in 0..64 {
            let d = match o {
                Outcome::Decision(d) => d,
                other => panic!("unexpected outcome: {other:?}"),
            };
            if d.kind == DecisionKind::Priority && d.seat == seat {
                return d;
            }
            o = self.apply(&d, 0);
        }
        panic!("did not reach priority for seat {seat}");
    }

    fn castable(&mut self, d: &Decision) -> Vec<u16> {
        let posing = d.frame;
        (0..d.count)
            .filter_map(|i| {
                let code = self.with(|cx| {
                    let f = cx.frame(posing).unwrap();
                    gx_core::legal::nth(cx, f, d.kind, u32::from(i)).unwrap()
                });
                match operand::decode(code) {
                    Action::Cast { slot, .. } => Some(slot),
                    _ => None,
                }
            })
            .collect()
    }

    fn potential(&mut self, seat: u8) -> Supply {
        let _guard = gx_alloc::check::arm();
        self.with(|cx| potential(cx, seat))
    }
}

/// CR 605.3a, 601.2g: an `ADD_MANA` inside a `FOR_EACH_SEAT` loop is not
/// guaranteed mana; the potential holds nothing and `{W}` is not listed.
#[test]
fn loop_only_mana_ability_adds_nothing_to_the_potential() {
    let (mut w, spell) = World::new(LOOP_STONE);
    let dec = w.until_priority(0);
    assert_eq!(
        w.potential(0).units(),
        0,
        "CR 605.3a: a loop's mana is not guaranteed"
    );
    assert!(
        !w.castable(&dec).contains(&spell),
        "{{W}} must not be listed from a loop-only mana ability"
    );
}

/// Guard: the same `ADD_MANA {W}` with no loop is one guaranteed unit.
#[test]
fn linear_mana_ability_is_counted() {
    let (mut w, spell) = World::new(PLAIN_STONE);
    let dec = w.until_priority(0);
    assert_eq!(w.potential(0).units(), 1);
    assert!(w.castable(&dec).contains(&spell), "{{W}} is listed");
}
