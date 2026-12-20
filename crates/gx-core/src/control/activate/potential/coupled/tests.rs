//! Unit tests for `potential::coupled` noting and filling (CR 605.1a, 601.2g,
//! 605.3a; issues #3640, #3820).

use core::sync::atomic::{AtomicUsize, Ordering};

use gx_prog::filter::Filter;
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Ability, GENERIC, Leg, Pips, Spell, leg, mana_bit};
use gx_state::event::{Event, mana as unit};
use gx_state::journal::Undo;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n2::Scratch;
use gx_state::store::n2;
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::features::Features;
use gx_view::ce::part::{Face, Part, Program, Static};

use super::super::cells::potential_cells_only;
use super::super::legs::Budget;
use super::super::slot::scan_source;
use super::super::{SlotPot, try_potential_into_without};
use super::{begin, end, fill};
use crate::control::activate::Bar;
use crate::control::game::{self, Options, Setup};
use crate::control::{Ctx, Env, StoreRng};
use crate::mana::{self, Supply};

type St = n2::Store;
type Dv = n2::Derived;
type J = Undo;

/// Ready cost-free `{T}: Add {C}` (ab 0) plus coupled `{1}, {T}: Add {W}{W}` (ab 1).
const FILTER_FREE_FIRST: u16 = 2;
/// Coupled `{1}, {T}: Add {W}{W}` (ab 0) plus ready cost-free `{T}: Add {C}` (ab 1).
const FILTER_COUPLED_FIRST: u16 = 3;
/// Coupled `{1}, {T}: Add {W}{W}` alone (ab 0).
const COUPLED_ONLY: u16 = 4;
/// Unready cost-free `{T}: Add {C}` (unmet life gate, ab 0) plus coupled `{1}, {T}: Add {W}{W}` (ab 1).
const UNREADY_FREE_AND_COUPLED: u16 = 5;
/// Cost-free `{T}: Add {G}` alone (ab 0).
const BASIC_G: u16 = 6;
/// Cost-free `{T}`, sacrifice another permanent: Add {R}{R} (ab 0).
const SACKER: u16 = 21;

/// Every slot: the range `fill` reads when a caller met no better.
const ALL: [u16; 2] = [u16::MAX, u16::MAX];

const BASE_SLOT: u16 = 160;
const ROUTINES: u16 = 100;
const DECK: [u16; 20] = [1; 20];

const fn word(ty: u8, n: u8) -> u32 {
    unit::word(unit::key(0, ty, unit::GENERIC), n)
}

const ONE_C: [u32; 1] = [word(5, 1)];
const TWO_W: [u32; 1] = [word(0, 2)];
const ONE_G: [u32; 1] = [word(4, 1)];
const fn w1(ty: u8) -> u32 {
    word(ty, 1)
}
const EXTRA: [u32; 7] = [w1(0), w1(1), w1(2), w1(3), w1(4), word(3, 2), word(3, 4)];
const PAIRS: [u32; 5] = [word(0, 2), word(1, 2), word(2, 2), word(3, 2), word(4, 2)];
const TWO_R: [u32; 1] = [word(3, 2)];
const fn cl(kind: u8, n: u16) -> Leg {
    Leg {
        kind,
        n,
        filter: Filter::ANY,
    }
}
const LEGS: [Leg; 3] = [
    cl(leg::SACRIFICE_SELF, 1),
    cl(leg::ONCE_PER_TURN, 0x8001),
    cl(leg::REMOVE_COUNTERS_SELF, 1 | (9 << 8)),
];

const SAC_OTHER: [Leg; 1] = [cl(leg::SACRIFICE_OTHER, 1)];

const COUPLED_COST: Pips = {
    let mut p = [0u8; 8];
    p[GENERIC] = 1;
    p
};

const UNMET_GATE: [Leg; 1] = [Leg {
    kind: leg::REQUIRES_CONTROL,
    n: leg::LIFE_ABOVE_START | 1,
    filter: Filter::ANY,
}];

struct Book {
    add: [Op; 3],
    flex_mana: bool,
    ability_reads: AtomicUsize,
}

