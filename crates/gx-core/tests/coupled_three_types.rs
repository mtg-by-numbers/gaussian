//! A mana ability that costs mana and adds three types at once is counted in
//! the potential as all three (CR 106.1, 601.2g, 605.1a, 605.3a; #6335).
//!
//! Invented cards only: "Grove" (`{T}`: add `{G}`), "Slate" (`{T}`: add
//! `{C}`), "Triad" (`{2}, {T}`,
//! sacrifice it: add `{U}{B}{R}`, three words, more than a coupled entry holds
//! as words) and "Quint" (`{5}, {T}`, sacrifice it: add one of each colour),
//! and a library of instants whose cost each case sets. Every engine call runs
//! armed: zero allocations.

gx_alloc::install!();

use gx_compile::layout::types as ty;
use gx_core::control::game::{self, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::legal::{Sink, class, class_of};
use gx_prog::filter::Filter;
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Ability, GENERIC, Leg, Pips, Spell, Timing, leg, mana_bit};
use gx_state::event::{Event, mana as emana};
use gx_state::journal::Undo;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::n4;
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::features::Features;
use gx_view::ce::part::{Face, Part, Program, Static};

type St = n4::Store;
type Dv = n4::Derived;
type Cx<'a, 'e> = Ctx<'a, 'e, Undo, (), St, StoreRng>;

const SPELL: u16 = 1;
const GROVE: u16 = 2;
const TRIAD: u16 = 3;
const QUINT: u16 = 4;
const SLATE: u16 = 5;

const SPELL_ROUTINE: u16 = 50;
const ROUTINES: u16 = 100;

const fn colour(t: u8) -> u32 {
    emana::word(emana::key(0, t, emana::GENERIC), 1)
}
const ONE_G: [u32; 1] = [colour(4)];
const ONE_C: [u32; 1] = [colour(5)];
const U_B_R: [u32; 3] = [colour(1), colour(2), colour(3)];
const W_U_B_R_G: [u32; 5] = [colour(0), colour(1), colour(2), colour(3), colour(4)];
const SAC_SELF: [Leg; 1] = [Leg {
    kind: leg::SACRIFICE_SELF,
    n: 1,
    filter: Filter::ANY,
}];

/// A cost of `generic` and `typed` units of each type in W, U, B, R, G order.
const fn pips(generic: u8, typed: [u8; 5]) -> Pips {
    let mut p = [0u8; 8];
    p[GENERIC] = generic;
    let mut t = 0;
    while t < 5 {
        p[t] = typed[t];
        t += 1;
    }
    p
}

struct Book {
    ret: [Op; 2],
    add: [Op; 3],
    add3: [Op; 5],
    add5: [Op; 7],
    cost: Pips,
}

impl Book {
    fn new(cost: Pips) -> Self {
        let adds = |n: usize, out: &mut [Op]| {
            let text = "ADD_MANA ctx.controller, k0\nADD_MANA ctx.controller, k1\n\
                        ADD_MANA ctx.controller, k2\nADD_MANA ctx.controller, k3\n\
                        ADD_MANA ctx.controller, k4\n";
            let lines: Vec<&str> = text.lines().map(str::trim).take(n).collect();
            assemble(&format!("{}\nRET", lines.join("\n")), out).unwrap();
        };
        let mut ret = [Op::ZERO; 2];
        assemble("RET", &mut ret).unwrap();
        let (mut add, mut add3, mut add5) = ([Op::ZERO; 3], [Op::ZERO; 5], [Op::ZERO; 7]);
        adds(1, &mut add);
        adds(3, &mut add3);
        adds(5, &mut add5);
        Self {
            ret,
            add,
            add3,
            add5,
            cost,
        }
    }

