//! Payments with mana abilities whose cost takes other objects, and the silent
//! choice of those objects (`canon.rs` grain rule 2; CR 601.2g, 602.2b, 605.1a).

use gx_compile::layout::types;
use gx_core::control::{DecisionKind, Outcome};
use gx_prog::casting::{self, Casting};
use gx_prog::filter::Filter;
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Ability, Leg, On, Spell, Timing, Trigger, leg, seat, this};
use gx_prog::spell_legs::MOVE_SELF_EXILE;
use gx_state::event::{EmitStore, mana as unit};
use gx_state::zone::status;
use gx_view::ce::part::{Face, Program, features::Features};

use super::super::tests::{put_counters, with_book_cast};

const SP_1: u16 = 2;
const SP_2: u16 = 3;
const SP_3: u16 = 4;
const SP_WR: u16 = 5;
const SP_3WU: u16 = 6;
const SP_UUR: u16 = 9;
/// `{1}{W}` with convoke.
const SP_HERD: u16 = 33;
const FILLER: u16 = 7;
/// Artifact: sacrifice an artifact: add `{C}{C}`.
const SMELTER: u16 = 10;
/// Artifact: sacrifice a creature: add `{W}`, or add `{U}`.
const PYRE: u16 = 11;
/// Artifact: `{T}`, tap an untapped creature you control: add `{G}`.
const HARNESS: u16 = 12;
/// Artifact creature: `{1}`: add `{W}`.
const MASCOT: u16 = 34;
/// Artifact creature with no ability.
const DRONE: u16 = 13;
/// Creature: `{T}`: add `{R}`.
const STOKER: u16 = 14;
/// Land: `{T}`: add `{C}`.
const WASTE: u16 = 15;
/// Land: `{1}`, `{T}`: add `{G}{G}`.
const SLUICE: u16 = 26;
/// Creature: `{T}`: add `{U}` that only activates abilities.
const SAGE: u16 = 28;
/// Land: `{1}`, `{T}`: add `{U}{R}`.
const CONFLUX: u16 = 29;
/// Artifact: `{2}`, sacrifice a creature: nothing.
const PIT: u16 = 16;
/// Land: `{T}`: add `{C}`; `{T}`, tap an untapped creature you control: add `{G}`.
const STABLE: u16 = 17;
/// Artifact creature: tap two untapped creatures you control: add `{C}`.
const TEAM: u16 = 18;
/// Creature: `{T}`: add two mana, each `{W}` or `{U}`.
const BRAID: u16 = 27;
/// Land: `{T}`: add `{C}{C}`.
const DEPTH: u16 = 19;
/// Artifact: whenever you tap a permanent for `{C}`, add `{C}`.
const ECHO: u16 = 20;
/// Artifact: `{T}`: add `{W}`; `{T}`, remove two counters from this: add `{C}{C}`.
const VIAL: u16 = 24;
/// Artifact: remove a counter from this: add `{C}{C}`.
const SHELL: u16 = 25;
/// Land: `{T}`: add `{C}` for each counter of that kind on this.
const HOARD: u16 = 32;
/// Land: `{T}`, forage: add `{G}{G}`; any artifact is a Food (CR 701.61a).
const GLEANER: u16 = 38;
/// Land: `{T}`, forage: add two mana, each `{W}` or `{U}`; any artifact is a Food.
const ORCHARD: u16 = 40;
/// Artifact: `{2}`, sacrifice this: nothing.
const MORSEL: u16 = 41;
/// Land: `{T}`: add `{G}{G}`, or with a counter of that kind on this `{G}{G}{G}` instead.
const CAVERN: u16 = 39;
/// Its routine, as `gx-compile` lays out a conditional amount.
const INSTEAD: &str = "COUNT_COUNTERS r0, ctx.self, #9\nJUMP_IF r0, #4\nADD_MANA ctx.controller, k0\nJUMP #5\nADD_MANA ctx.controller, k1\nRET";
/// The kind of those counters.
const CHARGE: u32 = 9;
/// Two picks between `k0` and `k1`, as `gx-compile` lays out a free pick for each mana.
const EACH: &str = "CHOOSE_VALUE r0, #258, ctx.controller\nEQ r1, r0, #0\nJUMP_IF_NOT r1, #5\nADD_MANA ctx.controller, k0\nJUMP #6\nADD_MANA ctx.controller, k1\nCHOOSE_VALUE r0, #258, ctx.controller\nEQ r1, r0, #0\nJUMP_IF_NOT r1, #11\nADD_MANA ctx.controller, k0\nJUMP #12\nADD_MANA ctx.controller, k1\nRET";
const ECHO_ROUTINE: u16 = 0x6100;
/// Artifact: sacrifice this: add `{C}`.
const FUSE: u16 = 30;
/// Land: `{T}`: add `{C}`; sacrifice this: add `{W}`.
const BOG: u16 = 37;
/// Artifact: `{T}`, exile this: add `{W}` (CR 605.1a).
const TORCH: u16 = 35;
/// Artifact: whenever you sacrifice an artifact, add `{C}` (CR 605.1b).
const LISTEN: u16 = 31;
const LISTEN_ROUTINE: u16 = 0x6101;
/// Artifact: whenever you tap a permanent for `{C}`, add `{W}` or `{U}` (CR 605.4a).
const MUSE: u16 = 36;
const MUSE_ROUTINE: u16 = 0x6102;
/// Artifact: `{2}`, tap creatures with total power 4 or more: nothing.
const WAGON: u16 = 21;
/// Creature of power 4.
const GIANT: u16 = 22;
/// Land: `{T}`: add `{R}`; and three times over `{T}`: add `{C}{C}`, as granted by three permanents.
const CHORUS: u16 = 42;
/// Creature of power 0.
const WALL: u16 = 23;

