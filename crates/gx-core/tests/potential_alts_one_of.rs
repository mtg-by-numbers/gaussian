//! `potential::alts`: a permanent combining a 1-mana ability (`{G}` or `{C}`)
//! with a multi-mana "any one colour" ability (`{W}{W}`..`{G}{G}`) must keep
//! its `ONE_TYPE` alternative (and any distinct lower-amount key such as `{C}`)
//! in `Supply::multi` instead of discarding it on `ALTS` overflow
//! (CR 106.1, 601.2g, 605.3a).

gx_alloc::install!();

use gx_core::control::activate::potential;
use gx_core::control::game::{self, Options, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::legal::{class, class_of};
use gx_core::mana::{self, Supply};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Ability, Pips, Spell, Timing, mana_bit};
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
const BASIC_G: u16 = 2;
const GREEN_AND_TWO_ANY: u16 = 3;
const TWO_ANY_AND_GREEN: u16 = 4;
const COLORLESS_AND_TWO_ANY: u16 = 5;
const COLORLESS_AND_RESTRICTED_TWO_ANY: u16 = 6;
const GREEN_TWO_ANY_AND_MULTI_OP: u16 = 8;

const BASE_SLOT: u16 = 300;
const ROUTINES: u16 = 100;
const DECK: [u16; 20] = [1; 20];

const fn word(class: u8, ty: u8, n: u8) -> u32 {
    unit::word(unit::key(class, ty, unit::GENERIC), n)
}

const ONE_G: [u32; 1] = [word(0, 4, 1)];
const ONE_C: [u32; 1] = [word(0, 5, 1)];
const TWO: [[u32; 1]; 5] = [
    [word(0, 0, 2)],
    [word(0, 1, 2)],
    [word(0, 2, 2)],
    [word(0, 3, 2)],
    [word(0, 4, 2)],
];
const TWO_CLASS1: [[u32; 1]; 5] = [
    [word(1, 0, 2)],
    [word(1, 1, 2)],
    [word(1, 2, 2)],
    [word(1, 3, 2)],
    [word(1, 4, 2)],
];
const TWO_RG: [u32; 2] = [word(0, 3, 1), word(0, 4, 1)];

struct Book {
    spell: [Op; 2],
    add: [Op; 3],
    add_two: [Op; 4],
    cost: Pips,
}

impl Book {
    fn new(cost: Pips) -> Self {
        let (mut spell, mut add, mut add_two) = ([Op::ZERO; 2], [Op::ZERO; 3], [Op::ZERO; 4]);
        assemble("RET", &mut spell).unwrap();
        assemble("ADD_MANA ctx.controller, k0\nRET", &mut add).unwrap();
        assemble(
            "ADD_MANA ctx.controller, k0\nADD_MANA ctx.controller, k1\nRET",
            &mut add_two,
        )
        .unwrap();
        Self {
            spell,
            add,
            add_two,
            cost,
        }
    }

    fn spell_row(&self) -> Spell<'_> {
        Spell {
            cost: self.cost,
            timing: Timing::Instant,
            ops: &self.spell,
            regs: 1,
            routine: SPELL,
            ..Spell::EMPTY
        }
    }

    fn mana<'a>(&'a self, r: u16, ops: &'a [Op], consts: &'static [u32]) -> Option<Ability<'a>> {
        Some(Ability {
            any_player: false,
            cost: [0; 8],
            tap: true,
            mana: mana_bit(false, true, false, false),
            effect: Spell {
                ops,
                consts,
                routine: r,
                ..Spell::EMPTY
            },
            costs: &[],
            identity: 0,
            zone: 0,
        })
    }

    fn ability_of(&self, card: u16, i: u8) -> Option<Ability<'_>> {
        let r = ROUTINES + 8 * card + u16::from(i);
        match (card, i) {
            (BASIC_G | GREEN_AND_TWO_ANY | GREEN_TWO_ANY_AND_MULTI_OP, 0) => {
                self.mana(r, &self.add, &ONE_G)
            }
            (GREEN_AND_TWO_ANY | COLORLESS_AND_TWO_ANY | GREEN_TWO_ANY_AND_MULTI_OP, 1..6) => {
                self.mana(r, &self.add, &TWO[usize::from(i - 1)])
            }
            (TWO_ANY_AND_GREEN, 0..5) => self.mana(r, &self.add, &TWO[usize::from(i)]),
            (TWO_ANY_AND_GREEN, 5) => self.mana(r, &self.add, &ONE_G),
            (COLORLESS_AND_TWO_ANY | COLORLESS_AND_RESTRICTED_TWO_ANY, 0) => {
                self.mana(r, &self.add, &ONE_C)
            }
            (COLORLESS_AND_RESTRICTED_TWO_ANY, 1..6) => {
                self.mana(r, &self.add, &TWO_CLASS1[usize::from(i - 1)])
            }
            (GREEN_TWO_ANY_AND_MULTI_OP, 6) => self.mana(r, &self.add_two, &TWO_RG),
            _ => None,
        }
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
        (card == 1).then(|| self.spell_row())
    }
    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        (r == SPELL).then(|| self.spell_row())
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

