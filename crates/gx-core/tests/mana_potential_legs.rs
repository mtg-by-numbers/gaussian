//! Tap-other and graveyard-exile mana abilities in mana potential (CR 605.1a,
//! 601.2g, 602.2b, 118.3, 118.10, 302.6, 406.2, 702.51a, 702.66a; #3783).
//! Invented cards only; zero allocations.

gx_alloc::install!();

use gx_compile::layout::types as ty;
use gx_core::control::{
    Ctx, DecisionKind, Env, Outcome, StoreRng, activate::operand, apply, game, step,
};
use gx_core::legal::{self, class, class_of, code};
use gx_prog::casting::{Casting, flag};
use gx_prog::filter::{self as pf, Filter};
use gx_prog::op::{assemble, d02_ir_program_filters::Op};
use gx_prog::spell::{Ability, GENERIC, Leg, Pips, Spell, leg, mana_bit};
use gx_prog::spell_legs;
use gx_state::event::{Event, mana};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_state::{journal::Undo, rng::Xoshiro256, scratch::n4::Scratch, store::n4};
use gx_view::ce::part::{Face, Program, features::Features};

const SICK: u16 = 0x8000;
const TAPPED: u16 = 0x4000;
const SPELL: u16 = 1;
const TAP_OTHER_ANY: u16 = 2; // "{T}, Tap an untapped permanent you control: Add any"
const TAP_TWO_ANY: u16 = 3; // Creature: "Tap two untapped creatures you control: Add any"
const EXILE_YARD_R: u16 = 4; // "{T}, Exile a card from your graveyard: Add {R}"
const EXILE_YARD_FREE: u16 = 5; // "Exile a card from your graveyard: Add {R}"
const FOREST: u16 = 6; // Land: "{T}: Add {G}"
const DORK: u16 = 7; // Creature: "{T}: Add {G}"
const BODY: u16 = 8; // Vanilla green creature
const ART_CREATURE: u16 = 9; // Vanilla artifact creature
const RELIC: u16 = 10; // Vanilla non-creature artifact
const ACT_TAP: u16 = 11; // Creature: "{1}, {T}: RET"
const ACT_TAP_LEG: u16 = 12; // Artifact: "{1}, Tap an untapped creature: RET"
const ACT_TAP_BOTH: u16 = 13; // Creature: "{1}, {T}, Tap an untapped creature: RET"
const SPAWN: u16 = 14; // Creature: "Sacrifice this: Add {G}"
const TAP_OTHER_R: u16 = 15; // "{T}, Tap an untapped permanent you control: Add {R}"
const DUAL_USE: u16 = 16; // Land: "{T}: Add {G}" and "{3}, {T}: RET"
const PLAIN: u8 = 0;
const DELVE: u8 = 1;
const CONVOKE: u8 = 2;
const COLS: [[u32; 1]; 5] = [
    [mana::word(mana::key(0, 0, mana::GENERIC), 1)],
    [mana::word(mana::key(0, 1, mana::GENERIC), 1)],
    [mana::word(mana::key(0, 2, mana::GENERIC), 1)],
    [mana::word(mana::key(0, 3, mana::GENERIC), 1)],
    [mana::word(mana::key(0, 4, mana::GENERIC), 1)],
];

const fn leg_of(kind: u8, n: u16, bits: u16) -> Leg {
    let mut f = Filter::ANY;
    if bits != 0 {
        let (m, c) = ((bits as u128) << pf::sig::TYPES, &mut f.clauses[0]);
        (c.mask, c.want, c.patch, f.n) = (m, m, pf::patch::NONE, 1);
    }
    Leg { kind, n, filter: f }
}
const LEGS: [Leg; 5] = [
    leg_of(leg::TAP_UNTAPPED, 1, 0),
    leg_of(leg::TAP_UNTAPPED, 2, ty::CREATURE),
    leg_of(spell_legs::EXILE_FROM_GRAVEYARD, 1, 0),
    leg_of(leg::TAP_UNTAPPED, 1, ty::CREATURE),
    leg_of(leg::SACRIFICE_SELF, 0, 0),
];
const CASTS: [Casting; 2] = [
    Casting { flags: flag::DELVE, pips: [0, 0, 0, 0, 0, 0, 0, 1], ..Casting::NONE },
    Casting {
        flags: flag::TAP_PAY,
        pips: [1, 1, 1, 1, 1, 0, 0, 1],
        per_types: ty::CREATURE,
        ..Casting::NONE
    },
];

