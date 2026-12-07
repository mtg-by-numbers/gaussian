//! Canonical payment planner tests (D-XPAR1; CR 601.2g, 601.2h, 605.3a).
//!
//! Exercises `gx_core::control::cast::autopay::plan` both over invented
//! permanents in a live `Store` (copying the harness of `autopay_cast.rs`) and
//! directly over caller-supplied `Cand` slices (as parity drivers do with
//! object refs). Every test is armed: zero allocations.

gx_alloc::install!();

use gx_compile::layout::types;
use gx_core::control::cast::autopay::plan::{self, Cand, MAX_CANDS};
use gx_core::control::cast::autopay::{self, Auto};
use gx_core::control::game::{self, Options, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::legal::{class, class_of};
use gx_core::mana as core_mana;
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Ability, Spell, Timing, mana_bit};
use gx_state::event::{Event, mana};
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

const SPELL_RT: u16 = 7;
/// Invented creature "Spore Mage": `{T}`: add `{G}`.
const SPORE_MAGE: u16 = 2;
/// Invented land "Moss Flat": `{T}`: add `{G}`.
const MOSS_FLAT: u16 = 3;
/// Invented artifact rock "Grey Stone": `{T}`: add `{C}{C}`.
const GREY_STONE: u16 = 4;
/// Invented creature "Bulk Mage": `{T}`: add `{C}{C}`.
const BULK_MAGE: u16 = 5;
/// Invented dual land "Ember Moss": `{T}`: add `{R}`; `{T}`: add `{G}`.
const EMBER_MOSS: u16 = 6;
/// Invented land "Ember Flat": `{T}`: add `{R}`.
const EMBER_FLAT: u16 = 8;

const RED_1: u32 = mana::word(mana::key(0, 3, mana::GENERIC), 1);
const GREEN_1: u32 = mana::word(mana::key(0, 4, mana::GENERIC), 1);
const COLORLESS_2: u32 = mana::word(mana::key(0, 5, mana::GENERIC), 2);
const KR: [u32; 1] = [RED_1];
const KG: [u32; 1] = [GREEN_1];
const KCC: [u32; 1] = [COLORLESS_2];

const DECK: [u16; 20] = [1; 20];
/// `{G}`.
const COST_G: [u8; 8] = [0, 0, 0, 0, 1, 0, 0, 0];
/// `{R}`.
const COST_R: [u8; 8] = [0, 0, 0, 1, 0, 0, 0, 0];
/// `{1}{G}`.
const COST_1G: [u8; 8] = [0, 0, 0, 0, 1, 0, 0, 1];
/// `{2}` (`{1}{1}`).
const COST_2: [u8; 8] = [0, 0, 0, 0, 0, 0, 0, 2];
/// `{R}{G}`.
const COST_RG: [u8; 8] = [0, 0, 0, 1, 1, 0, 0, 0];
/// `{1}`.
const COST_1: [u8; 8] = [0, 0, 0, 0, 0, 0, 0, 1];
/// `{1}{R}`.
const COST_1R: [u8; 8] = [0, 0, 0, 1, 0, 0, 0, 1];

struct Book {
    spell: [Op; 2],
    add: [Op; 3],
    cost: [u8; 8],
}

impl Book {
    fn new(cost: [u8; 8]) -> Self {
        let mut spell = [Op::ZERO; 2];
        assemble("RET", &mut spell).unwrap();
        let mut add = [Op::ZERO; 3];
        assemble("ADD_MANA ctx.controller, k0\nRET", &mut add).unwrap();
        Self { spell, add, cost }
    }

    fn spell(&self) -> Spell<'_> {
        Spell {
            cost: self.cost,
            timing: Timing::Instant,
            ops: &self.spell,
            regs: 1,
            routine: SPELL_RT,
            ..Spell::EMPTY
        }
    }

    fn ability_of(&self, card: u16, i: u8) -> Option<Ability<'_>> {
        let (consts, routine): (&[u32], u16) = match (card, i) {
            (SPORE_MAGE, 0) | (MOSS_FLAT, 0) => (&KG, 20 + 2 * card),
            (GREY_STONE, 0) | (BULK_MAGE, 0) => (&KCC, 20 + 2 * card),
            (EMBER_FLAT, 0) | (EMBER_MOSS, 0) => (&KR, 20 + 2 * card),
            (EMBER_MOSS, 1) => (&KG, 21 + 2 * card),
            _ => return None,
        };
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
            costs: &[],
            identity: 0,
            zone: 0,
        })
    }
}

