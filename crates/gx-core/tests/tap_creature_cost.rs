//! A mana ability whose cost taps other untapped creatures, beside convoke and
//! `{T}` mana sources (CR 601.2g-h, 605.3a, 702.51a; #6529): a creature counted
//! for its own `{T}` mana may be tapped for that cost instead, so each creature
//! is spent once, by its own `{T}`, by the cost, or by convoke. Invented cards
//! only; zero allocations.

gx_alloc::install!();

use gx_compile::layout::types as ty;
use gx_core::control::{Ctx, DecisionKind, Env, Outcome, StoreRng, apply, game, step};
use gx_core::legal::{self, class, class_of};
use gx_prog::casting::{Casting, flag};
use gx_prog::filter::{self as pf, Filter};
use gx_prog::op::{assemble, d02_ir_program_filters::Op};
use gx_prog::spell::{Ability, Leg, Spell, leg, mana_bit};
use gx_prog::spell_legs;
use gx_state::event::{Event, mana};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_state::{journal::Undo, rng::Xoshiro256, scratch::n4::Scratch, store::n4};
use gx_view::ce::part::{Face, Program};

const FILL: u16 = 1;
/// A sorcery with convoke costing `{B}{G}`.
const CONV: u16 = 2;
/// A red creature: "{T}, exile a card from your graveyard: add {R}".
const CINDER: u16 = 3;
/// An artifact: "{T}, tap an untapped creature you control: add {B}".
const RELIC: u16 = 4;
/// A green creature, no ability.
const VOLE: u16 = 5;
/// A red creature: "{T}: add {R}".
const EMBER: u16 = 6;
/// A green creature: "tap two untapped creatures you control: add {B}" (no `{T}`).
const BIRCH: u16 = 7;
/// A green creature: "{T}: add {G}".
const DRYAD: u16 = 8;
/// A sorcery costing `{B}`.
const BLACK: u16 = 9;
/// A sorcery costing `{1}{B}`.
const TWO: u16 = 10;
/// A vanilla creature card.
const BODY: u16 = 11;
/// A sorcery with convoke costing `{1}{B}{G}`.
const CONV3: u16 = 12;
/// A red creature: "{T}, sacrifice this: add {C}{C}".
const SERVANT: u16 = 13;
/// A green creature: "{T}, tap an untapped creature you control: add {B}".
const POLLEN: u16 = 14;
/// A green creature: "tap an untapped artifact you control: add {G}" (no `{T}`).
const LOOM: u16 = 15;
/// An artifact: "{T}: add {R}" and "{T}: add {C}{C}".
const SIGIL: u16 = 16;
/// A sorcery costing `{G}`.
const GREEN: u16 = 17;
/// A sorcery costing `{1}{G}`.
const DUO: u16 = 18;
/// A sorcery costing `{B}{G}`.
const PAIR: u16 = 19;
/// A sorcery costing `{1}{B}{G}`.
const PAIR3: u16 = 20;
/// A sorcery costing `{R}` and, as its caster chooses, an exiled graveyard card or `{1}`.
const EITHER: u16 = 21;

const fn leg_of(kind: u8, n: u16, bits: u16) -> Leg {
    let mut f = Filter::ANY;
    if bits != 0 {
        let (m, c) = ((bits as u128) << pf::sig::TYPES, &mut f.clauses[0]);
        (c.mask, c.want, c.patch, f.n) = (m, m, pf::patch::NONE, 1);
    }
    Leg { kind, n, filter: f }
}
const ANY_CARD: [Leg; 1] = [leg_of(spell_legs::EXILE_FROM_GRAVEYARD, 1, 0)];
const A_CREATURE: [Leg; 1] = [leg_of(leg::TAP_UNTAPPED, 1, ty::CREATURE)];
const TWO_CREATURES: [Leg; 1] = [leg_of(leg::TAP_UNTAPPED, 2, ty::CREATURE)];
const AN_ARTIFACT: [Leg; 1] = [leg_of(leg::TAP_UNTAPPED, 1, ty::ARTIFACT)];
const CONVOKE: [Casting; 1] = [Casting {
    flags: flag::TAP_PAY,
    pips: [1, 1, 1, 1, 1, 0, 0, 1],
    per_types: ty::CREATURE,
    ..Casting::NONE
}];
const CHOICE: [Casting; 2] = [
    Casting {
        flags: flag::CHOICE,
        alt: ANY_CARD[0],
        ..Casting::NONE
    },
    Casting {
        flags: flag::CHOICE,
        pips: [0, 0, 0, 0, 0, 0, 0, 1],
        ..Casting::NONE
    },
];
const fn one(colour: u8) -> [u32; 1] {
    [mana::word(mana::key(0, colour, mana::GENERIC), 1)]
}
const B: [u32; 1] = one(2);
const R: [u32; 1] = one(3);
const CC: [u32; 1] = [mana::word(mana::key(0, 5, mana::GENERIC), 2)];
const ITSELF: [Leg; 1] = [leg_of(leg::SACRIFICE_SELF, 1, 0)];
const G: [u32; 1] = one(4);