struct Book([Op; 2], Pips, bool, u8);
impl Book {
    fn mana(&self, r: u16, tap: bool, col: usize, costs: &'static [Leg]) -> Option<Ability<'_>> {
        let mut a = Ability::default();
        (a.tap, a.mana, a.costs) = (tap, mana_bit(false, true, false, false), costs);
        (a.effect.ops, a.effect.consts, a.effect.routine) = (&self.0, COLS.get(col)?, r);
        Some(a)
    }
    fn act(&self, r: u16, tap: bool, costs: &'static [Leg], n: u8) -> Option<Ability<'_>> {
        let mut a = Ability::default();
        (a.tap, a.cost[GENERIC], a.costs, a.effect.ops, a.effect.routine) =
            (tap, n, costs, &self.0[1..], r);
        Some(a)
    }
}
impl Program for Book {
    fn face(&self, c: u16, _: u8) -> Face {
        let mut f = Face::default();
        f.types = match c {
            TAP_OTHER_ANY | TAP_OTHER_R | EXILE_YARD_R | EXILE_YARD_FREE | RELIC | ACT_TAP_LEG => ty::ARTIFACT,
            TAP_TWO_ANY | DORK | BODY | ACT_TAP | ACT_TAP_BOTH | SPAWN => ty::CREATURE,
            ART_CREATURE => ty::ARTIFACT | ty::CREATURE,
            FOREST | DUAL_USE => ty::LAND,
            _ => return f,
        };
        (f.colours, f.power, f.toughness, f.name) = (u8::from(c == BODY) << 4, 1, 1, u32::from(c));
        f
    }
    fn has_casting(&self) -> bool {
        self.3 != PLAIN
    }
    fn casting(&self, card: u16, _: u8) -> &[Casting] {
        if card != SPELL || self.3 == PLAIN {
            return &[];
        }
        let i = usize::from(self.3 - 1);
        &CASTS[i..=i]
    }
    fn spell(&self, c: u16, _: u8) -> Option<Spell<'_>> {
        let mut s = (c == SPELL).then_some(Spell::EMPTY)?;
        (s.cost, s.ops, s.regs, s.routine) = (self.1, &self.0[1..], 1, SPELL);
        Some(s)
    }
    fn ability(&self, card: u16, _: u8, i: u8) -> Option<Ability<'_>> {
        let (r, c) = (100 + 8 * card + u16::from(i), usize::from(i));
        match (card, i) {
            (TAP_OTHER_ANY, 0..=4) => self.mana(r, true, c, &LEGS[0..1]),
            (TAP_OTHER_R, 0) => self.mana(r, true, 3, &LEGS[0..1]),
            (TAP_TWO_ANY, 0..=4) => self.mana(r, false, c, &LEGS[1..2]),
            (EXILE_YARD_R, 0) => self.mana(r, true, 3, &LEGS[2..3]),
            (EXILE_YARD_FREE, 0) => self.mana(r, false, 3, &LEGS[2..3]),
            (FOREST | DORK, 0) => self.mana(r, true, 4, &[]),
            (ACT_TAP, 0) => self.act(r, true, &[], 1),
            (ACT_TAP_LEG, 0) => self.act(r, false, &LEGS[3..4], 1),
            (ACT_TAP_BOTH, 0) => self.act(r, true, &LEGS[3..4], 1),
            (DUAL_USE, 0) => self.act(r, true, &[], 3),
            (DUAL_USE, 1) => self.mana(r, true, 4, &[]),
            (SPAWN, 0) => self.mana(r, false, 4, &LEGS[4..5]),
            _ => None,
        }
    }
    fn features(&self) -> Features {
        Features { flex_mana: self.2, ..Features::NONE }
    }
}

type St = n4::Store;
const fn p(w: u8, u: u8, r: u8, g: u8, n: u8) -> Pips {
    [w, u, 0, r, g, 0, 0, n]
}