    fn spell(&self) -> Spell<'_> {
        Spell {
            cost: self.cost,
            timing: Timing::Instant,
            ops: &self.ret,
            regs: 1,
            routine: SPELL_ROUTINE,
            ..Spell::EMPTY
        }
    }

    /// `{T}` and `cost`, with the legs `costs`: add the words of `consts`.
    fn mana<'a>(
        &'a self,
        routine: u16,
        (ops, consts): (&'a [Op], &'a [u32]),
        cost: Pips,
        costs: &'static [Leg],
    ) -> Ability<'a> {
        Ability {
            any_player: false,
            cost,
            tap: true,
            mana: mana_bit(false, true, false, false),
            effect: Spell {
                ops,
                consts,
                routine,
                ..Spell::EMPTY
            },
            costs,
            identity: 0,
            zone: 0,
        }
    }

    fn ability_of(&self, card: u16, i: u8) -> Option<Ability<'_>> {
        let r = ROUTINES + 8 * card + u16::from(i);
        match (card, i) {
            (GROVE, 0) => Some(self.mana(r, (&self.add, &ONE_G), [0; 8], &[])),
            (SLATE, 0) => Some(self.mana(r, (&self.add, &ONE_C), [0; 8], &[])),
            (TRIAD, 0) => Some(self.mana(r, (&self.add3, &U_B_R), pips(2, [0; 5]), &SAC_SELF)),
            (QUINT, 0) => Some(self.mana(r, (&self.add5, &W_U_B_R_G), pips(5, [0; 5]), &SAC_SELF)),
            _ => None,
        }
    }
}

impl Program for Book {
    fn face(&self, card: u16, _: u8) -> Face {
        let types = match card {
            GROVE | SLATE => ty::LAND,
            TRIAD | QUINT => ty::ARTIFACT,
            _ => return Face::default(),
        };
        Face {
            types,
            name: u32::from(card),
            ..Face::default()
        }
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }
    fn part(&self, _: u16, _: u8) -> Option<Part> {
        None
    }
    fn spell(&self, card: u16, _: u8) -> Option<Spell<'_>> {
        (card == SPELL).then(|| self.spell())
    }
    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        (r == SPELL_ROUTINE).then(|| self.spell())
    }
    fn ability(&self, card: u16, _: u8, i: u8) -> Option<Ability<'_>> {
        self.ability_of(card, i)
    }
    fn ability_by_routine(&self, r: u16) -> Option<Ability<'_>> {
        let k = r.checked_sub(ROUTINES)?;
        self.ability_of(k / 8, (k % 8) as u8)
    }
    fn features(&self) -> Features {
        Features::NONE
    }
}

const DECK: [u16; 20] = [SPELL; 20];

/// A started four-seat game whose library spells cost `cost`.
struct W {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    book: Book,
    next: u16,
}

impl W {
    fn new(cost: Pips) -> Self {
        let mut g = Box::new(St::EMPTY);
        g.set_rng(&Xoshiro256::from_seed(7));
        let mut w = Self {
            g,
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            book: Book::new(cost),
            next: 400,
        };
        let decks: [&[u16]; 4] = [&DECK; 4];
        w.with(|cx| {
            let setup = Setup {
                decks: &decks,
                life: 20,
                format: 0,
            };
            game::start(cx, &setup).unwrap();
        });
        let _ = w.to(DecisionKind::Priority);
        w
    }

    fn with<R>(&mut self, f: impl FnOnce(&mut Cx<'_, '_>) -> R) -> R {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut log = ();
        let mut cx = Cx::new(&mut *self.g, &mut *self.d, &mut log, &mut env);
        let armed = gx_alloc::check::arm();
        let r = f(&mut cx);
        assert_eq!(armed.disarm(), 0, "the engine allocated");
        r
    }

