//! Which mana of the pool pays a cost is the payer's to say (CR 118.3a, 601.2h, 602.2b, 605.3a;
//! #6767, #6945): a spell of `{1}` or `{G}{G}` and a permanent of `{1}, {T}: add {G}{U}`, with the
//! pool given. What the question lists, what each answer spends, its undo, that it is worked out
//! from the position alone, and that automatic payment asks nothing. Zero allocations.

gx_alloc::install!();

use gx_core::control::activate::operand;
use gx_core::control::game::{self, Options, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::legal::{class, class_of, code, fill, nth};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Ability, Spell, Timing, mana_bit};
use gx_state::event::emit::set_decision;
use gx_state::event::{Event, EventKind, mana, open_mark, rollback};
use gx_state::journal::Undo;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::n4;
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Part, Program, Static};

type St = n4::Store;
type Dv = n4::Derived;
type J = Undo;

const SPELL: u16 = 1;
/// `{1}, {T}: add {G}{U}`.
const SIGNET: u16 = 2;
const SIGNET_AT: u32 = 300;

const fn unit(ty: u8) -> u32 {
    mana::word(mana::key(0, ty, mana::GENERIC), 1)
}
const B: u32 = unit(2);
const R: u32 = unit(3);
const G: u32 = unit(4);
const KGU: [u32; 2] = [G, unit(1)];
const ONE: [u8; 8] = [0, 0, 0, 0, 0, 0, 0, 1];
const TWO: [u8; 8] = [0, 0, 0, 0, 0, 0, 0, 2];
const GG: [u8; 8] = [0, 0, 0, 0, 2, 0, 0, 0];
const DECK: [u16; 20] = [SPELL; 20];

struct Book {
    spell: [Op; 2],
    two: [Op; 4],
    cost: [u8; 8],
}

impl Program for Book {
    fn face(&self, _: u16, _: u8) -> Face {
        Face::default()
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }
    fn part(&self, _: u16, _: u8) -> Option<Part> {
        None
    }
    fn spell(&self, card: u16, _: u8) -> Option<Spell<'_>> {
        (card == SPELL).then_some(Spell {
            cost: self.cost,
            timing: Timing::Instant,
            ops: &self.spell,
            regs: 1,
            routine: 7,
            ..Spell::EMPTY
        })
    }
    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        (r == 7).then(|| self.spell(SPELL, 0)).flatten()
    }
    fn ability(&self, card: u16, _: u8, i: u8) -> Option<Ability<'_>> {
        (card == SIGNET && i == 0).then_some(Ability {
            any_player: false,
            cost: ONE,
            tap: true,
            mana: mana_bit(false, true, false, false),
            effect: Spell {
                ops: &self.two,
                consts: &KGU,
                routine: 100,
                ..Spell::EMPTY
            },
            costs: &[],
            identity: 0,
            zone: 0,
        })
    }
    fn ability_by_routine(&self, r: u16) -> Option<Ability<'_>> {
        (r == 100).then(|| self.ability(SIGNET, 0, 0)).flatten()
    }
}

struct World {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    book: Book,
}

