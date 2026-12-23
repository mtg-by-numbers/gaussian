//! "You may pay [cost]; if you do, [effect]" during a resolution (CR 118.12,
//! 608.2c, 601.2g, 601.2h, 800.4a; D6): the ask and pay ops of `gx-compile`'s
//! `routine::pay` as the engine runs them (`exec::pay`, `choose::pay`,
//! `activate::cost_only`), and the same pair with `PAY_MUST` on the ask, which
//! pays without asking. Invented cards only: "Stub Tollkeeper" (`{0}`:
//! you may pay `{2}`; if you do, draw two cards), "Stub Tomb Picker" (`{0}`:
//! you may discard a card; if you do, draw a card), "Stub Levy Stone" (`{0}`:
//! pay `{2}`; if you do, draw two cards) and "Stub Field" (`{T}`:
//! add `{C}`). The routines are the ops `routine::pay` emits. Four seats; every
//! engine call is armed with zero allocations.

gx_alloc::install!();

use gx_core::control::activate::operand;
use gx_core::control::game::{self, Options, Setup};
use gx_core::control::{
    Ctx, Decision, DecisionKind, Env, FrameKind, Outcome, StoreRng, Topic, apply, frame_at, step,
};
use gx_core::legal::{self, class, code};
use gx_prog::filter::Filter;
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Ability, GENERIC, Leg, Pips, Spell, Timing, leg, mana_bit};
use gx_state::event::{EmitStore, Event, mana};
use gx_state::journal::Undo;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::n4;
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::{Face, Part, Program, Static};

type St = n4::Store;
type Dv = n4::Derived;
type J = Undo;

const TOLL: u16 = 2;
const TOMB: u16 = 3;
const FIELD: u16 = 4;
const LEVY: u16 = 5;
const UNLS: u16 = 6;
const RETN: u16 = 7;
const EXLE: u16 = 8;
const TAPS: u16 = 9;
const OFFS: u16 = 10;
const ROUTINES: u16 = 100;
const COLOURLESS: [u32; 1] = [mana::word(mana::key(0, 5, mana::GENERIC), 1)];
const DISCARD: [Leg; 1] = [Leg {
    kind: leg::DISCARD,
    n: 1,
    filter: Filter::ANY,
}];
const RETURN: [Leg; 1] = [Leg {
    kind: leg::MOVE,
    n: 1,
    filter: Filter::ANY,
}];
const EXILE: [Leg; 1] = [Leg {
    kind: leg::MOVE_EXILE,
    n: 1,
    filter: Filter::ANY,
}];
const TAP: [Leg; 1] = [Leg {
    kind: leg::TAP_UNTAPPED,
    n: 1,
    filter: Filter::ANY,
}];

fn generic(n: u8) -> Pips {
    let mut p = [0u8; 8];
    p[GENERIC] = n;
    p
}

/// The routine key of ability 0 of `card`.
const fn routine(card: u16) -> u16 {
    ROUTINES + card * 8
}

struct Book {
    add: [Op; 3],
    toll: [Op; 8],
    tomb: [Op; 8],
    levy: [Op; 8],
    unls: [Op; 8],
    offs: [Op; 8],
    ret: [Op; 2],
}

fn text(t: &str) -> [Op; 8] {
    let mut o = [Op::ZERO; 8];
    assemble(t, &mut o).unwrap();
    o
}

