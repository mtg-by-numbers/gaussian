//! Multi-unit and unequal mana alternatives in the potential and payment window
//! (05 "Mana potential"; CR 106.1, 601.2g, 605.3a; issue #444, D-AP1).
//!
//! A source with two or more cost-free ready mana abilities that are not all
//! one unit of the same restriction key is recorded into [`gx_core::mana::Multi`]
//! counted buckets when every ability is a single constant `ADD_MANA` word and
//! the distinct keys fit [`gx_core::mana::ALTS`]. Overflow past
//! [`gx_core::mana::MULTI`] distinct buckets, past [`gx_core::mana::ALTS`]
//! alternatives, or non-single-word abilities fall back to the first ability
//! and bump `env.mana_approx`. Every run is armed: zero allocations.

gx_alloc::install!();

use core::sync::atomic::{AtomicUsize, Ordering};
use gx_view::ce::part::features::Features;

use gx_core::control::activate::{operand, potential};
use gx_core::control::game::{self, Options, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::legal::{class, class_of, code};
use gx_core::mana::{ALTS, MULTI, Supply};
use gx_prog::filter::Filter;
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Ability, Leg, Pips, Spell, Timing, leg, mana_bit};
use gx_state::event::{Event, mana};
use gx_state::journal::Undo;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::n4;
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::{Face, Part, Program, Static};

type St = n4::Store;
type Dv = n4::Derived;
type J = Undo;

const SPELL: u16 = 7;
/// `{T}: add {G}{G}` (ab 0) / `{T}: add {R}{R}` (ab 1).
const GG_OR_RR: u16 = 2;
/// `{T}: add {G}` (ab 0) / `{T}: add {R}{R}` (ab 1).
const G_OR_RR: u16 = 3;
/// `{T}: add {G}` (ab 0) / `{T}: add {G}{G}` (ab 1) (same key, larger kept).
const G_OR_GG: u16 = 4;
/// `{T}: add {G}` (ab 0) / `{T}: add {G}{G}` (ab 1) / `{T}: add {R}{R}` (ab 2).
const G_GG_OR_RR: u16 = 11;
/// One-unit dual `{T}: add {W}` (ab 0) / `{T}: add {U}` (ab 1).
const DUAL_WU: u16 = 5;
/// Basic `{T}: add {B}` (ab 0).
const BASIC_B: u16 = 6;
/// Self-sacrificing `{T}, Sacrifice: add {G}{G}` (ab 0) / `{R}{R}` (ab 1).
const SAC_GG_OR_RR: u16 = 8;
/// Five multi-unit alternatives (`ALTS + 1`): `{W}{W}`..`{G}{G}`.
const FIVE_ALTS: u16 = 9;
/// Five alternatives past `ALTS` with five distinct amounts (`{W}`x2, `{U}`x3,
/// `{B}`x4, `{R}`x5, `{G}`x1): cannot group into `<= ALTS` slots.
const FIVE_MIXED: u16 = 12;
/// Multi-op ability: ab 0 adds `{R}` then `{G}` (two `ADD_MANA` ops), ab 1 `{W}{W}`.
const TWO_OPS_OR_WW: u16 = 10;
/// Nine distinct multi-unit shapes: `SHAPE_BASE + 0..9`.
const SHAPE_BASE: u16 = 20;

const BASE_SLOT: u16 = 300;
const ROUTINES: u16 = 100;
const DECK: [u16; 20] = [1; 20];

const fn word(ty: u8, n: u8) -> u32 {
    mana::word(mana::key(0, ty, mana::GENERIC), n)
}

// Single-word constant pools indexed by `(ty, amt)`.
const ONE: [[u32; 1]; 6] = [
    [word(0, 1)],
    [word(1, 1)],
    [word(2, 1)],
    [word(3, 1)],
    [word(4, 1)],
    [word(5, 1)],
];
const TWO: [[u32; 1]; 6] = [
    [word(0, 2)],
    [word(1, 2)],
    [word(2, 2)],
    [word(3, 2)],
    [word(4, 2)],
    [word(5, 2)],
];
const MIXED_FIVE: [[u32; 1]; 5] = [
    [word(0, 2)],
    [word(1, 3)],
    [word(2, 4)],
    [word(3, 5)],
    [word(4, 1)],
];
const TWO_RG: [u32; 2] = [word(3, 1), word(4, 1)];