fn check(bf: &[u16], gy: usize, cost: Pips, (flex, mode, act): (bool, u8, bool)) -> bool {
    let (mut g, mut d) = (Box::new(St::EMPTY), Box::new(n4::Derived::ZERO));
    let (mut x, mut add) = (Box::new(Scratch::ZERO), [Op::ZERO; 2]);
    assemble("ADD_MANA ctx.controller, k0\nRET", &mut add).unwrap();
    let (book, decks) = (Book(add, cost, flex, mode), [&[SPELL; 20][..]; 4]);
    g.set_rng(&Xoshiro256::from_seed(7));
    let (mut src, mut log) = (StoreRng, ());
    let mut env = Env::new(&mut src, &book, &mut *x);
    {
        let mut cx = Ctx::<Undo, (), St, StoreRng>::new(&mut *g, &mut *d, &mut log, &mut env);
        let setup = game::Setup { decks: &decks, life: 20, format: 0 };
        game::start(&mut cx, &setup).unwrap();
    }
    let mut o = step::<Undo, (), St, StoreRng>(&mut g, &mut d, &mut (), &mut env).unwrap();
    let dec = loop {
        let Outcome::Decision(dec) = o else { panic!("{o:?}") };
        if dec.kind == DecisionKind::Priority {
            break dec;
        }
        o = apply::<Undo, (), St, StoreRng>(&mut g, &mut d, &mut (), &mut env, dec.tag, 0).unwrap();
    };
    let seat = dec.seat;
    {
        let mut cx = Ctx::<Undo, (), St, StoreRng>::new(&mut *g, &mut *d, &mut log, &mut env);
        let bf_z = pack_dest(zone::battlefield(4), Pos::Bottom);
        let gy_z = pack_dest(zone::graveyard(usize::from(seat)), Pos::Top);
        for (k, &raw) in bf.iter().enumerate() {
            let b = cx.batch().unwrap();
            let ev = Event::zone_move(b, 300 + k as u32, bf_z, Cause::Create)
                .with_b(u32::from(raw & !(SICK | TAPPED)));
            let sl = &mut cx.g.slots[cx.emit_with(&ev, &[]).unwrap().slot as usize];
            sl.set_controller(seat);
            sl.status &= !(status::SICK | status::TAPPED);
            sl.status |= status::SICK * u16::from(raw & SICK != 0);
            sl.status |= status::TAPPED * u16::from(raw & TAPPED != 0);
        }
        for k in 0..gy {
            let b = cx.batch().unwrap();
            let ev = Event::zone_move(b, 400 + k as u32, gy_z, Cause::Create).with_b(u32::from(BODY));
            cx.g.slots[cx.emit_with(&ev, &[]).unwrap().slot as usize].set_owner(seat);
        }
    }
    let armed = gx_alloc::check::arm();
    let mut cx = Ctx::<Undo, (), St, StoreRng>::new(&mut *g, &mut *d, &mut log, &mut env);
    let (f, k) = (cx.frame(dec.frame).unwrap(), dec.kind);
    let (count, want) = (legal::fill(&mut cx, f, k), code(class::ACTIVATE, operand(300, 0)));
    let hit = (0..count).any(|i| {
        let c = legal::nth(&mut cx, f, k, i).unwrap();
        (act && c == want) || (!act && class_of(c) == class::CAST)
    });
    assert_eq!(armed.disarm(), 0);
    hit
}