struct World {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    book: Book,
}

impl World {
    fn new(cards: &[u16], cost: Pips) -> Self {
        let mut w = Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            book: Book::new(cost),
        };
        w.g.set_rng(&Xoshiro256::from_seed(3));
        let decks: [&[u16]; 4] = [&DECK; 4];
        w.with(|cx| {
            let setup = Setup {
                decks: &decks,
                life: 20,
                format: 0,
            };
            game::start_with(cx, &setup, Options { autopay: false }).unwrap();
        });
        for (k, &card) in cards.iter().enumerate() {
            let o = w.with(|cx| {
                let b = cx.batch().unwrap();
                let to = pack_dest(zone::battlefield(4), Pos::Bottom);
                let ev = Event::zone_move(b, u32::from(BASE_SLOT) + k as u32, to, Cause::Create)
                    .with_b(u32::from(card));
                cx.emit_with(&ev, &[]).unwrap()
            });
            w.g.slots[o.slot as usize].set_controller(0);
        }
        w
    }

    fn with<R>(&mut self, f: impl FnOnce(&mut Ctx<'_, '_, J, (), St, StoreRng>) -> R) -> R {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut log = ();
        let mut cx =
            Ctx::<J, (), St, StoreRng>::new(&mut *self.g, &mut *self.d, &mut log, &mut env);
        f(&mut cx)
    }

    fn priority(&mut self) -> Decision {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut o =
            step::<J, (), St, StoreRng>(&mut self.g, &mut self.d, &mut (), &mut env).unwrap();
        for _ in 0..2000 {
            let Outcome::Decision(d) = o else {
                panic!("expected decision, got {o:?}");
            };
            if d.kind == DecisionKind::Priority && d.seat == 0 {
                return d;
            }
            o = apply::<J, (), St, StoreRng>(&mut self.g, &mut self.d, &mut (), &mut env, d.tag, 0)
                .unwrap();
        }
        panic!("no seat 0 priority");
    }

    fn cast_listed(&mut self) -> (bool, u32) {
        let p = self.priority();
        let armed = gx_alloc::check::arm();
        let (n, approx) = self.with(|cx| {
            let f = cx.frame(p.frame).unwrap();
            (gx_core::legal::fill(cx, f, p.kind), cx.env.mana_approx)
        });
        let has = self.x.legal[..n as usize]
            .iter()
            .any(|&c| class_of(c) == class::CAST);
        assert_eq!(armed.disarm(), 0);
        (has, approx)
    }

    fn potential(&mut self, seat: u8) -> (Supply, u32) {
        let armed = gx_alloc::check::arm();
        let out = self.with(|cx| (potential(cx, seat), cx.env.mana_approx));
        assert_eq!(armed.disarm(), 0);
        out
    }
}

fn pips(w: u8, u: u8, b: u8, r: u8, g: u8, c: u8, generic: u8) -> Pips {
    [w, u, b, r, g, c, 0, generic]
}

/// CR 106.1, 601.2g, 605.3a: a green land (`{T}: Add {G}`) with a granted
/// `{T}: Add two mana of any one colour` plus a second green land casts `{1}{G}{U}`.
#[test]
fn green_land_with_two_any_colour_casts_1gu_with_second_green_land() {
    let cost = pips(0, 1, 0, 0, 1, 0, 1);
    let mut w = World::new(&[GREEN_AND_TWO_ANY, BASIC_G], cost);
    let (has_cast, approx) = w.cast_listed();
    let (pot, pot_approx) = w.potential(0);

    assert!(has_cast, "must list {{1}}{{G}}{{U}} (approx={approx})");
    assert_eq!((approx, pot_approx), (0, 0));
    assert!(mana::pays(&pot, &cost, 0));
    assert_eq!(
        (pot.multi.len, pot.multi.n_alts[0], pot.multi.alt_amt[0][0]),
        (1, 1, 2)
    );
    assert_eq!(
        pot.multi.alt_mask[0][0],
        0b01_1111 | gx_core::mana::multi::ONE_TYPE
    );
}