impl Book {
    fn new() -> Self {
        let mut add = [Op::ZERO; 3];
        assemble("ADD_MANA ctx.controller, k0\nRET", &mut add).unwrap();
        let mut ret = [Op::ZERO; 2];
        assemble("RET", &mut ret).unwrap();
        // The ask and pay ops, then "if paid, draw".
        Self {
            add,
            toll: text(
                "PAY_COST r0, #0, #0\nPAY_COST r0, #16, #0\nJUMP_IF_NOT r0, #4\n\
                 DRAW ctx.controller, #2\nRET",
            ),
            tomb: text(
                "PAY_COST r0, #0, #0\nPAY_COST r0, #16, #0\nJUMP_IF_NOT r0, #4\n\
                 DRAW ctx.controller, #1\nRET",
            ),
            // The must ask (index 32), then the paired pay op.
            levy: text(
                "PAY_COST r0, #32, #0\nPAY_COST r0, #16, #0\nJUMP_IF_NOT r0, #4\n\
                 DRAW ctx.controller, #2\nRET",
            ),
            // The unless ask (index 64, `PAY_UNLESS`): the draw when it is paid.
            unls: text(
                "PAY_COST r0, #64, #0\nPAY_COST r0, #16, #0\nJUMP_IF_NOT r0, #4\n\
                 DRAW ctx.controller, #2\nRET",
            ),
            // The cost entry at offset 1 (third operand `#1`): an ordinary
            // payment, never the ward routine's marker.
            offs: text(
                "PAY_COST r0, #0, #1\nPAY_COST r0, #16, #1\nJUMP_IF_NOT r0, #4\n\
                 DRAW ctx.controller, #2\nRET",
            ),
            ret,
        }
    }
    fn ability_of(&self, card: u16, i: u8) -> Option<Ability<'_>> {
        match (card, i) {
            (FIELD, 0) => Some(Ability {
                any_player: false,
                cost: [0; 8],
                tap: true,
                mana: mana_bit(false, true, false, false),
                effect: Spell {
                    ops: &self.add,
                    consts: &COLOURLESS,
                    routine: routine(card),
                    ..Spell::EMPTY
                },
                costs: &[],
                identity: 0,
                zone: 0,
            }),
            (TOLL | TOMB | LEVY | UNLS | OFFS | RETN | EXLE | TAPS, 0) => Some(Ability {
                any_player: false,
                cost: [0; 8],
                tap: false,
                mana: false,
                effect: Spell {
                    ops: match card {
                        TOLL => &self.toll,
                        UNLS => &self.unls,
                        OFFS => &self.offs,
                        TOMB | RETN | EXLE | TAPS => &self.tomb,
                        _ => &self.levy,
                    },
                    timing: Timing::Instant,
                    regs: 1,
                    routine: routine(card),
                    ..Spell::EMPTY
                },
                costs: &[],
                identity: 0,
                zone: 0,
            }),
            _ => None,
        }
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
        self.ability_of(card, i)
    }
    fn ability_by_routine(&self, r: u16) -> Option<Ability<'_>> {
        let k = r.checked_sub(ROUTINES)?;
        self.ability_of(k / 8, (k % 8) as u8)
    }
    /// The payment of each routine: key = routine | j << 15 (`exec::pay`).
    fn cost_ability(&self, key: u16) -> Option<Ability<'_>> {
        let (cost, costs): (Pips, &'static [Leg]) = match key {
            k if k == routine(TOLL) || k == routine(OFFS) => (generic(2), &[]),
            k if k == routine(LEVY) || k == routine(UNLS) => (generic(2), &[]),
            k if k == routine(TOMB) => ([0; 8], &DISCARD),
            k if k == routine(RETN) => ([0; 8], &RETURN),
            k if k == routine(EXLE) => ([0; 8], &EXILE),
            k if k == routine(TAPS) => ([0; 8], &TAP),
            _ => return None,
        };
        Some(Ability {
            any_player: false,
            cost,
            tap: false,
            mana: false,
            effect: Spell {
                ops: &self.ret,
                timing: Timing::Instant,
                regs: 1,
                routine: key,
                ..Spell::EMPTY
            },
            costs,
            identity: 0,
            zone: 0,
        })
    }
}

const DECK: [u16; 20] = [1; 20];

struct World {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    book: Book,
}