impl Book {
    fn new(flex_mana: bool) -> Self {
        let mut add = [Op::ZERO; 3];
        assemble("ADD_MANA ctx.controller, k0\nRET", &mut add).unwrap();
        Self {
            add,
            flex_mana,
            ability_reads: AtomicUsize::new(0),
        }
    }

    fn reset_reads(&self) {
        self.ability_reads.store(0, Ordering::Relaxed);
    }

    fn reads(&self) -> usize {
        self.ability_reads.load(Ordering::Relaxed)
    }

    fn mana_nt(
        &self,
        r: u16,
        c: Pips,
        k: &'static [u32],
        l: &'static [Leg],
    ) -> Option<Ability<'_>> {
        let mut a = self.mana(r, c, k, l)?;
        a.tap = false;
        Some(a)
    }

    fn mana(
        &self,
        routine: u16,
        cost: Pips,
        consts: &'static [u32],
        costs: &'static [Leg],
    ) -> Option<Ability<'_>> {
        Some(Ability {
            any_player: false,
            cost,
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

    fn ability_of(&self, card: u16, i: u8) -> Option<Ability<'_>> {
        let r = ROUTINES + 8 * card + u16::from(i);
        let c = usize::from(i);
        match (card, i) {
            (FILTER_FREE_FIRST, 0) => self.mana(r, [0; 8], &ONE_C, &[]),
            (FILTER_FREE_FIRST, 1) => self.mana(r, COUPLED_COST, &TWO_W, &[]),
            (FILTER_COUPLED_FIRST, 0) => self.mana(r, COUPLED_COST, &TWO_W, &[]),
            (FILTER_COUPLED_FIRST, 1) => self.mana(r, [0; 8], &ONE_C, &[]),
            (COUPLED_ONLY, 0) => self.mana(r, COUPLED_COST, &TWO_W, &[]),
            (UNREADY_FREE_AND_COUPLED, 0) => self.mana(r, [0; 8], &ONE_C, &UNMET_GATE),
            (UNREADY_FREE_AND_COUPLED, 1) => self.mana(r, COUPLED_COST, &TWO_W, &[]),
            (BASIC_G, 0) => self.mana(r, [0; 8], &ONE_G, &[]),
            (7, 0) | (15, 0) | (17, 0) => self.mana(r, [0; 8], &ONE_C, &[]),
            (8, 0) => self.mana(r, [0; 8], &EXTRA[3..4], &[]),
            (9, 0..=4) => self.mana(r, pips(&[(GENERIC, 2)]), &EXTRA[c..c + 1], &[]),
            (10, 0) => self.mana_nt(r, pips(&[(3, 1)]), &EXTRA[2..3], &[]),
            (11, 0..=4) => self.mana_nt(r, pips(&[(4, 1)]), &EXTRA[c..c + 1], &[]),
            (12, 0..=4) => self.mana(r, COUPLED_COST, &EXTRA[c..c + 1], &LEGS[0..1]),
            (13, 0..=4) => self.mana_nt(r, COUPLED_COST, &EXTRA[c..c + 1], &LEGS[1..2]),
            (14, 0) => self.mana_nt(r, pips(&[(3, 1), (GENERIC, 1)]), &EXTRA[6..7], &LEGS[0..1]),
            (15, 1..=5) => self.mana(r, COUPLED_COST, &EXTRA[c - 1..c], &[]),
            (16, 0..=4) => self.mana_nt(r, [0; 8], &EXTRA[c..c + 1], &LEGS[2..3]),
            (17, 1..=5) => self.mana(r, [0; 8], &EXTRA[c - 1..c], &LEGS[2..3]),
            (18, 0..=4) => self.mana_nt(r, COUPLED_COST, &EXTRA[c..c + 1], &LEGS[2..3]),
            (20, 0..=4) => self.mana(r, COUPLED_COST, &PAIRS[c..c + 1], &LEGS[0..1]),
            (19, 0) => self.mana(r, COUPLED_COST, &EXTRA[5..6], &[]),
            (SACKER, 0) => self.mana(r, [0; 8], &TWO_R, &SAC_OTHER),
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
            flex_mana: self.flex_mana,
            ..Features::NONE
        }
    }
}

