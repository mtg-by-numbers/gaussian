//! Flexible mana sources (05 "Mana potential"; CR 106.1, 106.4, 605.1a,
//! 605.3a, 601.2g, 601.2h): a source with two or more cost-free mana
//! abilities, each adding one unit, is one unit that pays as any of their
//! types; payment is one exact matching over the pool's cells and those
//! units, so Hall's condition decides it. Invented sources only: card
//! `FLEXI + mask` has one `{T}: add one mana` ability per type in `mask`
//! (W U B R G C as bits 0 to 5), card `RESTR + mask` the same with
//! restriction class 3. Every engine run is armed: zero allocations.

gx_alloc::install!();

use gx_core::control::activate::potential;
use gx_core::control::cast::autopay::{self, Auto};
use gx_core::control::game::{self, Options, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::legal::{class, class_of};
use gx_core::mana::{self, FLEX, Flex, Supply, pays, plan_flex};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Ability, GENERIC, Pips, Spell, Timing, mana_bit};
use gx_state::event::{Event, mana as unit};
use gx_state::journal::Undo;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::n4;
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::features::Features;
use gx_view::ce::part::{Face, Part, Program, Static};

type St = n4::Store;
type Dv = n4::Derived;
type J = Undo;

const SPELL: u16 = 7;
const FLEXI: u16 = 64;
const RESTR: u16 = 128;
const ROUTINES: u16 = 1000;
const W: u8 = 1;
const U: u8 = 1 << 1;
const B: u8 = 1 << 2;
const R: u8 = 1 << 3;
const G: u8 = 1 << 4;
/// Slots between two seats' sources.
const STRIDE: u32 = 48;

/// A cost: coloured pips W U B R G C, then generic.
fn cost(c: [u8; 6], generic: u8) -> Pips {
    let mut p = [0u8; 8];
    p[..6].copy_from_slice(&c);
    p[GENERIC] = generic;
    p
}

struct Book {
    spell: [Op; 2],
    add: [Op; 3],
    /// Mana words: class 0 by type, then class 3 by type.
    words: [[u32; 1]; 12],
    cost: Pips,
    /// `Program::features().flex_mana`.
    flex: bool,
}