fn takes(kind: u8, types: u16) -> Leg {
    Leg {
        kind,
        n: 1,
        filter: of_type(types),
    }
}

/// Every object with one of `types`.
fn of_type(types: u16) -> Filter {
    let bits = (types as u128) << gx_prog::filter::sig::TYPES;
    let mut f = Filter::ANY;
    f.clauses[0].mask = bits;
    f.clauses[0].want = bits;
    f.n = 1;
    f.with_reads()
}
const fn made(t: u8, n: u8) -> [u32; 1] {
    [unit::word(unit::key(0, t, unit::GENERIC), n)]
}
const WU: [u32; 2] = [made(0, 1)[0], made(1, 1)[0]];
const W: [u32; 1] = made(0, 1);
const U: [u32; 1] = made(1, 1);
const R: [u32; 1] = made(3, 1);
const G: [u32; 1] = made(4, 1);
const GG: [u32; 1] = made(4, 2);
const GG_OR_GGG: [u32; 2] = [made(4, 2)[0], made(4, 3)[0]];
const UR: [u32; 2] = [made(1, 1)[0], made(3, 1)[0]];
const U_ABILITIES: [u32; 1] = [unit::word(unit::key(1, 1, unit::GENERIC), 1)];
const C: [u32; 1] = made(5, 1);
const CC: [u32; 1] = made(5, 2);

/// `{C}`, none of it, and the step of its count.
const PER_COUNTER: [u32; 2] = [made(5, 0)[0], 1 << 16];

struct Book {
    ret: [Op; 1],
    add: [Op; 2],
    each: [Op; 13],
    pick: [Op; 7],
    add_two: [Op; 3],
    per_counter: [Op; 5],
    sac_artifact: [Leg; 1],
    sac_self: [Leg; 1],
    exile_self: [Leg; 1],
    sac_creature: [Leg; 1],
    tap_creature: [Leg; 1],
    tap_two: [Leg; 1],
    tap_power: [Leg; 1],
    counters: [Leg; 2],
    forage: [Leg; 1],
    instead: [Op; 6],
}

impl Book {
    fn new() -> Self {
        let (mut ret, mut add, mut add_two) = ([Op::ZERO; 1], [Op::ZERO; 2], [Op::ZERO; 3]);
        let two = "ADD_MANA ctx.controller, k0\nADD_MANA ctx.controller, k1\nRET";
        assemble(two, &mut add_two).unwrap();
        assemble("RET", &mut ret).unwrap();
        assemble("ADD_MANA ctx.controller, k0\nRET", &mut add).unwrap();
        let mut per_counter = [Op::ZERO; 5];
        let count = "COUNT_COUNTERS r0, ctx.self, #9\nMUL r0, r0, k1\nADD r0, r0, k0\nADD_MANA ctx.controller, r0\nRET";
        assemble(count, &mut per_counter).unwrap();
        let mut each = [Op::ZERO; 13];
        assemble(EACH, &mut each).unwrap();
        let mut pick = [Op::ZERO; 7];
        assemble(
            &EACH
                .lines()
                .take(5)
                .chain(["ADD_MANA ctx.controller, k1", "RET"])
                .collect::<Vec<_>>()
                .join("\n"),
            &mut pick,
        )
        .unwrap();
        let mut instead = [Op::ZERO; 6];
        assemble(INSTEAD, &mut instead).unwrap();
        Self {
            instead,
            ret,
            add,
            each,
            pick,
            add_two,
            per_counter,
            sac_artifact: [takes(leg::SACRIFICE, types::ARTIFACT)],
            sac_self: [takes(leg::SACRIFICE_SELF, 0)],
            exile_self: [takes(MOVE_SELF_EXILE, 0)],
            sac_creature: [takes(leg::SACRIFICE, types::CREATURE)],
            tap_creature: [takes(leg::TAP_UNTAPPED, types::CREATURE)],
            tap_two: [Leg {
                n: 2,
                ..takes(leg::TAP_UNTAPPED, types::CREATURE)
            }],
            tap_power: [Leg {
                n: 4,
                ..takes(leg::TAP_POWER, types::CREATURE)
            }],
            counters: [1, 2].map(|n| Leg {
                n: n | (CHARGE as u16) << 8,
                ..takes(leg::REMOVE_COUNTERS_SELF, 0)
            }),
            forage: [Leg {
                n: 3,
                ..takes(gx_prog::spell_legs::FORAGE, types::ARTIFACT)
            }],
        }
    }
}