impl Program for Book {
    fn face(&self, card: u16, _: u8) -> Face {
        let card_types = match card {
            SPORE_MAGE | BULK_MAGE => types::CREATURE,
            MOSS_FLAT | EMBER_MOSS | EMBER_FLAT => types::LAND,
            GREY_STONE => types::ARTIFACT,
            1 => types::INSTANT,
            _ => 0,
        };
        let (power, toughness) = if card_types & types::CREATURE != 0 {
            (1, 1)
        } else {
            (0, 0)
        };
        Face {
            types: card_types,
            power,
            toughness,
            ..Face::default()
        }
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }
    fn part(&self, _: u16, _: u8) -> Option<Part> {
        None
    }
    fn spell(&self, card: u16, _: u8) -> Option<Spell<'_>> {
        (card == 1).then(|| self.spell())
    }
    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        (r == SPELL_RT).then(|| self.spell())
    }
    fn ability(&self, card: u16, _: u8, i: u8) -> Option<Ability<'_>> {
        self.ability_of(card, i)
    }
    fn ability_by_routine(&self, r: u16) -> Option<Ability<'_>> {
        [
            SPORE_MAGE, MOSS_FLAT, GREY_STONE, BULK_MAGE, EMBER_MOSS, EMBER_FLAT,
        ]
        .iter()
        .flat_map(|&c| (0..2).map(move |i| (c, i)))
        .filter_map(|(c, i)| self.ability_of(c, i))
        .find(|a| a.effect.routine == r)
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
    /// A started game whose seats each control `cards`, in that order from
    /// slot `300 + 8 * seat`.
    fn new(cost: [u8; 8], cards: &[u16]) -> Self {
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
            game::start_with(cx, &setup, Options { autopay: true }).unwrap();
        });
        for s in 0..4u32 {
            for (k, &card) in cards.iter().enumerate() {
                let o = w.with(|cx| {
                    let b = cx.batch().unwrap();
                    let to = pack_dest(zone::battlefield(4), Pos::Bottom);
                    let at = 300 + 8 * s + k as u32;
                    let ev = Event::zone_move(b, at, to, Cause::Create).with_b(u32::from(card));
                    cx.emit_with(&ev, &[]).unwrap()
                });
                w.g.slots[o.slot as usize].set_controller(s as u8);
            }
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

    fn until_cast(&mut self) -> Decision {
        let mut o = self.step();
        for _ in 0..2000 {
            let d = decision(o);
            if d.kind == DecisionKind::Priority && self.find(&d, class::CAST).is_some() {
                return d;
            }
            o = self.apply(&d, 0);
        }
        panic!("no cast offered");
    }
}

fn decision(o: Outcome) -> Decision {
    match o {
        Outcome::Decision(d) => d,
        other => panic!("{other:?}"),
    }
}

fn src(seat: u8, k: u32) -> u32 {
    300 + 8 * u32::from(seat) + k
}

/// Helper: collect candidates for `seat` and run `plan::best`, returning
/// `(count, chosen_keys[..count])` without heap allocation.
fn plan_keys(
    w: &mut World,
    seat: u8,
    pips: &[u8; 8],
) -> (Option<usize>, [u32; MAX_CANDS], [u8; MAX_CANDS]) {
    let mut keys = [0u32; MAX_CANDS];
    let mut abils = [u8::MAX; MAX_CANDS];
    let count = w.with(|cx| {
        let pool = core_mana::pool(cx.g, seat);
        let mut cands = [Cand::EMPTY; MAX_CANDS];
        let n = plan::collect(cx, seat, None, &mut cands)?;
        let mut out = [false; MAX_CANDS];
        let chosen = plan::best(&pool, pips, &cands[..n], &mut out[..n])?;
        let mut assigned = [mana::NO_TYPE; MAX_CANDS];
        assert!(plan::assign(
            &pool,
            pips,
            &cands[..n],
            &out[..n],
            &mut assigned[..n]
        ));
        let mut k = 0;
        for i in 0..n {
            if out[i] {
                keys[k] = cands[i].key;
                abils[k] = cands[i].ability_for(assigned[i]).unwrap();
                k += 1;
            }
        }
        assert_eq!(k, chosen);
        Some(chosen)
    });
    (count, keys, abils)
}

