//! Zero-allocation regression tests for unbranched rider-bearing and
//! board-counted dynamic `ADD_MANA` planning (CR 601.2g, 605.3a; part of #3776).

use gx_prog::casting::{self, Casting};
use gx_prog::filter::{self as pf, Clause, Filter};
use gx_prog::op::assemble;

use super::*;

const S_SPELL_2W: u16 = 1;
const S_SPELL_W: u16 = 2;
const S_SPELL_G: u16 = 3;
const S_SPELL_1G: u16 = 4;
const S_SPELL_UB: u16 = 5;
const S_SPELL_1: u16 = 6;
// 7 is CARD_FILLER in super.
/// Choose one of two modes; its cost is one `{W/U}`.
const S_SPELL_MODAL: u16 = 8;

const S_LAND_W: u16 = 10;
const S_LAND_G: u16 = 11;
const S_CREATURE: u16 = 12;
const S_RIDER_CC: u16 = 20;
const S_RIDER_FLEX: u16 = 21;
const S_RIDER_UB: u16 = 22;
const S_COUNTED_G: u16 = 23;
const S_SAC_NOTAP: u16 = 24;
/// Creature of power 2: `{T}`: add `{G}` for each of its power.
const S_POWER_G: u16 = 25;
/// The same with power 3.
const S_POWER_3G: u16 = 28;
/// An instant costing `{1}{G}` and tapping two untapped permanents, chosen after the mana is paid.
const S_SPELL_TAP_1G: u16 = 29;
/// A land whose `{T}` ability costs `{1}` and adds `{R}` (CR 605.1a).
const S_FILTER_R: u16 = 26;
/// An instant costing `{1}{R}{R}`.
const S_SPELL_1RR: u16 = 27;
/// `{W}`, tap two untapped permanents: nothing.
const S_SPELL_TAP: u16 = 9;
const TAPS_TWO: [Casting; 1] = [Casting {
    flags: casting::flag::ADDITIONAL,
    alt: Leg {
        kind: leg::TAP_UNTAPPED,
        n: 2,
        filter: Filter::ANY,
    },
    ..Casting::NONE
}];

const W_1: u32 = unit::word(unit::key(0, 0, unit::GENERIC), 1);
const B_1: u32 = unit::word(unit::key(0, 2, unit::GENERIC), 1);
const C_1: u32 = unit::word(unit::key(0, 5, unit::GENERIC), 1);
const C_2: u32 = unit::word(unit::key(0, 5, unit::GENERIC), 2);

fn asm(text: &str) -> Vec<Op> {
    let mut ops = vec![Op::ZERO; 16];
    let n = assemble(text, &mut ops).expect("assemble");
    ops.truncate(n);
    ops
}

fn creature_filter() -> Vec<u32> {
    let mask = (u128::from(types::CREATURE) << pf::sig::TYPES)
        | (1u128 << (pf::sig::ZONE + 2))
        | (1u128 << (pf::sig::STATUS + pf::status::PERMANENT));
    let mut f = Filter::ANY;
    f.clauses[0] = Clause {
        mask,
        want: mask,
        patch: pf::patch::CTRL_EQ,
    };
    f.n = 1;
    let mut words = vec![0u32; f.words()];
    let n = f.encode(&mut words);
    words.truncate(n);
    words
}

fn mana_ab<'a>(
    ops: &'a [Op],
    consts: &'a [u32],
    costs: &'a [Leg],
    tap: bool,
    r: u16,
) -> Ability<'a> {
    Ability {
        tap,
        mana: true,
        costs,
        effect: Spell {
            ops,
            consts,
            routine: r,
            ..Spell::EMPTY
        },
        ..Ability::default()
    }
}

struct YieldBook {
    ret_ops: Vec<Op>,
    add_ops: Vec<Op>,
    dmg_ops: Vec<Op>,
    life_ops: Vec<Op>,
    two_life_ops: Vec<Op>,
    counted_ops: Vec<Op>,
    power_ops: Vec<Op>,
    counted_consts: Vec<u32>,
}