/// Nine distinct `(first_ty, second_ty)` two-unit shapes; the 9th has `{C}{C}`
/// as its first ability so its fallback into `cells` is unambiguous.
const SHAPES: [(usize, usize); 9] = [
    (0, 1),
    (0, 2),
    (0, 3),
    (0, 4),
    (1, 2),
    (1, 3),
    (1, 4),
    (2, 3),
    (5, 4),
];

const SELF: [Leg; 1] = [Leg {
    kind: leg::SACRIFICE_SELF,
    n: 1,
    filter: Filter::ANY,
}];

fn mana_code(slot: u16, ab: u8) -> u32 {
    code(class::MANA, operand(slot, ab))
}

struct Book {
    spell: [Op; 2],
    add: [Op; 3],
    add_two: [Op; 4],
    cost: Pips,
    ability_reads: AtomicUsize,
}

impl Book {
    fn new(cost: Pips) -> Self {
        let mut spell = [Op::ZERO; 2];
        assemble("RET", &mut spell).unwrap();
        let mut add = [Op::ZERO; 3];
        assemble("ADD_MANA ctx.controller, k0\nRET", &mut add).unwrap();
        let mut add_two = [Op::ZERO; 4];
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

    fn mana(
        &self,
        routine: u16,
        consts: &'static [u32],
        costs: &'static [Leg],
    ) -> Option<Ability<'_>> {
        Some(Ability {
            any_player: false,
            cost: [0; 8],
            tap: true,
            mana: mana_bit(false, true, false, false),
            effect: Spell {
                ops: &self.add,
                consts,
                routine,
                ..Spell::EMPTY
            },
            costs,
            identity: 0,
            zone: 0,
        })
    }