impl Program for Book {
    fn face(&self, c: u16, _: u8) -> Face {
        let types = match c {
            SP_1..=SP_3WU | SP_UUR | SP_HERD => types::INSTANT,
            SMELTER | FUSE | TORCH | LISTEN | PYRE | HARNESS | PIT | FILLER | ECHO | WAGON
            | VIAL | SHELL | MUSE | MORSEL => types::ARTIFACT,
            DRONE | TEAM | MASCOT => types::ARTIFACT | types::CREATURE,
            STOKER | GIANT | WALL | BRAID | SAGE => types::CREATURE,
            _ => types::LAND,
        };
        Face {
            types,
            power: match c {
                GIANT => 4,
                WALL => 0,
                _ => 1,
            },
            toughness: 1,
            name: u32::from(c),
            ..Face::default()
        }
    }
    fn features(&self) -> Features {
        Features {
            faces: true,
            triggers: true,
            ..Features::NONE
        }
    }
    fn has_casting(&self) -> bool {
        true
    }
    fn casting(&self, c: u16, _: u8) -> &[Casting] {
        const CONVOKE: &[Casting] = &[Casting {
            flags: casting::flag::TAP_PAY,
            pips: [1, 1, 1, 1, 1, 0, 0, 1],
            per_types: types::CREATURE,
            ..Casting::NONE
        }];
        if c == SP_HERD { CONVOKE } else { &[] }
    }
    fn has_restricted_mana(&self) -> bool {
        true
    }
    fn has_mana_trigger(&self) -> bool {
        true
    }
    fn trigger(&self, c: u16, _: u8, i: u8) -> Option<Trigger<'_>> {
        let on = match c {
            ECHO | MUSE => On::Tapped,
            LISTEN => On::Sacrifice,
            _ => return None,
        };
        (i == 0).then_some(Trigger {
            on,
            seat: seat::YOU,
            this: this::ANY | this::FOR_MANA,
            filter: if c == LISTEN {
                of_type(types::ARTIFACT)
            } else {
                Filter::ANY
            },
            effect: Spell {
                ops: if c == MUSE { &self.pick } else { &self.add },
                consts: if c == MUSE { &WU } else { &C },
                routine: match c {
                    LISTEN => LISTEN_ROUTINE,
                    MUSE => MUSE_ROUTINE,
                    _ => ECHO_ROUTINE,
                },
                ..Spell::EMPTY
            },
        })
    }
    fn trigger_by_routine(&self, r: u16) -> Option<Trigger<'_>> {
        match r {
            ECHO_ROUTINE => self.trigger(ECHO, 0, 0),
            LISTEN_ROUTINE => self.trigger(LISTEN, 0, 0),
            MUSE_ROUTINE => self.trigger(MUSE, 0, 0),
            _ => None,
        }
    }
    fn spell(&self, c: u16, _: u8) -> Option<Spell<'_>> {
        let cost = match c {
            SP_1 => [0, 0, 0, 0, 0, 0, 0, 1],
            SP_2 => [0, 0, 0, 0, 0, 0, 0, 2],
            SP_3 => [0, 0, 0, 0, 0, 0, 0, 3],
            SP_WR => [1, 0, 0, 1, 0, 0, 0, 0],
            SP_3WU => [1, 1, 0, 0, 0, 0, 0, 3],
            SP_UUR => [0, 2, 0, 1, 0, 0, 0, 0],
            SP_HERD => [1, 0, 0, 0, 0, 0, 0, 1],
            _ => return None,
        };
        Some(Spell {
            cost,
            timing: Timing::Instant,
            ops: &self.ret,
            routine: c,
            ..Spell::EMPTY
        })
    }
    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        self.spell(r, 0)
    }
    fn ability(&self, c: u16, _: u8, i: u8) -> Option<Ability<'_>> {
        let (tap, costs, consts): (bool, &[Leg], &[u32]) = match (c, i) {
            (SMELTER, 0) => (false, &self.sac_artifact, &CC),
            (FUSE, 0) => (false, &self.sac_self, &C),
            (BOG, 0) => (true, &[], &C),
            (BOG, 1) => (false, &self.sac_self, &W),
            (TORCH, 0) => (true, &self.exile_self, &W),
            (PYRE, 0) => (false, &self.sac_creature, &W),
            (PYRE, 1) => (false, &self.sac_creature, &U),
            (HARNESS, 0) | (STABLE, 1) => (true, &self.tap_creature, &G),
            (SLUICE, 0) => (true, &[], &GG),
            (BRAID, 0) => (true, &[], &WU),
            (CONFLUX, 0) => (true, &[], &UR),
            (STOKER | CHORUS, 0) => (true, &[], &R),
            (SAGE, 0) => (true, &[], &U_ABILITIES),
            (WASTE | STABLE, 0) => (true, &[], &C),
            (DEPTH, 0) | (CHORUS, 1..=3) => (true, &[], &CC),
            (MASCOT, 0) => (false, &[], &W),
            (TEAM, 0) => (false, &self.tap_two, &C),
            (VIAL, 0) => (true, &[], &W),
            (VIAL, 1) => (true, &self.counters[1..], &CC),
            (HOARD, 0) => (true, &[], &PER_COUNTER),
            (SHELL, 0) => (false, &self.counters[..1], &CC),
            (CAVERN, 0) => (true, &[], &GG_OR_GGG),
            (GLEANER, 0) => (true, &self.forage, &GG),
            (ORCHARD, 0) => (true, &self.forage, &WU),
            (MORSEL, 0) => (false, &self.sac_self, &[]),
            (PIT, 0) => (false, &self.sac_creature, &[]),
            (WAGON, 0) => (false, &self.tap_power, &[]),
            _ => return None,
        };
        let mana = !consts.is_empty();
        let ops: &[Op] = match c {
            BRAID | ORCHARD => &self.each,
            CONFLUX => &self.add_two,
            HOARD => &self.per_counter,
            CAVERN => &self.instead,
            _ if mana => &self.add,
            _ => &self.ret,
        };
        Some(Ability {
            cost: match c {
                SLUICE | CONFLUX | MASCOT => [0, 0, 0, 0, 0, 0, 0, 1],
                _ if mana => [0; 8],
                _ => [0, 0, 0, 0, 0, 0, 0, 2],
            },
            tap,
            mana,
            costs,
            effect: Spell {
                ops,
                consts,
                timing: Timing::Instant,
                routine: 0x6200 + 4 * c + u16::from(i),
                ..Spell::EMPTY
            },
            ..Ability::default()
        })
    }
    fn ability_by_routine(&self, r: u16) -> Option<Ability<'_>> {
        let k = r.checked_sub(0x6200)?;
        self.ability(k / 4, 0, (k % 4) as u8)
    }
}

