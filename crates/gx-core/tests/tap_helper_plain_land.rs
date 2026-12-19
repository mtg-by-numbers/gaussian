//! A land with a cost-free `{T}` mana ability and a second `{T}` mana ability whose cost also taps
//! an untapped creature, beside creatures the walk counts for their own mana (CR 601.2g, 601.2h,
//! 605.3a, 118.10; #6321): one `{T}` pays one of the land's abilities, so the cast listing counts
//! the land's own unit and the creature's, or the second ability's unit, never the land's own unit
//! beside the second ability's. Invented cards only; zero allocations.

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
const CAMP: u16 = 2; // land: "{T}: Add {C}" and "{T}, Tap an untapped creature you control: Add {R}"
const ELF: u16 = 3; // creature: "{T}: Add {B}"
const DUO: u16 = 4; // creature: "{T}: Add {B}" and "{T}: Add {G}"
const BODY: u16 = 5; // vanilla creature

const fn units(colour: u8) -> [u32; 1] {
    [mana::word(mana::key(0, colour, mana::GENERIC), 1)]
}
const B: [u32; 1] = units(2);
const R: [u32; 1] = units(3);
const G: [u32; 1] = units(4);
const C: [u32; 1] = units(5);

const TAP_CREATURE: [Leg; 1] = [{
    let mut f = Filter::ANY;
    let m = (ty::CREATURE as u128) << pf::sig::TYPES;
    let c = &mut f.clauses[0];
    (c.mask, c.want, c.patch, f.n) = (m, m, pf::patch::NONE, 1);
    Leg {
        kind: leg::TAP_UNTAPPED,
        n: 1,
        filter: f,
    }
}];

/// The routine, the spell's pips and `flex_mana`.
struct Book([Op; 2], Pips, bool);
impl Book {
    fn mana(&self, r: u16, made: &'static [u32], costs: &'static [Leg]) -> Ability<'_> {
        let mut a = Ability::default();
        (a.tap, a.mana, a.costs) = (true, mana_bit(false, true, false, false), costs);
        (a.effect.ops, a.effect.consts, a.effect.routine) = (&self.0, made, r);
        a
    }
}
impl Program for Book {
    fn face(&self, c: u16, _: u8) -> Face {
        let mut f = Face::default();
        if (ELF..=BODY).contains(&c) {
            (f.types, f.power, f.toughness) = (ty::CREATURE, 1, 1);
        } else if c == CAMP {
            f.types = ty::LAND;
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
            (CAMP, 0) => Some(self.mana(r, &C, &[])),
            (CAMP, 1) => Some(self.mana(r, &R, &TAP_CREATURE)),
            (ELF | DUO, 0) => Some(self.mana(r, &B, &[])),
            (DUO, 1) => Some(self.mana(r, &G, &[])),
            _ => None,
        }
    }
    fn features(&self) -> Features {
        let mut f = Features::NONE;
        f.flex_mana = self.2;
        f
    }
}

type St = n4::Store;

/// Whether the first seat to get priority, with `cards` on the battlefield (in slot order) and
/// the spell in hand, is offered the cast.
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

/// A spell cost of `b` black, `r` red, `g` green and `n` generic pips.
const fn pips(b: u8, r: u8, g: u8, n: u8) -> Pips {
    let mut p = [0; 8];
    (p[2], p[3], p[4], p[GENERIC]) = (b, r, g, n);
    p
}

/// CR 601.2h, 605.3a, 118.10: the land makes `{C}` beside the creature's own mana, or taps the
/// creature for `{R}`; a vanilla creature pays the tap and leaves the other creature's mana. In
/// every slot order, with and without `flex_mana` (a program without it has no source of two
/// colours, so the two-colour creature is read with it only). `(battlefield, pips, listed)`.
#[test]
fn a_land_s_one_tap_is_its_plain_unit_or_the_tap_helper_ability_not_both() {
    let cases: &[(&[u16], Pips, bool)] = &[
        // The land's {C} and {R} together: never.
        (&[CAMP, ELF], pips(0, 1, 0, 1), false),
        (&[ELF, CAMP], pips(0, 1, 0, 1), false),
        (&[CAMP, DUO], pips(0, 1, 0, 1), false),
        (&[DUO, CAMP], pips(0, 1, 0, 1), false),
        (&[CAMP, ELF, CAMP], pips(0, 2, 0, 0), false),
        (&[CAMP, ELF, CAMP], pips(0, 1, 0, 2), false),
        // Either side alone.
        (&[CAMP, ELF], pips(0, 1, 0, 0), true),
        (&[ELF, CAMP], pips(0, 1, 0, 0), true),
        (&[CAMP, ELF], pips(1, 0, 0, 1), true),
        (&[CAMP, ELF], pips(0, 0, 0, 2), true),
        (&[CAMP, ELF], pips(1, 1, 0, 0), false),
        (&[CAMP, DUO], pips(0, 0, 1, 1), true),
        (&[DUO, CAMP], pips(0, 0, 1, 0), true),
        (&[CAMP, DUO], pips(0, 1, 1, 0), false),
        (&[CAMP, ELF, CAMP], pips(0, 1, 0, 1), true),
        (&[CAMP, ELF, CAMP], pips(1, 0, 0, 2), true),
        // A vanilla creature pays the tap.
        (&[CAMP, ELF, BODY], pips(1, 1, 0, 0), true),
        (&[BODY, ELF, CAMP], pips(1, 1, 0, 0), true),
        (&[CAMP, DUO, BODY], pips(0, 1, 1, 0), true),
        (&[CAMP, ELF, BODY], pips(0, 1, 0, 2), false),
    ];
    let mut wrong = Vec::new();
    for flex in [false, true] {
        for &(cards, pips, want) in cases {
            if (flex || !cards.contains(&DUO)) && listed(cards, pips, flex) != want {
                wrong.push((cards, pips, flex, want));
            }
        }
    }
    assert!(wrong.is_empty(), "(battlefield, pips, flex, want): {wrong:?}");
}
