//! Autopay and mana potential must never let a chosen-sacrifice mana ability
//! give up the enclosing activation's reserved or self-removed source (CR
//! 118.3, 601.2g, 601.2h, 602.2b; issue #5497). Invented cards only; zero
//! allocations.

gx_alloc::install!();

use gx_compile::layout::types as ty;
use gx_core::control::activate::operand;
use gx_core::control::game::{self, Options, Setup};
use gx_core::control::{Ctx, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::legal::{self, class, code};
use gx_prog::filter::{self as pf, Filter, Subtypes};
use gx_prog::op::{assemble, d02_ir_program_filters::Op};
use gx_prog::spell::{Ability, GENERIC, Leg, Pips, Spell, Timing, leg, mana_bit};
use gx_state::event::{Event, mana};
use gx_state::journal::Undo;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::n4;
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::{Face, Program, features::Features};

const SUB_FOOD: u16 = 41;
const FILLER: u16 = 1;
const FOOD: u16 = 2; // Artifact Food: "{2}, {T}, Sacrifice this: RET"
const GOOSE: u16 = 3; // Creature: "{T}, Sacrifice a Food: Add any"
const FOREST: u16 = 4; // Land: "{T}: Add {G}"
const ALTAR: u16 = 5; // Artifact: "Sacrifice a creature: Add {G}"
const BODY: u16 = 6; // Vanilla creature
const DRUM: u16 = 7; // Artifact: "{T}, Tap an untapped creature: Add {G}"
const TAP_FOOD: u16 = 8; // Artifact Food: "{1}, {T}: RET" (no self-sac)
const SAC_FOOD: u16 = 9; // Artifact Food: "{2}, Sacrifice this: RET" (no {T})
const SELF_TAP_SAC: u16 = 10; // Artifact: "{T}: Add {G}" & "{1}, Sacrifice this: RET"

const fn w(t: u8) -> u32 {
    mana::word(mana::key(0, t, mana::GENERIC), 1)
}
const COLS: [[u32; 1]; 5] = [[w(0)], [w(1)], [w(2)], [w(3)], [w(4)]];

const fn leg_of(kind: u8, sub: u16, bits: u16) -> Leg {
    let mut f = Filter::ANY;
    if sub != 0 {
        let a = &mut f.atoms[0];
        (a.kind, a.cmp, a.value, a.clauses, f.atoms_n) =
            (pf::atom::SUBTYPE, pf::cmp::EQ, sub as i16, 0xff, 1);
        f = f.with_needs();
    } else if bits != 0 {
        let (m, c) = ((bits as u128) << pf::sig::TYPES, &mut f.clauses[0]);
        (c.mask, c.want, c.patch, f.n) = (m, m, pf::patch::NONE, 1);
    }
    Leg {
        kind,
        n: 1,
        filter: f,
    }
}

const LEGS: [Leg; 4] = [
    leg_of(leg::SACRIFICE_SELF, 0, 0),
    leg_of(leg::SACRIFICE, SUB_FOOD, 0),
    leg_of(leg::SACRIFICE, 0, ty::CREATURE),
    leg_of(leg::TAP_UNTAPPED, 0, ty::CREATURE),
];

fn generic(n: u8) -> Pips {
    let mut p = [0u8; 8];
    p[GENERIC] = n;
    p
}

struct Book {
    add: [Op; 2],
}

impl Book {
    fn new() -> Self {
        let mut add = [Op::ZERO; 2];
        assemble("ADD_MANA ctx.controller, k0\nRET", &mut add).unwrap();
        Self { add }
    }
    fn mana(&self, r: u16, tap: bool, col: usize, costs: &'static [Leg]) -> Option<Ability<'_>> {
        let mut a = Ability::default();
        (a.tap, a.mana, a.costs) = (tap, mana_bit(false, true, false, false), costs);
        (a.effect.ops, a.effect.consts, a.effect.routine) = (&self.add, COLS.get(col)?, r);
        Some(a)
    }
    fn act(&self, r: u16, cost: Pips, tap: bool, costs: &'static [Leg]) -> Option<Ability<'_>> {
        Some(Ability {
            cost,
            tap,
            costs,
            effect: Spell {
                ops: &self.add[1..],
                routine: r,
                timing: Timing::Instant,
                regs: 1,
                ..Spell::EMPTY
            },
            ..Ability::default()
        })
    }
    fn ability_of(&self, card: u16, i: u8) -> Option<Ability<'_>> {
        let r = 100 + 8 * card + u16::from(i);
        match (card, i) {
            (FOOD, 0) => self.act(r, generic(2), true, &LEGS[0..1]),
            (GOOSE, 0..=4) => self.mana(r, true, usize::from(i), &LEGS[1..2]),
            (FOREST, 0) => self.mana(r, true, 4, &[]),
            (ALTAR, 0) => self.mana(r, false, 4, &LEGS[2..3]),
            (DRUM, 0) => self.mana(r, true, 4, &LEGS[3..4]),
            (TAP_FOOD, 0) => self.act(r, generic(1), true, &[]),
            (SAC_FOOD, 0) => self.act(r, generic(2), false, &LEGS[0..1]),
            (SELF_TAP_SAC, 0) => self.mana(r, true, 4, &[]),
            (SELF_TAP_SAC, 1) => self.act(r, generic(1), false, &LEGS[0..1]),
            _ => None,
        }
    }
}

impl Program for Book {
    fn face(&self, c: u16, _: u8) -> Face {
        let mut f = Face::default();
        f.types = match c {
            FOOD | ALTAR | DRUM | TAP_FOOD | SAC_FOOD | SELF_TAP_SAC => ty::ARTIFACT,
            GOOSE | BODY => ty::CREATURE,
            FOREST => ty::LAND,
            _ => return f,
        };
        (f.power, f.toughness, f.name) = (1, 1, u32::from(c));
        f
    }
    fn subtypes(&self, c: u16, _: u8) -> Subtypes {
        if matches!(c, FOOD | TAP_FOOD | SAC_FOOD) {
            [SUB_FOOD, 0, 0, 0, 0, 0]
        } else {
            [0; gx_prog::filter::SUBTYPE_CELLS]
        }
    }
    fn ability(&self, card: u16, _: u8, i: u8) -> Option<Ability<'_>> {
        self.ability_of(card, i)
    }
    fn ability_by_routine(&self, r: u16) -> Option<Ability<'_>> {
        let k = r.checked_sub(100)?;
        self.ability_of(k / 8, (k % 8) as u8)
    }
    fn features(&self) -> Features {
        Features {
            flex_mana: true,
            ..Features::NONE
        }
    }
}