/// Main D-XPAR1 rule test: Spore Mage (creature, `{T}: add {G}`) at a LOWER
/// slot than Moss Flat (land, `{T}: add {G}`), cost `{G}`.
/// Both `autopay::next` and the canonical planner choose Moss Flat (rule
/// key 1: fewest creature sources).
#[test]
fn land_beats_lower_slot_creature() {
    let mut w = World::new(COST_G, &[SPORE_MAGE, MOSS_FLAT]);
    let armed = gx_alloc::check::arm();
    let d = w.until_cast();
    let seat = d.seat;
    let chosen = w.with(|cx| autopay::next(cx, seat, &COST_G));
    let (count, keys, abils) = plan_keys(&mut w, seat, &COST_G);
    let allocs = armed.disarm();
    assert_eq!(
        chosen,
        Auto::Activate(src(seat, 1) as u16, 0),
        "autopay::next follows the canonical planner and picks Moss Flat"
    );
    assert_eq!(count, Some(1));
    assert_eq!(
        keys[0],
        src(seat, 1),
        "planner chooses Moss Flat, not Spore Mage"
    );
    assert_eq!(abils[0], 0);
    assert_eq!(allocs, 0);
}

/// Rule test (a): cost `{1}{G}` with Grey Stone (rock, `{T}: add {C}{C}`) at
/// the lowest slot, then Moss Flat L1 (`{G}`), then Moss Flat L2 (`{G}`).
/// Both `{R, L1}` and `{L1, L2}` have 0 creatures and 2 sources; rule key 3
/// (ascending keys, lowest first) selects `{R, L1}` (surplus `{C}` stays in pool).
#[test]
fn rock_and_land_beat_two_lands_by_lowest_keys() {
    let mut w = World::new(COST_1G, &[GREY_STONE, MOSS_FLAT, MOSS_FLAT]);
    let armed = gx_alloc::check::arm();
    let d = w.until_cast();
    let seat = d.seat;
    let (count, keys, _) = plan_keys(&mut w, seat, &COST_1G);
    let allocs = armed.disarm();
    assert_eq!(count, Some(2));
    assert_eq!(&keys[..2], &[src(seat, 0), src(seat, 1)]);
    assert_eq!(allocs, 0);
}

/// Rule test (b): Bulk Mage (creature, `{T}: add {C}{C}`) alone pays `{2}`
/// with 1 source, against two Moss Flats (lands, `{T}: add {G}` each) that
/// pay `{2}` with 2 sources. Rule key 1 (fewest creatures) overrides key 2
/// (fewest sources): the two lands win.
#[test]
fn two_lands_beat_single_two_mana_creature() {
    let mut w = World::new(COST_2, &[BULK_MAGE, MOSS_FLAT, MOSS_FLAT]);
    let armed = gx_alloc::check::arm();
    let d = w.until_cast();
    let seat = d.seat;
    let (count, keys, _) = plan_keys(&mut w, seat, &COST_2);
    let allocs = armed.disarm();
    assert_eq!(count, Some(2));
    assert_eq!(&keys[..2], &[src(seat, 1), src(seat, 2)]);
    assert_eq!(allocs, 0);
}