    fn step(&mut self) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let armed = gx_alloc::check::arm();
        let r =
            step::<Undo, (), St, StoreRng>(&mut self.g, &mut self.d, &mut (), &mut env).unwrap();
        assert_eq!(armed.disarm(), 0, "step allocated");
        r
    }

    fn apply(&mut self, d: &Decision, i: u16) -> Decision {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let armed = gx_alloc::check::arm();
        let r =
            apply::<Undo, (), St, StoreRng>(&mut self.g, &mut self.d, &mut (), &mut env, d.tag, i)
                .unwrap();
        assert_eq!(armed.disarm(), 0, "apply allocated");
        decision(r)
    }

    fn to(&mut self, kind: DecisionKind) -> Decision {
        let mut d = decision(self.step());
        for _ in 0..2000 {
            if d.kind == kind {
                return d;
            }
            d = self.apply(&d, 0);
        }
        panic!("no {kind:?}");
    }

    fn active(&mut self) -> u8 {
        gx_core::control::step::active(&mut *self.g)
    }

    /// Puts `card` on the battlefield under `owner`, untapped and not
    /// summoning sick.
    fn create(&mut self, card: u16, owner: u8) {
        let slot = self.next;
        self.next += 1;
        let ev = Event::zone_move(
            0,
            u32::from(slot),
            pack_dest(zone::battlefield(n4::N), Pos::Bottom),
            Cause::Create,
        )
        .with_b(u32::from(card) | u32::from(owner) << 24);
        let r = gx_state::event::emit::<Undo, (), St>(&mut self.g, &mut self.d, &mut (), &ev, &[])
            .unwrap();
        self.g.slots[usize::from(r.slot)].set_controller(owner);
        self.g.slots[usize::from(r.slot)].status &= !status::SICK;
    }

    /// The active seat's next priority decision.
    fn priority(&mut self) -> Decision {
        let a = self.active();
        let mut d = decision(self.step());
        for _ in 0..2000 {
            d = self.apply(&d, 0);
            if d.kind == DecisionKind::Priority && d.seat == a {
                return d;
            }
        }
        panic!("no priority");
    }
}

fn decision(o: Outcome) -> Decision {
    match o {
        Outcome::Decision(d) => {
            assert!(d.count > 0, "a decision with no option: {d:?}");
            d
        }
        other => panic!("{other:?}"),
    }
}

/// Whether the active seat's priority lists a cast of the spell costing
/// `cost` with `cards` on its battlefield.
fn cast_listed(cost: Pips, cards: &[u16]) -> bool {
    let mut w = W::new(cost);
    let a = w.active();
    for &c in cards {
        w.create(c, a);
    }
    let d = w.priority();
    w.with(|cx| {
        let (mut buf, f) = ([0u32; 32], cx.frame(d.frame).unwrap());
        let mut sink = Sink::all(&mut buf);
        gx_core::legal::enumerate(cx, f, d.kind, &mut sink);
        let n = sink.count() as usize;
        buf[..n].iter().any(|&c| class_of(c) == class::CAST)
    })
}

/// CR 601.2g, 605.1a, 605.3a: two lands pay Triad's `{2}` and it adds
/// `{U}{B}{R}`, so `{R}` and `{U}{B}{R}` are listed; `{R}{R}` and
/// `{U}{B}{R}{G}` (the lands went into its cost) are not, nor is anything
/// with one land.
#[test]
fn a_paid_source_of_three_types_adds_all_three() {
    let two = [GROVE, GROVE, TRIAD];
    for (c, cards, want, label) in [
        (pips(0, [0, 0, 0, 1, 0]), &two[..], true, "{R}"),
        (pips(0, [0, 1, 1, 1, 0]), &two[..], true, "{U}{B}{R}"),
        (pips(1, [0, 0, 1, 1, 0]), &two[..], true, "{1}{B}{R}"),
        (pips(0, [0, 0, 0, 2, 0]), &two[..], false, "{R}{R}"),
        (pips(0, [0, 1, 1, 1, 1]), &two[..], false, "{U}{B}{R}{G}"),
        (pips(0, [0, 0, 0, 1, 0]), &[GROVE, TRIAD][..], false, "one land"),
    ] {
        assert_eq!(cast_listed(c, cards), want, "{label}");
    }
}

/// CR 106.1, 605.1a: five colourless lands pay Quint's `{5}` and it adds one
/// of each colour: `{W}{U}{B}{R}{G}` is listed, `{G}{G}` is not, and with a
/// sixth land that adds `{G}` it is (that `{G}` beside Quint's).
#[test]
fn a_paid_source_of_five_colours_adds_one_of_each() {
    let five = [SLATE, SLATE, SLATE, SLATE, SLATE, QUINT];
    let six = [SLATE, SLATE, SLATE, SLATE, SLATE, GROVE, QUINT];
    assert!(cast_listed(pips(0, [1; 5]), &five), "WUBRG");
    assert!(cast_listed(pips(0, [1, 0, 0, 0, 0]), &five), "W");
    assert!(!cast_listed(pips(0, [0, 0, 0, 0, 2]), &five), "GG of five");
    assert!(!cast_listed(pips(1, [1; 5]), &five), "1WUBRG of five");
    assert!(cast_listed(pips(0, [0, 0, 0, 0, 2]), &six), "GG of six");
}