type St = n4::Store;
type Dv = n4::Derived;

struct World {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    book: Book,
}

impl World {
    fn new(cards: &[u16]) -> (Self, gx_core::control::Decision, u16) {
        let mut w = Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            book: Book::new(),
        };
        let decks = [&[FILLER; 20][..]; 4];
        w.g.set_rng(&Xoshiro256::from_seed(11));
        let (mut src, mut log) = (StoreRng, ());
        let mut env = Env::new(&mut src, &w.book, &mut *w.x);
        {
            let mut cx = Ctx::<Undo, (), St, StoreRng>::new(&mut *w.g, &mut *w.d, &mut log, &mut env);
            let setup = Setup {
                decks: &decks,
                life: 20,
                format: 0,
            };
            game::start_with(&mut cx, &setup, Options { autopay: true }).unwrap();
            let bf = pack_dest(zone::battlefield(4), Pos::Bottom);
            for s in 0..4u32 {
                for (k, &card) in cards.iter().enumerate() {
                    let b = cx.batch().unwrap();
                    let id = 300 + 32 * s + k as u32;
                    let ev = Event::zone_move(b, id, bf, Cause::Create).with_b(u32::from(card));
                    let sl = &mut cx.g.slots[cx.emit_with(&ev, &[]).unwrap().slot as usize];
                    sl.set_controller(s as u8);
                    sl.status &= !status::SICK;
                }
            }
        }
        let mut o = step::<Undo, (), St, StoreRng>(&mut w.g, &mut w.d, &mut (), &mut env).unwrap();
        let dec = loop {
            let Outcome::Decision(d) = o else {
                panic!("{o:?}");
            };
            if d.kind == DecisionKind::Priority {
                break d;
            }
            o = apply::<Undo, (), St, StoreRng>(&mut w.g, &mut w.d, &mut (), &mut env, d.tag, 0)
                .unwrap();
        };
        let base = 300 + 32 * u16::from(dec.seat);
        (w, dec, base)
    }

    fn find_action(&mut self, dec: gx_core::control::Decision, want: u32) -> Option<u16> {
        let (mut src, mut log) = (StoreRng, ());
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut cx =
            Ctx::<Undo, (), St, StoreRng>::new(&mut *self.g, &mut *self.d, &mut log, &mut env);
        let f = cx.frame(dec.frame).unwrap();
        let n = legal::fill(&mut cx, f, dec.kind);
        (0..n)
            .find(|&i| legal::nth(&mut cx, f, dec.kind, i) == Some(want))
            .map(|i| i as u16)
    }

    fn activate_and_step(
        &mut self,
        dec: gx_core::control::Decision,
        slot: u16,
        ab: u8,
    ) -> Outcome {
        let want = code(class::ACTIVATE, operand(slot, ab));
        let idx = self
            .find_action(dec, want)
            .expect("expected activation to be offered");
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        apply::<Undo, (), St, StoreRng>(&mut self.g, &mut self.d, &mut (), &mut env, dec.tag, idx)
            .unwrap()
    }
}

