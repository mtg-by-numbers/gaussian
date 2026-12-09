//! Linear scaling and exactness of the payment window and automatic payment
//! with self-sacrificing mana sources (`gx_core::control::activate::sacrifice`;
//! CR 601.2g, 601.2h, 605.3a; issue #805).
//!
//! With `T` five-colour self-sacrificing sources on the battlefield, listing
//! the payment window or picking the next automatic sacrifice must scan the
//! supply in `O(T)` ability reads rather than rescanning the entire board per
//! candidate (`O(T^2)`). Covers both `flex_mana` branches, `fixed_sac`
//! overflow, `unmerge_all` fallbacks, `mana_approx` flex overflow, exact
//! offered `(slot, ability)` codes, and exact automatic-payment source picks.
//! Every run is armed: zero allocations.

gx_alloc::install!();

use core::sync::atomic::{AtomicUsize, Ordering};
use gx_view::ce::part::features::Features;

use gx_core::control::activate::operand;
use gx_core::control::cast::autopay::{self, Auto};
use gx_core::control::game::{self, Options, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::legal::{class, class_of, code};
use gx_core::mana::FLEX;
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
/// 5-colour self-sacrificing mana source: ab 0..5 add W, U, B, R, G.
const GEM: u16 = 2;
/// Fixed single-ability self-sacrificing mana source: ab 0 adds `{W}`.
const FIXED_SAC: u16 = 3;
/// Self-sacrificing source with one free ability (`{W}`, ab 0) and one
/// non-free ability (`pay 1 life, sacrifice: add {B}`, ab 1) so `keeps_payable`
/// must remove its `{W}` contribution when testing ab 1.
const DUAL_SAC_LIFE: u16 = 4;
/// Non-sacrificing single-colour source: ab 0 adds `{R}`.
const RED_SRC: u16 = 5;
/// Non-sacrificing two-colour source: ab 0 adds `{B}`, ab 1 adds `{R}`.
const DUAL_BR: u16 = 6;

const BASE_SLOT: u16 = 300;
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

const SELF_AND_LIFE: [Leg; 2] = [
    Leg {
        kind: leg::SACRIFICE_SELF,
        n: 1,
        filter: Filter::ANY,
    },
    Leg {
        kind: gx_prog::spell_legs::LIFE_HALF,
        n: 0,
        filter: Filter::ANY,
    },
];

fn mana_code(slot: u16, ab: u8) -> u32 {
    code(class::MANA, operand(slot, ab))
}

struct Book {
    spell: [Op; 2],
    add: [Op; 3],
    cost: Pips,
    has_flex: bool,
    ability_reads: AtomicUsize,
}

impl Book {
    fn new(cost: Pips, has_flex: bool) -> Self {
        let mut spell = [Op::ZERO; 2];
        assemble("RET", &mut spell).unwrap();
        let mut add = [Op::ZERO; 3];
        assemble("ADD_MANA ctx.controller, k0\nRET", &mut add).unwrap();
        Self {
            spell,
            add,
            cost,
            has_flex,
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
            any_player: false,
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
        let r = ROUTINES + 8 * card + u16::from(i);
        match (card, i) {
            (GEM, 0..5) => self.mana(r, usize::from(i), &SELF),
            (FIXED_SAC, 0) => self.mana(r, 0, &SELF),
            (DUAL_SAC_LIFE, 0) => self.mana(r, 0, &SELF),
            (DUAL_SAC_LIFE, 1) => self.mana(r, 2, &SELF_AND_LIFE),
            (RED_SRC, 0) => self.mana(r, 3, &[]),
            (DUAL_BR, 0) => self.mana(r, 2, &[]),
            (DUAL_BR, 1) => self.mana(r, 3, &[]),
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
    fn features(&self) -> Features {
        Features {
            flex_mana: self.has_flex,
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

fn decision(o: Outcome) -> Decision {
    match o {
        Outcome::Decision(d) => d,
        other => panic!("expected decision, got {other:?}"),
    }
}

impl World {
    fn new(cards: &[u16], cost: Pips, autopay: bool, has_flex: bool) -> Self {
        let mut w = Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            book: Book::new(cost, has_flex),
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

    fn enumerate_window(&mut self, d: &Decision) -> (u32, u32) {
        let posing = d.frame;
        let kind = d.kind;
        self.with(|cx| {
            let f = cx.frame(posing).unwrap();
            let n = gx_core::legal::fill(cx, f, kind);
            (n, cx.env.mana_approx)
        })
    }

    fn offered(&self, n: u32) -> &[u32] {
        &self.x.legal[..n as usize]
    }

    fn seed_pool_cell(&mut self, seat: usize, idx: usize, key: u16, count: u16) {
        let w = u32::from(key) | (u32::from(count) << 16);
        self.g.seats[seat].mana_pool[4 * idx..4 * idx + 4].copy_from_slice(&w.to_le_bytes());
    }

    fn in_graveyard(&self, slot: u16) -> bool {
        self.g.slots[usize::from(slot)].zone == zone::graveyard(0)
    }

    fn on_battlefield(&self, slot: u16) -> bool {
        self.g.slots[usize::from(slot)].zone == zone::battlefield(4)
    }

    fn stack_len(&self) -> usize {
        zone::segment(
            &self.g.order,
            &self.g.zones,
            &n4::ZONE_HEADER_IDX,
            zone::stack(4),
        )
        .len()
    }

    fn pool_units(&self, seat: usize) -> u32 {
        (0..mana::CELLS)
            .map(|i| u32::from(mana::count(mana::cell(&self.g.seats[seat].mana_pool, i))))
            .sum()
    }
}

fn all_gem_codes(count: u16) -> Vec<u32> {
    let mut out = Vec::with_capacity(usize::from(count) * 5);
    for k in 0..count {
        for c in 0..5u8 {
            out.push(mana_code(BASE_SLOT + k, c));
        }
    }
    out
}

/// Listing the payment window with `T` five-colour sacrificing sources scales
/// linearly in `T`, not quadratically (issue #805), and offers every
/// `(slot, colour)` pair.
#[test]
fn pay_window_scales_linearly_with_sacrificing_mana_sources() {
    let mut cost = [0u8; 8];
    cost[0] = 1; // {W}
    cost[1] = 1; // {U}
    cost[GENERIC] = 1; // {1}

    let mut w4 = World::new(&[GEM; 4], cost, false, true);
    let p4 = w4.priority();
    let cast4 = w4.find(&p4, class::CAST).expect("castable with 4 gems");
    let win4 = decision(w4.apply(&p4, cast4));

    let mut w12 = World::new(&[GEM; 12], cost, false, true);
    let p12 = w12.priority();
    let cast12 = w12.find(&p12, class::CAST).expect("castable with 12 gems");
    let win12 = decision(w12.apply(&p12, cast12));

    let armed = gx_alloc::check::arm();
    w4.book.reset_reads();
    let (n4, approx4) = w4.enumerate_window(&win4);
    let reads4 = w4.book.reads();

    w12.book.reset_reads();
    let (n12, approx12) = w12.enumerate_window(&win12);
    let reads12 = w12.book.reads();
    assert_eq!(armed.disarm(), 0);

    assert_eq!((approx4, approx12), (0, 0));
    assert_eq!(w4.offered(n4), all_gem_codes(4).as_slice());
    assert_eq!(w12.offered(n12), all_gem_codes(12).as_slice());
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
    let mut w = World::new(&[GEM; 2], cost, false, true);
    let p = w.priority();
    let cast = w.find(&p, class::CAST).expect("castable with 2 gems");
    let win = decision(w.apply(&p, cast));

    let armed = gx_alloc::check::arm();
    let (n, approx) = w.enumerate_window(&win);
    assert_eq!(armed.disarm(), 0);

    assert_eq!(approx, 0);
    assert_eq!(
        w.offered(n),
        &[
            mana_code(BASE_SLOT, 0),
            mana_code(BASE_SLOT, 1),
            mana_code(BASE_SLOT + 1, 0),
            mana_code(BASE_SLOT + 1, 1),
        ]
    );
}

/// Mixed board with a fixed-yield sacrificing source (`{W}`), a non-sacrificing
/// red source (`{R}`), and a 5-colour sacrificing Gem paying `{W}{U}{R}`:
/// the fixed `{W}` source is offered, the red source is offered, and the Gem
/// offers `{U}` only.
#[test]
fn mixed_fixed_and_flex_sacrificing_sources_keep_exact_offers() {
    let mut cost = [0u8; 8];
    cost[0] = 1; // {W}
    cost[1] = 1; // {U}
    cost[3] = 1; // {R}
    let mut w = World::new(&[GEM, FIXED_SAC, RED_SRC], cost, false, true);
    let p = w.priority();
    let cast = w.find(&p, class::CAST).expect("castable");
    let win = decision(w.apply(&p, cast));

    let armed = gx_alloc::check::arm();
    let (n, approx) = w.enumerate_window(&win);
    assert_eq!(armed.disarm(), 0);

    assert_eq!(approx, 0);
    assert_eq!(
        w.offered(n),
        &[
            mana_code(BASE_SLOT, 1),     // Gem: {U} only
            mana_code(BASE_SLOT + 1, 0), // FixedSac: {W}
            mana_code(BASE_SLOT + 2, 0), // RedSrc: {R}
        ]
    );
}

/// Non-flex branch (`Program::features().flex_mana == false`): `SlotPot::build`
/// takes the `!has_flex` path (merging non-sacrificing sources directly and
/// delegating sacrificing sources to `add_source`), preserving both exact
/// `(slot, colour)` offers and `O(T)` scaling.
#[test]
fn non_flex_program_scales_linearly_and_keeps_exact_offers() {
    let mut mixed_cost = [0u8; 8];
    mixed_cost[0] = 1; // {W}
    mixed_cost[1] = 1; // {U}
    mixed_cost[3] = 1; // {R}
    let mut wm = World::new(&[GEM, FIXED_SAC, RED_SRC], mixed_cost, false, false);
    let pm = wm.priority();
    let castm = wm.find(&pm, class::CAST).expect("castable with !has_flex");
    let winm = decision(wm.apply(&pm, castm));

    let mut scale_cost = [0u8; 8];
    scale_cost[0] = 1;
    scale_cost[1] = 1;
    scale_cost[GENERIC] = 1;
    let mut w4 = World::new(&[GEM; 4], scale_cost, false, false);
    let p4 = w4.priority();
    let cast4 = w4.find(&p4, class::CAST).expect("castable with 4 gems");
    let win4 = decision(w4.apply(&p4, cast4));

    let mut w12 = World::new(&[GEM; 12], scale_cost, false, false);
    let p12 = w12.priority();
    let cast12 = w12.find(&p12, class::CAST).expect("castable with 12 gems");
    let win12 = decision(w12.apply(&p12, cast12));

    let armed = gx_alloc::check::arm();
    let (nm, approxm) = wm.enumerate_window(&winm);
    w4.book.reset_reads();
    let (n4, approx4) = w4.enumerate_window(&win4);
    let reads4 = w4.book.reads();
    w12.book.reset_reads();
    let (n12, approx12) = w12.enumerate_window(&win12);
    let reads12 = w12.book.reads();
    assert_eq!(armed.disarm(), 0);

    assert_eq!((approxm, approx4, approx12), (0, 0, 0));
    assert_eq!(
        wm.offered(nm),
        &[
            mana_code(BASE_SLOT, 1),
            mana_code(BASE_SLOT + 1, 0),
            mana_code(BASE_SLOT + 2, 0),
        ]
    );
    assert_eq!(w4.offered(n4), all_gem_codes(4).as_slice());
    assert_eq!(w12.offered(n12), all_gem_codes(12).as_slice());
    assert!(
        reads12 <= reads4 * 4 && reads12 < 350,
        "expected O(T) reads under !has_flex: T=4 took {reads4}, T=12 took {reads12}"
    );
}

/// `fixed_sac` overflow (`> MAX_FIXED_SAC = 32`): 32 `FIXED_SAC` sources fill
/// `SlotPot.fixed_sac`, so the 33rd fixed sacrificing source (`DUAL_SAC_LIFE`
/// at slot `BASE_SLOT + 32`) is not recorded inline and must fall back to
/// `potential_into_without`. With cost `{W}` x 33, its `{W}` ability (ab 0) is
/// offered while its life+sac `{B}` ability (ab 1) is withheld.
#[test]
fn fixed_sac_overflow_falls_back_and_keeps_exact_offers() {
    let mut fit_cards = [FIXED_SAC; 32];
    fit_cards[31] = DUAL_SAC_LIFE;
    let mut fit_cost = [0u8; 8];
    fit_cost[0] = 32;
    let mut w_fit = World::new(&fit_cards, fit_cost, false, true);
    let p_fit = w_fit.priority();
    let cast_fit = w_fit.find(&p_fit, class::CAST).expect("castable at 32");
    let win_fit = decision(w_fit.apply(&p_fit, cast_fit));

    let mut ovf_cards = [FIXED_SAC; 33];
    ovf_cards[32] = DUAL_SAC_LIFE;
    let mut ovf_cost = [0u8; 8];
    ovf_cost[0] = 33;
    let mut w_ovf = World::new(&ovf_cards, ovf_cost, false, true);
    let p_ovf = w_ovf.priority();
    let cast_ovf = w_ovf.find(&p_ovf, class::CAST).expect("castable at 33");
    let win_ovf = decision(w_ovf.apply(&p_ovf, cast_ovf));

    let armed = gx_alloc::check::arm();
    w_fit.book.reset_reads();
    let (n_fit, approx_fit) = w_fit.enumerate_window(&win_fit);
    let reads_fit = w_fit.book.reads();

    w_ovf.book.reset_reads();
    let (n_ovf, approx_ovf) = w_ovf.enumerate_window(&win_ovf);
    let reads_ovf = w_ovf.book.reads();
    assert_eq!(armed.disarm(), 0);

    assert_eq!((approx_fit, approx_ovf), (0, 0));
    let expected_fit: Vec<u32> = (0..32u16).map(|k| mana_code(BASE_SLOT + k, 0)).collect();
    let expected_ovf: Vec<u32> = (0..33u16).map(|k| mana_code(BASE_SLOT + k, 0)).collect();
    assert_eq!(w_fit.offered(n_fit), expected_fit.as_slice());
    assert_eq!(w_ovf.offered(n_ovf), expected_ovf.as_slice());
    assert!(
        !w_ovf.offered(n_ovf).contains(&mana_code(BASE_SLOT + 32, 1)),
        "overflowed slot's wrong-colour ability must be withheld"
    );
    // Slot 32 overflows `fixed_sac` and triggers `potential_into_without`,
    // rescanning the other 32 sources (well above +1 source's O(1) delta).
    assert!(
        reads_ovf > reads_fit + 30,
        "expected fixed_sac overflow fallback rescan: fit={reads_fit}, ovf={reads_ovf}"
    );
}

/// `unmerge_all` fallbacks: when all `mana::CELLS` (12) cells are occupied or
/// any cell is saturated (`0xffff`), `unmerge_all` refuses and `SacCache` falls
/// back to `potential_into_without`, preserving exact offers (withholding
/// `DUAL_SAC_LIFE` ab 1 `{B}` on a `{W}` spell).
#[test]
fn unmerge_all_fallbacks_preserve_exact_offers() {
    let cards = [DUAL_SAC_LIFE, RED_SRC, RED_SRC, RED_SRC, RED_SRC];
    let mut cost = [0u8; 8];
    cost[0] = 1; // {W}
    let expected = [
        mana_code(BASE_SLOT, 0),
        mana_code(BASE_SLOT + 1, 0),
        mana_code(BASE_SLOT + 2, 0),
        mana_code(BASE_SLOT + 3, 0),
        mana_code(BASE_SLOT + 4, 0),
    ];

    // Fast path: 9 restricted pool cells + {R} cell + {W} cell = 11 < 12 cells.
    let mut w_fast = World::new(&cards, cost, false, true);
    let p_fast = w_fast.priority();
    let c_fast = w_fast.find(&p_fast, class::CAST).expect("castable");
    for i in 0..9 {
        w_fast.seed_pool_cell(0, i, mana::key((i + 1) as u8, 2, 0), 1);
    }
    let win_fast = decision(w_fast.apply(&p_fast, c_fast));

    // All-cells-full fallback: 10 restricted pool cells + {R} + {W} = 12 == CELLS.
    let mut w_full = World::new(&cards, cost, false, true);
    let p_full = w_full.priority();
    let c_full = w_full.find(&p_full, class::CAST).expect("castable");
    for i in 0..10 {
        w_full.seed_pool_cell(0, i, mana::key((i + 1) as u8, 2, 0), 1);
    }
    let win_full = decision(w_full.apply(&p_full, c_full));

    // Saturated-cell fallback: one restricted cell at 0xffff.
    let mut w_sat = World::new(&cards, cost, false, true);
    let p_sat = w_sat.priority();
    let c_sat = w_sat.find(&p_sat, class::CAST).expect("castable");
    w_sat.seed_pool_cell(0, 0, mana::key(1, 2, 0), u16::MAX);
    let win_sat = decision(w_sat.apply(&p_sat, c_sat));

    let armed = gx_alloc::check::arm();
    w_fast.book.reset_reads();
    let (n_fast, a_fast) = w_fast.enumerate_window(&win_fast);
    let reads_fast = w_fast.book.reads();

    w_full.book.reset_reads();
    let (n_full, a_full) = w_full.enumerate_window(&win_full);
    let reads_full = w_full.book.reads();

    w_sat.book.reset_reads();
    let (n_sat, a_sat) = w_sat.enumerate_window(&win_sat);
    let reads_sat = w_sat.book.reads();
    assert_eq!(armed.disarm(), 0);

    assert_eq!((a_fast, a_full, a_sat), (0, 0, 0));
    assert_eq!(w_fast.offered(n_fast), &expected);
    assert_eq!(w_full.offered(n_full), &expected);
    assert_eq!(w_sat.offered(n_sat), &expected);
    assert!(
        reads_full > reads_fast,
        "expected all-cells-full fallback rescan: fast={reads_fast}, full={reads_full}"
    );
    assert!(
        reads_sat > reads_fast,
        "expected saturated-cell fallback rescan: fast={reads_fast}, sat={reads_sat}"
    );
}

/// With bucketing (#444), 1 `GEM` (slot 300) and `FLEX` (40) `{B}/{R}` duals
/// (slots 301..341) occupy only 2 distinct buckets (`mana_approx == 0`) instead
/// of overflowing `mana::FLEX`. Paying `{R}` x 40 + `{B}`, `SlotPot::without_slot`
/// removes `GEM`'s count-1 bucket (swap-removing the 40-count `{B}/{R}` bucket),
/// keeping `GEM` `{B}` (ab 2) and `{R}` (ab 3) legal while withholding
/// `{W}/{U}/{G}` (ab 0, 1, 4).
#[test]
fn forty_one_flex_sources_bucket_without_overflow_and_keep_exact_offers() {
    let mut cards = [DUAL_BR; FLEX + 1];
    cards[0] = GEM;
    let mut cost = [0u8; 8];
    cost[2] = 1; // {B}
    cost[3] = FLEX as u8; // {R} x 40

    let mut w = World::new(&cards, cost, false, true);
    let p = w.priority();
    let cast = w
        .find(&p, class::CAST)
        .expect("castable via 2 flex buckets");
    let win = decision(w.apply(&p, cast));

    let armed = gx_alloc::check::arm();
    let (n, approx) = w.enumerate_window(&win);
    assert_eq!(armed.disarm(), 0);

    assert_eq!(approx, 0, "expected no mana_approx with 2 distinct buckets");
    let mut expected = Vec::with_capacity(2 + 2 * FLEX);
    expected.push(mana_code(BASE_SLOT, 2)); // Gem: {B}
    expected.push(mana_code(BASE_SLOT, 3)); // Gem: {R}
    for k in 1..=FLEX as u16 {
        expected.push(mana_code(BASE_SLOT + k, 0));
        expected.push(mana_code(BASE_SLOT + k, 1));
    }
    assert_eq!(w.offered(n), expected.as_slice());
}

/// Automatic payment (`first_sacrificing`) scales linearly in `T` when picking
/// sacrificing sources on a 12-source board (issue #805), and picks the lowest
/// slots for the needed colours in order.
#[test]
fn autopay_first_sacrificing_scales_linearly() {
    let mut cost = [0u8; 8];
    cost[0] = 1; // {W}
    cost[1] = 1; // {U}
    cost[2] = 1; // {B}

    let mut w4 = World::new(&[GEM; 4], cost, true, true);
    let p4 = w4.priority();
    let cast4 = w4.find(&p4, class::CAST).expect("castable with 4 gems");

    let mut w12 = World::new(&[GEM; 12], cost, true, true);
    let p12 = w12.priority();
    let cast12 = w12.find(&p12, class::CAST).expect("castable with 12 gems");

    let armed = gx_alloc::check::arm();
    let first4 = w4.with(|cx| autopay::next(cx, 0, &cost));
    w4.book.reset_reads();
    let after4 = decision(w4.apply(&p4, cast4));
    let reads4 = w4.book.reads();

    let first12 = w12.with(|cx| autopay::next(cx, 0, &cost));
    w12.book.reset_reads();
    let after12 = decision(w12.apply(&p12, cast12));
    let reads12 = w12.book.reads();
    assert_eq!(armed.disarm(), 0);

    assert_eq!(first4, Auto::Activate(BASE_SLOT, 0));
    assert_eq!(first12, Auto::Activate(BASE_SLOT, 0));
    assert_eq!((after4.kind, after4.seat), (DecisionKind::Priority, 0));
    assert_eq!((after12.kind, after12.seat), (DecisionKind::Priority, 0));
    assert_eq!((w4.stack_len(), w4.pool_units(0)), (1, 0));
    assert_eq!((w12.stack_len(), w12.pool_units(0)), (1, 0));
    for k in 0..3u16 {
        assert!(w4.in_graveyard(BASE_SLOT + k), "w4 slot {} sacrificed", k);
        assert!(w12.in_graveyard(BASE_SLOT + k), "w12 slot {} sacrificed", k);
    }
    assert!(w4.on_battlefield(BASE_SLOT + 3), "4th gem kept");
    for k in 3..12u16 {
        assert!(w12.on_battlefield(BASE_SLOT + k), "w12 slot {} kept", k);
    }

    // Three sacrifices are picked automatically to pay {W}{U}{B}; each pick
    // must be O(T), not O(T^2).
    assert!(
        reads12 <= reads4 * 4,
        "expected O(T) autopay reads: T=4 took {reads4}, T=12 took {reads12}"
    );
}

/// Automatic payment (`first_sacrificing`) skips an unneeded lower-slot
/// sacrificing source (`FIXED_SAC` `{W}` at slot 300) and sacrifices the
/// sources that add the needed colours (`GEM` slot 301 `{U}`, `GEM` slot 302
/// `{B}`) for `{U}{B}`.
#[test]
fn autopay_first_sacrificing_picks_needed_source_and_colour() {
    let mut cost = [0u8; 8];
    cost[1] = 1; // {U}
    cost[2] = 1; // {B}

    let mut w = World::new(&[FIXED_SAC, GEM, GEM], cost, true, false);
    let p = w.priority();
    let cast = w.find(&p, class::CAST).expect("castable with 2 gems");

    let armed = gx_alloc::check::arm();
    let first = w.with(|cx| autopay::next(cx, 0, &cost));
    let after = decision(w.apply(&p, cast));
    assert_eq!(armed.disarm(), 0);

    assert_eq!(
        first,
        Auto::Activate(BASE_SLOT + 1, 1),
        "skips slot 300 ({{W}}) and picks slot 301 for {{U}}"
    );
    assert_eq!((after.kind, after.seat), (DecisionKind::Priority, 0));
    assert_eq!((w.stack_len(), w.pool_units(0)), (1, 0));
    assert!(
        w.on_battlefield(BASE_SLOT),
        "unneeded fixed white source stays on battlefield"
    );
    assert!(w.in_graveyard(BASE_SLOT + 1), "slot 301 sacrificed");
    assert!(w.in_graveyard(BASE_SLOT + 2), "slot 302 sacrificed");
}
