//! Sacrifice legs sharing permanents, or beside a candidate that makes its own mana (CR 601.2g,
//! 605.3a, 701.21a, 118.3; #6403): each permanent goes to the leg the payment needs, once, in every
//! slot order, and one tapped for its own mana is still sacrificed after. Invented cards only.

gx_alloc::install!();

use gx_compile::layout::types as ty;
use gx_core::control::{Ctx, DecisionKind, Env, Outcome, StoreRng, apply, game, step};
use gx_core::legal::{self, class, class_of};
use gx_prog::filter::{self as pf, Filter};
use gx_prog::op::{assemble, d02_ir_program_filters::Op};
use gx_prog::spell::{Ability, GENERIC, Leg, Pips, Spell, leg, mana_bit};
use gx_state::event::{Event, mana};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_state::{journal::Undo, rng::Xoshiro256, scratch::n4::Scratch, store::n4};
use gx_view::ce::part::{Face, Program, features::Features};

const SPELL: u16 = 1; // `Book.1` pips
const PLINTH: u16 = 2; // artifact: "Sacrifice a creature: Add {C}{C}" (no {T})
const CENSER: u16 = 3; // artifact: "Sacrifice a creature: Add {B}" (no {T})
const MOSS: u16 = 4; // creature: "{T}: Add {G}"
const HUSK: u16 = 5; // creature, no ability
const SPIRE: u16 = 6; // land: "{T}: Add {C}" and "{T}, Sacrifice a creature: Add {B}{B}"
const WISP: u16 = 7; // creature: "Sacrifice this: Add {G}" (no {T})
const KILN: u16 = 8; // creature: "{T}, Sacrifice an artifact: Add {R}{R}"
const SEED: u16 = 9; // artifact: "{T}, Sacrifice this: Add {G}{G}{G}"
const LENS: u16 = 10; // land: "{T}: Add {C}"
const PEAT: u16 = 11; // creature: "{T}: Add {B}"
const CAIRN: u16 = 12; // land: "{T}, Sacrifice an artifact: Add {B}{B}"
const FEN: u16 = 13; // land: "Sacrifice a creature: Add {G}" (no {T})
const DOLL: u16 = 14; // artifact creature, no ability
const CHIT: u16 = 15; // artifact, no ability

const fn units(colour: u8, n: u8) -> [u32; 1] {
    [mana::word(mana::key(0, colour, mana::GENERIC), n)]
}
const B: [u32; 1] = units(2, 1);
const BB: [u32; 1] = units(2, 2);
const RR: [u32; 1] = units(3, 2);
const G: [u32; 1] = units(4, 1);
const GGG: [u32; 1] = units(4, 3);
const C: [u32; 1] = units(5, 1);
const CC: [u32; 1] = units(5, 2);

const SELF: [Leg; 1] = [Leg {
    kind: leg::SACRIFICE_SELF,
    n: 1,
    filter: Filter::ANY,
}];
/// A sacrifice leg taking one permanent of the types `bits`.
const fn sac(bits: u16) -> [Leg; 1] {
    let mut f = Filter::ANY;
    let m = (bits as u128) << pf::sig::TYPES;
    let c = &mut f.clauses[0];
    (c.mask, c.want, c.patch, f.n) = (m, m, pf::patch::NONE, 1);
    [Leg {
        kind: leg::SACRIFICE,
        n: 1,
        filter: f,
    }]
}
const SAC_CREATURE: [Leg; 1] = sac(ty::CREATURE);
const SAC_ARTIFACT: [Leg; 1] = sac(ty::ARTIFACT);

/// A cost of `b` black, `r` red, `g` green and `n` generic pips.
const fn pips(b: u8, r: u8, g: u8, n: u8) -> Pips {
    let mut p = [0; 8];
    (p[2], p[3], p[4], p[GENERIC]) = (b, r, g, n);
    p
}