impl World {
    /// A started game at a priority decision that lists the cast, its seat with `pool` and,
    /// when `signet`, the permanent.
    fn new(cost: [u8; 8], autopay: bool, pool: &[u32], signet: bool) -> (Self, Decision) {
        let (mut spell, mut two) = ([Op::ZERO; 2], [Op::ZERO; 4]);
        assemble("RET", &mut spell).unwrap();
        assemble(
            "ADD_MANA ctx.controller, k0\nADD_MANA ctx.controller, k1\nRET",
            &mut two,
        )
        .unwrap();
        let mut w = Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            book: Book { spell, two, cost },
        };
        w.g.set_rng(&Xoshiro256::from_seed(3));
        let decks: [&[u16]; 4] = [&DECK; 4];
        w.with(|cx| {
            let setup = Setup {
                decks: &decks,
                life: 20,
                format: 0,
            };
            game::start_with(cx, &setup, Options { autopay }).unwrap();
        });
        let mut d = decision(w.step());
        while d.kind != DecisionKind::Priority {
            d = decision(w.apply(&d, 0));
        }
        w.with(|cx| {
            let b = cx.batch().unwrap();
            if signet {
                let to = pack_dest(zone::battlefield(4), Pos::Bottom);
                let ev =
                    Event::zone_move(b, SIGNET_AT, to, Cause::Create).with_b(u32::from(SIGNET));
                cx.emit_with(&ev, &[]).unwrap();
            }
            for &u in pool {
                let ev = Event::new(EventKind::AddMana, b)
                    .with_seat(d.seat)
                    .with_c(u);
                cx.emit_with(&ev, &[]).unwrap();
            }
        });
        w.g.slots[SIGNET_AT as usize].set_controller(d.seat);
        // The decision is posed again, with as many answers as there now are.
        let d = w.with(|cx| {
            let f = cx.frame(d.frame).unwrap();
            let n = fill(cx, f, d.kind) as u16;
            let (a, b) = set_decision(d.seat, d.answerer, d.kind as u8, 0, d.frame, n);
            let ev = Event::new(EventKind::SetDecision, 0).with_a(a).with_b(b);
            cx.emit_with(&ev, &[]).unwrap();
            cx.decision().unwrap().unwrap()
        });
        (w, d)
    }
    fn with<T>(&mut self, f: impl FnOnce(&mut Ctx<'_, '_, J, (), St, StoreRng>) -> T) -> T {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut log = ();
        let mut cx =
            Ctx::<J, (), St, StoreRng>::new(&mut *self.g, &mut *self.d, &mut log, &mut env);
        f(&mut cx)
    }
    fn step(&mut self) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        step::<J, (), St, StoreRng>(&mut self.g, &mut self.d, &mut (), &mut env).unwrap()
    }
    fn apply(&mut self, d: &Decision, i: u16) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        apply::<J, (), St, StoreRng>(&mut self.g, &mut self.d, &mut (), &mut env, d.tag, i).unwrap()
    }
    /// The codes `d` lists.
    fn codes(&mut self, d: &Decision) -> ([u32; 16], usize) {
        let (mut out, n) = ([0; 16], usize::from(d.count));
        for (i, c) in out.iter_mut().enumerate().take(n) {
            *c = self.with(|cx| {
                let f = cx.frame(d.frame).unwrap();
                nth(cx, f, d.kind, i as u32).unwrap()
            });
        }
        (out, n)
    }
    fn answer(&mut self, d: &Decision, want: u32) -> Outcome {
        let (codes, n) = self.codes(d);
        let i = codes[..n].iter().position(|&c| c == want).expect("listed");
        self.apply(d, i as u16)
    }
    fn cast(&mut self, d: &Decision) -> Decision {
        let (codes, n) = self.codes(d);
        let i = codes[..n]
            .iter()
            .position(|&c| class_of(c) == class::CAST)
            .expect("listed");
        decision(self.apply(d, i as u16))
    }
    /// The units of colour `ty` in the pool of `seat`.
    fn has(&mut self, seat: u8, ty: u8) -> u16 {
        let pool = self.with(|cx| gx_core::mana::pool(cx.g, seat));
        let of = pool
            .iter()
            .filter(|&&c| mana::count(c) > 0 && mana::ty(mana::key_of(c)) == ty);
        of.map(|&c| mana::count(c)).sum()
    }
}

fn decision(o: Outcome) -> Decision {
    match o {
        Outcome::Decision(d) => d,
        other => panic!("{other:?}"),
    }
}

fn spend_question(d: &Decision, seat: u8) -> bool {
    (d.kind, d.seat, d.count) == (DecisionKind::Choose, seat, 2)
}