#[test]
fn food_with_only_itself_and_goose_is_not_legal() {
    let (mut w, dec, base) = World::new(&[FOOD, GOOSE, FOREST]);
    let armed = gx_alloc::check::arm();
    assert_eq!(
        w.find_action(dec, code(class::ACTIVATE, operand(base, 0))),
        None,
        "Food must not count Goose sacrificing that same Food"
    );
    assert_eq!(armed.disarm(), 0);
}

#[test]
fn food_with_second_food_and_goose_autopays_cleanly() {
    let (mut w, dec, base) = World::new(&[FOOD, GOOSE, FOREST, FOOD]);
    let armed = gx_alloc::check::arm();
    let Outcome::Decision(next) = w.activate_and_step(dec, base, 0) else {
        panic!("expected Priority after activation");
    };
    assert_eq!(armed.disarm(), 0);
    assert_eq!(next.kind, DecisionKind::Priority);
    let gy = zone::graveyard(usize::from(dec.seat));
    assert_eq!(w.g.slots[usize::from(base)].zone, gy);
    assert_eq!(w.g.slots[usize::from(base + 3)].zone, gy);
}

#[test]
fn autopay_skips_goose_with_only_reserved_food_and_uses_altar() {
    let (mut w, dec, base) = World::new(&[FOOD, GOOSE, ALTAR, FOREST, BODY]);
    let armed = gx_alloc::check::arm();
    let Outcome::Decision(next) = w.activate_and_step(dec, base, 0) else {
        panic!("expected Priority after activation");
    };
    assert_eq!(armed.disarm(), 0);
    assert_eq!(next.kind, DecisionKind::Priority);
    let gy = zone::graveyard(usize::from(dec.seat));
    assert_eq!(w.g.slots[usize::from(base)].zone, gy);
    assert_eq!(w.g.slots[usize::from(base + 4)].zone, gy);
}