/// What a payment did: for each permanent of the board whether it was tapped
/// and whether it was given up, in the order the `G` records list them; and the
/// number of recorded decisions.
#[derive(Debug, PartialEq, Eq)]
struct Paid {
    tapped: Vec<usize>,
    given: Vec<usize>,
    decisions: usize,
}

/// Pays for `sp`, or for the first ability on offer, from `board` (its
/// permanents in ascending ref order). The game must not stop or fall back.
fn pay(sp: u16, board: &[u16], activate: bool) -> Paid {
    pay_with(sp, board, activate, 0)
}

/// [`pay`], with `n` counters on the first permanent.
fn pay_with(sp: u16, board: &[u16], activate: bool, n: u32) -> Paid {
    let placed: Vec<(u32, u16)> = (300..).zip(board.iter().copied()).collect();
    with_book_cast(
        &Book::new(),
        sp,
        &placed,
        (activate, true),
        |s, _, b| {
            if n > 0 {
                put_counters(s, b.slots[0], CHARGE, n);
            }
        },
        |s, mut o, b| {
            assert!(b.refs.is_sorted());
            let from = s.out.trace.len();
            let mut steps = 0;
            while let Outcome::Decision(d) = o {
                if s.stopped || d.kind == DecisionKind::Priority {
                    break;
                }
                steps += 1;
                assert!(steps < 100, "no end: {d:?} {}", &s.out.trace[from..]);
                o = s.handle_decision(d).expect("pay");
            }
            let trace = &s.out.trace[from..];
            assert!(!trace.lines().any(|l| l.starts_with('X')), "{trace}");
            let at = |r: &str| {
                let r = r.parse::<u16>().unwrap();
                b.refs.iter().position(|&x| x == r).unwrap()
            };
            let given = |l: &str| {
                l.starts_with('G')
                    .then(|| at(l.rsplit('\t').next().unwrap()))
            };
            let (given, decisions) = (
                trace.lines().filter_map(given).collect(),
                trace.lines().filter(|l| l.starts_with('D')).count(),
            );
            let slots = EmitStore::regions(s.g).slots;
            let tapped = |i: &usize| slots[usize::from(b.slots[*i])].status & status::TAPPED != 0;
            Paid {
                tapped: (0..board.len()).filter(tapped).collect(),
                given,
                decisions,
            }
        },
    )
}