fn with_source<R>(
    card: u16,
    flex_mana: bool,
    f: impl FnOnce(&mut Ctx<'_, '_, J, (), St, StoreRng>, &Book, u16) -> R,
) -> R {
    with_sources(&[card], flex_mana, f)
}

/// [`with_source`] over several sources (`cards`), handing `f` the last slot.
fn with_sources<R>(
    cards: &[u16],
    flex_mana: bool,
    f: impl FnOnce(&mut Ctx<'_, '_, J, (), St, StoreRng>, &Book, u16) -> R,
) -> R {
    let mut g = St::EMPTY;
    let mut d = Dv::ZERO;
    let mut x = Scratch::ZERO;
    let book = Book::new(flex_mana);
    g.set_rng(&Xoshiro256::from_seed(7));
    let decks: [&[u16]; 2] = [&DECK; 2];
    let mut src = StoreRng;
    let mut env = Env::new(&mut src, &book, &mut x);
    let mut log = ();
    let mut cx = Ctx::<J, (), St, StoreRng>::new(&mut g, &mut d, &mut log, &mut env);
    let setup = Setup {
        decks: &decks,
        life: 20,
        format: 0,
    };
    game::start_with(&mut cx, &setup, Options { autopay: false }).unwrap();
    let mut last = 0;
    for (k, &card) in cards.iter().enumerate() {
        let b = cx.batch().unwrap();
        let to = pack_dest(zone::battlefield(2), Pos::Bottom);
        let at = u32::from(BASE_SLOT) + k as u32;
        let ev = Event::zone_move(b, at, to, Cause::Create).with_b(u32::from(card));
        let o = cx.emit_with(&ev, &[]).unwrap();
        cx.g.slots[usize::from(o.slot)].set_controller(0);
        last = o.slot;
    }
    // Warm `SbaCand` so read counts measure the walk under test alone.
    cx.pull(gx_view::derive::ViewId::SbaCand).unwrap();
    book.reset_reads();
    f(&mut cx, &book, last)
}

/// CR 601.2g, 605.3a: a filter-land-shaped source (a ready cost-free `{T}:
/// Add {C}` plus a coupled `{1}, {T}: Add {W}{W}`, in either ability order)
/// is noted by every walk and pushed with its `{C}` to forfeit, so its one
/// `{T}` adds `{C}` or converts, never both, and never pays its own cost.
#[test]
fn filter_land_shaped_source_notes_coupled_and_forfeits_its_free_word() {
    for card in [FILTER_FREE_FIRST, FILTER_COUPLED_FIRST] {
        // 1. `scan_source`: sets `coupled_seen`.
        with_source(card, true, |cx, _, slot| {
            let prev = begin(cx);
            let mut budget = Budget::new(0);
            let scanned = scan_source(cx, 0, slot, None, None, &mut budget).unwrap().0;
            assert!(scanned.is_some(), "card {card}: ready free ability found");
            assert!(
                end(cx, prev) != [0; 2],
                "card {card}: scan_source notes coupled"
            );
        });

        // 2. `potential_cells_only` (non-flex): hands off to the full walk.
        with_source(card, false, |cx, _, _| {
            let mut cells = [0u32; unit::CELLS];
            assert!(
                !potential_cells_only(cx, 0, &mut cells, None).unwrap(),
                "card {card}"
            );
        });

        // 3. `try_potential_into_without` and `SlotPot::build` (non-flex and
        //    flex): one entry forfeiting `{C}`, one unit, and `{W}` unpaid.
        for flex_mana in [false, true] {
            let check = |s: &Supply| {
                assert_eq!(s.coupled.len, 1, "card {card} flex={flex_mana}");
                assert_eq!(s.coupled.free[0], ONE_C[0], "card {card} flex={flex_mana}");
                assert_eq!(s.units(), 1, "card {card} flex={flex_mana}");
                assert!(mana::pays(s, &COUPLED_COST, 0), "{{1}} from its {{C}}");
                assert!(!mana::pays(s, &pips(&[(0, 1)]), 0), "{{W}}: its own cost");
            };
            with_source(card, flex_mana, |cx, _, _| {
                let mut s = Supply::of([0; unit::CELLS]);
                try_potential_into_without(cx, 0, ([None, None], None), &mut s).unwrap();
                check(&s);
            });
            with_source(card, flex_mana, |cx, _, _| {
                let mut pot = SlotPot::empty();
                pot.build(cx, 0, &Bar::NONE).unwrap();
                check(&pot.full);
            });
        }

        // 4. Direct `coupled::fill` pushes it with its free word.
        with_source(card, false, |cx, _, _| {
            let mut s = Supply::of([0; unit::CELLS]);
            fill(
                cx,
                0,
                ([None, None], None),
                ALL,
                &mut Budget::new(0),
                &mut s,
            )
            .unwrap();
            assert_eq!((s.coupled.len, s.coupled.free[0]), (1, ONE_C[0]));
        });
    }
}