/// The slot of card `k` of `seat`'s permanents.
fn at(seat: u8, k: u32) -> u32 {
    300 + 20 * u32::from(seat) + k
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

impl World {
    /// A started game whose seats each control `cards`, in that order.
    fn new(cards: &[u16]) -> Self {
        let mut w = Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            book: Book::new(),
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
        for s in 0..4u32 {
            for (k, &card) in cards.iter().enumerate() {
                let o = w.with(|cx| {
                    let b = cx.batch().unwrap();
                    let to = pack_dest(zone::battlefield(4), Pos::Bottom);
                    let ev = Event::zone_move(b, at(s as u8, k as u32), to, Cause::Create)
                        .with_b(u32::from(card));
                    cx.emit_with(&ev, &[]).unwrap()
                });
                w.g.slots[o.slot as usize].set_controller(s as u8);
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
    fn posing(&mut self, d: &Decision) -> Option<FrameKind> {
        let r = self.g.regions();
        frame_at(r.frames, r.control.used, d.frame).map(|f| f.kind)
    }
    /// The first priority decision (entry 0 is answered until one is posed).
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
    /// Activates ability 0 of `seat`'s permanent `k` from the priority
    /// decision `d` and passes until a `Choose` decision (the payment's
    /// question) or the stack is empty again.
    fn activate_and_pass(&mut self, d: &Decision, k: u32) -> Decision {
        let seat = d.seat;
        let pick = self
            .index(d, code(class::ACTIVATE, operand(at(seat, k) as u16, 0)))
            .expect("the ability is listed");
        let mut d = decision(self.apply(d, pick));
        // `{0}` is all this ability costs, so its mana window opens (CR 118.5, 601.2g).
        if d.kind == DecisionKind::Choose {
            let done = self
                .index(&d, code(class::DONE, 0))
                .expect("the pool pays {0}");
            d = decision(self.apply(&d, done));
        }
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
    fn hand(&self, seat: u8) -> u32 {
        self.g.zones[zone::hand(usize::from(seat)) as usize]
            .len
            .into()
    }
    fn graveyard(&self, seat: u8) -> u32 {
        self.g.zones[zone::graveyard(usize::from(seat)) as usize]
            .len
            .into()
    }
    fn tapped(&self, slot: u32) -> bool {
        self.g.slots[slot as usize].status & status::TAPPED != 0
    }
    fn pool_units(&self, seat: u8) -> u32 {
        (0..mana::CELLS)
            .map(|i| {
                u32::from(mana::count(mana::cell(
                    &self.g.seats[usize::from(seat)].mana_pool,
                    i,
                )))
            })
            .sum()
    }
}

/// Answers "yes" at the payment's question `q` and pays through the window
/// (one `{C}` source at a time, CR 601.2g) until a priority decision with an
/// empty stack; returns it.
fn pay_through(w: &mut World, q: Decision) -> Decision {
    let yes = w.index(&q, code(class::CHOOSE, 1)).expect("yes");
    let mut d = decision(w.apply(&q, yes));
    for _ in 0..50 {
        if d.kind == DecisionKind::Priority && w.stack_len() == 0 {
            return d;
        }
        d = decision(w.apply(&d, 0));
    }
    panic!("the payment never ended");
}

/// CR 118.12, 608.2c, 601.2g, 601.2h, 605.3a: with two untapped sources and an
/// empty pool the controller is asked yes or no (preceded by ready mana
/// abilities); yes opens the mana window, the sources are tapped and two cards
/// are drawn.
#[test]
fn yes_pays_through_the_window_and_the_effect_follows() {
    let mut w = World::new(&[TOLL, FIELD, FIELD]);
    let armed = gx_alloc::check::arm();
    let d = w.priority();
    let seat = d.seat;
    let hand = w.hand(seat);
    let q = w.activate_and_pass(&d, 0);
    assert_eq!((q.kind, q.seat), (DecisionKind::Choose, seat));
    assert_eq!(w.posing(&q), Some(FrameKind::Choose));
    assert_eq!(q.count, 4, "two mana sources, no and yes");
    assert_eq!(q.topic, Topic::YesNo, "the payment is a yes or no question");
    assert_eq!(w.code(&q, 0), code(class::MANA, operand(at(seat, 1) as u16, 0)));
    assert_eq!(w.code(&q, 1), code(class::MANA, operand(at(seat, 2) as u16, 0)));
    assert_eq!(w.code(&q, 2), code(class::CHOOSE, 0));
    assert_eq!(w.code(&q, 3), code(class::CHOOSE, 1));
    let win = decision(w.apply(&q, 3));
    assert_eq!((win.kind, win.topic), (DecisionKind::Choose, Topic::Mana));
    assert_eq!(win.count, 2, "both sources");
    assert_eq!(w.posing(&win), Some(FrameKind::Activate));
    let rest = decision(w.apply(&win, 0));
    assert_eq!(rest.topic, Topic::Mana, "the window is posed again");
    let end = decision(w.apply(&rest, 0));
    assert_eq!(end.kind, DecisionKind::Priority);
    assert_eq!(w.stack_len(), 0);
    assert!(w.tapped(at(seat, 1)) && w.tapped(at(seat, 2)));
    assert_eq!(w.pool_units(seat), 0, "the mana paid the {{2}}");
    assert_eq!(w.hand(seat), hand + 2, "two cards drawn");
    assert_eq!(armed.disarm(), 0);
}

/// CR 118.12, 608.2c: "no" pays nothing and draws nothing, and the
/// resolution ends.
#[test]
fn no_pays_nothing() {
    let mut w = World::new(&[TOLL, FIELD, FIELD]);
    let armed = gx_alloc::check::arm();
    let d = w.priority();
    let seat = d.seat;
    let hand = w.hand(seat);
    let q = w.activate_and_pass(&d, 0);
    assert_eq!(q.kind, DecisionKind::Choose);
    let no = w.index(&q, code(class::CHOOSE, 0)).expect("no");
    let end = decision(w.apply(&q, no));
    assert_eq!(end.kind, DecisionKind::Priority);
    assert_eq!(w.stack_len(), 0);
    assert!(!w.tapped(at(seat, 1)) && !w.tapped(at(seat, 2)));
    assert_eq!(w.hand(seat), hand);
    assert_eq!(armed.disarm(), 0);
}

/// CR 605.3a, 118.12: activating a ready mana ability during an open `PAY`
/// mana ask re-poses the ask, and declining still keeps the floating mana.
#[test]
fn mana_ability_during_pay_ask_reposes_and_decline_keeps_mana() {
    let mut w = World::new(&[TOLL, FIELD, FIELD]);
    let armed = gx_alloc::check::arm();
    let d = w.priority();
    let seat = d.seat;
    let hand = w.hand(seat);
    let q = w.activate_and_pass(&d, 0);
    let m1 = w
        .index(&q, code(class::MANA, operand(at(seat, 1) as u16, 0)))
        .expect("mana ability offered during pay ask");
    let q2 = decision(w.apply(&q, m1));
    assert_eq!((q2.kind, q2.topic, q2.count), (DecisionKind::Choose, Topic::YesNo, 3));
    assert!(w.tapped(at(seat, 1)) && w.pool_units(seat) == 1);
    let no = w.index(&q2, code(class::CHOOSE, 0)).expect("no");
    let end = decision(w.apply(&q2, no));
    assert_eq!(end.kind, DecisionKind::Priority);
    assert_eq!(w.pool_units(seat), 1, "mana stays floating after decline");
    assert_eq!(w.hand(seat), hand, "declined: nothing drawn");
    assert_eq!(armed.disarm(), 0);
}

/// CR 118.12: a player cannot choose to pay a cost they cannot pay: with one
/// source for a `{2}` cost the question is not asked, nothing is paid and
/// nothing drawn.
#[test]
fn an_unpayable_cost_is_not_asked() {
    let mut w = World::new(&[TOLL, FIELD]);
    let armed = gx_alloc::check::arm();
    let d = w.priority();
    let seat = d.seat;
    let hand = w.hand(seat);
    let end = w.activate_and_pass(&d, 0);
    assert_eq!(end.kind, DecisionKind::Priority, "no question was asked");
    assert_eq!(w.stack_len(), 0);
    assert!(!w.tapped(at(seat, 1)));
    assert_eq!(w.hand(seat), hand);
    assert_eq!(armed.disarm(), 0);
}

/// CR 118.12: a payment that is not optional is paid without asking: the
/// run goes straight to the mana window, the sources are tapped, and the
/// "if you do" effect follows; no yes or no is posed anywhere.
#[test]
fn a_mandatory_payment_pays_without_asking() {
    let mut w = World::new(&[LEVY, FIELD, FIELD]);
    let armed = gx_alloc::check::arm();
    let d = w.priority();
    let seat = d.seat;
    let hand = w.hand(seat);
    let win = w.activate_and_pass(&d, 0);
    assert_eq!(
        (win.kind, win.topic),
        (DecisionKind::Choose, Topic::Mana),
        "the payment's window, never a yes or no"
    );
    assert_eq!(win.count, 2, "both sources");
    assert_eq!(w.posing(&win), Some(FrameKind::Activate));
    let mut asked = false;
    let mut d = decision(w.apply(&win, 0));
    for _ in 0..50 {
        if d.kind == DecisionKind::Choose {
            asked |= d.topic == Topic::YesNo;
        }
        if d.kind == DecisionKind::Priority && w.stack_len() == 0 {
            break;
        }
        d = decision(w.apply(&d, 0));
    }
    assert!(!asked, "a mandatory payment poses no question");
    assert!(w.tapped(at(seat, 1)) && w.tapped(at(seat, 2)));
    assert_eq!(w.pool_units(seat), 0, "the mana paid the {{2}}");
    assert_eq!(w.hand(seat), hand + 2, "the if-you-do effect followed");
    assert_eq!(armed.disarm(), 0);
}

/// CR 118.12: a mandatory payment the payer cannot pay is not paid, and the
/// "if you do" is false: nothing is drawn and the cost's source is
/// untouched (the `If` takes its "otherwise" branch).
#[test]
fn a_mandatory_payment_that_cannot_be_paid_is_not_paid() {
    let mut w = World::new(&[LEVY, FIELD]);
    let armed = gx_alloc::check::arm();
    let d = w.priority();
    let seat = d.seat;
    let hand = w.hand(seat);
    let end = w.activate_and_pass(&d, 0);
    assert_eq!(
        end.kind,
        DecisionKind::Priority,
        "no question was asked and no window opened"
    );
    assert_eq!(w.stack_len(), 0);
    assert!(!w.tapped(at(seat, 1)), "the cost was not paid");
    assert_eq!(w.pool_units(seat), 0);
    assert_eq!(w.hand(seat), hand, "the otherwise branch: nothing drawn");
    assert_eq!(armed.disarm(), 0);
}

/// CR 601.2h, 734.1; D6: a payment that fails after mana was made (the
/// window's `DONE ABANDON` is the same rollback) rolls back only the
/// payment, its mana and its tap, and the `If` takes its "otherwise"
/// branch: nothing is drawn and the resolution still ends.
#[test]
fn abandoning_inside_the_window_rolls_back_the_payment_only() {
    let mut w = World::new(&[TOLL, FIELD, FIELD]);
    let armed = gx_alloc::check::arm();
    let d = w.priority();
    let seat = d.seat;
    let hand = w.hand(seat);
    let q = w.activate_and_pass(&d, 0);
    let yes = w.index(&q, code(class::CHOOSE, 1)).expect("yes");
    let win = decision(w.apply(&q, yes));
    assert_eq!(win.topic, Topic::Mana);
    // The second source stops being able to make mana (a card's effect, in a
    // real game) while the window is open.
    w.g.slots[at(seat, 2) as usize].status |= status::TAPPED;
    let first = w
        .index(&win, code(class::MANA, operand(at(seat, 1) as u16, 0)))
        .expect("the first source is listed");
    // No source is left to offer and the pool (one) cannot pay: the payment
    // fails at once (601.2h) and its mark rolls back.
    let end = decision(w.apply(&win, first));
    assert_eq!(end.kind, DecisionKind::Priority);
    assert_eq!(w.stack_len(), 0, "the resolution ended");
    assert!(!w.tapped(at(seat, 1)), "the payment's tap was rolled back");
    assert_eq!(w.pool_units(seat), 0, "and its mana");
    assert_eq!(w.hand(seat), hand, "the otherwise branch: nothing drawn");
    assert_eq!(armed.disarm(), 0);
}

/// CR 601.2h: a discard cost is a hand choice inside the payment: the chosen
/// card goes to the graveyard and the effect follows.
#[test]
fn a_discard_cost_is_chosen_from_the_hand() {
    let mut w = World::new(&[TOMB]);
    let armed = gx_alloc::check::arm();
    let d = w.priority();
    let seat = d.seat;
    let (hand, yard) = (w.hand(seat), w.graveyard(seat));
    let q = w.activate_and_pass(&d, 0);
    assert_eq!(q.kind, DecisionKind::Choose);
    let pick = decision(w.apply(&q, 1));
    assert_eq!(
        (pick.kind, pick.topic),
        (DecisionKind::Choose, Topic::Permanent)
    );
    assert_eq!(w.posing(&pick), Some(FrameKind::Activate));
    let end = decision(w.apply(&pick, 0));
    assert_eq!(end.kind, DecisionKind::Priority);
    assert_eq!(w.stack_len(), 0);
    assert_eq!(w.graveyard(seat), yard + 1, "the discarded card");
    assert_eq!(w.hand(seat), hand, "one out, one drawn");
    assert_eq!(armed.disarm(), 0);
}

/// CR 800.4a: the payer concedes while the question is pending. The ability
/// leaves with it, the frames unwind and the game goes on with no decision
/// asked of the departed seat and none empty.
#[test]
fn a_concession_while_the_payer_chooses_leaves_the_game_sound() {
    let mut w = World::new(&[TOLL, FIELD, FIELD]);
    let armed = gx_alloc::check::arm();
    let d = w.priority();
    let me = d.seat;
    let q = w.activate_and_pass(&d, 0);
    assert_eq!((q.kind, q.seat), (DecisionKind::Choose, me));
    w.with(|cx| assert!(game::leave(cx, 1 << me).unwrap()));
    let mut o = w.step();
    assert_eq!(w.stack_len(), 0);
    for _ in 0..300 {
        let Outcome::Decision(x) = o else { break };
        assert_ne!(x.answerer, me);
        assert!(x.count > 0, "a decision with no action: {x:?}");
        o = w.apply(&x, 0);
    }
    assert_eq!(armed.disarm(), 0);
}

/// `pay_through` is the shortcut a longer scenario reuses: yes, then the
/// window's first option until the resolution ends.
#[test]
fn the_shortcut_pays_the_same() {
    let mut w = World::new(&[TOLL, FIELD, FIELD]);
    let armed = gx_alloc::check::arm();
    let d = w.priority();
    let seat = d.seat;
    let hand = w.hand(seat);
    let q = w.activate_and_pass(&d, 0);
    pay_through(&mut w, q);
    assert_eq!(w.hand(seat), hand + 2);
    assert_eq!(armed.disarm(), 0);
}

/// Whether the `Choose` frame `q` poses is a `PAY` ask marked "unless you pay".
fn is_unless(w: &mut World, q: &Decision) -> bool {
    let r = w.g.regions();
    gx_core::control::choose::is_unless(r.frames, r.control.used, q.frame)
}

/// CR 118.12: an ask whose op carries `PAY_UNLESS` poses the same yes or no
/// but its frame is marked; an ordinary "you may pay" ask is not, and an
/// answer of yes pays through the window all the same.
#[test]
fn an_unless_ask_is_marked_and_an_ordinary_ask_is_not() {
    let mut w = World::new(&[UNLS, FIELD, FIELD]);
    let d = w.priority();
    let seat = d.seat;
    let hand = w.hand(seat);
    let q = w.activate_and_pass(&d, 0);
    assert_eq!((q.kind, q.topic), (DecisionKind::Choose, Topic::YesNo));
    assert!(is_unless(&mut w, &q), "the unless bit is on the frame");
    let end = pay_through(&mut w, q);
    assert_eq!(w.hand(seat), hand + 2, "yes still pays");
    assert_eq!(end.kind, DecisionKind::Priority);
    let mut w = World::new(&[TOLL, FIELD, FIELD]);
    let d = w.priority();
    let q = w.activate_and_pass(&d, 0);
    assert_eq!(q.topic, Topic::YesNo);
    assert!(!is_unless(&mut w, &q), "an ordinary ask is unmarked");
}

/// Runs the payment of `card` (a "you may [leg]; if you do, draw a card" ability
/// whose source is the first permanent) with `FIELD` as the second: yes, then
/// the object the leg poses is the `pick`th option; returns the seat, its hand
/// before, and the game's battlefield count before and after.
fn pay_with_leg(card: u16, pick: u16) -> (World, u8, u32, usize, usize) {
    let mut w = World::new(&[card, FIELD]);
    let armed = gx_alloc::check::arm();
    let d = w.priority();
    let seat = d.seat;
    let hand = w.hand(seat);
    let bf = || zone::battlefield(4) as usize;
    let before = w.g.zones[bf()].len as usize;
    let q = w.activate_and_pass(&d, 0);
    assert_eq!((q.kind, q.topic), (DecisionKind::Choose, Topic::YesNo));
    let o = decision(w.apply(&q, 1));
    assert_eq!(
        (o.kind, o.topic, w.posing(&o)),
        (
            DecisionKind::Choose,
            Topic::Permanent,
            Some(FrameKind::Activate)
        ),
        "the leg poses a permanent choice inside the payment's frame"
    );
    let end = decision(w.apply(&o, pick));
    assert_eq!(end.kind, DecisionKind::Priority);
    assert_eq!(w.stack_len(), 0);
    let after = w.g.zones[bf()].len as usize;
    assert_eq!(armed.disarm(), 0);
    (w, seat, hand, before, after)
}

/// CR 118.3, 400.3, 602.2b: "return a permanent you control to its owner's
/// hand" is paid inside a resolution: the chosen permanent goes to hand (CR
/// 400.3) and the "if you do" card is drawn.
#[test]
fn a_return_cost_moves_the_chosen_permanent_to_hand() {
    let (w, seat, hand, before, after) = pay_with_leg(RETN, 1);
    assert_eq!(after, before - 1, "the field left the battlefield");
    // The draw is the payer's; the card returns to its owner's hand (CR 400.3).
    let all: u32 = (0..4).map(|s| w.hand(s)).sum();
    assert_eq!(w.hand(seat), hand + 1, "the draw");
    assert_eq!(all, 4 * hand + 2, "and one card returned to some hand");
}

/// CR 118.3, 406.2, 602.2b: "exile a permanent you control" is paid inside a
/// resolution: it leaves the battlefield for exile, not the hand.
#[test]
fn an_exile_cost_exiles_the_chosen_permanent() {
    let (w, seat, hand, before, after) = pay_with_leg(EXLE, 1);
    assert_eq!(after, before - 1);
    assert_eq!(w.hand(seat), hand + 1, "only the draw");
    assert_eq!(w.g.zones[zone::exile(4) as usize].len, 1);
}

/// CR 602.2b: "tap an untapped permanent you control" is paid inside a
/// resolution: the chosen permanent is tapped and stays on the battlefield.
#[test]
fn a_tap_cost_taps_the_chosen_permanent() {
    let (w, seat, hand, before, after) = pay_with_leg(TAPS, 1);
    assert_eq!(after, before);
    assert_eq!(w.hand(seat), hand + 1);
    assert!(w.tapped(at(seat, 1)) && !w.tapped(at(seat, 0)));
}

/// CR 118.12, 702.21a: a payment whose cost entry sits at offset 1 (third
/// operand `#1`) is an ordinary payment by the ability's controller, not Ward:
/// the ask is posed and "yes" pays and draws.
#[test]
fn a_payment_whose_entry_is_at_offset_one_is_not_ward() {
    let mut w = World::new(&[OFFS, FIELD, FIELD]);
    let d = w.priority();
    let seat = d.seat;
    let hand = w.hand(seat);
    let q = w.activate_and_pass(&d, 0);
    assert_eq!((q.kind, q.seat), (DecisionKind::Choose, seat));
    assert_eq!(q.topic, Topic::YesNo, "the payment is asked");
    let end = pay_through(&mut w, q);
    assert_eq!(end.kind, DecisionKind::Priority);
    assert_eq!(w.hand(seat), hand + 2, "yes pays and draws");
}