#[test]
fn autopay_leaves_the_mana_source_that_would_take_the_reserved_food() {
    // Forest + Drum (tap creature) pay {2}, so Food is legal; Goose sits at a
    // lower slot with only the reserved Food as candidate. Autopay leaves
    // Goose alone and pays with the other two.
    let (mut w, dec, base) = World::new(&[FOOD, GOOSE, FOREST, DRUM, BODY]);
    let armed = gx_alloc::check::arm();
    let Outcome::Decision(next) = w.activate_and_step(dec, base, 0) else {
        panic!("expected Priority after activation");
    };
    assert_eq!(armed.disarm(), 0);
    assert_eq!(next.kind, DecisionKind::Priority);
    let gy = zone::graveyard(usize::from(dec.seat));
    assert_eq!(w.g.slots[usize::from(base)].zone, gy, "the cost took the Food");
    assert_eq!(w.g.slots[usize::from(base + 1)].zone, zone::battlefield(4));
}

#[test]
fn tap_only_food_excludes_itself_from_goose_potential_and_autopay() {
    let (mut w1, dec1, base1) = World::new(&[TAP_FOOD, GOOSE]);
    let armed = gx_alloc::check::arm();
    assert_eq!(
        w1.find_action(dec1, code(class::ACTIVATE, operand(base1, 0))),
        None,
        "non-mana {{T}} source must not count Goose sacrificing it"
    );
    assert_eq!(armed.disarm(), 0);

    let (mut w2, dec2, base2) = World::new(&[TAP_FOOD, GOOSE, TAP_FOOD]);
    let armed = gx_alloc::check::arm();
    let Outcome::Decision(next) = w2.activate_and_step(dec2, base2, 0) else {
        panic!("expected Priority after activation");
    };
    assert_eq!(armed.disarm(), 0);
    assert_eq!(next.kind, DecisionKind::Priority);
    assert_ne!(w2.g.slots[usize::from(base2)].status & status::TAPPED, 0);
    assert_eq!(
        w2.g.slots[usize::from(base2 + 2)].zone,
        zone::graveyard(usize::from(dec2.seat))
    );
}

#[test]
fn non_tap_removes_self_excludes_itself_from_goose_but_still_taps_itself_for_mana() {
    let (mut w1, dec1, base1) = World::new(&[SAC_FOOD, GOOSE, FOREST]);
    let armed = gx_alloc::check::arm();
    assert_eq!(
        w1.find_action(dec1, code(class::ACTIVATE, operand(base1, 0))),
        None
    );
    assert_eq!(armed.disarm(), 0);

    let (mut w2, dec2, base2) = World::new(&[SAC_FOOD, GOOSE, FOREST, SAC_FOOD]);
    let armed = gx_alloc::check::arm();
    let Outcome::Decision(next2) = w2.activate_and_step(dec2, base2, 0) else {
        panic!("expected Priority after activation");
    };
    assert_eq!(armed.disarm(), 0);
    assert_eq!(next2.kind, DecisionKind::Priority);
    let gy2 = zone::graveyard(usize::from(dec2.seat));
    assert_eq!(w2.g.slots[usize::from(base2)].zone, gy2);
    assert_eq!(w2.g.slots[usize::from(base2 + 3)].zone, gy2);

    // CR 601.2g, 601.2h: a permanent with "{T}: Add {G}" and "{1}, Sacrifice
    // this" can tap itself for {G} during mana payment and then sacrifice itself.
    let (mut w3, dec3, base3) = World::new(&[SELF_TAP_SAC]);
    let armed = gx_alloc::check::arm();
    let Outcome::Decision(next3) = w3.activate_and_step(dec3, base3, 1) else {
        panic!("expected Priority after activation");
    };
    assert_eq!(armed.disarm(), 0);
    assert_eq!(next3.kind, DecisionKind::Priority);
    assert_eq!(
        w3.g.slots[usize::from(base3)].zone,
        zone::graveyard(usize::from(dec3.seat))
    );
}
