//! A tap of X permanents as a cost (`spell_legs::TAP_UNTAPPED_X`, CR 107.3a,
//! 602.2b): X runs to what the whole cost leaves, and every X offered is paid.

gx_alloc::install!();

use gx_compile::layout::types::ARTIFACT;
use gx_core::control::activate;
use gx_core::control::game::{self, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::legal::{self, class, code};
use gx_prog::filter::{Clause, Filter, sig};
use gx_prog::op::{assemble, d02_ir_program_filters::Op};
use gx_prog::spell::{Ability, Leg, Spell, Timing, leg, mana_bit};
use gx_prog::spell_legs::TAP_UNTAPPED_X;
use gx_state::event::{Event, EventKind as K, mana};
use gx_state::journal::NoJournal;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Program};

type J = NoJournal;
type St = n4::Store;

/// An artifact with three abilities gaining X life: 0 taps X untapped
/// artifacts; 1 adds its own `{T}`; 2 adds an `{X}` of mana too.
const DIAL: u16 = 1;
const ROCK: u16 = 2; // no ability
const STONE: u16 = 3; // `{T}`: add one mana
const ONE: [u32; 1] = [mana::word(mana::key(0, 3, mana::GENERIC), 1)];

fn artifacts() -> Filter {
    let mut f = Filter::ANY;
    let ty = u128::from(ARTIFACT) << sig::TYPES;
    f.clauses[0] = Clause { mask: ty, want: ty, ..Clause::default() };
    f.n = 1;
    f.with_reads()
}

struct Book {
    x_life: [Op; 3],
    add: [Op; 3],
    tap: [Leg; 1],
    tap_mana: [Leg; 2],
}

impl Book {
    fn new() -> Self {
        let (mut x_life, mut add) = ([Op::ZERO; 3], [Op::ZERO; 3]);
        assemble("GAIN_LIFE ctx.controller, ctx.x\nRET", &mut x_life).unwrap();
        assemble("ADD_MANA ctx.controller, k0\nRET", &mut add).unwrap();
        let tap = Leg { kind: TAP_UNTAPPED_X, n: 1, filter: artifacts() };
        let x_mana = Leg { kind: leg::X_MANA, n: 1, filter: Filter::ANY };
        Self { x_life, add, tap: [tap], tap_mana: [x_mana, tap] }
    }

    fn by_routine(&self, routine: u16) -> Option<Ability<'_>> {
        let mk = |ops, consts, costs, tap, mana| Ability {
            any_player: false,
            cost: [0; 8],
            tap,
            mana,
            effect: Spell { ops, consts, timing: Timing::Instant, routine, regs: 1, ..Spell::EMPTY },
            costs,
            identity: 0,
            zone: 0,
        };
        let m = mana_bit(false, true, false, false);
        match routine {
            0 => Some(mk(&self.x_life, &[], &self.tap, false, false)),
            1 => Some(mk(&self.x_life, &[], &self.tap, true, false)),
            2 => Some(mk(&self.x_life, &[], &self.tap_mana, true, false)),
            3 => Some(mk(&self.add, &ONE, &[], true, m)),
            _ => None,
        }
    }
}

impl Program for Book {
    fn face(&self, card: u16, _: u8) -> Face {
        let types = if matches!(card, DIAL | ROCK | STONE) { ARTIFACT } else { 0 };
        Face { types, ..Face::default() }
    }
    fn ability(&self, card: u16, _: u8, i: u8) -> Option<Ability<'_>> {
        match (card, i) {
            (DIAL, i @ 0..=2) => self.by_routine(u16::from(i)),
            (STONE, 0) => self.by_routine(3),
            _ => None,
        }
    }
    fn ability_by_routine(&self, routine: u16) -> Option<Ability<'_>> {
        self.by_routine(routine)
    }
}

struct World {
    g: Box<St>,
    d: Box<n4::Derived>,
    x: Box<Scratch>,
    book: Book,
}

impl World {
    /// Seat 0's first main phase with `cards` (owner, card) on the battlefield.
    fn at_main(cards: &[(u8, u16)]) -> (Self, Vec<ObjRef>, Decision) {
        let mut w = Self {
            g: Box::new(St::EMPTY),
            d: Box::new(n4::Derived::ZERO),
            x: Box::new(Scratch::ZERO),
            book: Book::new(),
        };
        w.g.set_rng(&Xoshiro256::from_seed(7));
        let decks: [&[u16]; 2] = [&[6; 20]; 2];
        w.with(|cx| {
            game::start(cx, &Setup { decks: &decks, life: 20, format: 0 }).unwrap();
        });
        let objs = cards.iter().map(|&(s, c)| w.put(s, c)).collect();
        let mut dec = w.go(None);
        while !(dec.kind == DecisionKind::Priority && dec.seat == 0) {
            dec = w.go(Some((&dec, 0)));
        }
        (w, objs, dec)
    }

    fn with<R>(&mut self, f: impl FnOnce(&mut Ctx<'_, '_, J, (), St, StoreRng>) -> R) -> R {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut log = ();
        f(&mut Ctx::new(&mut *self.g, &mut *self.d, &mut log, &mut env))
    }