/// `{1}` from `{B}{R}`: two options, and each leaves the other unit (CR 118.3a, 601.2h).
#[test]
fn each_answer_leaves_the_other_mana() {
    let mut left = [(0, 0); 2];
    for (i, l) in left.iter_mut().enumerate() {
        let (mut w, d) = World::new(ONE, false, &[B, R], false);
        let seat = d.seat;
        let armed = gx_alloc::check::arm();
        let q = w.cast(&d);
        assert!(spend_question(&q, seat));
        let next = decision(w.apply(&q, i as u16));
        assert_eq!(armed.disarm(), 0);
        assert_eq!((next.kind, next.seat), (DecisionKind::Priority, seat));
        *l = (w.has(seat, 2), w.has(seat, 3));
    }
    left.sort_unstable();
    assert_eq!(left, [(0, 1), (1, 0)]);
}

/// Nothing is asked where one kind of mana is there, where all of it is spent, or with automatic
/// payment (CR 118.3a).
#[test]
fn one_way_to_pay_asks_nothing() {
    let cases: [([u8; 8], bool, &[u32]); 4] = [
        (ONE, false, &[B, B]),
        (TWO, false, &[B, R]),
        (GG, false, &[G, G, R]),
        (ONE, true, &[B, R]),
    ];
    for (cost, auto, pool) in cases {
        let (mut w, d) = World::new(cost, auto, pool, false);
        let next = w.cast(&d);
        assert_eq!(next.kind, DecisionKind::Priority, "{cost:?} {auto}");
    }
}

/// An answer undone leaves the position as it was, the question with it (CR 734.1): every byte of
/// the store, the same list, and the other answer still works.
#[test]
fn an_undone_answer_asks_again() {
    let (mut w, d) = World::new(ONE, false, &[B, R], false);
    let seat = d.seat;
    let mut q = w.cast(&d);
    let (codes, before) = (w.codes(&q), w.g.clone());
    for i in 0..2 {
        let h = open_mark::<J, (), St>(&mut w.g, &()).unwrap();
        let next = decision(w.apply(&q, i));
        assert_eq!(next.kind, DecisionKind::Priority);
        let mut keeps = [];
        rollback::<J, (), St>(&mut w.g, &mut w.d, &mut (), h, &mut keeps, &[]).unwrap();
        assert!(*w.g == *before, "the store differs after the undo");
        let again = decision(w.step());
        assert!(spend_question(&again, seat));
        assert_eq!(w.codes(&again), codes);
        q = again;
    }
}

/// The list is worked out from the position: a copy of the store with nothing derived poses the
/// same question.
#[test]
fn a_copy_of_the_position_asks_the_same() {
    let (mut w, d) = World::new(ONE, false, &[B, R], false);
    let q = w.cast(&d);
    let codes = w.codes(&q);
    let book = Book {
        spell: w.book.spell,
        two: w.book.two,
        cost: w.book.cost,
    };
    let mut c = World {
        g: w.g.clone(),
        d: Box::new(Dv::ZERO),
        x: Box::new(Scratch::ZERO),
        book,
    };
    let same = decision(c.step());
    assert_eq!(
        (same.kind, same.seat, same.count),
        (q.kind, q.seat, q.count)
    );
    assert_eq!(c.codes(&same), codes);
}

/// Inside a payment of `{G}{G}` with `{G}{R}` there, the permanent's `{1}` can only take the
/// `{R}`: with `{G}` spent the spell could not be paid, so nothing is asked (CR 601.2g, 605.3a).
/// One more `{G}` in the pool makes both picks good.
#[test]
fn a_pick_that_ends_the_payment_is_not_listed() {
    let (mut w, d) = World::new(GG, false, &[G, R], true);
    let seat = d.seat;
    let win = w.cast(&d);
    let signet = code(class::MANA, operand(SIGNET_AT as u16, 0));
    let next = decision(w.answer(&win, signet));
    assert_eq!(
        next.kind,
        DecisionKind::Priority,
        "one pick is left, then the spell is paid"
    );
    assert_eq!((w.has(seat, 1), w.has(seat, 3), w.has(seat, 4)), (1, 0, 0));

    let (mut w, d) = World::new(GG, false, &[G, G, R], true);
    let win = w.cast(&d);
    let q = decision(w.answer(&win, signet));
    assert!(spend_question(&q, d.seat));
}