impl YieldBook {
    fn new() -> Self {
        let mut counted_consts = vec![u32::from(unit::key(0, 4, unit::GENERIC)), 1u32 << 16];
        counted_consts.extend(creature_filter());
        Self {
            ret_ops: asm("RET"),
            add_ops: asm("ADD_MANA ctx.controller, k0\nRET"),
            dmg_ops: asm(
                "ADD_MANA ctx.controller, k0\nDEAL_DAMAGE ctx.self, ctx.controller, #1\nRET",
            ),
            life_ops: asm("ADD_MANA ctx.controller, k0\nLOSE_LIFE ctx.controller, #1\nRET"),
            two_life_ops: asm(
                "ADD_MANA ctx.controller, k0\nADD_MANA ctx.controller, k1\nLOSE_LIFE ctx.controller, #1\nRET",
            ),
            counted_ops: asm(
                "COUNT r0, #2\nMUL r1, r0, #1\nMIN r1, r1, #255\nMUL r1, r1, k1\nADD r1, r1, k0\nADD_MANA ctx.controller, r1\nRET",
            ),
            power_ops: asm(&format!(
                "GET r0, ctx.self, #{}\nMUL r1, r0, k1\nADD r1, r1, k0\nADD_MANA ctx.controller, r1\nRET",
                pf::prop::POWER
            )),
            counted_consts,
        }
    }
}

impl Program for YieldBook {
    fn face(&self, card: u16, _face: u8) -> Face {
        let (types, pt) = match card {
            S_SPELL_2W..=S_SPELL_1 | S_SPELL_1RR | S_SPELL_MODAL | S_SPELL_TAP | S_SPELL_TAP_1G => {
                (types::INSTANT, 0)
            }
            S_POWER_G => (types::CREATURE, 2),
            S_POWER_3G => (types::CREATURE, 3),
            S_CREATURE | S_SAC_NOTAP => (types::CREATURE, 1),
            S_LAND_W | S_LAND_G | S_FILTER_R | S_RIDER_CC | S_RIDER_FLEX | S_RIDER_UB
            | S_COUNTED_G => (types::LAND, 0),
            _ => (types::ARTIFACT, 0),
        };
        Face {
            types,
            power: pt,
            toughness: pt,
            name: u32::from(card),
            ..Face::default()
        }
    }

    fn spell(&self, card: u16, _face: u8) -> Option<Spell<'_>> {
        let cost = match card {
            S_SPELL_2W => [1, 0, 0, 0, 0, 0, 0, 2],
            S_SPELL_W | S_SPELL_TAP => [1, 0, 0, 0, 0, 0, 0, 0],
            S_SPELL_G => [0, 0, 0, 0, 1, 0, 0, 0],
            S_SPELL_1G | S_SPELL_TAP_1G => [0, 0, 0, 0, 1, 0, 0, 1],
            S_SPELL_UB => [0, 1, 1, 0, 0, 0, 0, 0],
            S_SPELL_1 => [0, 0, 0, 0, 0, 0, 0, 1],
            S_SPELL_1RR => [0, 0, 0, 2, 0, 0, 0, 1],
            S_SPELL_MODAL => [0; 8],
            _ => return None,
        };
        Some(Spell {
            cost,
            timing: Timing::Instant,
            ops: &self.ret_ops,
            routine: card,
            modes: if card == S_SPELL_MODAL { 2 } else { 0 },
            ..Spell::EMPTY
        })
    }

    fn has_casting(&self) -> bool {
        true
    }

    fn casting(&self, card: u16, _face: u8) -> &[Casting] {
        if matches!(card, S_SPELL_TAP | S_SPELL_TAP_1G) {
            &TAPS_TWO
        } else {
            &[]
        }
    }

    fn has_flex_pips(&self) -> bool {
        true
    }

    fn flex_pips(&self, card: u16, _face: u8) -> &[FlexPip] {
        if card == S_SPELL_MODAL {
            const { &[FlexPip::hybrid(0, 1)] }
        } else {
            &[]
        }
    }

    fn spell_by_routine(&self, routine: u16) -> Option<Spell<'_>> {
        self.spell(routine, 0)
    }

    fn ability(&self, card: u16, _face: u8, i: u8) -> Option<Ability<'_>> {
        let r = 0x5000 + 4 * card + u16::from(i);
        Some(match (card, i) {
            (S_LAND_W, 0) => mana_ab(&self.add_ops, &[W_1], &[], true, r),
            (S_FILTER_R, 0) => Ability {
                cost: [0, 0, 0, 0, 0, 0, 0, 1],
                ..mana_ab(&self.add_ops, &[RED_1], &[], true, r)
            },
            (S_LAND_G, 0) => mana_ab(&self.add_ops, &[GREEN_1], &[], true, r),
            (S_RIDER_CC, 0) => mana_ab(&self.dmg_ops, &[C_2], &[], true, r),
            (S_RIDER_FLEX, 0) => mana_ab(&self.life_ops, &[W_1], &[], true, r),
            (S_RIDER_FLEX, 1) => mana_ab(&self.life_ops, &[BLUE_1], &[], true, r),
            (S_RIDER_UB, 0) => mana_ab(&self.two_life_ops, &[BLUE_1, B_1], &[], true, r),
            (S_COUNTED_G, 0) => mana_ab(&self.counted_ops, &self.counted_consts, &[], true, r),
            (S_POWER_G | S_POWER_3G, 0) => {
                mana_ab(&self.power_ops, &self.counted_consts, &[], true, r)
            }
            (S_SAC_NOTAP, 0) => mana_ab(&self.add_ops, &[C_1], &SAC_SELF, false, r),
            _ => return None,
        })
    }

    fn ability_by_routine(&self, routine: u16) -> Option<Ability<'_>> {
        let rel = routine.checked_sub(0x5000)?;
        self.ability(rel / 4, 0, (rel % 4) as u8)
    }

    fn features(&self) -> Features {
        Features {
            flex_mana: true,
            ..Features::NONE
        }
    }
}