/// Pips of `(type, n)` pairs (type 7 is generic).
fn pips(p: &[(usize, u8)]) -> Pips {
    let mut out = [0u8; 8];
    for &(t, n) in p {
        out[t] = n;
    }
    out
}

/// CR 601.2g, 605.3a (#3820): a filter-land-shaped source beside a `{T}: Add
/// {G}` source pays `{W}{W}` (the `{G}` into its cost), or its `{C}` and the
/// `{G}`, never both of its own choices at once.
#[test]
fn filter_land_shaped_source_beside_another_pays_either_choice() {
    for card in [FILTER_FREE_FIRST, FILTER_COUPLED_FIRST] {
        for flex_mana in [false, true] {
            with_sources(&[BASIC_G, card], flex_mana, |cx, _, _| {
                let mut s = Supply::of([0; unit::CELLS]);
                try_potential_into_without(cx, 0, ([None, None], None), &mut s).unwrap();
                assert_eq!(s.units(), 2, "card {card} flex={flex_mana}");
                for ok in [&[(0, 2)][..], &[(7, 1), (4, 1)], &[(7, 2)], &[(0, 1)]] {
                    assert!(
                        mana::pays(&s, &pips(ok), 0),
                        "card {card} flex={flex_mana}: pays {ok:?}"
                    );
                }
                for no in [
                    &[(4, 1), (0, 1)][..],
                    &[(0, 2), (4, 1)],
                    &[(7, 3)],
                    &[(5, 1), (0, 1)],
                ] {
                    assert!(
                        !mana::pays(&s, &pips(no), 0),
                        "card {card} flex={flex_mana}: not {no:?}"
                    );
                }
            });
        }
    }
}

/// A board of one-ability cost-free sources keeps the cells-only walk: no
/// coupled note and one ability read per source.
#[test]
fn one_ability_sources_stay_cells_only() {
    with_sources(&[BASIC_G, BASIC_G], false, |cx, book, _| {
        let mut cells = [0u32; unit::CELLS];
        assert!(potential_cells_only(cx, 0, &mut cells, None).unwrap());
        assert_eq!(Supply::of(cells).units(), 2);
        assert!(book.reads() <= 2, "{} reads", book.reads());
    });
}

/// Exactness: a source whose only mana ability is coupled (or whose cost-free
/// mana ability is not ready) must set `coupled_seen` true across every walk
/// and `coupled::fill` must push it.
#[test]
fn coupled_only_and_unready_free_sources_note_coupled_and_fill() {
    for card in [COUPLED_ONLY, UNREADY_FREE_AND_COUPLED] {
        // 1. `scan_source`: sets `coupled_seen` true.
        with_source(card, true, |cx, _, slot| {
            let prev = begin(cx);
            let mut budget = Budget::new(0);
            let scanned = scan_source(cx, 0, slot, None, None, &mut budget).unwrap().0;
            assert!(scanned.is_none(), "card {card}: no ready free ability");
            assert!(
                end(cx, prev) != [0; 2],
                "card {card}: scan_source must set coupled_seen true"
            );
        });

        // 2. `potential_cells_only`: returns false so the caller runs the full walk.
        with_source(card, false, |cx, _, _| {
            let mut cells = [0u32; unit::CELLS];
            let ok = potential_cells_only(cx, 0, &mut cells, None).unwrap();
            assert!(
                !ok,
                "card {card}: potential_cells_only must hand off to full walk"
            );
        });

        // 3. `try_potential_into_without` (non-flex and flex): fills `s.coupled`.
        for flex_mana in [false, true] {
            with_source(card, flex_mana, |cx, _, _| {
                let mut s = Supply::of([0; unit::CELLS]);
                try_potential_into_without(cx, 0, ([None, None], None), &mut s).unwrap();
                assert_eq!(
                    s.coupled.len, 1,
                    "card {card} flex={flex_mana}: try_potential_into_without must push coupled source"
                );
            });
        }

        // 4. `SlotPot::build` (non-flex and flex): fills `pot.full.coupled`.
        for flex_mana in [false, true] {
            with_source(card, flex_mana, |cx, _, _| {
                let mut pot = SlotPot::empty();
                pot.build(cx, 0, &Bar::NONE).unwrap();
                assert_eq!(
                    pot.full.coupled.len, 1,
                    "card {card} flex={flex_mana}: SlotPot::build must push coupled source"
                );
            });
        }

        // 5. Direct `coupled::fill` pushes the coupled source.
        with_source(card, false, |cx, _, _| {
            let mut s = Supply::of([0; unit::CELLS]);
            fill(
                cx,
                0,
                ([None, None], None),
                ALL,
                &mut Budget::new(0),
                &mut s,
            )
            .unwrap();
            assert_eq!(s.coupled.len, 1);
        });
    }
}