struct Book([Op; 2]);
impl Program for Book {
    fn face(&self, c: u16, _: u8) -> Face {
        let mut f = Face::default();
        (f.types, f.colours) = match c {
            RELIC | SIGIL => (ty::ARTIFACT, 0),
            CINDER | EMBER | SERVANT => (ty::CREATURE, 1 << 3),
            VOLE | BIRCH | DRYAD | POLLEN | LOOM => (ty::CREATURE, 1 << 4),
            BODY => (ty::CREATURE, 0),
            CONV | CONV3 | BLACK | TWO | GREEN | DUO | PAIR | PAIR3 | EITHER => (ty::SORCERY, 0),
            _ => return f,
        };
        (f.power, f.toughness, f.name) = (1, 1, u32::from(c));
        f
    }
    fn has_casting(&self) -> bool {
        true
    }
    fn casting(&self, card: u16, _: u8) -> &[Casting] {
        if matches!(card, CONV | CONV3) {
            &CONVOKE
        } else if card == EITHER {
            &CHOICE
        } else {
            &[]
        }
    }
    fn spell(&self, c: u16, _: u8) -> Option<Spell<'_>> {
        let cost = match c {
            CONV => [0, 0, 1, 0, 1, 0, 0, 0],
            CONV3 => [0, 0, 1, 0, 1, 0, 0, 1],
            BLACK => [0, 0, 1, 0, 0, 0, 0, 0],
            TWO => [0, 0, 1, 0, 0, 0, 0, 1],
            GREEN => [0, 0, 0, 0, 1, 0, 0, 0],
            DUO => [0, 0, 0, 0, 1, 0, 0, 1],
            PAIR => [0, 0, 1, 0, 1, 0, 0, 0],
            PAIR3 => [0, 0, 1, 0, 1, 0, 0, 1],
            EITHER => [0, 0, 0, 1, 0, 0, 0, 0],
            _ => return None,
        };
        let mut s = Spell::EMPTY;
        s.cost = cost;
        (s.ops, s.regs, s.routine) = (&self.0[1..], 1, c);
        Some(s)
    }
    fn ability(&self, card: u16, _: u8, i: u8) -> Option<Ability<'_>> {
        let (tap, costs, made): (bool, &'static [Leg], &'static [u32]) = match (card, i) {
            (CINDER, 0) => (true, &ANY_CARD, &R),
            (RELIC, 0) => (true, &A_CREATURE, &B),
            (EMBER, 0) => (true, &[], &R),
            (BIRCH, 0) => (false, &TWO_CREATURES, &B),
            (DRYAD, 0) => (true, &[], &G),
            (SERVANT, 0) => (true, &ITSELF, &CC),
            (POLLEN, 0) => (true, &A_CREATURE, &B),
            (LOOM, 0) => (false, &AN_ARTIFACT, &G),
            (SIGIL, 0) => (true, &[], &R),
            (SIGIL, 1) => (true, &[], &CC),
            _ => return None,
        };
        let mut a = Ability::default();
        (a.tap, a.mana, a.costs) = (tap, mana_bit(false, true, false, false), costs);
        (a.effect.ops, a.effect.consts, a.effect.routine) = (&self.0, made, 100 + card);
        Some(a)
    }
}

type St = n4::Store;