fn run_yield(spell_card: u16, board: &[(u32, u16)]) -> EdgeRun {
    run_book(&YieldBook::new(), spell_card, board, (false, true, true))
}

fn assert_clean(res: &EdgeRun, want_tapped: &[bool]) {
    assert!(!res.stopped, "{}", res.trace);
    assert!(
        !res.trace.contains("mana plan fallback"),
        "expected clean plan without fallback:\n{}",
        res.trace
    );
    assert_eq!(res.allocs, 0, "planned window must allocate zero bytes");
    if !want_tapped.is_empty() {
        assert_eq!(res.tapped, want_tapped);
    }
}

#[test]
fn rider_damage_two_colourless_plans_without_fallback() {
    let res = run_yield(S_SPELL_2W, &[(300, S_RIDER_CC), (301, S_LAND_W)]);
    assert_clean(&res, &[true, true]);
}

#[test]
fn rider_lose_life_flex_source_plans_without_fallback() {
    let res = run_yield(S_SPELL_W, &[(300, S_RIDER_FLEX)]);
    assert_clean(&res, &[true]);
}

#[test]
fn rider_two_word_source_plans_without_fallback() {
    let res = run_yield(S_SPELL_UB, &[(300, S_RIDER_UB)]);
    assert_clean(&res, &[true]);
}

#[test]
fn counted_creature_mana_one_creature_pays_g_without_fallback() {
    let res = run_yield(S_SPELL_G, &[(300, S_COUNTED_G), (301, S_CREATURE)]);
    assert_clean(&res, &[true, false]);
}

#[test]
fn counted_creature_mana_two_creatures_pays_1g_alone_without_fallback() {
    let res = run_yield(
        S_SPELL_1G,
        &[(300, S_COUNTED_G), (301, S_CREATURE), (302, S_CREATURE)],
    );
    assert_clean(&res, &[true, false, false]);
}

#[test]
fn counted_creature_mana_zero_creatures_does_not_overcount() {
    let res = run_yield(S_SPELL_G, &[(300, S_COUNTED_G), (301, S_LAND_G)]);
    assert_clean(&res, &[false, true]);
}

#[test]
fn sacrifice_without_tap_plans_in_sacrifice_pass() {
    let res = run_yield(S_SPELL_1, &[(300, S_SAC_NOTAP)]);
    assert_clean(&res, &[]);
}