/// The routine, the spell's pips, and whether the program has flexible sources.
struct Book([Op; 2], Pips, bool);
impl Book {
    fn mana(&self, r: u16, tap: bool, made: &'static [u32], costs: &'static [Leg]) -> Ability<'_> {
        let mut a = Ability::default();
        (a.tap, a.mana, a.costs) = (tap, mana_bit(false, true, false, false), costs);
        (a.effect.ops, a.effect.consts, a.effect.routine) = (&self.0, made, r);
        a
    }
}
impl Program for Book {
    fn face(&self, c: u16, _: u8) -> Face {
        let mut f = Face::default();
        match c {
            MOSS | HUSK | WISP | KILN | PEAT => (f.types, f.power, f.toughness) = (ty::CREATURE, 1, 1),
            PLINTH | CENSER | SEED | CHIT => f.types = ty::ARTIFACT,
            DOLL => (f.types, f.power, f.toughness) = (ty::ARTIFACT | ty::CREATURE, 1, 1),
            SPIRE | LENS | CAIRN | FEN => f.types = ty::LAND,
            _ => {}
        }
        f.name = u32::from(c);
        f
    }
    fn spell(&self, c: u16, _: u8) -> Option<Spell<'_>> {
        let mut s = (c == SPELL).then_some(Spell::EMPTY)?;
        s.cost = self.1;
        (s.ops, s.regs, s.routine) = (&self.0[1..], 1, SPELL);
        Some(s)
    }
    fn ability(&self, card: u16, _: u8, i: u8) -> Option<Ability<'_>> {
        let r = 100 + 4 * card + u16::from(i);
        match (card, i) {
            (PLINTH, 0) => Some(self.mana(r, false, &CC, &SAC_CREATURE)),
            (CENSER, 0) => Some(self.mana(r, false, &B, &SAC_CREATURE)),
            (MOSS, 0) => Some(self.mana(r, true, &G, &[])),
            (PEAT, 0) => Some(self.mana(r, true, &B, &[])),
            (SPIRE | LENS, 0) => Some(self.mana(r, true, &C, &[])),
            (SPIRE, 1) => Some(self.mana(r, true, &BB, &SAC_CREATURE)),
            (WISP, 0) => Some(self.mana(r, false, &G, &SELF)),
            (KILN, 0) => Some(self.mana(r, true, &RR, &SAC_ARTIFACT)),
            (SEED, 0) => Some(self.mana(r, true, &GGG, &SELF)),
            (CAIRN, 0) => Some(self.mana(r, true, &BB, &SAC_ARTIFACT)),
            (FEN, 0) => Some(self.mana(r, false, &G, &SAC_CREATURE)),
            _ => None,
        }
    }
    fn features(&self) -> Features {
        Features {
            flex_mana: self.2,
            ..Features::NONE
        }
    }
}

type St = n4::Store;

/// Whether the first seat to get priority, with `cards` on the battlefield (in slot order) and
/// seven copies of the spell in hand, is offered the cast.
fn listed(cards: &[u16], pips: Pips, flex: bool) -> bool {
    let (mut g, mut d) = (Box::new(St::EMPTY), Box::new(n4::Derived::ZERO));
    let x = &mut *Box::new(Scratch::ZERO);
    let mut add = [Op::ZERO; 2];
    assemble("ADD_MANA ctx.controller, k0\nRET", &mut add).unwrap();
    let book = Book(add, pips, flex);
    let decks = [&[SPELL; 20][..]; 4];
    g.set_rng(&Xoshiro256::from_seed(5));
    let (mut src, mut log) = (StoreRng, ());
    let mut env = Env::new(&mut src, &book, x);
    {
        let mut cx = Ctx::<Undo, (), St, StoreRng>::new(&mut *g, &mut *d, &mut log, &mut env);
        let setup = game::Setup {
            decks: &decks,
            life: 20,
            format: 0,
        };
        game::start(&mut cx, &setup).unwrap();
        let bf = pack_dest(zone::battlefield(4), Pos::Bottom);
        for s in 0..4u32 {
            for (k, &card) in cards.iter().enumerate() {
                let (b, id) = (cx.batch().unwrap(), 300 + 32 * s + k as u32);
                let ev = Event::zone_move(b, id, bf, Cause::Create).with_b(u32::from(card));
                let sl = &mut cx.g.slots[cx.emit_with(&ev, &[]).unwrap().slot as usize];
                sl.set_controller(s as u8);
            }
        }
    }
    let armed = gx_alloc::check::arm();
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
    let mut cx = Ctx::<Undo, (), St, StoreRng>::new(&mut *g, &mut *d, &mut log, &mut env);
    let (f, k) = (cx.frame(dec.frame).unwrap(), dec.kind);
    let hit = (0..dec.count).any(|i| {
        class_of(legal::nth(&mut cx, f, k, i.into()).unwrap()) == class::CAST
    });
    assert_eq!(armed.disarm(), 0);
    hit
}