/// Rule test (c): Ember Moss (dual land: ability 0 `{R}`, ability 1 `{G}`)
/// pays `{R}` with ability 0, `{G}` with ability 1, and pairs cleanly with a
/// mono-colour land to pay `{R}{G}`.
#[test]
fn dual_source_pays_either_colour() {
    let mut w_r = World::new(COST_R, &[EMBER_MOSS]);
    let mut w_g = World::new(COST_G, &[EMBER_MOSS]);
    let mut w_rg = World::new(COST_RG, &[EMBER_MOSS, EMBER_FLAT]);
    let armed = gx_alloc::check::arm();

    let dr = w_r.until_cast();
    let (cr, kr, ar) = plan_keys(&mut w_r, dr.seat, &COST_R);

    let dg = w_g.until_cast();
    let (cg, kg, ag) = plan_keys(&mut w_g, dg.seat, &COST_G);

    let drg = w_rg.until_cast();
    let (crg, krg, arg) = plan_keys(&mut w_rg, drg.seat, &COST_RG);

    let allocs = armed.disarm();
    assert_eq!(cr, Some(1));
    assert_eq!((kr[0], ar[0]), (src(dr.seat, 0), 0));

    assert_eq!(cg, Some(1));
    assert_eq!((kg[0], ag[0]), (src(dg.seat, 0), 1));

    assert_eq!(crg, Some(2));
    assert_eq!(&krg[..2], &[src(drg.seat, 0), src(drg.seat, 1)]);
    assert_eq!(
        &arg[..2],
        &[1, 0],
        "dual yields green while Ember Flat yields red"
    );
    assert_eq!(allocs, 0);
}

/// Rule test (d): chosen subset never contains a source twice, never exceeds
/// the candidate slice length, and respects the 24-candidate cap and 4096-node
/// budget (returning `None` on either limit; interchangeable sources walk as
/// classes, so only a board of distinct sources reaches the budget).
#[test]
fn structural_invariants_and_declared_limits() {
    let empty_pool = [0u32; mana::CELLS];
    let armed = gx_alloc::check::arm();

    // Every candidate appears at most once in `out`, count matches true bits
    // and never exceeds `cands.len()`.
    let cands = [
        Cand::one(50, false, 4),
        Cand::one(10, false, 4),
        Cand::one(30, false, 4),
    ];
    let mut out = [true; 6];
    let n = plan::best(&empty_pool, &COST_2, &cands, &mut out);
    assert_eq!(n, Some(2));
    // Lowest two keys are 10 (idx 1) and 30 (idx 2).
    assert_eq!(&out[..3], &[false, true, true]);
    assert_eq!(out[..3].iter().filter(|&&b| b).count(), 2);

    // 25 candidates exceeds MAX_CANDS (24) -> None.
    let too_many = [Cand::one(1, false, 4); MAX_CANDS + 1];
    let mut out25 = [false; MAX_CANDS + 1];
    assert_eq!(
        plan::best(&empty_pool, &COST_G, &too_many, &mut out25),
        None
    );

    // 24 flex candidates in two interchangeable classes with a Hall bottleneck:
    // 0..5 and 19..24: {B|R}, 5..19: {W|U}; cost {W}{U}{B}^5{R}^5. The full
    // walk spends its 4096 nodes on 5-subsets of 7..24; the class walk takes a
    // count per class and finds the canonical set: every {B|R} source and the
    // two lowest {W|U} sources (CR 601.2g-h, 118.3).
    let rest = mana::key(0, 0, mana::GENERIC) & 0xf0ff;
    let abil = [0, 1, 2, 3, 4, 5];
    let mut hard = [Cand::EMPTY; MAX_CANDS];
    for (i, c) in hard.iter_mut().enumerate() {
        let mask = if (5..19).contains(&i) {
            (1 << 0) | (1 << 1) // W | U
        } else {
            (1 << 2) | (1 << 3) // B | R
        };
        *c = Cand::flex(i as u32 + 1, false, rest, mask, abil);
    }
    let cost_hard = [1, 1, 5, 5, 0, 0, 0, 0];
    let mut out24 = [false; MAX_CANDS];
    assert_eq!(
        plan::best(&empty_pool, &cost_hard, &hard, &mut out24),
        Some(12)
    );
    for (i, &b) in out24.iter().enumerate() {
        assert_eq!(b, !(7..19).contains(&i), "source {i}");
    }

    // 16 sources no two of which are interchangeable (one-unit flex sources of
    // distinct masks, then a two-colourless rock last by key) and cost {13}:
    // the only paying sets take the rock, targets of 7 to 11 sources pass
    // the per-source bound, and the walk hits the 4096-node budget -> None
    // (caller falls back to greedy).
    let mut distinct = [Cand::EMPTY; 16];
    for (i, c) in distinct.iter_mut().enumerate().take(15) {
        *c = Cand::flex(i as u32 + 1, false, rest, i as u8 + 1, abil);
    }
    distinct[15] = Cand::fixed(100, false, &KCC, 0).unwrap();
    let mut cost_13 = [0u8; 8];
    cost_13[7] = 13;
    let mut out16 = [false; 16];
    assert_eq!(
        plan::best(&empty_pool, &cost_13, &distinct, &mut out16),
        None
    );

    let allocs = armed.disarm();
    assert_eq!(allocs, 0);
}

