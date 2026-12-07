//! A payment by another player that exiles cards from the payer's own
//! graveyard (CR 118.12, 118.3, 602.2b, 406.2; `gx-compile`
//! `routine::pay::own_yard`): the payer is asked, the card choice is theirs
//! and comes only from their graveyard, and a payer with no card there is
//! not asked. Invented card only ("Stub Levy": `{0}`: another player may
//! exile a card from their graveyard; if they do, you draw a card). Four
//! seats; every engine call is armed with zero allocations.

gx_alloc::install!();

use gx_core::control::activate::operand;
use gx_core::control::game::{self, Options, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, Topic, apply, step};
use gx_core::legal::{self, class, code};
use gx_prog::filter::Filter;
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Ability, Leg, Spell, Timing};
use gx_prog::spell_legs::EXILE_FROM_GRAVEYARD;
use gx_state::event::Event;
use gx_state::journal::Undo;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::n4;
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Part, Program, Static};

type St = n4::Store;
type Dv = n4::Derived;
type J = Undo;

const LEVY: u16 = 2;
const ROUTINES: u16 = 100;
const DECK: [u16; 20] = [1; 20];
/// `PAY_PAYER` with the payer's register (1) in the high byte.
const BY: u16 = 128 | 1 << 8;
const YARD: [Leg; 1] = [Leg {
    kind: EXILE_FROM_GRAVEYARD,
    n: 1,
    filter: Filter::ANY,
}];

const fn routine(card: u16) -> u16 {
    ROUTINES + card * 8
}

struct Book {
    levy: [Op; 8],
    ret: [Op; 2],
}

impl Book {
    /// The routine `routine::line_by` emits: the payer's seat into `r1`,
    /// the ask and pay ops carrying it, then "if paid, draw a card".
    fn new(payer: u8) -> Self {
        let mut levy = [Op::ZERO; 8];
        let text = format!(
            "MAX r1, #{payer}, #{payer}\nPAY_COST r0, #{BY}, #0\nPAY_COST r0, #{}, #0\n\
             JUMP_IF_NOT r0, #5\nDRAW ctx.controller, #1\nRET",
            BY | 16
        );
        assemble(&text, &mut levy).unwrap();
        let mut ret = [Op::ZERO; 2];
        assemble("RET", &mut ret).unwrap();
        Self { levy, ret }
    }
    fn ability_of(&self, card: u16, i: u8, own: bool) -> Option<Ability<'_>> {
        if card != LEVY || i != 0 {
            return None;
        }
        let (ops, costs): (&[Op], &'static [Leg]) = if own {
            (&self.ret, &YARD)
        } else {
            (&self.levy, &[])
        };
        Some(Ability {
            any_player: false,
            cost: [0; 8],
            tap: false,
            mana: false,
            effect: Spell {
                ops,
                timing: Timing::Instant,
                regs: 2,
                routine: routine(card),
                ..Spell::EMPTY
            },
            costs,
            identity: 0,
            zone: 0,
        })
    }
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
    fn ability(&self, card: u16, _: u8, i: u8) -> Option<Ability<'_>> {
        self.ability_of(card, i, false)
    }
    fn ability_by_routine(&self, r: u16) -> Option<Ability<'_>> {
        let k = r.checked_sub(ROUTINES)?;
        self.ability_of(k / 8, (k % 8) as u8, false)
    }
    /// The payment's cost entry: one graveyard-exile leg.
    fn cost_ability(&self, key: u16) -> Option<Ability<'_>> {
        (key == routine(LEVY)).then_some(())?;
        self.ability_of(LEVY, 0, true)
    }
}

