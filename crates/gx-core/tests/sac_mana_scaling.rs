//! Linear scaling and exactness of the payment window and automatic payment
//! with self-sacrificing mana sources (`gx_core::control::activate::sacrifice`;
//! CR 601.2g, 601.2h, 605.3a; issue #805).
//!
//! With `T` five-colour self-sacrificing sources on the battlefield, listing
//! the payment window or picking the next automatic sacrifice must scan the
//! supply in `O(T)` ability reads rather than rescanning the entire board per
//! candidate (`O(T^2)`). Every run is armed: zero allocations.

gx_alloc::install!();

use core::sync::atomic::{AtomicUsize, Ordering};

use gx_core::control::game::{self, Options, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::legal::{class, class_of};
use gx_prog::filter::Filter;
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Ability, GENERIC, Leg, Pips, Spell, Timing, leg, mana_bit};
use gx_state::event::{Event, mana};
use gx_state::journal::Undo;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::n4;
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Part, Program, Static};

type St = n4::Store;
type Dv = n4::Derived;
type J = Undo;

const SPELL: u16 = 7;
const GEM: u16 = 2;
const FIXED_SAC: u16 = 3;
const MOUNTAIN: u16 = 5;
const ROUTINES: u16 = 100;
const DECK: [u16; 20] = [1; 20];

const fn word(ty: u8) -> u32 {
    mana::word(mana::key(0, ty, mana::GENERIC), 1)
}
const WORDS: [[u32; 1]; 5] = [[word(0)], [word(1)], [word(2)], [word(3)], [word(4)]];

const SELF: [Leg; 1] = [Leg {
    kind: leg::SACRIFICE_SELF,
    n: 1,
    filter: Filter::ANY,
}];

struct Book {
    spell: [Op; 2],
    add: [Op; 3],
    cost: Pips,
    ability_reads: AtomicUsize,
}

impl Book {
    fn new(cost: Pips) -> Self {
        let mut spell = [Op::ZERO; 2];
        assemble("RET", &mut spell).unwrap();
        let mut add = [Op::ZERO; 3];
        assemble("ADD_MANA ctx.controller, k0\nRET", &mut add).unwrap();
        Self {
            spell,
            add,
            cost,
            ability_reads: AtomicUsize::new(0),
        }
    }

    fn reset_reads(&self) {
        self.ability_reads.store(0, Ordering::Relaxed);
    }

