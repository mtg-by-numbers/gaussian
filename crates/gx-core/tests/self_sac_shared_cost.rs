//! A sacrifice outlet beside a creature whose own mana ability sacrifices it and also takes a
//! cost other sources share: a hand card, another creature, or life (CR 118.3, 601.2g, 605.3a;
//! #6528). The creature makes its own mana or feeds the outlet, whichever the cost needs, in
//! either slot order, and its own mana is counted only while what the other sources left still
//! pays its shared cost. Invented cards only; zero allocations.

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
const ALTAR: u16 = 2; // artifact: "Sacrifice a creature: Add {B}" (no {T})
const HUSK: u16 = 3; // colourless creature, no ability
const WRETCH: u16 = 4; // creature: "Discard a card, Sacrifice this: Add {C}{C}{C}"
const MARTYR: u16 = 5; // creature: "Pay 1 life, Sacrifice this: Add {C}{C}"
const GHOUL: u16 = 6; // creature: "Sacrifice another creature, Sacrifice this: Add {C}{C}{C}"
const SHRINE: u16 = 7; // artifact: "Sacrifice a creature: Add one mana of any colour" (five abilities)
const PRESS: u16 = 8; // artifact: "{T}, Sacrifice a creature: Add {B}"
const LEECH: u16 = 9; // artifact: "Pay 1 life, Sacrifice a creature: Add {B}"
const MAW: u16 = 10; // artifact: "Sacrifice two creatures: Add {B}"

const fn units(colour: u8, n: u8) -> [u32; 1] {
    [mana::word(mana::key(0, colour, mana::GENERIC), n)]
}
const B: [u32; 1] = units(2, 1);
/// One unit of each colour, white to green.
const WUBRG: [[u32; 1]; 5] = [units(0, 1), units(1, 1), units(2, 1), units(3, 1), units(4, 1)];
const CC: [u32; 1] = units(5, 2);
const CCC: [u32; 1] = units(5, 3);

const SELF: Leg = Leg {
    kind: leg::SACRIFICE_SELF,
    n: 1,
    filter: Filter::ANY,
};
/// A leg of `kind` taking one creature.
const fn creature(kind: u8) -> Leg {
    let mut f = Filter::ANY;
    let m = (ty::CREATURE as u128) << pf::sig::TYPES;
    let c = &mut f.clauses[0];
    (c.mask, c.want, c.patch, f.n) = (m, m, pf::patch::NONE, 1);
    Leg { kind, n: 1, filter: f }
}
const SAC_CREATURE: [Leg; 1] = [creature(leg::SACRIFICE)];
const SAC_TWO: [Leg; 1] = [Leg {
    n: 2,
    ..creature(leg::SACRIFICE)
}];
const LIFE_CREATURE: [Leg; 2] = [
    Leg {
        kind: leg::LIFE,
        n: 1,
        filter: Filter::ANY,
    },
    creature(leg::SACRIFICE),
];
const DISCARD_SELF: [Leg; 2] = [
    Leg {
        kind: leg::DISCARD,
        n: 1,
        filter: Filter::ANY,
    },
    SELF,
];
const LIFE_SELF: [Leg; 2] = [
    Leg {
        kind: leg::LIFE,
        n: 1,
        filter: Filter::ANY,
    },
    SELF,
];
const OTHER_SELF: [Leg; 2] = [creature(leg::SACRIFICE_OTHER), SELF];

/// A cost of `u` blue, `b` black and `n` generic pips.
const fn pips(u: u8, b: u8, n: u8) -> Pips {
    let mut p = [0; 8];
    (p[1], p[2], p[GENERIC]) = (u, b, n);
    p
}