/// `plan::each_minimal`'s masks for `pips` over `cands`, and how many.
fn each(pool: &[u32; mana::CELLS], pips: &[u8; 8], cands: &[Cand]) -> (Option<usize>, [u32; 32]) {
    let mut out = [u32::MAX; 32];
    let n = plan::each_minimal(pool, pips, cands, 0, &mut out);
    (n, out)
}

/// `plan::each_minimal` lists exactly the inclusion-minimal paying subsets, the
/// plans a search over payment would choose among (SRCH-P0): `{1}` over two
/// identical `{R}` lands and a `{G}` land is each single source and no pair,
/// `{R}` is the two red lands, and `{1}{R}` over a `{G}` creature and two `{R}`
/// lands is the creature with either land or both. A pool that already pays is
/// one plan tapping nothing; an unpayable total and a list past `MAX_CANDS` are
/// `None`, as for `best`.
#[test]
fn each_minimal_lists_only_minimal_paying_subsets() {
    let empty_pool = [0u32; mana::CELLS];
    let lands = [
        Cand::one(10, false, 3),
        Cand::one(20, false, 3),
        Cand::one(30, false, 4),
    ];
    let board = [
        Cand::one(10, true, 4),
        Cand::one(20, false, 3),
        Cand::one(30, false, 3),
    ];
    let armed = gx_alloc::check::arm();

    let (n, out) = each(&empty_pool, &COST_1, &lands);
    assert_eq!(
        (n, &out[..3]),
        (Some(3), &[0b001, 0b010, 0b100][..]),
        "one source, no pairs"
    );
    let (n, out) = each(&empty_pool, &COST_R, &lands);
    assert_eq!(
        (n, &out[..2]),
        (Some(2), &[0b001, 0b010][..]),
        "the red lands, never the green"
    );
    let (n, out) = each(&empty_pool, &COST_1R, &board);
    assert_eq!(
        (n, &out[..3]),
        (Some(3), &[0b011, 0b101, 0b110][..]),
        "the creature and a land, or both lands"
    );

    // The pool alone pays: the one minimal plan taps nothing.
    let mut pool = [0u32; mana::CELLS];
    pool[0] = RED_1;
    let (n, out) = each(&pool, &COST_R, &lands);
    assert_eq!((n, &out[..1]), (Some(1), &[0][..]));

    // `{R}{R}{R}`: only two red units, so no subset pays.
    let unpayable = [0, 0, 0, 3, 0, 0, 0, 0];
    assert_eq!(each(&empty_pool, &unpayable, &lands).0, None);

    // Past `MAX_CANDS` candidates: the same refusal as `best`.
    let too_many = [Cand::one(1, false, 4); MAX_CANDS + 1];
    assert_eq!(each(&empty_pool, &COST_G, &too_many).0, None);

    let allocs = armed.disarm();
    assert_eq!(allocs, 0);
}