    fn mana_two_ops(&self, routine: u16, consts: &'static [u32]) -> Option<Ability<'_>> {
        Some(Ability {
            any_player: false,
            cost: [0; 8],
            tap: true,
            mana: mana_bit(false, true, false, false),
            effect: Spell {
                ops: &self.add_two,
                consts,
                routine,
                ..Spell::EMPTY
            },
            costs: &[],
            identity: 0,
            zone: 0,
        })
    }

    fn ability_of(&self, card: u16, i: u8) -> Option<Ability<'_>> {
        let r = ROUTINES + 8 * card + u16::from(i);
        if (SHAPE_BASE..SHAPE_BASE + SHAPES.len() as u16).contains(&card) {
            let (a, b) = SHAPES[usize::from(card - SHAPE_BASE)];
            return match i {
                0 => self.mana(r, &TWO[a], &[]),
                1 => self.mana(r, &TWO[b], &[]),
                _ => None,
            };
        }
        match (card, i) {
            (GG_OR_RR, 0) => self.mana(r, &TWO[4], &[]),
            (GG_OR_RR, 1) => self.mana(r, &TWO[3], &[]),
            (G_OR_RR, 0) => self.mana(r, &ONE[4], &[]),
            (G_OR_RR, 1) => self.mana(r, &TWO[3], &[]),
            (G_OR_GG, 0) => self.mana(r, &ONE[4], &[]),
            (G_OR_GG, 1) => self.mana(r, &TWO[4], &[]),
            (G_GG_OR_RR, 0) => self.mana(r, &ONE[4], &[]),
            (G_GG_OR_RR, 1) => self.mana(r, &TWO[4], &[]),
            (G_GG_OR_RR, 2) => self.mana(r, &TWO[3], &[]),
            (DUAL_WU, 0) => self.mana(r, &ONE[0], &[]),
            (DUAL_WU, 1) => self.mana(r, &ONE[1], &[]),
            (BASIC_B, 0) => self.mana(r, &ONE[2], &[]),
            (SAC_GG_OR_RR, 0) => self.mana(r, &TWO[4], &SELF),
            (SAC_GG_OR_RR, 1) => self.mana(r, &TWO[3], &SELF),
            (FIVE_ALTS, 0..5) => self.mana(r, &TWO[usize::from(i)], &[]),
            (FIVE_MIXED, 0..5) => self.mana(r, &MIXED_FIVE[usize::from(i)], &[]),
            (TWO_OPS_OR_WW, 0) => self.mana_two_ops(r, &TWO_RG),
            (TWO_OPS_OR_WW, 1) => self.mana(r, &TWO[0], &[]),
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

fn decision(o: Outcome) -> Decision {
    match o {
        Outcome::Decision(d) => d,
        other => panic!("expected decision, got {other:?}"),
    }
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

    fn potential(&mut self, seat: u8) -> (Supply, u32) {
        self.with(|cx| {
            let s = potential(cx, seat);
            (s, cx.env.mana_approx)
        })
    }
}

fn fixed_of(s: &Supply, ty: u8) -> u32 {
    s.cells
        .iter()
        .filter(|&&c| mana::count(c) > 0 && mana::ty(mana::key_of(c)) == ty)
        .map(|&c| u32::from(mana::count(c)))
        .sum()
}

/// CR 601.2g, 106.1: two sources each with `{T}: add {G}{G}` and
/// `{T}: add {R}{R}` bucket into `Supply::multi`, listing a `{R}{R}{R}{R}`
/// spell with `mana_approx == 0` and zero allocations.
#[test]
fn a_two_unit_either_source_pays_a_four_unit_cast() {
    let mut cost = [0u8; 8];
    cost[3] = 4; // {R}{R}{R}{R}
    let mut w = World::new(&[GG_OR_RR, GG_OR_RR], cost);
    let p = w.priority();

    let armed = gx_alloc::check::arm();
    let (n, approx) = w.enumerate_window(&p);
    let has_cast = w.offered(n).iter().any(|&c| class_of(c) == class::CAST);
    let (pot, pot_approx) = w.potential(0);
    assert_eq!(armed.disarm(), 0);

    assert!(
        has_cast,
        "two {{G}}{{G}}/{{R}}{{R}} sources must list {{R}}{{R}}{{R}}{{R}} (mana_approx={approx})"
    );
    assert_eq!((approx, pot_approx), (0, 0));
    assert_eq!(pot.multi.len, 1);
    assert_eq!(pot.multi.count[0], 2);
    assert_eq!(pot.multi.n_alts[0], 2);
    assert_eq!(pot.cells, [0; mana::CELLS]);
}

/// CR 601.2g, 106.1: unequal alternatives `{T}: add {G}` / `{T}: add {R}{R}`
/// pay `{R}{R}` with `mana_approx == 0`, and same-key alternatives `{G}` /
/// `{G}{G}` keep the larger amount `{G}{G}`.
#[test]
fn unequal_alternatives_pay_by_the_better_one() {
    let mut cost_rr = [0u8; 8];
    cost_rr[3] = 2; // {R}{R}
    let mut w = World::new(&[G_OR_RR], cost_rr);
    let p = w.priority();

    let armed = gx_alloc::check::arm();
    let (n, approx) = w.enumerate_window(&p);
    let has_cast = w.offered(n).iter().any(|&c| class_of(c) == class::CAST);
    let (pot, pot_approx) = w.potential(0);
    assert_eq!(armed.disarm(), 0);

    assert!(has_cast, "{{G}}/{{R}}{{R}} source must list {{R}}{{R}}");
    assert_eq!((approx, pot_approx), (0, 0));
    assert_eq!((pot.multi.len, pot.multi.count[0]), (1, 1));

    let mut cost_gg = [0u8; 8];
    cost_gg[4] = 2; // {G}{G}
    let mut w2 = World::new(&[G_OR_GG], cost_gg);
    let p2 = w2.priority();

    let armed = gx_alloc::check::arm();
    let (n2, approx2) = w2.enumerate_window(&p2);
    let has_cast2 = w2.offered(n2).iter().any(|&c| class_of(c) == class::CAST);
    let (pot2, pot_approx2) = w2.potential(0);
    assert_eq!(armed.disarm(), 0);

    assert!(has_cast2, "{{G}}/{{G}}{{G}} source must keep {{G}}{{G}}");
    assert_eq!((approx2, pot_approx2), (0, 0));
    assert_eq!(fixed_of(&pot2, 4), 2);
    assert_eq!(pot2.multi.len, 0);

    // Three abilities where two share `{G}` (`{G}` and `{G}{G}`) alongside `{R}{R}`:
    // deduplicates to 2 alternatives `[(R, 2), (G, 2)]` in `Multi`, keeping the larger `{G}{G}`.
    let mut w3 = World::new(&[G_GG_OR_RR], cost_gg);
    let p3 = w3.priority();
    let armed = gx_alloc::check::arm();
    let (n3, approx3) = w3.enumerate_window(&p3);
    let has_cast3 = w3.offered(n3).iter().any(|&c| class_of(c) == class::CAST);
    let (pot3, pot_approx3) = w3.potential(0);
    assert_eq!(armed.disarm(), 0);
    assert!(has_cast3, "{{G}}/{{G}}{{G}}/{{R}}{{R}} must pay {{G}}{{G}}");
    assert_eq!((approx3, pot_approx3), (0, 0));
    assert_eq!((pot3.multi.len, pot3.multi.n_alts[0]), (1, 2));
    assert_eq!(&pot3.multi.alt_amt[0][..2], &[2, 2]);
}

/// CR 601.2g, 106.1: three `{W}/{U}` duals, one `{G}{G}`/`{R}{R}` multi source,
/// and two `{B}` basics pay `{W}{U}{B}{R}{R}` (five pips), whose only solution
/// uses the multi source's second alternative `{R}{R}`.
#[test]
fn a_mixed_board() {
    let cards = [DUAL_WU, DUAL_WU, DUAL_WU, GG_OR_RR, BASIC_B, BASIC_B];
    let mut cost = [0u8; 8];
    cost[0] = 1; // {W}
    cost[1] = 1; // {U}
    cost[2] = 1; // {B}
    cost[3] = 2; // {R}{R}

    let mut w = World::new(&cards, cost);
    let p = w.priority();

    let armed = gx_alloc::check::arm();
    let (n, approx) = w.enumerate_window(&p);
    let has_cast = w.offered(n).iter().any(|&c| class_of(c) == class::CAST);
    let (pot, pot_approx) = w.potential(0);
    assert_eq!(armed.disarm(), 0);

    assert!(
        has_cast,
        "mixed board must list {{W}}{{U}}{{B}}{{R}}{{R}} via multi second alt"
    );
    assert_eq!((approx, pot_approx), (0, 0));
    assert_eq!((pot.flex.len, pot.flex.counts[0]), (1, 3));
    assert_eq!((pot.multi.len, pot.multi.count[0]), (1, 1));
    assert_eq!(fixed_of(&pot, 2), 2);
}

/// CR 601.2g, 605.3a: tapping a multi-unit source removes it from the
/// potential so the cast needing it is no longer listed, and `SlotPot`'s
/// `without_slot` falls back to exact recompute for a self-sacrificing
/// multi-unit source so the payment window withholds its dead alternative.
#[test]
fn spending_a_multi_source_removes_it() {
    let mut cost = [0u8; 8];
    cost[3] = 4; // {R}{R}{R}{R}
    let mut w = World::new(&[GG_OR_RR, GG_OR_RR], cost);
    let p = w.priority();
    assert!(
        w.find(&p, class::CAST).is_some(),
        "initially castable with two untapped multi sources"
    );

    // Tap the first multi source as if spent for another cost.
    w.g.slots[usize::from(BASE_SLOT)].status |= status::TAPPED;
    gx_state::event::EmitDerived::regions(&mut *w.d).bump(gx_state::event::facet::TAPPED);
    let armed = gx_alloc::check::arm();
    let (n, approx) = w.enumerate_window(&p);
    let has_cast = w.offered(n).iter().any(|&c| class_of(c) == class::CAST);
    let (pot, pot_approx) = w.potential(0);
    assert_eq!(armed.disarm(), 0);

    assert!(
        !has_cast,
        "after tapping one multi source, {{R}}{{R}}{{R}}{{R}} is no longer listed"
    );
    assert_eq!((approx, pot_approx), (0, 0));
    assert_eq!((pot.multi.len, pot.multi.count[0]), (1, 1));

    // Self-sacrificing multi-unit sources: `SlotPot` marks `overflowed = true`
    // and falls back to `try_potential_into_without`, so only `{R}{R}` (ab 1)
    // is offered on each source in the payment window for `{R}{R}{R}{R}`.
    let mut ws = World::new(&[SAC_GG_OR_RR, SAC_GG_OR_RR], cost);
    let ps = ws.priority();
    let cast = ws
        .find(&ps, class::CAST)
        .expect("two sacrificing multi sources list {R}{R}{R}{R}");
    let win = decision(ws.apply(&ps, cast));

    let mut cost8 = [0u8; 8];
    cost8[3] = 8; // {R} x 8
    let mut ws4 = World::new(&[SAC_GG_OR_RR; 4], cost8);
    let ps4 = ws4.priority();
    let cast4 = ws4
        .find(&ps4, class::CAST)
        .expect("four sacrificing multi sources list {R}x8");
    let win4 = decision(ws4.apply(&ps4, cast4));

    let armed = gx_alloc::check::arm();
    ws.book.reset_reads();
    let (nw, approxw) = ws.enumerate_window(&win);
    let reads2 = ws.book.reads();

    ws4.book.reset_reads();
    let (nw4, approxw4) = ws4.enumerate_window(&win4);
    let reads4 = ws4.book.reads();
    assert_eq!(armed.disarm(), 0);

    assert_eq!((approxw, approxw4), (0, 0));
    assert_eq!(
        ws.offered(nw),
        &[mana_code(BASE_SLOT, 1), mana_code(BASE_SLOT + 1, 1)],
        "only {{R}}{{R}} keeps {{R}}{{R}}{{R}}{{R}} payable"
    );
    assert_eq!(
        ws4.offered(nw4),
        &[
            mana_code(BASE_SLOT, 1),
            mana_code(BASE_SLOT + 1, 1),
            mana_code(BASE_SLOT + 2, 1),
            mana_code(BASE_SLOT + 3, 1),
        ],
        "each of 4 sacrificing multi sources offers {{R}}{{R}} only for {{R}}x8"
    );
    // Exact recompute per slot (`SlotPot::overflowed = true`):
    // T=2 -> 12 ability reads, T=4 -> 40 ability reads (listing reads the
    // window's stuck bit, set when it opened, instead of running `stuck`: 4
    // and 8 reads fewer than before). Once a window: the payment judge's question for the
    // hidden {G}{G}, which also answers whether {G}{G} pays too.
    // A debug build asks the judge once more, to check that nothing listed loses.
    let check = if cfg!(debug_assertions) { (4, 8) } else { (0, 0) };
    assert_eq!((reads2, reads4), (18 + check.0, 52 + check.1));
}

/// CR 601.2g: declared capacity limits (`MULTI = 8` distinct buckets,
/// `ALTS = 4` alternatives per source unless all add one amount of one key but
/// the type, and non-single-word abilities) fall back to the first ability and
/// increment `env.mana_approx`.
#[test]
fn past_eight_buckets_is_counted() {
    let cards: [u16; MULTI + 1] = core::array::from_fn(|i| SHAPE_BASE + i as u16);
    let mut cost = [0u8; 8];
    cost[5] = 2; // {C}{C}
    let mut w = World::new(&cards, cost);

    let armed = gx_alloc::check::arm();
    let (pot, approx) = w.potential(0);
    assert_eq!(armed.disarm(), 0);

    assert_eq!(usize::from(pot.multi.len), MULTI);
    assert_eq!(approx, 1, "9th distinct multi-unit shape is approximated");
    assert_eq!(
        fixed_of(&pot, 5),
        2,
        "9th shape's first ability ({{C}}{{C}}) is merged into cells"
    );

    // Past ALTS (5 alternatives of two units, keys differing only in type):
    // one exact alternative of two units of any one type (CR 106.1).
    let mut w_alts = World::new(&[FIVE_ALTS], [0; 8]);
    let armed = gx_alloc::check::arm();
    let (pot_alts, approx_alts) = w_alts.potential(0);
    assert_eq!(armed.disarm(), 0);
    assert_eq!(
        approx_alts,
        0,
        "{} two-unit alts of one key are exact",
        ALTS + 1
    );
    assert_eq!(pot_alts.multi.len, 1);
    assert_eq!(pot_alts.multi.alt_amt[0][0], 2);
    assert_eq!(
        pot_alts.multi.alt_mask[0][0],
        0b1_1111 | gx_core::mana::multi::ONE_TYPE
    );
    assert_eq!(fixed_of(&pot_alts, 0), 0);

    // Past ALTS with two amounts -> first ability ({W}{W}) + approx 1.
    let mut w_mixed = World::new(&[FIVE_MIXED], [0; 8]);
    let armed = gx_alloc::check::arm();
    let (pot_mixed, approx_mixed) = w_mixed.potential(0);
    assert_eq!(armed.disarm(), 0);
    assert_eq!(pot_mixed.multi.len, 0);
    assert_eq!(
        approx_mixed,
        1,
        "source with {} > ALTS ({ALTS}) mixed alts is approximated",
        ALTS + 1
    );
    assert_eq!(fixed_of(&pot_mixed, 0), 2);

    // Two ADD_MANA ops in one ability -> exact = false -> first ability ({R}{G}) + approx 1.
    let mut w_ops = World::new(&[TWO_OPS_OR_WW], [0; 8]);
    let armed = gx_alloc::check::arm();
    let (pot_ops, approx_ops) = w_ops.potential(0);
    assert_eq!(armed.disarm(), 0);
    assert_eq!(pot_ops.multi.len, 0);
    assert_eq!(
        approx_ops, 1,
        "multi-op ability falls back with mana_approx == 1"
    );
    assert_eq!((fixed_of(&pot_ops, 3), fixed_of(&pot_ops, 4)), (1, 1));
}