struct World {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    book: Book,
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

/// The slot of the `k`th created object of `seat`.
fn at(seat: u8, k: u32) -> u32 {
    300 + 20 * u32::from(seat) + k
}

impl World {
    /// A started game; seat `s` holds the source (when `s` is the first
    /// priority seat) and `yards[s]` cards in its graveyard.
    fn new(payer: u8, yards: [u32; 4]) -> Self {
        let mut w = Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            book: Book::new(payer),
        };
        w.g.set_rng(&Xoshiro256::from_seed(5));
        let decks: [&[u16]; 4] = [&DECK; 4];
        w.with(|cx| {
            let setup = Setup {
                decks: &decks,
                life: 20,
                format: 0,
            };
            game::start_with(cx, &setup, Options { autopay: false }).unwrap();
        });
        for s in 0..4u8 {
            let o = w.with(|cx| {
                let b = cx.batch().unwrap();
                let to = pack_dest(zone::battlefield(4), Pos::Bottom);
                let ev = Event::zone_move(b, at(s, 0), to, Cause::Create).with_b(u32::from(LEVY));
                cx.emit_with(&ev, &[]).unwrap()
            });
            w.g.slots[o.slot as usize].set_controller(s);
            for k in 0..yards[usize::from(s)] {
                w.with(|cx| {
                    let b = cx.batch().unwrap();
                    let to = pack_dest(zone::graveyard(usize::from(s)), Pos::Top);
                    let ev = Event::zone_move(b, at(s, 1 + k), to, Cause::Create).with_b(1);
                    cx.emit_with(&ev, &[]).unwrap()
                });
            }
        }
        w
    }
    fn with<R>(&mut self, f: impl FnOnce(&mut Ctx<'_, '_, J, (), St, StoreRng>) -> R) -> R {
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
    fn code(&mut self, d: &Decision, i: u16) -> u32 {
        let posing = d.frame;
        self.with(|cx| {
            let f = cx.frame(posing).unwrap();
            legal::nth(cx, f, d.kind, u32::from(i)).unwrap()
        })
    }
    fn index(&mut self, d: &Decision, want: u32) -> Option<u16> {
        (0..d.count).find(|&i| self.code(d, i) == want)
    }
    fn priority(&mut self) -> Decision {
        let mut o = self.step();
        for _ in 0..2000 {
            let d = decision(o);
            if d.kind == DecisionKind::Priority {
                return d;
            }
            o = self.apply(&d, 0);
        }
        panic!("no priority");
    }
    /// Activates the priority seat's source and passes until a `Choose`
    /// decision (the payer's question) or the stack is empty again.
    fn activate_and_pass(&mut self, d: &Decision) -> Decision {
        let pick = self
            .index(d, code(class::ACTIVATE, operand(at(d.seat, 0) as u16, 0)))
            .expect("the ability is listed");
        let mut d = decision(self.apply(d, pick));
        for _ in 0..50 {
            if d.kind == DecisionKind::Choose || self.stack_len() == 0 {
                break;
            }
            d = decision(self.apply(&d, 0));
        }
        d
    }
    fn stack_len(&self) -> usize {
        self.g.zones[zone::stack(4) as usize].len as usize
    }
    fn len(&self, z: u8) -> u32 {
        self.g.zones[usize::from(z)].len.into()
    }
}

/// The seat that first holds priority, and the seat after it: the payer.
fn seats() -> (u8, u8) {
    let mut w = World::new(0, [0; 4]);
    let s = w.priority().seat;
    (s, (s + 1) % 4)
}

/// CR 118.12, 406.2, 602.2b: the payer, not the controller, is asked; the
/// card is chosen from the payer's graveyard alone (the controller's and a
/// third seat's hold cards too); it is exiled and the controller draws.
#[test]
fn the_payer_exiles_a_card_from_their_own_graveyard() {
    let (ctl, payer) = seats();
    let mut yards = [1; 4];
    yards[usize::from(payer)] = 2;
    let mut w = World::new(payer, yards);
    let armed = gx_alloc::check::arm();
    let d = w.priority();
    assert_eq!(d.seat, ctl);
    let hand = w.len(zone::hand(usize::from(ctl)));
    let q = w.activate_and_pass(&d);
    assert_eq!(
        (q.kind, q.topic, q.seat),
        (DecisionKind::Choose, Topic::YesNo, payer)
    );
    let pick = decision(w.apply(&q, 1));
    assert_eq!((pick.kind, pick.seat), (DecisionKind::Choose, payer));
    assert_eq!(pick.count, 2, "only the payer's two graveyard cards");
    let end = decision(w.apply(&pick, 0));
    assert_eq!(end.kind, DecisionKind::Priority);
    assert_eq!(w.stack_len(), 0);
    assert_eq!(w.len(zone::graveyard(usize::from(payer))), 1, "one exiled");
    assert_eq!(w.len(zone::exile(4)), 1);
    for s in (0..4).filter(|&s| s != payer) {
        assert_eq!(
            w.len(zone::graveyard(usize::from(s))),
            1,
            "seat {s} untouched"
        );
    }
    assert_eq!(w.len(zone::hand(usize::from(ctl))), hand + 1, "the draw");
    assert_eq!(armed.disarm(), 0);
}

/// CR 118.12: a payer whose graveyard is empty cannot pay, so is not asked,
/// though the controller's graveyard holds a card; nothing is drawn.
#[test]
fn a_payer_with_an_empty_graveyard_is_not_asked() {
    let (ctl, payer) = seats();
    let mut yards = [1; 4];
    yards[usize::from(payer)] = 0;
    let mut w = World::new(payer, yards);
    let d = w.priority();
    let hand = w.len(zone::hand(usize::from(ctl)));
    let end = w.activate_and_pass(&d);
    assert_eq!(end.kind, DecisionKind::Priority, "no question was posed");
    assert_eq!(w.stack_len(), 0);
    assert_eq!(w.len(zone::exile(4)), 0);
    assert_eq!(w.len(zone::hand(usize::from(ctl))), hand);
}