/// CR 106.1, 605.3a: forward and reverse ability orders merge into one bucket,
/// and a single source cannot pay two colours at once (`{G}{U}`) or three mana.
#[test]
fn ability_order_is_canonical_and_sound() {
    let mut w = World::new(&[GREEN_AND_TWO_ANY, TWO_ANY_AND_GREEN], [0; 8]);
    let (pot, approx) = w.potential(0);
    assert_eq!(approx, 0);
    assert_eq!((pot.multi.len, pot.multi.count[0]), (1, 2));

    let mut single = World::new(&[TWO_ANY_AND_GREEN], [0; 8]);
    let (spot, sapprox) = single.potential(0);
    assert_eq!(sapprox, 0);
    assert!(mana::pays(&spot, &pips(0, 2, 0, 0, 0, 0, 0), 0));
    assert!(mana::pays(&spot, &pips(0, 0, 0, 0, 2, 0, 0), 0));
    assert!(!mana::pays(&spot, &pips(0, 1, 0, 0, 1, 0, 0), 0));
    assert!(!mana::pays(&spot, &pips(0, 0, 0, 0, 3, 0, 0), 0));
}

/// CR 106.1, 601.2g, 605.3a: a colourless land (`{T}: Add {C}`) with a granted
/// `{T}: Add two mana of any one colour` pays BOTH `{G}{G}` and `{C}` while
/// refusing `{C}{G}` and `{G}{U}` from one tap.
#[test]
fn colourless_land_with_two_any_colour_pays_both_gg_and_c() {
    let cost_gg = pips(0, 0, 0, 0, 2, 0, 0);
    let mut w_gg = World::new(&[COLORLESS_AND_TWO_ANY], cost_gg);
    let (has_gg, approx_gg) = w_gg.cast_listed();
    let (pot, pot_approx) = w_gg.potential(0);
    assert!(has_gg, "must list {{G}}{{G}} (approx={approx_gg})");
    assert_eq!((approx_gg, pot_approx), (0, 0));

    let cost_c = pips(0, 0, 0, 0, 0, 1, 0);
    let mut w_c = World::new(&[COLORLESS_AND_TWO_ANY], cost_c);
    let (has_c, approx_c) = w_c.cast_listed();
    assert!(has_c, "must still list {{C}} (approx={approx_c})");
    assert_eq!(approx_c, 0);

    assert!(mana::pays(&pot, &cost_gg, 0));
    assert!(mana::pays(&pot, &cost_c, 0));
    assert!(!mana::pays(&pot, &pips(0, 0, 0, 0, 1, 1, 0), 0));
    assert!(!mana::pays(&pot, &pips(0, 1, 0, 0, 1, 0, 0), 0));

    let mut w2 = World::new(&[COLORLESS_AND_TWO_ANY, COLORLESS_AND_TWO_ANY], [0; 8]);
    let (pot2, approx2) = w2.potential(0);
    assert_eq!(approx2, 0);
    assert!(mana::pays(&pot2, &pips(0, 0, 0, 0, 2, 1, 0), 0));
}

/// CR 106.6, 605.3a: an unrestricted `{C}` ability paired with a restricted
/// (class 1) two-of-any-one-colour ability respects `admit`.
#[test]
fn mixed_restriction_classes_respect_admit() {
    let mut w = World::new(&[COLORLESS_AND_RESTRICTED_TWO_ANY], [0; 8]);
    let (pot, approx) = w.potential(0);
    assert_eq!(approx, 0);
    let (cost_c, cost_gg, cost_cg) = (
        pips(0, 0, 0, 0, 0, 1, 0),
        pips(0, 0, 0, 0, 2, 0, 0),
        pips(0, 0, 0, 0, 1, 1, 0),
    );
    assert!(mana::pays(&pot, &cost_c, 0));
    assert!(!mana::pays(&pot, &cost_gg, 0));
    assert!(mana::pays(&pot, &cost_gg, 1 << 1));
    assert!(mana::pays(&pot, &cost_c, 1 << 1));
    assert!(!mana::pays(&pot, &cost_cg, 1 << 1));
}

/// Soundness: a non-single-word `ADD_MANA` ability (`SingleAdd::Other`)
/// invalidates grouped alternatives and falls back with `mana_approx == 1`.
#[test]
fn non_constant_ability_invalidates_grouped_alternatives() {
    let mut w = World::new(&[GREEN_TWO_ANY_AND_MULTI_OP], [0; 8]);
    let (pot, approx) = w.potential(0);
    assert_eq!((approx, pot.multi.len), (1, 0));
    assert!(mana::pays(&pot, &pips(0, 0, 0, 0, 1, 0, 0), 0));
    assert!(!mana::pays(&pot, &pips(0, 0, 0, 0, 2, 0, 0), 0));
}