/// Whether seat 0's first priority lists a cast, with `bf` on its battlefield,
/// `hand` in its hand and `gy` in its graveyard, each in slot order.
fn listed(bf: &[u16], hand: &[u16], gy: &[u16]) -> bool {
    let (mut g, mut d) = (Box::new(St::EMPTY), Box::new(n4::Derived::ZERO));
    let (mut x, mut add) = (Box::new(Scratch::ZERO), [Op::ZERO; 2]);
    assemble("ADD_MANA ctx.controller, k0\nRET", &mut add).unwrap();
    let (book, decks) = (Book(add), [&[FILL; 20][..]; 4]);
    g.set_rng(&Xoshiro256::from_seed(7));
    let (mut src, mut log) = (StoreRng, ());
    let mut env = Env::new(&mut src, &book, &mut *x);
    {
        let mut cx = Ctx::<Undo, (), St, StoreRng>::new(&mut *g, &mut *d, &mut log, &mut env);
        let setup = game::Setup {
            decks: &decks,
            life: 20,
            format: 0,
        };
        game::start(&mut cx, &setup).unwrap();
    }
    let mut o = step::<Undo, (), St, StoreRng>(&mut g, &mut d, &mut (), &mut env).unwrap();
    let dec = loop {
        let Outcome::Decision(dec) = o else {
            panic!("{o:?}")
        };
        if dec.kind == DecisionKind::Priority {
            break dec;
        }
        o = apply::<Undo, (), St, StoreRng>(&mut g, &mut d, &mut (), &mut env, dec.tag, 0).unwrap();
    };
    let seat = dec.seat;
    {
        let mut cx = Ctx::<Undo, (), St, StoreRng>::new(&mut *g, &mut *d, &mut log, &mut env);
        let s = usize::from(seat);
        let bf_z = pack_dest(zone::battlefield(4), Pos::Bottom);
        let zones = [(zone::hand(s), hand), (zone::graveyard(s), gy)];
        for (k, &card) in bf.iter().enumerate() {
            let b = cx.batch().unwrap();
            let ev =
                Event::zone_move(b, 300 + k as u32, bf_z, Cause::Create).with_b(u32::from(card));
            let sl = &mut cx.g.slots[cx.emit_with(&ev, &[]).unwrap().slot as usize];
            sl.set_controller(seat);
            sl.set_owner(seat);
            sl.status &= !(status::SICK | status::TAPPED | status::TOKEN);
        }
        for (j, (z, cards)) in zones.into_iter().enumerate() {
            for (k, &card) in cards.iter().enumerate() {
                let (b, to) = (cx.batch().unwrap(), pack_dest(z, Pos::Top));
                let id = 400 + 100 * j as u32 + k as u32;
                let ev = Event::zone_move(b, id, to, Cause::Create).with_b(u32::from(card));
                cx.g.slots[cx.emit_with(&ev, &[]).unwrap().slot as usize].set_owner(seat);
            }
        }
    }
    let armed = gx_alloc::check::arm();
    let mut cx = Ctx::<Undo, (), St, StoreRng>::new(&mut *g, &mut *d, &mut log, &mut env);
    let (f, k) = (cx.frame(dec.frame).unwrap(), dec.kind);
    let count = legal::fill(&mut cx, f, k);
    let hit = (0..count).any(|i| class_of(legal::nth(&mut cx, f, k, i).unwrap()) == class::CAST);
    assert_eq!(armed.disarm(), 0);
    hit
}

/// The cases whose listing differs from `want`, each with its battlefield in
/// slot order and reversed. `(battlefield, hand, graveyard, want)`.
fn wrong(cases: &[(&[u16], u16, &[u16], bool)]) -> Vec<(Vec<u16>, u16, usize, bool)> {
    let mut out = Vec::new();
    for &(bf, spell, gy, want) in cases {
        let rev: Vec<u16> = bf.iter().rev().copied().collect();
        for order in [bf.to_vec(), rev] {
            if listed(&order, &[spell], gy) != want {
                out.push((order, spell, gy.len(), want));
            }
        }
    }
    out
}

/// CR 605.3a, 601.2h: a creature whose `{T}` mana ability exiles a graveyard
/// card makes that mana or is tapped for the artifact's cost, never both: the
/// artifact's `{B}` pays a `{B}` spell, not a `{1}{B}` one. Beside convoke, the
/// artifact taps it and the green creature convokes for `{G}` (#6529, seed
/// 3269); with a plain `{T}` source in its place that was already so.
#[test]
fn a_creature_counted_for_its_graveyard_mana_is_tapped_for_another_cost() {
    let w = wrong(&[
        (&[RELIC, CINDER], BLACK, &[BODY], true),
        (&[RELIC, CINDER], TWO, &[BODY], false),
        (&[RELIC, CINDER, VOLE], CONV, &[BODY], true),
        (&[RELIC, CINDER, VOLE], CONV3, &[BODY], false),
        (&[RELIC, EMBER, VOLE], CONV, &[], true),
        (&[RELIC, EMBER, VOLE], CONV3, &[], false),
    ]);
    assert!(
        w.is_empty(),
        "(battlefield, spell, graveyard cards, want): {w:?}"
    );
}

/// CR 605.3a, 601.2h: an ability without `{T}` whose cost taps two creatures
/// may tap its own source and a creature counted for its own `{G}`: the `{B}`
/// or the `{G}`, never both (#6529, seed 9048). The two it taps do not also
/// convoke; a third creature does. With two free creatures it was already so.
#[test]
fn a_tapless_ability_tapping_two_creatures_may_tap_a_mana_creature() {
    let w = wrong(&[
        (&[BIRCH, DRYAD], BLACK, &[], true),
        (&[BIRCH, DRYAD], TWO, &[], false),
        (&[BIRCH, CINDER], BLACK, &[BODY], true),
        (&[BIRCH, CINDER], TWO, &[BODY], false),
        (&[BIRCH, DRYAD, EMBER], TWO, &[], true),
        (&[BIRCH, DRYAD], CONV, &[], false),
        (&[BIRCH, DRYAD, VOLE], CONV, &[], true),
        (&[BIRCH, DRYAD, VOLE], CONV3, &[], false),
        (&[BIRCH, VOLE], BLACK, &[], true),
    ]);
    assert!(
        w.is_empty(),
        "(battlefield, spell, graveyard cards, want): {w:?}"
    );
}