    fn put(&mut self, seat: u8, card: u16) -> ObjRef {
        let slot = (0..self.g.slots.len()).find(|&i| zone::bit(&self.g.free, i)).unwrap() as u16;
        let ev = Event::new(K::ZoneMove, 0)
            .with_a(u32::from(slot))
            .with_b(u32::from(card) | (u32::from(seat) << 24))
            .with_c(pack_dest(zone::battlefield(4), Pos::Top))
            .with_cause(Cause::Create as u8);
        gx_state::event::emit::<J, _, _>(&mut *self.g, &mut *self.d, &mut (), &ev, &[]).unwrap()
    }

    fn tap(&mut self, o: ObjRef) {
        let ev = Event::tap(0, o.to_u32());
        gx_state::event::emit::<J, _, _>(&mut *self.g, &mut *self.d, &mut (), &ev, &[]).unwrap();
    }

    /// The next decision: after the game's start (`None`) or `answer`'s action.
    fn go(&mut self, answer: Option<(&Decision, u16)>) -> Decision {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let (g, d) = (&mut self.g, &mut self.d);
        let out = match answer {
            None => step::<J, (), St, StoreRng>(g, d, &mut (), &mut env),
            Some((dec, i)) => apply::<J, (), St, StoreRng>(g, d, &mut (), &mut env, dec.tag, i),
        };
        match out.unwrap() {
            Outcome::Decision(dec) => dec,
            other => panic!("expected decision, got {other:?}"),
        }
    }

    fn codes(&mut self, dec: &Decision) -> Vec<u32> {
        let (posing, kind) = (dec.frame, dec.kind);
        (0..dec.count)
            .map(|i| {
                self.with(|cx| {
                    let f = cx.frame(posing).unwrap();
                    legal::nth(cx, f, kind, u32::from(i)).unwrap()
                })
            })
            .collect()
    }

    fn find_code(&mut self, dec: &Decision, want: u32) -> Option<u16> {
        self.codes(dec).iter().position(|&c| c == want).map(|i| i as u16)
    }

    fn apply_code(&mut self, dec: &Decision, want: u32) -> Decision {
        let i = self.find_code(dec, want).unwrap_or_else(|| panic!("{want:#x} not offered"));
        self.go(Some((dec, i)))
    }

    /// Activates ability `i` of `o`: X's announcement, or `None` when not offered.
    fn activate(&mut self, dec: &Decision, o: ObjRef, i: u8) -> Option<Decision> {
        let act = code(class::ACTIVATE, activate::operand(o.slot, i));
        self.find_code(dec, act).map(|_| self.apply_code(dec, act))
    }

    /// The X values `dec` (an announcement) offers.
    fn xs(&mut self, dec: &Decision) -> Vec<u32> {
        assert_eq!(dec.kind, DecisionKind::Choose, "X is announced first");
        self.codes(dec).iter().map(|&c| c & 0xFFFF).collect()
    }

    /// Answers X, then each decision with its `pick`th action (`count` less
    /// one for the last) until priority returns, passes it out, and gives
    /// seat 0's life.
    fn pay_x(&mut self, dec: &Decision, x: u32, last: bool) -> i32 {
        let mut dec = self.apply_code(dec, code(class::CHOOSE, x));
        for _ in 0..64 {
            if dec.kind == DecisionKind::Priority {
                let pass = code(class::PASS, 0);
                let d = self.apply_code(&dec, pass);
                self.apply_code(&d, pass);
                return self.g.seats[0].life;
            }
            let i = if last { dec.count - 1 } else { 0 };
            dec = self.go(Some((&dec, i)));
        }
        panic!("the activation never ended");
    }
}

/// CR 107.5, 602.2b: X runs to the untapped artifacts the activator controls:
/// the source counts unless its own `{T}` taps it; a tapped one, a foe's not.
#[test]
fn x_runs_to_the_untapped_artifacts() {
    for (ability, most) in [(0, 3), (1, 2)] {
        let cards = [(0, DIAL), (0, ROCK), (0, ROCK), (0, ROCK), (1, ROCK)];
        let (mut w, o, dec) = World::at_main(&cards);
        w.tap(o[3]);
        let a = w.activate(&dec, o[0], ability).expect("offered");
        assert_eq!(w.xs(&a), (0..=most).collect::<Vec<_>>(), "ability {ability}");
    }
}

/// CR 601.2g, 601.2h: a stone tapped for the `{X}` is not tapped again for the
/// cost: four stones and the dial's own `{T}` allow X of 2 at most. Every X
/// offered is paid to the end, taking either the first or the last action
/// offered at each decision (the mana window included).
#[test]
fn a_permanent_is_not_counted_for_mana_and_for_the_tap() {
    let cards = [(0, DIAL), (0, STONE), (0, STONE), (0, STONE), (0, STONE)];
    let (mut w, o, dec) = World::at_main(&cards);
    let a = w.activate(&dec, o[0], 2).expect("offered");
    let xs = w.xs(&a);
    assert_eq!(xs, [0, 1, 2]);
    for (x, last) in xs.iter().flat_map(|&x| [(x, false), (x, true)]) {
        let (mut w, o, dec) = World::at_main(&cards);
        let a = w.activate(&dec, o[0], 2).expect("offered");
        assert_eq!(w.pay_x(&a, x, last), 20 + x as i32, "X {x}");
    }
}