/// Key-3 tie-break when creatures and non-creatures are interleaved in key
/// order: `{C1(10), L2(30)}` (`[10, 30]`) beats `{L1(20), C2(40)}` (`[20, 40]`),
/// even though `L1` has a lower key than `L2`.
#[test]
fn interleaved_creature_and_land_tie_breaks_by_sorted_keys() {
    let empty_pool = [0u32; mana::CELLS];
    let cands = [
        Cand::one(10, true, 3),  // C1: R (creature)
        Cand::one(20, false, 4), // L1: G (land)
        Cand::one(30, false, 4), // L2: G (land)
        Cand::one(40, true, 3),  // C2: R (creature)
    ];
    // Cost {R}{G}: both {C1, L1} ([10, 20]) and {C1, L2} ([10, 30]) pay;
    // [10, 20] wins.
    let armed = gx_alloc::check::arm();
    let mut out = [false; 4];
    assert_eq!(plan::best(&empty_pool, &COST_RG, &cands, &mut out), Some(2));
    assert_eq!(out, [true, true, false, false]);

    // True 1-creature tie where L1 < L2:
    //   C1(10, creature): {R}{R}
    //   L1(20, land):     {R}{G}
    //   L2(30, land):     {G}{G}
    //   C2(40, creature): {R}{G}
    // Cost {R}{R}{G}{G}:
    //   - {L1, L2} = {R}{G}{G}{G} (only 1 R, does not pay)
    //   - {C1, L1} = {R}{R}{R}{G} (only 1 G, does not pay)
    //   - {C1, L2} = {R}{R}{G}{G} (1 creature, 2 sources, sorted keys [10, 30])
    //   - {L1, C2} = {R}{R}{G}{G} (1 creature, 2 sources, sorted keys [20, 40])
    // Keys [10, 30] < [20, 40], so {C1(10), L2(30)} wins.
    let rr = [mana::word(mana::key(0, 3, mana::GENERIC), 2)];
    let gg = [mana::word(mana::key(0, 4, mana::GENERIC), 2)];
    let rg = [RED_1, GREEN_1];
    let cands3 = [
        Cand::fixed(40, true, &rg, 0).unwrap(),  // C2
        Cand::fixed(20, false, &rg, 0).unwrap(), // L1
        Cand::fixed(30, false, &gg, 0).unwrap(), // L2
        Cand::fixed(10, true, &rr, 0).unwrap(),  // C1
    ];
    let cost_rrgg = [0, 0, 0, 2, 2, 0, 0, 0];
    let mut out3 = [false; 4];
    assert_eq!(
        plan::best(&empty_pool, &cost_rrgg, &cands3, &mut out3),
        Some(2)
    );
    // C1 (idx 3, key 10) and L2 (idx 2, key 30) win over L1 (idx 1, key 20) and C2 (idx 0, key 40).
    assert_eq!(out3, [false, false, true, true]);

    let allocs = armed.disarm();
    assert_eq!(allocs, 0);
}

/// Pool already pays (`Some(0)`), pool partially pays, and unpayable (`None`).
#[test]
fn pool_shortcuts_and_unpayable() {
    let mut pool = [0u32; mana::CELLS];
    pool[0] = GREEN_1;
    let cands = [Cand::one(10, false, 3), Cand::one(20, false, 4)];
    let armed = gx_alloc::check::arm();

    // Pool already pays {G} -> 0 sources tapped.
    let mut out = [true; 2];
    assert_eq!(plan::best(&pool, &COST_G, &cands, &mut out), Some(0));
    assert_eq!(out, [false, false]);

    // Pool has {G}, cost is {R}{G} -> only the {R} source (key 10) is tapped.
    assert_eq!(plan::best(&pool, &COST_RG, &cands, &mut out), Some(1));
    assert_eq!(out, [true, false]);

    // Unpayable cost {R}{R}{R} -> None.
    let unpayable = [0, 0, 0, 3, 0, 0, 0, 0];
    assert_eq!(plan::best(&pool, &unpayable, &cands, &mut out), None);

    // Non-empty pool + empty candidates when unpayable -> None; when payable -> Some(0).
    let mut empty_out: [bool; 0] = [];
    assert_eq!(plan::best(&pool, &COST_G, &[], &mut empty_out), Some(0));
    assert_eq!(plan::best(&pool, &COST_R, &[], &mut empty_out), None);

    let allocs = armed.disarm();
    assert_eq!(allocs, 0);
}