/// Every slot order of `cards`, once each.
fn orders(cards: &[u16]) -> Vec<Vec<u16>> {
    let mut out: Vec<Vec<u16>> = vec![vec![]];
    for &c in cards {
        let at = |o: Vec<u16>| (0..=o.len()).map(move |i| [&o[..i], &[c], &o[i..]].concat());
        out = out.into_iter().flat_map(at).collect();
    }
    (out.sort(), out.dedup(), out).2
}

/// Asserts each case's battlefield, in every slot order, with and without flexible sources, is
/// offered each cost: black, red, green and generic pips, one digit each (`!`: not offered).
fn check(cases: &[(&[u16], &str)]) {
    let mut wrong = Vec::new();
    for flex in [false, true] {
        for &(cards, costs) in cases {
            for cost in costs.split(' ') {
                let d: Vec<u8> = cost.bytes().filter(u8::is_ascii_digit).map(|b| b - b'0').collect();
                let (pips, want) = (pips(d[0], d[1], d[2], d[3]), !cost.starts_with('!'));
                for order in orders(cards) {
                    if listed(&order, pips, flex) != want {
                        wrong.push((flex, order, cost));
                    }
                }
            }
        }
    }
    assert!(wrong.is_empty(), "(flex, battlefield, cost): {wrong:?}");
}

/// CR 601.2g, 605.3a, 701.21a (seeds 2241 and 794's shape): two outlets, for two colourless and
/// for black, split the creatures as the payment needs; one that taps for green does so first.
#[test]
fn two_outlets_split_the_creatures_a_payment_needs() {
    check(&[
        (&[PLINTH, CENSER, MOSS, HUSK], "1003 2001 0014 !1004 !2002"),
        (&[PLINTH, CENSER, HUSK, HUSK, HUSK], "2002 1004 3000 !2003 !1005"),
        (&[CENSER, KILN, PEAT, FEN], "!0030"),
    ]);
}

/// CR 605.3a, 118.3, 701.21a (seed 9963's shape): a land's `{T}` makes `{C}` or, sacrificing a
/// creature, `{B}{B}`; the creature goes to it or to the outlet, after making its own mana.
#[test]
fn a_tap_and_sacrifice_land_leaves_the_creature_to_the_outlet() {
    check(&[
        (&[SPIRE, PLINTH, PEAT], "3000 1003 !1004"),
        (&[SPIRE, PLINTH, MOSS], "0013 2010 !2011"),
        (&[SPIRE, PLINTH, CENSER, HUSK], "1001 !2001 !1002"),
        (&[SPIRE, PLINTH, HUSK], "0003 2000 !0004 !2001 !1002"),
    ]);
}

/// CR 601.2g, 118.3 (#6403, review): a leg that met the passed permanent in its dry run leaves
/// it in its claim too; one taken by a `{T}` leg is contested alone, never with the source of
/// every leg that met it, so the re-walks reach it past eight such sources.
#[test]
fn the_passed_permanent_stays_passed_and_contests_alone() {
    let eight: &[u16] = &[PLINTH, SPIRE, SPIRE, SPIRE, SPIRE, SPIRE, SPIRE, SPIRE, SPIRE, HUSK];
    check(&[
        (&[CAIRN, FEN, DOLL, CHIT], "0010 2010 !2020 !4000"),
        (eight, "2000 !4000"),
    ]);
}

/// CR 118.3, 605.3a (seeds 7705 and 2435's shape): the only creature or artifact a `{T}`
/// sacrifice leg may take is a source that sacrifices itself for its own mana. It makes that
/// mana, or the leg takes it, never both.
#[test]
fn a_leg_whose_only_candidate_sacrifices_itself_leaves_it_its_mana() {
    check(&[
        (&[SPIRE, WISP], "0011 2000 !1010 !0012"),
        (&[KILN, SEED, LENS], "0031 0201 !0130 !0032"),
    ]);
}

/// CR 601.2g, 605.3a, 118.3 (seed 7190's shape): the outlet takes the plain creature, then the
/// creature whose `{T}` sacrifices an artifact sacrifices the outlet.
#[test]
fn an_outlet_leaves_the_creature_that_sacrifices_it_afterwards() {
    check(&[
        (&[CENSER, KILN, HUSK], "1200 2000 !2100 !1201"),
    ]);
}