/// CR 605.3a, 702.51a: beside a creature whose `{T}` mana ability taps one other
/// creature for `{B}`, a creature that sacrifices itself for `{C}{C}` and one
/// that taps for `{G}`, the first taps the sacrificing one for `{B}` and the
/// `{G}` pays beside it, as before this change (seed 655).
#[test]
fn a_one_creature_tap_leg_beside_convoke_is_listed_as_before() {
    let w = wrong(&[(&[POLLEN, SERVANT, DRYAD], CONV, &[], true)]);
    assert!(
        w.is_empty(),
        "(battlefield, spell, graveyard cards, want): {w:?}"
    );
}

/// CR 605.3a, 601.2h: a creature whose ability without `{T}` taps an artifact
/// for `{G}`, beside an artifact whose `{T}` ability taps that creature for
/// `{B}`: one of the two abilities, so `{G}` or `{B}`, never both. Which one
/// the walk counts depends on slot order; the payment asked about chooses
/// (#6405, seed 789).
#[test]
fn two_sources_tapping_each_other_pay_either_colour() {
    let w = wrong(&[
        (&[LOOM, RELIC], BLACK, &[], true),
        (&[LOOM, RELIC], GREEN, &[], true),
        (&[LOOM, RELIC], TWO, &[], false),
        (&[LOOM, RELIC], DUO, &[], false),
    ]);
    assert!(
        w.is_empty(),
        "(battlefield, spell, graveyard cards, want): {w:?}"
    );
}

/// CR 605.3a, 601.2h: an artifact counted for "`{R}` or `{C}{C}`" may be
/// tapped by the creature's ability for `{G}` instead: `{G}` is payable, and
/// `{1}{G}` is not, for the artifact makes its own mana or is tapped for the
/// cost, never both (#6405, seed 2730).
#[test]
fn an_artifact_of_two_mana_shapes_is_tapped_for_another_cost() {
    let w = wrong(&[
        (&[LOOM, SIGIL], GREEN, &[], true),
        (&[LOOM, SIGIL], DUO, &[], false),
        (&[LOOM, SIGIL], TWO, &[], false),
    ]);
    assert!(
        w.is_empty(),
        "(battlefield, spell, graveyard cards, want): {w:?}"
    );
}

/// CR 605.3a, 601.2h: a creature whose `{T}` taps another creature for `{B}`,
/// beside one that sacrifices itself for `{C}{C}` and one that taps for `{G}`:
/// the pairing takes the `{G}` creature by unit shape, but a `{B}{G}` spell
/// needs the sacrificing one tapped for the cost and the `{G}` beside it
/// (#6588 item 3, without convoke). Two mana of those two colours at most.
#[test]
fn the_payment_chooses_which_creature_the_tap_cost_takes() {
    let w = wrong(&[
        (&[POLLEN, SERVANT, DRYAD], PAIR, &[], true),
        (&[POLLEN, SERVANT, DRYAD], PAIR3, &[], false),
    ]);
    assert!(
        w.is_empty(),
        "(battlefield, spell, graveyard cards, want): {w:?}"
    );
}

/// CR 118.3, 601.2b, 601.2h: the one graveyard card makes `{R}` or pays the additional cost, never
/// both. The spell is listed when the other way to pay that cost, `{1}`, can be paid beside the
/// `{R}`, or with a second card (#6755).
#[test]
fn a_choice_of_costs_is_listed_when_either_way_pays() {
    let w = wrong(&[
        (&[CINDER], EITHER, &[BODY], false),
        (&[CINDER], EITHER, &[BODY, BODY], true),
        (&[CINDER, RELIC], EITHER, &[BODY], false),
        (&[CINDER, RELIC, VOLE], EITHER, &[BODY], true),
        (&[CINDER, DRYAD], EITHER, &[BODY], true),
    ]);
    assert!(
        w.is_empty(),
        "(battlefield, spell, graveyard cards, want): {w:?}"
    );
}

/// CR 702.51a, 118.3: a creature tapped for another one's mana does not convoke, nor does the one
/// that makes that mana (#6588 item 1).
#[test]
fn a_creature_tapped_for_another_s_mana_does_not_convoke() {
    let w = wrong(&[
        (&[POLLEN, DRYAD], CONV, &[], false),
        (&[POLLEN, DRYAD, VOLE], CONV, &[], true),
        (&[POLLEN, DRYAD, VOLE], CONV3, &[], false),
    ]);
    assert!(
        w.is_empty(),
        "(battlefield, spell, graveyard cards, want): {w:?}"
    );
}