/// CR 601.2b: the mode is announced first and is a decision; which half of the hybrid symbol is paid follows from the
/// payment and is none.
#[test]
fn the_hybrid_cost_of_a_modal_spell_is_settled_after_its_mode() {
    let board = [(300, S_LAND_W)];
    let book = YieldBook::new();
    with_book_cast(
        &book,
        S_SPELL_MODAL,
        &board,
        (false, true),
        |_, _, _| {},
        |s, mut o, b| {
            let from = s.out.trace.len();
            while let Outcome::Decision(d) = o {
                if s.stopped || d.kind == DecisionKind::Priority {
                    break;
                }
                o = s.handle_decision(d).expect("announce and pay");
            }
            let trace = &s.out.trace[from..];
            assert!(!s.stopped, "{trace}");
            assert_eq!(
                trace.lines().filter(|l| l.starts_with('D')).count(),
                1,
                "{trace}"
            );
            let slot = EmitStore::regions(s.g).slots[usize::from(b.slots[0])];
            assert!(slot.status & status::TAPPED != 0);
        },
    );
}

/// CR 106.4, 605.3b: an amount the planner does not read off the ops is read off a copy of the game.
#[test]
fn an_amount_equal_to_its_power_plans_without_fallback() {
    // The copy pays the whole cost: with power 3 only the one mana left over is still in its pool.
    let boards: [&[(u32, u16)]; 2] = [&[(300, S_POWER_G), (301, S_LAND_W)], &[(300, S_POWER_3G)]];
    for (board, tapped) in boards.into_iter().zip([&[true, false][..], &[true]]) {
        let res = run_yield(S_SPELL_1G, board);
        assert!(
            !res.stopped && !res.trace.contains("mana plan fallback"),
            "{}",
            res.trace
        );
        assert_eq!(res.tapped, tapped);
    }
}

/// CR 601.2g before 601.2h: the land that pays the mana is no choice for the cost that taps two, and the two others are
/// then all there are. With one more there is a choice.
#[test]
fn a_tap_cost_leaves_out_what_the_mana_taps() {
    let picks = |card: u16, board: &[(u32, u16)]| {
        with_book_cast(
            &YieldBook::new(),
            card,
            board,
            (false, true),
            |_, _, _| {},
            |sess, mut o, b| {
                while let Outcome::Decision(dec) = o
                    && dec.kind != DecisionKind::Priority
                {
                    o = sess.handle_decision(dec).expect("handle decision");
                }
                let trace = &sess.out.trace;
                assert!(
                    !sess.stopped && !trace.contains("mana plan fallback"),
                    "{trace}"
                );
                let r = EmitStore::regions(sess.g);
                let tapped = |&&s: &&u16| r.slots[usize::from(s)].status & status::TAPPED != 0;
                let tapped = b.slots.iter().filter(tapped).count();
                let asked = |l: &&str| l.starts_with("D\t") && l.contains("\tb0");
                (sess.out.trace.lines().filter(asked).count(), tapped)
            },
        )
    };
    let lands = [300, 301, 302, 303].map(|at| (at, S_LAND_W));
    assert_eq!(picks(S_SPELL_TAP, &lands[..3]), (0, 3));
    assert_eq!(picks(S_SPELL_TAP, &lands), (2, 3));
    // A source read off a copy of the game pays all the mana there, and the copy stops at that choice, its mana spent.
    let mut board = lands.map(|(at, _)| (at, S_CREATURE));
    board[0].1 = S_POWER_3G;
    assert_eq!(picks(S_SPELL_TAP_1G, &board), (2, 3));
}

/// CR 601.2g, 605.1a: each filter's `{1}` is paid by its own plain land, so the unit
/// one filter makes is not spent on the other's cost. The search tried only the
/// pool's mana for the second cost and found no way to pay `{1}{R}{R}`.
#[test]
fn two_filters_each_paid_by_a_land_pay_two_red_without_fallback() {
    let board = [
        (300, S_FILTER_R),
        (301, S_FILTER_R),
        (302, S_LAND_W),
        (303, S_LAND_W),
        (304, S_LAND_W),
    ];
    let res = run_yield(S_SPELL_1RR, &board);
    assert!(!res.stopped, "{}", res.trace);
    assert!(
        !res.trace.contains("mana plan fallback"),
        "expected clean plan without fallback:\n{}",
        res.trace
    );
    assert_eq!(res.tapped, [true; 5], "{}", res.trace);
}