fn paid(tapped: &[usize], given: &[usize], decisions: usize) -> Paid {
    Paid {
        tapped: tapped.to_vec(),
        given: given.to_vec(),
        decisions,
    }
}

/// A source that must be activated again is not what its own cost takes, though
/// it has the lowest ref; at its last activation it may be.
#[test]
fn a_source_still_needed_is_not_given_up() {
    assert_eq!(pay(SP_3, &[SMELTER, DRONE], false), paid(&[], &[1, 0], 0));
    assert_eq!(
        pay(SP_3, &[SMELTER, DRONE, DRONE], false),
        paid(&[], &[1, 0], 0)
    );
    assert_eq!(pay(SP_2, &[DRONE, SMELTER], false), paid(&[], &[0], 0));
}

/// `{3}{W}{U}` from one source, five times: the two colours and the three generic, not cut short.
#[test]
fn one_source_pays_every_part_of_a_cost() {
    let mut board = [DRONE; 7];
    board[0] = PYRE;
    board[1] = PYRE;
    assert_eq!(pay(SP_3WU, &board, false), paid(&[], &[2, 3, 4, 5, 6], 0));
}

/// `{W}{R}`: the creature that makes the `{R}` has the lower ref, but is still
/// to be tapped when the other ability sacrifices a creature.
#[test]
fn another_planned_source_is_not_given_up() {
    assert_eq!(
        pay(SP_WR, &[PYRE, STOKER, DRONE], false),
        paid(&[1], &[2], 0)
    );
    // Tapped first, it is a source already used: the lowest ref that fits.
    assert_eq!(pay(SP_WR, &[STOKER, PYRE, DRONE], false).given, [0]);
}

/// A source of two mana, or three under a condition: it counts for what it adds now (CR 605.3b).
#[test]
fn a_source_with_another_amount_instead_counts_what_it_adds_now() {
    let board = [CAVERN, WASTE, WASTE];
    assert_eq!(pay(SP_3, &board, false), paid(&[0, 1], &[], 0));
    assert_eq!(pay_with(SP_3, &board, false, 1), paid(&[0], &[], 0));
}

/// More sources than a plan holds: the lowest refs of those that are alike pay (grain rule 2), beside the one that is not.
#[test]
fn sources_past_the_most_a_plan_holds_are_spare() {
    let mut board = [WASTE; 30];
    assert_eq!(pay(SP_3, &board, false), paid(&[0, 1, 2], &[], 0));
    board[29] = DEPTH;
    assert_eq!(pay(SP_3, &board, false), paid(&[0, 29], &[], 0));
}

/// `{T}`, forage: one source of two mana, a smaller set than two lands. One Food pays it, the lowest ref (CR 701.61a).
#[test]
fn a_source_pays_by_foraging() {
    let board = [GLEANER, WASTE, FILLER, WASTE, FILLER];
    assert_eq!(pay(SP_2, &board, false), paid(&[0], &[2], 0));
}

/// The same where the two mana are of any combination: what is given is picked by the rule before the types are, though
/// there are as many Foods as types, and neither is a decision (CR 602.2b, 605.3b, 701.61a).
#[test]
fn a_source_of_any_combination_pays_by_foraging() {
    for foods in 1..=3 {
        let board = [&[ORCHARD, WASTE, WASTE, WASTE][..], &[FILLER; 3][..foods]].concat();
        let want = paid(&[0, 1, 2, 3], &[4], 0);
        assert_eq!(pay(SP_3WU, &board, false), want, "{foods} Foods");
    }
}