#[test]
fn tap_and_graveyard_exile_mana_potential_rules() {
    let (t1, s2, e, ef) = (TAP_OTHER_ANY, TAP_TWO_ANY | SICK, EXILE_YARD_R, EXILE_YARD_FREE);
    let (f, d, b, bd, ac) = (FOREST, DORK, BODY, BODY | SICK, ART_CREATURE | SICK);
    let (r, at, al) = (RELIC, ACT_TAP, ACT_TAP_LEG | TAPPED);
    let six = [f, f, f, f, f, f, e];
    for flex in [false, true] {
        for &(bf, gy, cost, want) in &[
            (&[t1, ac][..], 0, p(1, 0, 0, 0, 0), true),
            (&[f, t1, ac], 0, p(0, 0, 0, 1, 1), true), // g006
            (&[t1], 0, p(1, 0, 0, 0, 0), false),       // CR 107.5 self excluded
            (&[t1, ART_CREATURE | TAPPED], 0, p(1, 0, 0, 0, 0), false),
            (&[s2, bd], 0, p(1, 0, 0, 0, 0), true),    // CR 302.6 sick pair
            (&[f, s2, bd], 0, p(1, 0, 0, 0, 1), true), // g081
            (&[s2], 0, p(1, 0, 0, 0, 0), false),
            (&[s2, r], 0, p(1, 0, 0, 0, 0), false),
            (&[e], 1, p(0, 0, 1, 0, 0), true),
            (&six, 1, p(0, 0, 0, 0, 7), true),         // g147
            (&[e], 0, p(0, 0, 1, 0, 0), false),
        ] {
            assert_eq!(check(bf, gy, cost, (flex, PLAIN, false)), want, "{bf:?} gy={gy}");
        }
    }
    for &(bf, gy, cost, mode, act, want) in &[
        (&[f, t1][..], 0, p(0, 0, 0, 1, 1), PLAIN, false, false),
        (&[t1, f], 0, p(0, 0, 0, 1, 1), PLAIN, false, false),
        (&[f, t1], 0, p(0, 0, 0, 1, 0), PLAIN, false, true),
        (&[d, t1], 0, p(0, 0, 0, 1, 1), PLAIN, false, false),
        (&[d | SICK, t1], 0, p(1, 0, 0, 0, 0), PLAIN, false, true),
        (&[t1, t1], 0, p(1, 0, 0, 0, 0), PLAIN, false, true),
        (&[t1, t1], 0, p(1, 0, 0, 0, 1), PLAIN, false, false),
        (&[t1, t1, ac], 0, p(1, 0, 0, 0, 1), PLAIN, false, false),
        (&[t1, t1, ac, ac], 0, p(1, 0, 0, 0, 1), PLAIN, false, true),
        (&[at, t1], 0, p(0, 0, 0, 0, 0), PLAIN, true, false),
        (&[at, t1, ac], 0, p(0, 0, 0, 0, 0), PLAIN, true, true),
        (&[al, t1, d | SICK], 0, p(0, 0, 0, 0, 0), PLAIN, true, false),
        (&[al, t1, b], 0, p(0, 0, 0, 0, 0), PLAIN, true, false),
        (&[al, t1, d | SICK, r], 0, p(0, 0, 0, 0, 0), PLAIN, true, true),
        (&[t1, b], 0, p(0, 0, 1, 0, 0), CONVOKE, false, true),
        (&[t1, b], 0, p(0, 0, 1, 1, 0), CONVOKE, false, false),
        (&[t1, b, b], 0, p(0, 0, 1, 1, 0), CONVOKE, false, true),
        (&[s2, bd, bd, bd], 0, p(1, 1, 0, 0, 0), PLAIN, false, true),
        (&[s2, bd, bd, bd], 0, p(1, 1, 0, 0, 1), PLAIN, false, false),
        (&[s2, d], 0, p(0, 0, 0, 1, 1), PLAIN, false, false),
        (&[s2, d | SICK], 0, p(1, 0, 0, 0, 0), PLAIN, false, true),
        (&[s2, s2], 0, p(1, 0, 0, 0, 0), PLAIN, false, true),
        (&[s2, s2], 0, p(1, 0, 0, 0, 1), PLAIN, false, false),
        (&[e, e], 1, p(0, 0, 1, 0, 0), PLAIN, false, true),
        (&[e, e], 1, p(0, 0, 2, 0, 0), PLAIN, false, false),
        (&[e, e], 2, p(0, 0, 2, 0, 0), PLAIN, false, true),
        (&[ef], 2, p(0, 0, 2, 0, 0), PLAIN, false, true),
        (&[ef], 2, p(0, 0, 3, 0, 0), PLAIN, false, false),
        (&[e], 1, p(0, 0, 1, 0, 0), DELVE, false, true),
        (&[e], 1, p(0, 0, 1, 0, 1), DELVE, false, false),
        (&[e], 2, p(0, 0, 1, 0, 1), DELVE, false, true),
        (&[e | TAPPED], 1, p(0, 0, 0, 0, 1), DELVE, false, true),
    ] {
        assert_eq!(check(bf, gy, cost, (true, mode, act)), want, "{bf:?} gy={gy} {cost:?}");
    }
}