/// Exhaustive oracle over all subsets of `cands` (`<= 8` items) implementing
/// Grain Rule 2 directly, with zero heap allocation.
fn brute_best(pool: &[u32; mana::CELLS], pips: &[u8; 8], cands: &[Cand]) -> Option<u32> {
    let n = cands.len();
    let mut best: Option<(u32, u32, [u32; 8], u32)> = None;
    for mask in 0..(1u32 << n) {
        let mut s = core_mana::Supply::of(*pool);
        let mut creatures = 0u32;
        let mut size = 0u32;
        let mut keys = [u32::MAX; 8];
        for (i, c) in cands.iter().enumerate() {
            if mask & (1 << i) == 0 {
                continue;
            }
            if c.creature {
                creatures += 1;
            }
            keys[size as usize] = c.key;
            size += 1;
            match c.yield_ {
                plan::Yield::Fixed { words, len, .. } => {
                    for &w in words.iter().take(usize::from(len)) {
                        core_mana::merge(&mut s.cells, w);
                    }
                }
                plan::Yield::Flex { rest, mask: m, .. } => {
                    assert!(s.flex.push(rest, m));
                }
            }
        }
        if !core_mana::pays(&s, pips, 0) {
            continue;
        }
        keys[..size as usize].sort_unstable();
        let rank = (creatures, size, keys);
        if best.is_none_or(|(bc, bs, bk, _)| rank < (bc, bs, bk)) {
            best = Some((creatures, size, keys, mask));
        }
    }
    best.map(|(_, _, _, m)| m)
}

/// Cross-checks `plan::best` against the brute-force Grain Rule 2 oracle over
/// mixed creatures, lands, multi-mana rocks, bounce lands, duals, unsorted
/// keys, and partial pools.
#[test]
fn matches_brute_force_oracle_across_mixed_boards() {
    let rest = mana::key(0, 0, mana::GENERIC) & 0xf0ff;
    let abil = [0, 1, 2, 3, 4, 5];
    let cands = [
        Cand::one(70, true, 4),                                 // creature {G}
        Cand::fixed(20, false, &[COLORLESS_2], 0).unwrap(),     // rock {C}{C}
        Cand::flex(50, false, rest, (1 << 3) | (1 << 4), abil), // dual {R|G}
        Cand::fixed(10, true, &[RED_1, GREEN_1], 0).unwrap(),   // creature {R}{G}
        Cand::one(40, false, 3),                                // land {R}
        Cand::flex(30, true, rest, (1 << 0) | (1 << 4), abil),  // creature {W|G}
        Cand::fixed(60, false, &[RED_1, GREEN_1], 0).unwrap(),  // land {R}{G}
        Cand::one(80, false, 0),                                // land {W}
    ];
    let pools: [[u32; mana::CELLS]; 2] = [[0; mana::CELLS], {
        let mut p = [0; mana::CELLS];
        p[0] = GREEN_1;
        p
    }];
    let costs: [[u8; 8]; 9] = [
        [0, 0, 0, 0, 0, 0, 0, 0], // {0}
        COST_G,
        COST_1G,
        COST_2,
        COST_RG,
        [1, 0, 0, 1, 1, 0, 0, 2], // {2}{W}{R}{G}
        [0, 0, 0, 2, 2, 0, 0, 1], // {1}{R}{R}{G}{G}
        [1, 0, 0, 2, 3, 0, 0, 3], // {3}{W}{R}{R}{G}{G}{G}
        [2, 0, 0, 2, 2, 0, 0, 4], // {4}{W}{W}{R}{R}{G}{G} (needs creatures)
    ];

    let armed = gx_alloc::check::arm();
    for pool in &pools {
        for cost in &costs {
            let expected = brute_best(pool, cost, &cands);
            let mut out = [false; 8];
            let got = plan::best(pool, cost, &cands, &mut out);
            match expected {
                None => assert_eq!(got, None, "pool={pool:?} cost={cost:?}"),
                Some(exp_mask) => {
                    let count = got.expect("payable");
                    assert_eq!(count, exp_mask.count_ones() as usize);
                    let mut got_mask = 0u32;
                    for (i, &b) in out.iter().enumerate() {
                        if b {
                            got_mask |= 1 << i;
                        }
                    }
                    assert_eq!(got_mask, exp_mask, "pool={pool:?} cost={cost:?}");
                    let mut ty = [mana::NO_TYPE; 8];
                    assert!(plan::assign(pool, cost, &cands, &out, &mut ty));
                }
            }
        }
    }
    let allocs = armed.disarm();
    assert_eq!(allocs, 0);
}