/// A Food whose own ability is paid for is not foraged for that payment: its cost needs it (CR 602.2b, 701.21a). Two
/// lands pay instead; with another Food that one is given.
#[test]
fn a_food_does_not_pay_for_its_own_ability() {
    for source in [GLEANER, ORCHARD] {
        let got = pay(FILLER, &[source, MORSEL, WASTE, WASTE], true);
        assert_eq!((got.tapped, got.given), (vec![2, 3], vec![]));
        let got = pay(FILLER, &[source, MORSEL, WASTE, WASTE, FILLER], true);
        assert_eq!((got.tapped, got.given), (vec![0], vec![4]));
    }
}

/// An ability that removes counters from its own source pays like any other: two mana from one source are a smaller set
/// than a land more, and it is activated again while counters last (grain rule 2; CR 118.3, 602.2b).
#[test]
fn a_source_pays_with_its_counters() {
    let vial = [VIAL, WASTE, WASTE, WASTE];
    assert_eq!(pay(SP_3, &vial, false), paid(&[0, 1, 2], &[], 0));
    assert_eq!(pay_with(SP_3, &vial, false, 2), paid(&[0, 1], &[], 0));
    assert_eq!(pay_with(SP_3, &vial, false, 1), paid(&[0, 1, 2], &[], 0));
    let shell = [SHELL, WASTE, WASTE, WASTE];
    assert_eq!(pay_with(SP_3, &shell, false, 1), paid(&[1], &[], 0));
    assert_eq!(pay_with(SP_3, &shell, false, 2), paid(&[], &[], 0));
}

/// "Add {C} for each counter on this": as many as it holds now, and no source with none (CR 122.1, 605.3b, 608.2h).
#[test]
fn a_source_pays_one_mana_for_each_of_its_counters() {
    let hoard = [HOARD, WASTE, WASTE];
    assert_eq!(pay_with(SP_1, &hoard, false, 1), paid(&[0], &[], 0));
    assert_eq!(pay_with(SP_2, &hoard, false, 2), paid(&[0], &[], 0));
    assert_eq!(pay_with(SP_2, &hoard, false, 0), paid(&[1, 2], &[], 0));
}

/// `{3}` with two lands that add `{C}` each and a permanent that adds one more for each tap: the two lands pay, counted
/// with what their taps add. Without that permanent nothing is offered (CR 605.4a).
#[test]
fn the_extra_mana_of_a_tap_pays_where_nothing_else_does() {
    assert_eq!(
        pay(SP_3, &[WASTE, WASTE, ECHO], false),
        paid(&[0, 1], &[], 0)
    );
}

/// `{2}` with a source that sacrifices itself for one mana and a permanent that adds one more whenever its controller
/// sacrifices an artifact: the source alone pays, counted with what its sacrifice adds (CR 605.1b, 605.4a). Without that
/// permanent no set pays.
#[test]
fn the_extra_mana_of_a_sacrifice_pays_where_nothing_else_does() {
    let paid_by = pay(SP_2, &[FUSE, LISTEN], false);
    assert_eq!(paid_by.given.len() + paid_by.tapped.len(), 0, "{paid_by:?}");
}

/// The types of a source that adds two mana in any combination are the plan's picks and no decision: one of each for
/// `{3}{W}{U}`, whatever else pays for a generic cost (grain rule 2; CR 106.1, 605.3b).
#[test]
fn the_plan_picks_each_unit_of_a_combination() {
    assert_eq!(
        pay(SP_3WU, &[BRAID, WASTE, WASTE, WASTE], false),
        paid(&[0, 1, 2, 3], &[], 0)
    );
    assert_eq!(pay(SP_2, &[BRAID], false), paid(&[0], &[], 0));
}

/// An ability that sacrifices another permanent pays only where no set without
/// one does; one that taps another is a source like any.
#[test]
fn a_sacrifice_pays_only_when_nothing_else_does() {
    let lands = [SMELTER, DRONE, WASTE, WASTE];
    assert_eq!(pay(SP_2, &lands, false), paid(&[2, 3], &[], 0));
    // Once it is needed it is one source however often it is activated: alone
    // it is a smaller set than with a land.
    assert_eq!(pay(SP_3, &lands, false), paid(&[], &[1, 0], 0));
    assert_eq!(
        pay(SP_1, &[HARNESS, DRONE, SMELTER], false),
        paid(&[0, 1], &[1], 0)
    );
}

/// Where one land has a free ability and one that taps a creature, a cost either pays is paid by the first printed:
/// no creature is tapped for it.
#[test]
fn a_free_ability_of_the_same_source_comes_first() {
    assert_eq!(pay(SP_1, &[STABLE, DRONE], false), paid(&[0], &[], 0));
    assert_eq!(
        pay(SP_2, &[STABLE, WASTE, DRONE], false),
        paid(&[0, 1], &[], 0)
    );
}

