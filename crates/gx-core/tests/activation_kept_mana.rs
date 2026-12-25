//! An activated ability whose cost sacrifices a creature, or puts counters on one, beside the
//! mana sources that could pay for it (CR 602.2b, 601.2g, 601.2h, 118.3; #6399): the listing
//! keeps the permanents the leg takes before it counts the mana. A kept permanent still taps for
//! mana, since the leg is paid after the mana, but a mana ability that sacrifices it, or another
//! source's sacrifice leg that would take it, is not there. Invented cards only; zero
//! allocations.

gx_alloc::install!();

use gx_compile::layout::types as ty;
use gx_core::control::{Ctx, DecisionKind, Env, Outcome, StoreRng, apply, game, step};
use gx_core::legal::{self, class, class_of};
use gx_prog::filter::{self as pf, Filter};
use gx_prog::op::{assemble, d02_ir_program_filters::Op};
use gx_prog::spell::{Ability, Leg, leg, mana_bit};
use gx_prog::spell_legs;
use gx_state::event::{Event, mana};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_state::{journal::Undo, rng::Xoshiro256, scratch::n4::Scratch, store::n4};
use gx_view::ce::part::{Face, Program, features::Features};

const HOST: u16 = 1; // artifact: "{g}, <leg>: no effect"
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
const SAC_OTHER: [Leg; 1] = [creatures(leg::SACRIFICE_OTHER, 1)];
const READ_TOUGHNESS: [Leg; 1] = [creatures(spell_legs::SACRIFICE_TOUGHNESS, 1)];
const READ_OTHER_POWER: [Leg; 1] = [creatures(leg::SACRIFICE_OTHER_POWER, 1)];
const BLIGHT_TWO: [Leg; 1] = [creatures(spell_legs::BLIGHT, 2)];

/// The mana routine, the empty routine, the host's generic pips and leg, and `flex_mana`.
struct Book([Op; 2], [Op; 1], u8, &'static [Leg], bool);
impl Book {
    fn new(generic: u8, host: &'static [Leg], flex: bool) -> Self {
        let (mut add, mut ret) = ([Op::ZERO; 2], [Op::ZERO; 1]);
        assemble("ADD_MANA ctx.controller, k0\nRET", &mut add).unwrap();
        assemble("RET", &mut ret).unwrap();
        Self(add, ret, generic, host, flex)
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
            HOST | ALTAR => ty::ARTIFACT,
            _ => return f,
        };
        (f.power, f.toughness, f.name) = (3, 3, u32::from(c));
        f
    }
    fn ability(&self, card: u16, _: u8, i: u8) -> Option<Ability<'_>> {
        let r = 100 + card;
        match (card, i) {
            (HOST, 0) => {
                let mut a = Ability::default();
                a.cost[7] = self.2;
                a.costs = self.3;
                (a.effect.ops, a.effect.routine) = (&self.1, r);
                Some(a)
            }
            (GEM, 0) => Some(self.mana(r, false, &SELF)),
            (ELF, 0) => Some(self.mana(r, true, &[])),
            (TREASURE, 0) => Some(self.mana(r, true, &SELF)),
            (ALTAR, 0) => Some(self.mana(r, false, &ONE)),
            _ => None,
        }
    }
    fn features(&self) -> Features {
        let mut f = Features::NONE;
        f.flex_mana = self.4;
        f
    }
}

type St = n4::Store;

/// Whether the first seat to get priority, with the host and `cards` on the battlefield, is
/// offered the host's ability.
fn listed(cards: &[u16], generic: u8, host: &'static [Leg], flex: bool) -> bool {
    let (mut g, mut d) = (Box::new(St::EMPTY), Box::new(n4::Derived::ZERO));
    let x = &mut *Box::new(Scratch::ZERO);
    let book = Book::new(generic, host, flex);
    let decks = [&[BODY; 20][..]; 4];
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
            for (k, &card) in core::iter::once(&HOST).chain(cards).enumerate() {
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
        class_of(legal::nth(&mut cx, f, k, i.into()).unwrap()) == class::ACTIVATE
    });
    assert_eq!(armed.disarm(), 0);
    hit
}

/// CR 601.2h, 118.3: one permanent cannot be both the creature the ability's cost takes and a
/// mana source that sacrifices itself (or is sacrificed by another source); a creature that
/// taps for mana is still there for the cost. `(battlefield, generic pips, leg, listed)`.
#[test]
fn a_creature_the_cost_takes_is_kept_out_of_the_mana_that_takes_it() {
    let cases: &[(&[u16], u8, &'static [Leg], bool)] = &[
        // Two sources that each sacrifice themselves: one is the cost's (seed 1161's shape).
        (&[GEM, TREASURE], 2, &SAC_OTHER, false),
        (&[GEM, TREASURE], 1, &SAC_OTHER, true),
        (&[GEM, GEM, TREASURE], 2, &SAC_OTHER, true),
        (&[GEM], 1, &SAC_OTHER, false),
        (&[GEM, BODY], 1, &SAC_OTHER, true),
        // An outlet whose only creature is the cost's (seed 6940's shape).
        (&[ALTAR, BODY], 1, &ONE, false),
        (&[ALTAR, BODY, BODY], 1, &ONE, true),
        (&[ALTAR, BODY, BODY], 2, &ONE, false),
        (&[ELF], 1, &ONE, true),
        // A sacrifice whose toughness or power the effect reads.
        (&[ALTAR, BODY], 1, &READ_TOUGHNESS, false),
        (&[ALTAR, BODY, BODY], 1, &READ_TOUGHNESS, true),
        (&[ALTAR, BODY, BODY], 2, &READ_TOUGHNESS, false),
        (&[ELF], 1, &READ_TOUGHNESS, true),
        (&[GEM, TREASURE], 2, &READ_OTHER_POWER, false),
        (&[GEM, GEM, TREASURE], 2, &READ_OTHER_POWER, true),
        // Counters on the only creature, which taps for mana or feeds an outlet (seed 4336's).
        (&[ELF, ALTAR], 2, &BLIGHT_TWO, false),
        (&[ELF, ALTAR], 1, &BLIGHT_TWO, true),
        (&[ELF, ALTAR, BODY], 2, &BLIGHT_TWO, true),
        (&[GEM], 1, &BLIGHT_TWO, false),
        (&[GEM, BODY], 1, &BLIGHT_TWO, true),
    ];
    for flex in [false, true] {
        for &(cards, generic, host, want) in cases {
            let got = listed(cards, generic, host, flex);
            assert_eq!(
                got, want,
                "{cards:?} generic={generic} leg={} flex={flex}",
                host[0].kind
            );
        }
    }
}