    fn reads(&self) -> usize {
        self.ability_reads.load(Ordering::Relaxed)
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

    fn mana(&self, routine: u16, k: usize, costs: &'static [Leg]) -> Option<Ability<'_>> {
        Some(Ability {
            cost: [0; 8],
            tap: true,
            mana: mana_bit(false, true, false, false),
            effect: Spell {
                ops: &self.add,
                consts: WORDS.get(k)?,
                routine,
                ..Spell::EMPTY
            },
            costs,
            identity: 0,
            zone: 0,
        })
    }

    fn ability_of(&self, card: u16, i: u8) -> Option<Ability<'_>> {
        match card {
            GEM if i < 5 => self.mana(ROUTINES + 8 * GEM + u16::from(i), usize::from(i), &SELF),
            FIXED_SAC if i == 0 => self.mana(ROUTINES + 8 * FIXED_SAC, 0, &SELF),
            MOUNTAIN if i == 0 => self.mana(ROUTINES + 8 * MOUNTAIN, 3, &[]),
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
        self.ability_reads.fetch_add(1, Ordering::Relaxed);
        self.ability_of(card, i)
    }
    fn ability_by_routine(&self, r: u16) -> Option<Ability<'_>> {
        let k = r.checked_sub(ROUTINES)?;
        self.ability_of(k / 8, (k % 8) as u8)
    }
    fn has_flex_mana(&self) -> bool {
        true
    }
}

struct World {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    book: Book,
}

fn decision(o: Outcome) -> Decision {
    match o {
        Outcome::Decision(d) => d,
        other => panic!("expected decision, got {other:?}"),
    }
}

impl World {
    fn new(cards: &[u16], cost: Pips, autopay: bool) -> Self {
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
            game::start_with(cx, &setup, Options { autopay }).unwrap();
        });
        for (k, &card) in cards.iter().enumerate() {
            let o = w.with(|cx| {
                let b = cx.batch().unwrap();
                let to = pack_dest(zone::battlefield(4), Pos::Bottom);
                let ev =
                    Event::zone_move(b, 300 + k as u32, to, Cause::Create).with_b(u32::from(card));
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

    fn code(&mut self, d: &Decision, i: u16) -> u32 {
        let posing = d.frame;
        self.with(|cx| {
            let f = cx.frame(posing).unwrap();
            gx_core::legal::nth(cx, f, d.kind, u32::from(i)).unwrap()
        })
    }

    fn find(&mut self, d: &Decision, cls: u8) -> Option<u16> {
        (0..d.count).find(|&i| class_of(self.code(d, i)) == cls)
    }

    fn priority(&mut self) -> Decision {
        let mut o = self.step();
        for _ in 0..2000 {
            let d = decision(o);
            if d.kind == DecisionKind::Priority && d.seat == 0 {
                return d;
            }
            o = self.apply(&d, 0);
        }
        panic!("no seat 0 priority");
    }

    fn enumerate_window(&mut self, d: &Decision) -> u32 {
        let posing = d.frame;
        let kind = d.kind;
        self.with(|cx| {
            let f = cx.frame(posing).unwrap();
            gx_core::legal::fill(cx, f, kind)
        })
    }
}

/// Listing the payment window with `T` five-colour sacrificing sources scales
/// linearly in `T`, not quadratically (issue #805).
#[test]
fn pay_window_scales_linearly_with_sacrificing_mana_sources() {
    let mut cost = [0u8; 8];
    cost[0] = 1; // {W}
    cost[1] = 1; // {U}
    cost[GENERIC] = 1; // {1}

    let mut w4 = World::new(&[GEM; 4], cost, false);
    let p4 = w4.priority();
    let cast4 = w4.find(&p4, class::CAST).expect("castable with 4 gems");
    let win4 = decision(w4.apply(&p4, cast4));

    let mut w12 = World::new(&[GEM; 12], cost, false);
    let p12 = w12.priority();
    let cast12 = w12.find(&p12, class::CAST).expect("castable with 12 gems");
    let win12 = decision(w12.apply(&p12, cast12));

    let armed = gx_alloc::check::arm();
    w4.book.reset_reads();
    let n4 = w4.enumerate_window(&win4);
    let reads4 = w4.book.reads();

    w12.book.reset_reads();
    let n12 = w12.enumerate_window(&win12);
    let reads12 = w12.book.reads();
    assert_eq!(armed.disarm(), 0);

    // 4 gems x 5 colours = 20 mana actions; 12 gems x 5 colours = 60 mana actions.
    assert_eq!(n4, 20);
    assert_eq!(n12, 60);
    // Linear: 3x sources => at most 3.5x reads (quadratic is ~9x, >3,000 reads).
    assert!(
        reads12 <= reads4 * 4 && reads12 < 350,
        "expected O(T) reads: T=4 took {reads4}, T=12 took {reads12}"
    );
}

/// Exactness: with two 5-colour sacrificing sources and a `{W}{U}` spell, only
/// the two needed colours (`W` and `U`) are offered on each source; `{B}/{R}/{G}`
/// are withheld because spending either source for a wrong colour leaves the
/// spell unpayable (CR 601.2g, 605.3a).
#[test]
fn pay_window_withholds_dead_colours_on_tight_sacrificing_board() {
    let mut cost = [0u8; 8];
    cost[0] = 1; // {W}
    cost[1] = 1; // {U}
    let mut w = World::new(&[GEM; 2], cost, false);
    let p = w.priority();
    let cast = w.find(&p, class::CAST).expect("castable with 2 gems");
    let win = decision(w.apply(&p, cast));

    let armed = gx_alloc::check::arm();
    let n = w.enumerate_window(&win);
    assert_eq!(armed.disarm(), 0);
    // 2 gems x 2 legal colours (W, U) = 4 mana actions.
    assert_eq!(n, 4);
}

/// Mixed board with a fixed-yield sacrificing source (`{W}`), a non-sacrificing
/// Mountain (`{R}`), and a 5-colour sacrificing Gem paying `{W}{U}{R}`:
/// the fixed `{W}` source is offered, the Mountain is offered, and the Gem only
/// offers `{U}`.
#[test]
fn mixed_fixed_and_flex_sacrificing_sources_keep_exact_offers() {
    let mut cost = [0u8; 8];
    cost[0] = 1; // {W}
    cost[1] = 1; // {U}
    cost[3] = 1; // {R}
    let mut w = World::new(&[GEM, FIXED_SAC, MOUNTAIN], cost, false);
    let p = w.priority();
    let cast = w.find(&p, class::CAST).expect("castable");
    let win = decision(w.apply(&p, cast));

    let armed = gx_alloc::check::arm();
    let n = w.enumerate_window(&win);
    assert_eq!(armed.disarm(), 0);
    // 1 Gem ({U} only) + 1 FixedSac ({W}) + 1 Mountain ({R}) = 3 actions.
    assert_eq!(n, 3);
}

/// Automatic payment (`first_sacrificing`) also scales linearly in `T` when
/// picking a sacrificing source on a 12-Treasure board (issue #805).
#[test]
fn autopay_first_sacrificing_scales_linearly() {
    let mut cost = [0u8; 8];
    cost[0] = 1; // {W}
    cost[1] = 1; // {U}
    cost[2] = 1; // {B}

    let mut w4 = World::new(&[GEM; 4], cost, true);
    let p4 = w4.priority();
    let cast4 = w4.find(&p4, class::CAST).expect("castable with 4 gems");

    let mut w12 = World::new(&[GEM; 12], cost, true);
    let p12 = w12.priority();
    let cast12 = w12.find(&p12, class::CAST).expect("castable with 12 gems");

    let armed = gx_alloc::check::arm();
    w4.book.reset_reads();
    let _ = decision(w4.apply(&p4, cast4));
    let reads4 = w4.book.reads();

    w12.book.reset_reads();
    let _ = decision(w12.apply(&p12, cast12));
    let reads12 = w12.book.reads();
    assert_eq!(armed.disarm(), 0);

    // Three sacrifices are picked automatically to pay {W}{U}{B}; each pick
    // must be O(T), not O(T^2).
    assert!(
        reads12 <= reads4 * 4,
        "expected O(T) autopay reads: T=4 took {reads4}, T=12 took {reads12}"
    );
}