/// Only the mana ability's cost is chosen in silence: the ability paid for asks
/// for the creature it sacrifices as a decision.
#[test]
fn the_cost_of_what_is_paid_for_is_still_a_decision() {
    let got = pay(FILLER, &[SMELTER, PIT, DRONE, DRONE], true);
    assert_eq!((got.given.len(), got.decisions), (1, 1), "{got:?}");
}

/// A source that is activated more than once may pay another source's cost with one activation and the cost itself with
/// the next (grain rule 2; CR 601.2g, 605.1a).
#[test]
fn one_source_pays_a_sources_cost_and_the_rest() {
    assert_eq!(
        pay(SP_3, &[SLUICE, PYRE, DRONE, DRONE], false),
        paid(&[0], &[2, 3], 0)
    );
}

/// Mana that only activates abilities pays the cost of a source that costs mana, and no part of the spell (CR 106.6,
/// 605.1a): beside a land that makes any mana, that land is kept for the spell.
#[test]
fn mana_for_abilities_pays_a_sources_cost() {
    assert_eq!(pay(SP_2, &[SLUICE, SAGE], false), paid(&[0, 1], &[], 0));
    assert_eq!(
        pay(SP_3, &[SLUICE, WASTE, SAGE], false),
        paid(&[0, 1, 2], &[], 0)
    );
    // Either pays the cost: the set without a creature.
    assert_eq!(
        pay(SP_2, &[SAGE, SLUICE, WASTE], false),
        paid(&[1, 2], &[], 0)
    );
}

/// A creature whose mana ability costs `{1}` and no `{T}` makes the `{W}` and is tapped for convoke's generic mana (CR
/// 702.51a, 602.2b).
#[test]
fn a_creature_that_made_mana_untapped_still_convokes() {
    assert_eq!(pay(SP_HERD, &[WASTE, MASCOT], false).tapped, [0, 1]);
}

/// The second source's `{1}` takes the colour the spell can spare, whichever comes first in the pool (CR 601.2g,
/// 605.3a).
#[test]
fn a_sources_cost_spares_what_the_spell_needs() {
    assert_eq!(
        pay(SP_UUR, &[CONFLUX, CONFLUX, WASTE], false),
        paid(&[0, 1, 2], &[], 0)
    );
}

/// A creature tapped for its own mana is not there for a cost that taps two: the second activation is not planned,
/// though both could be paid before.
#[test]
fn a_permanent_is_not_planned_to_be_tapped_twice() {
    assert_eq!(
        pay(SP_3, &[TEAM, STOKER, STOKER, DRONE], false),
        paid(&[0, 1, 2, 3], &[0, 3], 0)
    );
    // With enough others, the smaller set with both activations and one other source stands.
    assert_eq!(
        pay(SP_3, &[TEAM, STOKER, STOKER, DRONE, DRONE], false),
        paid(&[0, 1, 2, 3, 4], &[2, 3, 0, 4], 0)
    );
}

/// Two sources that each sacrifice a creature do not count on the same one: `{3}` with two creatures is two sacrifices
/// and a land, not three sacrifices.
#[test]
fn a_permanent_is_not_planned_to_be_sacrificed_twice() {
    let board = [PYRE, PYRE, DRONE, DRONE, WASTE];
    assert_eq!(pay(SP_3, &board, false), paid(&[4], &[2, 3], 0));
}

/// `{3}`: the first land makes two, so one more mana is needed, and the lowest land that makes one is tapped, not the
/// one that makes two of the first plan.
#[test]
fn more_mana_than_planned_plans_the_rest_again() {
    let board = [WASTE, WASTE, DEPTH];
    assert_eq!(pay(SP_3, &board, false), paid(&[0, 2], &[], 0));
    let echo = [WASTE, WASTE, DEPTH, ECHO];
    assert_eq!(pay(SP_3, &echo, false), paid(&[0, 1], &[], 0));
}

/// A cost paid with power lists no creature that does not help, and asks nothing while each one that does is needed
/// (grain rule 3; CR 702.122a).
#[test]
fn a_power_cost_asks_only_among_creatures_that_help() {
    let alone = pay(FILLER, &[WAGON, WASTE, WASTE, WALL, GIANT], true);
    assert_eq!(alone, paid(&[1, 2, 4], &[], 0));
    let choice = pay(FILLER, &[WAGON, WASTE, WASTE, WALL, DRONE, GIANT], true);
    assert!(
        choice.decisions > 0 && !choice.tapped.contains(&3),
        "{choice:?}"
    );
}