/// CR 107.5, 601.2h: the source an ability's own `{T}` taps pays no tap leg of
/// that ability, also once a mana ability has sacrificed the other candidate
/// (CR 601.2g): the one creature left to tap is then the tapped source.
#[test]
fn the_tapped_source_replaces_no_sacrificed_candidate() {
    let (a, s, b, f) = (ACT_TAP_BOTH, SPAWN, BODY, FOREST);
    for (bf, want) in [(&[a, s][..], false), (&[a, s, s], true), (&[a, s, b], true), (&[a, s, f], true)] {
        let cost = p(0, 0, 0, 0, 0);
        assert_eq!(check(bf, 0, cost, (false, PLAIN, true)), want, "{bf:?}");
    }
}

/// What is offered can be paid, and the reverse (CR 601.2g, 601.2h, 602.2b):
/// `{1}` plus tapping an untapped creature, with and without the source's own
/// `{T}`, over every board of up to three creatures and lands, against the
/// plain question whether some source makes the mana and leaves a creature.
#[test]
fn an_offered_tap_cost_can_be_paid_on_every_small_board() {
    const IDS: [u16; 4] = [SPAWN, DORK, BODY, FOREST];
    let mut boards: Vec<Vec<u16>> = vec![vec![]];
    for size in 0..3 {
        for b in boards.clone().into_iter().filter(|b| b.len() == size) {
            let from = b.last().copied();
            for &id in IDS.iter().skip_while(|&&i| from.is_some_and(|f| f != i)) {
                boards.push([&b[..], &[id]].concat());
            }
        }
    }
    let mut offered = 0;
    for ability in [ACT_TAP_LEG, ACT_TAP_BOTH] {
        for board in &boards {
            // The source is no creature, or its own `{T}` has tapped it.
            let want = board.iter().enumerate().any(|(i, &source)| {
                let rest = board.iter().enumerate().filter(|&(j, _)| j != i);
                source != BODY && rest.map(|(_, &c)| c).any(|c| c != FOREST)
            });
            let all = [&[ability][..], board].concat();
            let cost = p(0, 0, 0, 0, 0);
            assert_eq!(check(&all, 0, cost, (false, PLAIN, true)), want, "{all:?}");
            offered += u32::from(want);
        }
    }
    assert_eq!((boards.len(), offered > 20), (35, true), "{offered}");
}

/// CR 605.3a, 601.2g, 118.10: a counted source makes its own mana or is tapped
/// for another source's cost. Either may be what pays, and never both.
#[test]
fn a_source_tapped_for_a_cost_may_make_its_own_mana_instead() {
    let (f, any, red) = (FOREST, TAP_OTHER_ANY, TAP_OTHER_R);
    for &(bf, cost, want) in &[
        (&[f, f, red][..], p(0, 0, 0, 2, 0), true), // no land is tapped for it
        (&[f, f, red], p(0, 0, 1, 1, 0), true),
        (&[f, f, red], p(0, 0, 2, 0, 0), false),
        (&[f, f, red], p(0, 0, 1, 1, 1), false),
        (&[f, red], p(0, 0, 0, 1, 0), true),
        (&[f, red], p(0, 0, 1, 0, 0), true),
        (&[f, red], p(0, 0, 1, 1, 0), false),
        (&[f, f, any], p(1, 0, 0, 1, 0), true),
        (&[f, f, any], p(1, 1, 0, 0, 0), false),
        (&[f, f, red, red], p(0, 0, 1, 2, 0), true), // one taps the other
        (&[f, f, red, red], p(0, 0, 2, 0, 1), false),
    ] {
        for flex in [false, true] {
            assert_eq!(check(bf, 0, cost, (flex, PLAIN, false)), want, "{bf:?} {cost:?} {flex}");
        }
    }
}

/// CR 602.2b, 601.2g-h, 118.3: a land whose `{3}, {T}` ability needs its own
/// `{T}` is tapped for that cost, so it makes none of the `{3}`: two other
/// lands do not pay it, three do.
#[test]
fn a_tap_cost_source_adds_none_of_its_own_mana_to_the_generic_cost() {
    let (a, f) = (DUAL_USE, FOREST);
    for (bf, want) in [
        (&[a][..], false),
        (&[a, f, f], false),
        (&[a, f, f, f], true),
        (&[a, f, f, f | TAPPED], false),
        (&[a, a, f, f], true), // the other act land pays {3} with two forests
    ] {
        assert_eq!(check(bf, 0, p(0, 0, 0, 0, 0), (false, PLAIN, true)), want, "{bf:?}");
    }
}