/// The routine, the spell's pips, and whether the program has flexible sources.
struct Book([Op; 2], Pips, bool);
impl Book {
    fn mana(&self, r: u16, made: &'static [u32], costs: &'static [Leg]) -> Ability<'_> {
        let mut a = Ability::default();
        (a.tap, a.mana, a.costs) = (false, mana_bit(false, true, false, false), costs);
        (a.effect.ops, a.effect.consts, a.effect.routine) = (&self.0, made, r);
        a
    }
}
impl Program for Book {
    fn face(&self, c: u16, _: u8) -> Face {
        let mut f = Face::default();
        match c {
            HUSK | WRETCH | MARTYR | GHOUL => (f.types, f.power, f.toughness) = (ty::CREATURE, 2, 2),
            ALTAR | SHRINE | PRESS | LEECH | MAW => f.types = ty::ARTIFACT,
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
        let r = 100 + 8 * card + u16::from(i);
        match (card, i) {
            (ALTAR, 0) => Some(self.mana(r, &B, &SAC_CREATURE)),
            (PRESS, 0) => Some(Ability {
                tap: true,
                ..self.mana(r, &B, &SAC_CREATURE)
            }),
            (LEECH, 0) => Some(self.mana(r, &B, &LIFE_CREATURE)),
            (MAW, 0) => Some(self.mana(r, &B, &SAC_TWO)),
            (WRETCH, 0) => Some(self.mana(r, &CCC, &DISCARD_SELF)),
            (MARTYR, 0) => Some(self.mana(r, &CC, &LIFE_SELF)),
            (GHOUL, 0) => Some(self.mana(r, &CCC, &OTHER_SELF)),
            (SHRINE, 0..5) => Some(self.mana(r, &WUBRG[usize::from(i)], &SAC_CREATURE)),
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

/// Whether the first seat to get priority, at `life`, with `cards` on the battlefield (in slot
/// order) and seven copies of the spell in hand, is offered the cast.
fn listed(cards: &[u16], pips: Pips, life: u32, flex: bool) -> bool {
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
            life,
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

type Case = (Vec<u16>, Pips, bool);

/// The cases whose `listed` differs from `want` at `life`, with and without flexible sources, in
/// both slot orders. `(flex, battlefield, pips, want)`.
fn wrong_at(life: u32, cases: &[Case]) -> Vec<(bool, Vec<u16>, Pips, bool)> {
    let mut all = cases.to_vec();
    all.extend(cases.iter().map(|(c, p, w)| (c.iter().rev().copied().collect(), *p, *w)));
    [false, true]
        .iter()
        .flat_map(|&flex| all.iter().map(move |c| (flex, c)))
        .filter(|(flex, (cards, pips, want))| listed(cards, *pips, life, *flex) != *want)
        .map(|(flex, (cards, pips, want))| (flex, cards.clone(), *pips, *want))
        .collect()
}

fn wrong(cases: &[Case]) -> Vec<(bool, Vec<u16>, Pips, bool)> {
    wrong_at(20, cases)
}

/// CR 118.3, 601.2g, 605.3a (#6528, the issue's shape): the altar takes the plain creature and
/// the discarding one for two black; or that one discards a card for its own three colourless
/// and the altar takes the plain one. Never both.
#[test]
fn a_discarding_creature_makes_its_own_mana_or_feeds_the_altar() {
    let wrong = wrong(&[
        (vec![ALTAR, WRETCH, HUSK], pips(0, 2, 0), true),
        (vec![ALTAR, WRETCH, HUSK], pips(0, 1, 3), true),
        (vec![ALTAR, WRETCH, HUSK], pips(0, 0, 4), true),
        (vec![ALTAR, WRETCH, HUSK], pips(0, 2, 3), false),
        (vec![ALTAR, WRETCH, HUSK], pips(0, 1, 4), false),
        (vec![ALTAR, WRETCH, HUSK], pips(0, 0, 5), false),
    ]);
    assert!(wrong.is_empty(), "(flex, battlefield, pips, want): {wrong:?}");
}

/// CR 118.3, 601.2a, 601.2g: seven discarding creatures and a hand of seven copies of the spell;
/// the spell leaves the hand before costs are paid, so six cards are left to discard. At most
/// six of them make their own mana and the altar takes the seventh; the shared hand is the
/// budget either way, whichever the walk reads first.
#[test]
fn the_hand_left_bounds_the_traded_creatures() {
    let field = || [&[ALTAR][..], &[WRETCH; 7]].concat();
    let wrong = wrong(&[
        (field(), pips(0, 7, 0), true),
        (field(), pips(0, 1, 18), true),
        (field(), pips(0, 2, 15), true),
        (field(), pips(0, 2, 16), false),
        (field(), pips(0, 0, 20), false),
    ]);
    assert!(wrong.is_empty(), "(flex, battlefield, pips, want): {wrong:?}");
}

/// CR 118.3, 119.4, 601.2g: two creatures that each pay 1 life and sacrifice themselves for two
/// colourless. At 1 life only one of them pays; the altar takes the other.
#[test]
fn the_life_left_bounds_the_traded_creatures() {
    let field = || vec![ALTAR, MARTYR, MARTYR];
    let low = wrong_at(
        1,
        &[
            (field(), pips(0, 2, 0), true),
            (field(), pips(0, 1, 2), true),
            (field(), pips(0, 1, 3), false),
            (field(), pips(0, 0, 4), false),
        ],
    );
    assert!(low.is_empty(), "at 1 life (flex, battlefield, pips, want): {low:?}");
    let wrong = wrong(&[
        (field(), pips(0, 2, 0), true),
        (field(), pips(0, 1, 2), true),
        (field(), pips(0, 0, 4), true),
        (field(), pips(0, 1, 4), false),
    ]);
    assert!(wrong.is_empty(), "at 20 life (flex, battlefield, pips, want): {wrong:?}");
}

/// CR 118.3, 601.2g, 605.3a: a creature that sacrifices another creature and itself for three
/// colourless, beside the altar and a plain creature. The altar takes both for two black, or the
/// creature takes the plain one for its own three, never both.
#[test]
fn a_creature_that_sacrifices_another_feeds_the_altar_or_takes_its_fodder() {
    let wrong = wrong(&[
        (vec![ALTAR, GHOUL, HUSK], pips(0, 2, 0), true),
        (vec![ALTAR, GHOUL, HUSK], pips(0, 0, 3), true),
        (vec![ALTAR, GHOUL, HUSK], pips(0, 1, 0), true),
        (vec![ALTAR, GHOUL, HUSK], pips(0, 1, 3), false),
        (vec![ALTAR, GHOUL, HUSK], pips(0, 2, 1), false),
        (vec![ALTAR, GHOUL, HUSK], pips(0, 0, 4), false),
    ]);
    assert!(wrong.is_empty(), "(flex, battlefield, pips, want): {wrong:?}");
}

/// CR 106.1, 118.3, 605.3a: an outlet whose "any colour" is five abilities of one cost trades
/// with the discarding creature as one choice of colour.
#[test]
fn an_any_colour_outlet_trades_with_the_discarding_creature() {
    let wrong = wrong(&[
        (vec![SHRINE, WRETCH, HUSK], pips(2, 0, 0), true),
        (vec![SHRINE, WRETCH, HUSK], pips(1, 0, 3), true),
        (vec![SHRINE, WRETCH, HUSK], pips(1, 1, 0), true),
        (vec![SHRINE, WRETCH, HUSK], pips(1, 0, 4), false),
        (vec![SHRINE, WRETCH, HUSK], pips(2, 0, 1), false),
    ]);
    assert!(wrong.is_empty(), "(flex, battlefield, pips, want): {wrong:?}");
}

/// `cards` in every slot order.
fn orders(cards: &[u16]) -> Vec<Vec<u16>> {
    let Some((&first, rest)) = cards.split_first() else {
        return vec![vec![]];
    };
    let mut all = vec![];
    for o in orders(rest) {
        for i in 0..=o.len() {
            let mut o = o.clone();
            o.insert(i, first);
            all.push(o);
        }
    }
    all.sort();
    all.dedup();
    all
}

/// [`wrong_at`] over every slot order of each board.
fn wrong_in_some_order(life: u32, cases: &[Case]) -> Vec<(bool, Vec<u16>, Pips, bool)> {
    let each = |(c, p, w): &Case| orders(c).into_iter().map(|o| (o, *p, *w)).collect::<Vec<_>>();
    wrong_at(life, &cases.iter().flat_map(each).collect::<Vec<_>>())
}

/// CR 118.3, 601.2g, 605.3a (#6528): two outlets, or one whose cost has more than the one creature
/// in it ({T}, life, a second creature). Each creature is still given up once, and a tapped or
/// unpaid outlet makes nothing.
#[test]
fn outlets_of_every_kind_trade_with_the_discarding_creature() {
    let (one, two) = (vec![PRESS, WRETCH, HUSK], vec![PRESS, PRESS, WRETCH, HUSK]);
    let wrong = wrong_in_some_order(
        20,
        &[
            (vec![ALTAR, ALTAR, WRETCH, HUSK], pips(0, 2, 0), true),
            (vec![ALTAR, ALTAR, WRETCH, HUSK], pips(0, 1, 3), true),
            (vec![ALTAR, ALTAR, WRETCH, HUSK], pips(0, 2, 1), false),
            (one.clone(), pips(0, 1, 3), true),
            (one, pips(0, 2, 0), false),
            (two.clone(), pips(0, 2, 0), true),
            (two.clone(), pips(0, 1, 3), true),
            (two, pips(0, 2, 1), false),
            (vec![LEECH, WRETCH, HUSK], pips(0, 2, 0), true),
            (vec![LEECH, WRETCH, HUSK], pips(0, 1, 3), true),
            (vec![LEECH, WRETCH, HUSK], pips(0, 1, 4), false),
            (vec![MAW, WRETCH, HUSK], pips(0, 1, 0), true),
            (vec![MAW, WRETCH, HUSK], pips(0, 1, 3), false),
            (vec![MAW, WRETCH, HUSK, HUSK], pips(0, 1, 3), true),
        ],
    );
    assert!(wrong.is_empty(), "(flex, battlefield, pips, want): {wrong:?}");
    // At 1 life one of the two creatures is paid for.
    let low = wrong_in_some_order(
        1,
        &[
            (vec![LEECH, WRETCH, HUSK], pips(0, 1, 3), true),
            (vec![LEECH, WRETCH, HUSK], pips(0, 2, 0), false),
        ],
    );
    assert!(low.is_empty(), "at 1 life (flex, battlefield, pips, want): {low:?}");
}