/// A source whose cost taps it and exiles it is a candidate like one that sacrifices itself (CR 605.1a, 601.2g): `{W}{R}`
/// from a creature and the artifact that is exiled for its mana (a permanent that left is no longer tapped).
#[test]
fn a_source_that_exiles_itself_pays() {
    assert_eq!(pay(SP_WR, &[TORCH, STOKER], false), paid(&[1], &[], 0));
}

/// A creature tapped for mana is then sacrificed to another source in the same payment (CR 118.3, 601.2h, 605.1a):
/// `{W}{R}` from the creature's `{R}` and the `{W}` its sacrifice makes.
#[test]
fn a_creature_tapped_for_mana_is_then_sacrificed() {
    assert_eq!(pay(SP_WR, &[PYRE, STOKER], false), paid(&[], &[1], 0));
}

/// A land tapped for mana can then be sacrificed for more (CR 601.2g, 605.1a), but only where no set that uses each
/// land one way pays (`canon.rs`, grain rule 2): not at all with three lands, one of the two sacrificed with two. A land that is gone is not in the list of the tapped ones.
#[test]
fn a_land_is_tapped_and_then_sacrificed_only_where_nothing_else_pays() {
    let three = [BOG, BOG, WASTE];
    assert_eq!(pay(SP_3, &three, false), paid(&[0, 1, 2], &[], 0));
    assert_eq!(pay(SP_3, &[BOG, WASTE], false), paid(&[1], &[], 0));
    assert_eq!(pay(SP_3, &[BOG, BOG], false), paid(&[0], &[], 0));
}

/// `{1}{W}` from two lands that make the `{W}` only when sacrificed: one is, and the other is tapped for `{1}` (`canon.rs`,
/// grain rule 2: the ability that sacrifices nothing comes first; CR 601.2g).
#[test]
fn a_land_is_not_sacrificed_for_mana_a_tap_gives() {
    assert_eq!(pay(SP_HERD, &[BOG, BOG], false), paid(&[0], &[], 0));
}

/// The colour a triggered mana ability asks while a cast is paid carries the
/// cast's purpose, never its own source's (grain rule 10; CR 605.4a, 601.2g).
#[test]
fn a_triggered_mana_colour_in_a_payment_carries_the_casts_purpose() {
    let placed: Vec<(u32, u16)> = (300..).zip([WASTE, MUSE]).collect();
    let rows = with_book_cast(
        &Book::new(),
        SP_1,
        &placed,
        (false, true),
        |_, _, _| {},
        |s, mut o, _| {
            while let Outcome::Decision(d) = o {
                if s.stopped || d.kind == DecisionKind::Priority {
                    break;
                }
                o = s.handle_decision(d).expect("pay");
            }
            s.out
                .trace
                .lines()
                .filter(|l| l.starts_with('D'))
                .map(str::to_owned)
                .collect::<Vec<_>>()
        },
    );
    let colour = rows
        .iter()
        .find(|l| l.split('\t').nth(4) == Some("4"))
        .unwrap_or_else(|| panic!("{rows:?}"));
    assert!(
        colour.split('\t').nth(5).unwrap().starts_with('3'),
        "{colour}"
    );
}

/// CR 601.2g: the creature whose own mana may not pay for a spell is the one the source taps, and the other makes its
/// mana. The engine's count misses that and lists "abandon" too; the driver has a plan and pays.
#[test]
fn a_planned_payment_is_made_where_abandoning_is_listed() {
    assert_eq!(
        pay(SP_2, &[HARNESS, STOKER, SAGE], false),
        paid(&[0, 1, 2], &[2], 0)
    );
}

/// CR 605.3a: a source that makes only {C} is no help for a cost of two colours, and the lands pay it.
#[test]
fn a_source_that_pays_none_of_the_cost_is_left_out() {
    assert_eq!(
        pay_with(SP_WR, &[SHELL, VIAL, STOKER], false, 3),
        paid(&[1, 2], &[], 0)
    );
}

/// CR 601.2g: a source that costs mana is found among more permanents than a small table holds.
#[test]
fn a_source_that_costs_mana_is_found_on_a_large_board() {
    let mut board = [FILLER; 140];
    for at in [0, 138] {
        board[at..at + 2].copy_from_slice(&[WASTE, SLUICE]);
        assert_eq!(pay(SP_2, &board, false).tapped, [at, at + 1]);
        board = [FILLER; 140];
    }
}

/// CR 605.3a: abilities of one source that add the same mana are one choice, however many permanents grant them.
#[test]
fn equal_abilities_of_one_source_are_one_choice() {
    assert_eq!(pay(SP_3, &[CHORUS; 6], false), paid(&[0, 1], &[], 0));
}