#[test]
fn paid_repeatable_legged_and_counter_filters() {
    use gx_state::event::EventKind as K;
    use gx_state::zone::status::{SICK, TAPPED};
    let ps = |s: &str| {
        s.bytes().fold([0u8; 8], |mut p, b| {
            let i = b"WUBRGC".iter().position(|&x| x == b).unwrap_or(GENERIC);
            p[i] += if b.is_ascii_digit() { b - b'0' } else { 1 };
            p
        })
    };
    let cases: &[(&[u16], u16, u8, &str, &str)] = &[
        (&[7, 7, 9], 0, 0, "G", "1G"),
        (&[8, 8, 10], SICK | TAPPED, 0, "BB", "BBB"),
        (&[6, 6, 11], SICK, 0, "WU", "WUB"),
        (&[7, 7, 12], 0, 0, "1B", "BU"),
        (&[7, 7, 13], TAPPED, 0, "1U", "UB"),
        (&[7, 8, 14], 0, 0, "2RR", "3RR"),
        (&[8, 15], 0, 0, "U", "1U"),
        (&[16], 0, 2, "WU", "WUB"),
        (&[17], 0, 1, "G", "GC"),
        (&[7, 7, 7, 18], 0, 2, "1WU", "WUB"),
        (&[7, 19, 10], 0, 0, "BB", "BBB"),
        (&[7, 10, 19], 0, 0, "BB", "BBB"),
        (&[7, 7, 20], 0, 0, "1BB", "1BU"),
        (&[7, 7, 20], 0, 0, "1RR", "WU"),
        (&[7, 7, 20], 0, 0, "1GG", "BBB"),
        (&[7, 7, 20], 0, 0, "BB", "RRR"),
    ];
    for &(cards, st, ctrs, ok, no) in cases {
        for flex in [false, true] {
            with_sources(cards, flex, |cx, _, last| {
                cx.g.slots[usize::from(last)].status |= st;
                let mut s = Supply::of([0; unit::CELLS]);
                if ctrs > 0 {
                    try_potential_into_without(cx, 0, ([None, None], None), &mut s).unwrap();
                    assert!(!mana::pays(&s, &ps(ok), 0));
                    let b = cx.batch().unwrap();
                    let a = (u32::from(cx.g.slots[usize::from(last)].incarnation) << 16)
                        | u32::from(last);
                    let c = 9 | (u32::from(ctrs) << 8);
                    cx.emit_with(&Event::new(K::AddCounters, b).with_a(a).with_c(c), &[])
                        .unwrap();
                    s = Supply::of([0; unit::CELLS]);
                }
                try_potential_into_without(cx, 0, ([None, None], None), &mut s).unwrap();
                assert!(mana::pays(&s, &ps(ok), 0) && !mana::pays(&s, &ps(no), 0));
            });
        }
    }
}

