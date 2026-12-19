//! A spell's required additional sacrifice beside the mana sources that could pay for it (CR
//! 601.2g, 601.2h, 118.3; #6241): the cast listing keeps the permanents the sacrifice takes
//! before it counts the mana. A kept permanent still taps for mana, since the sacrifice is paid
//! after the mana, but a mana ability that sacrifices it, or another source's sacrifice leg that
//! would take it, is not there. Invented cards only; zero allocations.

gx_alloc::install!();

use gx_compile::layout::types as ty;
use gx_core::control::{Ctx, DecisionKind, Env, Outcome, StoreRng, apply, game, step};
use gx_core::legal::{self, class, class_of};
use gx_prog::casting::{Casting, flag};
use gx_prog::filter::{self as pf, Filter};
use gx_prog::op::{assemble, d02_ir_program_filters::Op};
use gx_prog::spell::{Ability, Leg, Spell, leg, mana_bit};
use gx_state::event::{Event, mana};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_state::{journal::Undo, rng::Xoshiro256, scratch::n4::Scratch, store::n4};
use gx_view::ce::part::{Face, Program, features::Features};

const SPELL: u16 = 1; // {R} per `Book.1`; as an additional cost, sacrifice `Book.2` creatures
const GEM: u16 = 2; // creature: "Sacrifice this: Add {R}"
const BODY: u16 = 3; // vanilla creature
const ELF: u16 = 4; // creature: "{T}: Add {R}"
const TREASURE: u16 = 5; // creature: "{T}, Sacrifice this: Add {R}"
const ALTAR: u16 = 6; // artifact: "Sacrifice a creature: Add {R}"

const RED: [u32; 1] = [mana::word(mana::key(0, 3, mana::GENERIC), 1)];

const fn creatures(kind: u8, n: u16) -> Leg {
    let mut f = Filter::ANY;
    if kind != leg::SACRIFICE_SELF {
        let m = (ty::CREATURE as u128) << pf::sig::TYPES;
        let c = &mut f.clauses[0];
        (c.mask, c.want, c.patch, f.n) = (m, m, pf::patch::NONE, 1);
    }
    Leg { kind, n, filter: f }
}
const SELF: [Leg; 1] = [creatures(leg::SACRIFICE_SELF, 1)];
const ONE: [Leg; 1] = [creatures(leg::SACRIFICE, 1)];

/// The routine, the spell's red pips, `flex_mana`, and the spell's casting record.
struct Book([Op; 2], u8, bool, [Casting; 1]);
impl Book {
    fn new(red: u8, n: u16, flex: bool) -> Self {
        let mut add = [Op::ZERO; 2];
        assemble("ADD_MANA ctx.controller, k0\nRET", &mut add).unwrap();
        let addl = Casting {
            flags: flag::ADDITIONAL,
            alt: creatures(leg::SACRIFICE, n),
            ..Default::default()
        };
        Self(add, red, flex, [addl])
    }
    fn mana(&self, r: u16, tap: bool, costs: &'static [Leg]) -> Ability<'_> {
        let mut a = Ability::default();
        (a.tap, a.mana, a.costs) = (tap, mana_bit(false, true, false, false), costs);
        (a.effect.ops, a.effect.consts, a.effect.routine) = (&self.0, &RED, r);
        a
    }
}
impl Program for Book {
    fn face(&self, c: u16, _: u8) -> Face {
        let mut f = Face::default();
        f.types = match c {
            GEM..=TREASURE => ty::CREATURE,
            ALTAR => ty::ARTIFACT,
            _ => return f,
        };
        (f.power, f.toughness, f.name) = (1, 1, u32::from(c));
        f
    }
    fn spell(&self, c: u16, _: u8) -> Option<Spell<'_>> {
        let mut s = (c == SPELL).then_some(Spell::EMPTY)?;
        s.cost[3] = self.1;
        (s.ops, s.regs, s.routine) = (&self.0[1..], 1, SPELL);
        Some(s)
    }
    fn ability(&self, card: u16, _: u8, i: u8) -> Option<Ability<'_>> {
        let r = 100 + card;
        match (card, i) {
            (GEM, 0) => Some(self.mana(r, false, &SELF)),
            (ELF, 0) => Some(self.mana(r, true, &[])),
            (TREASURE, 0) => Some(self.mana(r, true, &SELF)),
            (ALTAR, 0) => Some(self.mana(r, false, &ONE)),
            _ => None,
        }
    }
    fn has_casting(&self) -> bool {
        true
    }
    fn casting(&self, card: u16, _: u8) -> &[Casting] {
        if card == SPELL { &self.3 } else { &[] }
    }
    fn features(&self) -> Features {
        let mut f = Features::NONE;
        f.flex_mana = self.2;
        f
    }
}

type St = n4::Store;

/// Whether the first seat to get priority, with `cards` on the battlefield and the spell in
/// hand, is offered the cast.
fn listed(cards: &[u16], red: u8, n: u16, flex: bool) -> bool {
    let (mut g, mut d) = (Box::new(St::EMPTY), Box::new(n4::Derived::ZERO));
    let x = &mut *Box::new(Scratch::ZERO);
    let book = Book::new(red, n, flex);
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

/// CR 601.2h, 118.3: one permanent cannot be both the creature the spell sacrifices and a mana
/// source that sacrifices itself (or is sacrificed by another source); a creature that taps for
/// mana is still there to sacrifice. `(battlefield, red pips, creatures sacrificed, listed)`.
#[test]
fn a_sacrificed_creature_is_kept_out_of_the_mana_that_takes_it() {
    let cases: &[(&[u16], u8, u16, bool)] = &[
        (&[GEM], 1, 1, false),
        (&[GEM, BODY], 1, 1, true),
        (&[ELF], 1, 1, true),
        (&[TREASURE], 1, 1, false),
        (&[TREASURE, BODY], 1, 1, true),
        (&[ALTAR, BODY], 1, 1, false),
        (&[ALTAR, BODY, BODY], 1, 1, true),
        (&[GEM, GEM], 2, 1, false),
        (&[GEM, GEM, GEM], 2, 1, true),
        (&[GEM, ELF], 2, 1, true),
        (&[GEM, BODY], 1, 2, false),
        (&[GEM, BODY, BODY], 1, 2, true),
    ];
    for flex in [false, true] {
        for &(cards, red, n, want) in cases {
            let got = listed(cards, red, n, flex);
            assert_eq!(got, want, "{cards:?} red={red} sacrifice={n} flex={flex}");
        }
    }
}