impl Book {
    fn new(cost: Pips, flex: bool) -> Self {
        let mut spell = [Op::ZERO; 2];
        assemble("RET", &mut spell).unwrap();
        let mut add = [Op::ZERO; 3];
        assemble("ADD_MANA ctx.controller, k0\nRET", &mut add).unwrap();
        let mut words = [[0u32; 1]; 12];
        for (i, w) in words.iter_mut().enumerate() {
            let class = if i < 6 { 0 } else { 3 };
            w[0] = unit::word(unit::key(class, (i % 6) as u8, unit::GENERIC), 1);
        }
        Self {
            spell,
            add,
            words,
            cost,
            flex,
        }
    }
    fn ability_of(&self, card: u16, i: u8) -> Option<Ability<'_>> {
        let (mask, class) = match card {
            c if (FLEXI..FLEXI + 64).contains(&c) => ((c - FLEXI) as u8, 0),
            c if (RESTR..RESTR + 64).contains(&c) => ((c - RESTR) as u8, 6),
            _ => return None,
        };
        let ty = (0..6u8)
            .filter(|t| mask & 1 << t != 0)
            .nth(usize::from(i))?;
        Some(Ability {
            any_player: false,
            cost: [0; 8],
            tap: true,
            mana: mana_bit(false, true, false, false),
            effect: Spell {
                ops: &self.add,
                consts: &self.words[class + usize::from(ty)],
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
        (card == 1).then_some(Spell {
            cost: self.cost,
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
            flex_mana: self.flex,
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
    /// A started game whose seats each control sources `cards`, in that
    /// order from slot 300 + [`STRIDE`] x seat.
    fn new(cost: Pips, flex: bool, autopay: bool, cards: &[u16]) -> Self {
        let mut w = Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            book: Book::new(cost, flex),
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
        for s in 0..4u32 {
            for (k, &card) in cards.iter().enumerate() {
                let o = w.with(|cx| {
                    let b = cx.batch().unwrap();
                    let to = pack_dest(zone::battlefield(4), Pos::Bottom);
                    let ev = Event::zone_move(b, src(s as u8, k), to, Cause::Create)
                        .with_b(u32::from(card));
                    cx.emit_with(&ev, &[]).unwrap()
                });
                w.g.slots[o.slot as usize].set_controller(s as u8);
            }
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
    fn find(&mut self, d: &Decision, cls: u8) -> Option<u16> {
        let posing = d.frame;
        (0..d.count).find(|&i| {
            let c = self.with(|cx| {
                let f = cx.frame(posing).unwrap();
                gx_core::legal::nth(cx, f, d.kind, u32::from(i)).unwrap()
            });
            class_of(c) == cls
        })
    }
    /// Answers entry 0 until a priority decision with a cast in it; None
    /// when none comes in `budget` decisions.
    fn until_cast(&mut self, budget: u32) -> Option<Decision> {
        let mut o = self.step();
        for _ in 0..budget {
            let d = decision(o);
            if d.kind == DecisionKind::Priority && self.find(&d, class::CAST).is_some() {
                return Some(d);
            }
            o = self.apply(&d, 0);
        }
        None
    }
    fn tapped(&self, slot: u32) -> bool {
        self.g.slots[slot as usize].status & status::TAPPED != 0
    }
    /// Seat `seat`'s potential and the approximation count it left.
    fn potential(&mut self, seat: u8) -> (Supply, u32) {
        self.with(|cx| {
            let s = potential(cx, seat);
            (s, cx.env.mana_approx)
        })
    }
}

fn decision(o: Outcome) -> Decision {
    match o {
        Outcome::Decision(d) => d,
        other => panic!("{other:?}"),
    }
}

/// The slot of source `k` of `seat`.
fn src(seat: u8, k: usize) -> u32 {
    300 + STRIDE * u32::from(seat) + k as u32
}

/// Supply with one flexible unit per mask, unrestricted.
fn units(masks: &[u8]) -> Supply {
    let mut s = Supply::of([0; unit::CELLS]);
    for &m in masks {
        assert!(s.flex.push(unit::key(0, 0, unit::GENERIC), m));
    }
    s
}

/// CR 106.1, 601.2g: two sources that each give red or green pay `{R}{G}`,
/// one pip each, and the cast is listed and paid automatically.
#[test]
fn two_choice_sources_pay_one_pip_each() {
    let c = cost([0, 0, 0, 1, 1, 0], 0);
    let s = units(&[R | G, R | G]);
    let (_, ty) = plan_flex(&s, &c, 0).expect("payable");
    let mut got = [ty[0], ty[1]];
    got.sort_unstable();
    assert_eq!(got, [3, 4], "one red, one green");
    let mut w = World::new(c, true, true, &[FLEXI + (R | G) as u16; 2]);
    let armed = gx_alloc::check::arm();
    let (pot, approx) = w.potential(0);
    let d = w.until_cast(2000).expect("castable");
    let seat = d.seat;
    let at = w.find(&d, class::CAST).unwrap();
    let p = decision(w.apply(&d, at));
    assert_eq!(armed.disarm(), 0);
    assert_eq!((pot.flex.len, pot.flex.counts[0], approx), (1, 2, 0));
    assert_eq!(p.kind, DecisionKind::Priority, "no mana window");
    assert!(w.tapped(src(seat, 0)) && w.tapped(src(seat, 1)));
    assert_eq!(w.g.history[seat as usize][3], 1, "cast committed");
}

/// The same two sources under a program that says it has no flexible
/// source count their first ability only (red twice): `{R}{G}` is not
/// payable. This is the old behaviour the `FlexCountsFirstOnly` mutant
/// restores.
#[test]
fn without_the_program_flag_a_source_counts_its_first_ability() {
    let c = cost([0, 0, 0, 1, 1, 0], 0);
    let mut w = World::new(c, false, false, &[FLEXI + (R | G) as u16; 2]);
    let armed = gx_alloc::check::arm();
    let (pot, _) = w.potential(0);
    assert_eq!(armed.disarm(), 0);
    assert_eq!(pot.flex.len, 0);
    assert!(!pays(&pot, &c, 0));
}

/// Hall's condition (05 "Payable"): `{R}{G}{W}` from a red-or-green source
/// and two white-or-blue sources has three units for three pips, but red
/// and green both need the one red-or-green source: not payable, and the
/// cast is never listed (601.2g, no dead end).
#[test]
fn two_pips_that_need_one_source_are_not_payable() {
    let c = cost([1, 0, 0, 1, 1, 0], 0);
    assert!(plan_flex(&units(&[R | G, W | U, W | U]), &c, 0).is_none());
    assert!(plan_flex(&units(&[R | G, W | G, W | U]), &c, 0).is_some());
    let cards = [
        FLEXI + (R | G) as u16,
        FLEXI + (W | U) as u16,
        FLEXI + (W | U) as u16,
    ];
    let mut w = World::new(c, true, true, &cards);
    let armed = gx_alloc::check::arm();
    let (pot, _) = w.potential(0);
    let listed = w.until_cast(300);
    assert_eq!(armed.disarm(), 0);
    assert_eq!((pot.flex.len, pot.units()), (2, 3));
    assert!(!pays(&pot, &c, 0));
    assert!(listed.is_none(), "never listed");
}

/// Fixed and flexible together: a red-only source, a red-or-green and a
/// green-or-white source pay `{1}{R}{W}`. The fixed red unit pays `{R}`,
/// green-or-white pays `{W}` and red-or-green the generic pip; automatic
/// payment taps exactly those three, the lowest slot of the canonical plan
/// (the fixed red source) first (D-XPAR1), and pays.
#[test]
fn fixed_and_flexible_units_mix() {
    let c = cost([1, 0, 0, 1, 0, 0], 1);
    let mut s = units(&[R | G, G | W]);
    s.cells[0] = unit::word(unit::key(0, 3, unit::GENERIC), 1);
    let (spent, ty) = plan_flex(&s, &c, 0).expect("payable");
    assert_eq!(spent[0], 1, "the fixed red unit is spent");
    assert_eq!((ty[0], ty[1]), (3, 0), "generic as red, then white");
    let cards = [
        FLEXI + R as u16,
        FLEXI + (R | G) as u16,
        FLEXI + (G | W) as u16,
    ];
    let mut w = World::new(c, true, true, &cards);
    let armed = gx_alloc::check::arm();
    let (pot, _) = w.potential(0);
    let d = w.until_cast(2000).expect("castable");
    let seat = d.seat;
    let first = w.with(|cx| autopay::next(cx, seat, &c));
    let at = w.find(&d, class::CAST).unwrap();
    let p = decision(w.apply(&d, at));
    assert_eq!(armed.disarm(), 0);
    assert_eq!(pot.flex.len, 2, "the red-only source is fixed");
    assert_eq!(
        first,
        Auto::Activate(src(seat, 0) as u16, 0),
        "the lowest slot of the plan first"
    );
    assert_eq!(p.kind, DecisionKind::Priority, "no mana window");
    assert!((0..3).all(|k| w.tapped(src(seat, k))));
}

/// A flexible unit keeps its restriction class (CR 106.6): it pays only a
/// cost that admits the class.
#[test]
fn a_restricted_flexible_unit_pays_only_where_admitted() {
    let c = cost([0, 0, 0, 1, 0, 0], 0);
    let mut s = Supply::of([0; unit::CELLS]);
    assert!(s.flex.push(unit::key(3, 0, unit::GENERIC), R | G));
    let armed = gx_alloc::check::arm();
    let refused = plan_flex(&s, &c, 0);
    let admitted = plan_flex(&s, &c, 1 << 3);
    assert_eq!(armed.disarm(), 0);
    assert!(refused.is_none());
    assert_eq!(admitted.map(|(_, t)| t[0]), Some(3));
    let mut w = World::new(c, true, false, &[RESTR + (R | G) as u16; 2]);
    let (pot, _) = w.potential(0);
    assert_eq!((pot.flex.len, pot.flex.counts[0]), (1, 2));
    assert_eq!(unit::class(pot.flex.keys[0]), 3);
    assert!(!pays(&pot, &c, 0));
}

/// Past [`FLEX`] distinct `(key, mask)` buckets, the 41st counts its first
/// ability as a fixed unit and the environment's `mana_approx` counts it; it
/// never stalls.
#[test]
fn the_41st_choice_source_counts_its_first_ability() {
    let masks: Vec<u8> = (0u8..64)
        .filter(|m| m.count_ones() >= 2)
        .take(FLEX + 1)
        .collect();
    let cards: Vec<u16> = masks.iter().map(|&m| FLEXI + u16::from(m)).collect();
    let last_first_ty = masks[FLEX].trailing_zeros() as u8;
    let mut w = World::new(cost([0; 6], 1), true, false, &cards);
    let armed = gx_alloc::check::arm();
    let (pot, approx) = w.potential(0);
    assert_eq!(armed.disarm(), 0);
    assert_eq!(usize::from(pot.flex.len), FLEX);
    assert_eq!(approx, 1);
    let first: u32 = pot
        .cells
        .iter()
        .filter(|&&c| unit::ty(unit::key_of(c)) == last_first_ty)
        .map(|&c| u32::from(unit::count(c)))
        .sum();
    assert_eq!(first, 1, "the 41st distinct bucket's first ability");
    assert_eq!(pot.units(), FLEX as u32 + 1);
}

/// `Flex::push` refuses a unit past [`FLEX`] and changes nothing.
#[test]
fn flex_holds_at_most_forty_units() {
    let mut f = Flex::NONE;
    for _ in 0..FLEX {
        assert!(f.push(0, R | G));
    }
    let before = f;
    assert!(!f.push(0, W | U));
    assert_eq!(f, before);
}

/// CR 106.5: a flexible unit with no mana-type bit produces no mana and is not
/// held; higher bits outside the six mana types are masked off.
#[test]
fn a_unit_with_no_mana_type_is_not_held() {
    let mut f = Flex::NONE;
    assert!(f.push(0, 0));
    assert_eq!(f.len, 0);
    assert!(f.push(0, 0xC0));
    assert_eq!(f.len, 0);
    assert!(f.push(0, 0xC0 | R | G));
    assert_eq!((f.len, f.masks[0]), (1, R | G));
}

/// CR 106.5: a hand-built flexible unit with no mana-type bit pays nothing,
/// even for a generic pip.
#[test]
fn a_hand_built_typeless_unit_pays_no_generic_pip() {
    let mut s = Supply::of([0; unit::CELLS]);
    s.flex.len = 1;
    s.flex.keys[0] = unit::key(0, 0, unit::GENERIC);
    s.flex.masks[0] = 0x40;
    s.flex.counts[0] = 1;
    assert!(plan_flex(&s, &cost([0; 6], 1), 0).is_none());
    assert!(!pays(&s, &cost([0; 6], 1), 0));
}

/// A small deterministic generator (tests only).
struct Gen(u64);

impl Gen {
    fn next(&mut self, bound: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % bound
    }
}

/// Whether one type per source (or none) covers `c` (brute force).
fn brute(masks: &[u8], c: &Pips) -> bool {
    let n = masks.len();
    let mut pick = vec![0usize; n];
    loop {
        let mut have = [0u8; 6];
        let mut spare = 0u8;
        for (m, &p) in masks.iter().zip(&pick) {
            match (0..6).filter(|t| m & 1 << t != 0).nth(p) {
                Some(t) => have[t] += 1,
                None => spare += 1,
            }
        }
        let short = (0..6).any(|t| have[t] < c[t]);
        let extra: u8 = (0..6).map(|t| have[t] - c[t].min(have[t])).sum::<u8>() + spare;
        if !short && extra >= c[GENERIC] {
            return true;
        }
        let mut i = 0;
        loop {
            if i == n {
                return false;
            }
            pick[i] += 1;
            if pick[i] <= masks[i].count_ones() as usize {
                break;
            }
            pick[i] = 0;
            i += 1;
        }
    }
}

/// Automatic payment never strands a pip (05 "Automatic payment"): over
/// 200 random small boards of one- to three-type sources, the potential
/// pays exactly when brute force does, and when it does the automatic cast
/// pays with no mana window.
#[test]
fn autopay_never_strands_a_pip_over_random_boards() {
    let mut r = Gen(0x9e37_79b9_7f4a_7c15);
    let (mut payable, mut refused) = (0, 0);
    for _ in 0..200 {
        let n = 1 + r.next(4) as usize;
        let masks: Vec<u8> = (0..n)
            .map(|_| {
                let mut m = 0u8;
                for _ in 0..1 + r.next(3) {
                    m |= 1 << r.next(6);
                }
                m
            })
            .collect();
        let mut pip = [0u8; 6];
        for _ in 0..1 + r.next(n as u64) {
            pip[r.next(6) as usize] += 1;
        }
        let c = cost(pip, r.next(2) as u8);
        let want = brute(&masks, &c);
        let cards: Vec<u16> = masks.iter().map(|&m| FLEXI + u16::from(m)).collect();
        let mut w = World::new(c, true, true, &cards);
        let armed = gx_alloc::check::arm();
        let (pot, _) = w.potential(0);
        let got = pays(&pot, &c, 0);
        let outcome = if want {
            let d = w.until_cast(2000).expect("a payable cast is listed");
            let at = w.find(&d, class::CAST).unwrap();
            Some((d.seat, decision(w.apply(&d, at)).kind))
        } else {
            None
        };
        assert_eq!(armed.disarm(), 0);
        assert_eq!(got, want, "masks {masks:?} cost {c:?}");
        if let Some((seat, kind)) = outcome {
            assert_eq!(kind, DecisionKind::Priority, "stranded: {masks:?} {c:?}");
            assert_eq!(w.g.history[seat as usize][3], 1);
            payable += 1;
        } else {
            refused += 1;
        }
    }
    assert!(payable > 20 && refused > 20, "{payable} {refused}");
}

/// The cost bench (05 "Mana potential", cost): instructions per priority
/// listing with `GX_FLEX_K` flexible sources among 20, `GX_FLEX_N`
/// listings; `GX_FLEX_K=off` lists 20 fixed sources under a program with
/// no flexible source. Run under Callgrind at two counts and difference
/// (see the handoff); ignored in the suite.
#[test]
#[ignore = "a bench: run by hand under Callgrind"]
fn flex_listing_cost() {
    let k = std::env::var("GX_FLEX_K").unwrap_or_else(|_| "0".into());
    let n: u32 = std::env::var("GX_FLEX_N")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(100);
    let (flex, k) = match k.as_str() {
        "off" => (false, 0),
        v => (true, v.parse::<usize>().unwrap()),
    };
    let cards: Vec<u16> = (0..20)
        .map(|i| {
            if i < k {
                FLEXI + u16::from(R | G)
            } else {
                FLEXI + u16::from(if i % 2 == 0 { R } else { G })
            }
        })
        .collect();
    let c = cost([0, 0, 0, 1, 1, 0], 1);
    let mut w = World::new(c, flex, false, &cards);
    let d = w.until_cast(2000).expect("castable");
    let armed = gx_alloc::check::arm();
    let mut sum = 0u32;
    for _ in 0..n {
        sum = sum.wrapping_add(w.with(|cx| {
            let f = cx.frame(d.frame).unwrap();
            gx_core::legal::fill(cx, f, d.kind)
        }));
    }
    assert_eq!(armed.disarm(), 0);
    std::hint::black_box(sum);
}

/// `mana::pays` with no flexible unit is `mana::plan` on the cells.
#[test]
fn pays_without_flex_is_plan() {
    let c = cost([0, 0, 0, 1, 0, 0], 1);
    let mut s = Supply::of([0; unit::CELLS]);
    s.cells[0] = unit::word(unit::key(0, 3, unit::GENERIC), 2);
    assert!(pays(&s, &c, 0));
    assert_eq!(pays(&s, &c, 0), mana::plan(&s.cells, &c, 0).is_some());
    s.cells[0] = unit::word(unit::key(0, 4, unit::GENERIC), 2);
    assert!(!pays(&s, &c, 0));
    let _ = B;
}