/// CR 605.1a: `fill` reads only the slots `note` was called for, and finds a
/// coupled source at the lowest or the highest of them, and one whose cost-free
/// ability is ready too (its `{C}` is forfeited).
#[test]
fn fill_finds_a_coupled_source_at_either_end() {
    let boards: [(&[u16], u16); 4] = [
        (&[COUPLED_ONLY, BASIC_G, BASIC_G], 0),
        (&[BASIC_G, BASIC_G, COUPLED_ONLY], 2),
        (&[BASIC_G, FILTER_FREE_FIRST, BASIC_G], 1),
        (&[FILTER_COUPLED_FIRST, BASIC_G, COUPLED_ONLY], 0),
    ];
    for (cards, at) in boards {
        for flex_mana in [false, true] {
            with_sources(cards, flex_mana, |cx, book, last| {
                let first = last + 1 - cards.len() as u16;
                // The whole walk notes the slots and fills from their range.
                let mut s = Supply::of([0; unit::CELLS]);
                try_potential_into_without(cx, 0, ([None, None], None), &mut s).unwrap();
                let want = cards.iter().filter(|&&c| c != BASIC_G).count();
                assert_eq!(s.coupled.len as usize, want, "{cards:?} flex={flex_mana}");
                // `fill` over the one slot finds it, and reads less than all.
                let slot = first + at;
                let mut one = Supply::of([0; unit::CELLS]);
                book.reset_reads();
                let range = [!slot, slot + 1];
                fill(
                    cx,
                    0,
                    ([None, None], None),
                    range,
                    &mut Budget::new(0),
                    &mut one,
                )
                .unwrap();
                let narrow = book.reads();
                assert_eq!(one.coupled.len, 1, "{cards:?} slot {slot}");
                if cards[usize::from(at)] == FILTER_FREE_FIRST {
                    assert_eq!(one.coupled.free[0], ONE_C[0], "its ready free word");
                }
                book.reset_reads();
                let mut again = Supply::of([0; unit::CELLS]);
                fill(
                    cx,
                    0,
                    ([None, None], None),
                    ALL,
                    &mut Budget::new(0),
                    &mut again,
                )
                .unwrap();
                assert!(
                    narrow < book.reads(),
                    "narrow {narrow} wide {}",
                    book.reads()
                );
            });
        }
    }
}

/// CR 601.2g, 601.2h, 118.3 (#6401): a leg that sacrifices the only other
/// permanent, a filter-land-shaped source, makes `{R}{R}` that pays anything
/// but that source's own `{1}, {T}` ability: once sacrificed it cannot tap. So
/// `{W}` (its `{1}` from its own `{C}` or that `{R}`) is not paid, `{R}{R}{C}`
/// is. Beside a `{T}: Add {G}` source the leg takes that one instead, and the
/// `{G}` pays the filter: `{W}{W}{R}{R}`.
#[test]
fn a_sacrifice_leg_pays_none_of_the_tap_filter_of_the_source_it_takes() {
    with_sources(&[FILTER_FREE_FIRST, SACKER], false, |cx, _, _| {
        let mut s = Supply::of([0; unit::CELLS]);
        try_potential_into_without(cx, 0, ([None, None], None), &mut s).unwrap();
        assert_eq!(s.coupled.len, 1);
        let back = crate::mana::coupled::RETURNED;
        assert_eq!(
            s.coupled.helper[0],
            TWO_R[0] | back,
            "{:x}",
            s.coupled.helper[0]
        );
        assert!(!mana::pays(&s, &pips(&[(0, 1)]), 0), "{{W}}");
        assert!(
            mana::pays(&s, &pips(&[(3, 2), (5, 1)]), 0),
            "{{R}}{{R}}{{C}}"
        );
    });
    with_sources(&[BASIC_G, FILTER_FREE_FIRST, SACKER], false, |cx, _, _| {
        let mut s = Supply::of([0; unit::CELLS]);
        try_potential_into_without(cx, 0, ([None, None], None), &mut s).unwrap();
        assert_eq!((s.coupled.len, s.coupled.helper[0]), (1, 0));
        assert!(
            mana::pays(&s, &pips(&[(0, 2), (3, 2)]), 0),
            "{{W}}{{W}}{{R}}{{R}}"
        );
        assert!(!mana::pays(&s, &pips(&[(0, 2), (3, 2), (5, 1)]), 0), "five");
    });
}
