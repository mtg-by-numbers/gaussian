//! "For each player" at four seats (CR 608.2c, 101.4, 800.4a), the loop the players family
//! compiles to: a `FOR_EACH_SEAT` over every seat or the controller's opponents, the body run
//! at each in turn order from the active player. The spells are invented: "Stub Levy" (each
//! opponent loses 2 life and you gain 2 for each opponent who lost life this way), "Stub
//! Round" (each player draws a card) and "Stub Toll" (each player may lose 1 life: one yes or
//! no question per seat). Seat 1 casts each during seat 0's turn, so the active seat and the
//! controller differ and the start of the walk shows. Every engine call runs armed with zero
//! allocations.

gx_alloc::install!();

use gx_core::control::game::{self, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Spell, Timing};
use gx_state::event::{EmitStore, Event, EventKind as K, open_mark, rollback};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::d13_multiplayer::SeatHeader;
use gx_state::store::n4;
use gx_view::ce::part::{Face, Part, Program, Static};

type St = n4::Store;
type Dv = n4::Derived;
type J = Full;

const ROUTINE: u16 = 7;

/// Each opponent loses 2 life; the controller gains 2 for each (CR 102.2, 608.2c).
const LEVY: &str = "LOAD r0, #0\nFOR_EACH_SEAT r1, #1, #6\nLOSE_LIFE r1, #2\nADD r0, r0, #2\n\
                    NEXT #1\nGAIN_LIFE ctx.controller, r0\nRET";
/// Each player draws a card (CR 121.1, 608.2c).
const ROUND: &str = "FOR_EACH_SEAT r1, #0, #3\nDRAW r1, #1\nNEXT #0\nRET";
/// Each player may lose 1 life: a question per seat, then the loss (CR 608.2d).
const TOLL: &str = "FOR_EACH_SEAT r1, #0, #5\nCHOOSE_MAY r2, r1\nJUMP_IF_NOT r2, #4\n\
                    LOSE_LIFE r1, #1\nNEXT #0\nRET";

/// The one card of every deck: a free instant whose routine is `text`.
struct Book {
    ops: [Op; 12],
    n: usize,
}

impl Book {
    fn new(text: &str) -> Self {
        let mut ops = [Op::ZERO; 12];
        let n = assemble(text, &mut ops).unwrap() + 1;
        Self { ops, n }
    }
    fn spell(&self) -> Spell<'_> {
        Spell {
            targets: &[],
            timing: Timing::Instant,
            ops: &self.ops[..self.n],
            regs: 3,
            routine: ROUTINE,
            ..Spell::EMPTY
        }
    }
}

impl Program for Book {
    fn face(&self, _: u16, _: u8) -> Face {
        Face::default()
    }
    fn subtype_types(&self, _: u16) -> u16 {
        0
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }
    fn part(&self, _: u16, _: u8) -> Option<Part> {
        None
    }
    fn spell(&self, card: u16, _: u8) -> Option<Spell<'_>> {
        (card == 1).then(|| self.spell())
    }
    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        (r == ROUTINE).then(|| self.spell())
    }
}

/// A log that keeps the seat of each life loss and draw once `on`, in order (no allocation).
struct Rec {
    on: bool,
    lost: [u8; 16],
    nlost: usize,
    drew: [u8; 16],
    ndrew: usize,
}

impl Rec {
    const NEW: Self = Self {
        on: false,
        lost: [0; 16],
        nlost: 0,
        drew: [0; 16],
        ndrew: 0,
    };
}

impl FullLog for Rec {
    fn append(&mut self, e: &Event) {
        if !self.on {
            return;
        }
        match e.event_kind() {
            Some(K::LoseLife) if self.nlost < 16 => {
                self.lost[self.nlost] = e.seat();
                self.nlost += 1;
            }
            Some(K::Draw) if self.ndrew < 16 => {
                self.drew[self.ndrew] = e.seat();
                self.ndrew += 1;
            }
            _ => {}
        }
    }
    fn mark(&self) -> FullMark {
        FullMark::ZERO
    }
    fn check(&self, _: FullMark) -> Result<(), FullLogError> {
        Ok(())
    }
    fn restore(&mut self, _: FullMark) -> Result<(), FullLogError> {
        Ok(())
    }
}

struct World {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    log: Rec,
    book: Book,
}

impl World {
    /// Four seats, every deck all of the one spell.
    fn new(text: &str) -> Self {
        let mut w = Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            log: Rec::NEW,
            book: Book::new(text),
        };
        w.g.set_rng(&Xoshiro256::from_seed(5));
        let a = [1u16; 30];
        let decks: [&[u16]; 4] = [&a, &a, &a, &a];
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &w.book, &mut *w.x);
        let mut cx = Ctx::<J, Rec, St, StoreRng>::new(&mut *w.g, &mut *w.d, &mut w.log, &mut env);
        game::start(
            &mut cx,
            &Setup {
                decks: &decks,
                life: 20,
                format: 0,
            },
        )
        .unwrap();
        w
    }
    /// Plays to the first priority decision; with `third`, the seat two places after the active
    /// one then leaves and the decision is posed again.
    fn first_priority(&mut self, third: bool) -> Decision {
        let mut d = self.step();
        while d.kind != DecisionKind::Priority {
            d = self.apply(&d, 0);
        }
        if third {
            let a = self.active();
            let mut src = StoreRng;
            let mut env = Env::new(&mut src, &self.book, &mut *self.x);
            let mut cx = Ctx::<J, Rec, St, StoreRng>::new(
                &mut *self.g,
                &mut *self.d,
                &mut self.log,
                &mut env,
            );
            assert!(game::leave(&mut cx, 1 << ((a + 2) % 4)).unwrap());
            d = self.step();
        }
        d
    }
    fn step(&mut self) -> Decision {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        decision(
            step::<J, Rec, St, StoreRng>(&mut self.g, &mut self.d, &mut self.log, &mut env)
                .unwrap(),
        )
    }
    fn apply(&mut self, d: &Decision, i: u16) -> Decision {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        decision(
            apply::<J, Rec, St, StoreRng>(
                &mut self.g,
                &mut self.d,
                &mut self.log,
                &mut env,
                d.tag,
                i,
            )
            .unwrap(),
        )
    }
    fn lives(&self) -> [i32; 4] {
        core::array::from_fn(|s| self.g.seats[s].life)
    }
    fn active(&mut self) -> u8 {
        self.g.regions().seat_fields[core::mem::offset_of!(SeatHeader, active)]
    }
    fn stack_len(&self) -> u32 {
        self.g.zones[gx_state::zone::stack(4) as usize].len.into()
    }
}

fn decision(o: Outcome) -> Decision {
    match o {
        Outcome::Decision(d) => d,
        other => panic!("{other:?}"),
    }
}

/// What a run saw: lives at the end, the seats that lost life and drew in order, and the seats
/// that were asked a question in order.
struct Seen {
    active: u8,
    controller: u8,
    lives: [i32; 4],
    lost: Vec<u8>,
    drew: Vec<u8>,
    asked: Vec<u8>,
    hands: [u32; 4],
}

/// The first non-active seat to hold priority casts the spell and every seat passes
/// until it has resolved; each question goes to `answer(seat)`.
fn run(text: &str, third: bool, answer: impl Fn(u8) -> u16) -> Seen {
    let mut w = World::new(text);
    let armed = gx_alloc::check::arm();
    let mut d = w.first_priority(third);
    let (mut cast, mut asked, mut controller) = (false, [0u8; 8], 0u8);
    let mut n_asked = 0;
    let hand =
        |w: &World, s: usize| -> u32 { w.g.zones[gx_state::zone::hand(s) as usize].len.into() };
    let mut hands0 = [0u32; 4];
    for _ in 0..400 {
        if cast && w.stack_len() == 0 && d.kind == DecisionKind::Priority {
            break;
        }
        if d.kind == DecisionKind::Priority && d.seat != w.active() && d.count > 1 && !cast {
            cast = true;
            controller = d.seat;
            w.log.on = true;
            hands0 = core::array::from_fn(|s| hand(&w, s));
            d = w.apply(&d, 1);
            // The spell is on the stack and its card has left the hand.
            hands0[usize::from(controller)] -= 1;
            continue;
        }
        if cast && d.kind == DecisionKind::Choose {
            asked[n_asked] = d.seat;
            n_asked += 1;
            let a = answer(d.seat);
            d = w.apply(&d, a);
            continue;
        }
        d = w.apply(&d, 0);
    }
    assert!(
        cast,
        "a seat that is not the active one was offered the spell"
    );
    assert_eq!(w.stack_len(), 0, "the spell resolved");
    let hands = core::array::from_fn(|s| hand(&w, s) - hands0[s]);
    let lives = w.lives();
    assert_eq!(armed.disarm(), 0, "no allocation");
    Seen {
        active: w.active(),
        controller,
        lives,
        lost: w.log.lost[..w.log.nlost].to_vec(),
        drew: w.log.drew[..w.log.ndrew].to_vec(),
        asked: asked[..n_asked].to_vec(),
        hands,
    }
}

/// The seat `k` places after `a` in turn order.
fn after(a: u8, k: u8) -> u8 {
    (a + k) % 4
}

/// Lives from `(seat offset from the active seat, life)` pairs; the rest stay at 20.
fn lives(a: u8, set: &[(u8, i32)]) -> [i32; 4] {
    let mut l = [20; 4];
    for &(k, v) in set {
        l[usize::from(after(a, k))] = v;
    }
    l
}

/// CR 102.2, 101.4, 608.2c: each opponent loses 2 in turn order from the active seat, the
/// controller (the next seat) is skipped, and it gains 2 for each of the three: +6.
#[test]
fn levy_hits_three_opponents_in_turn_order() {
    let s = run(LEVY, false, |_| 0);
    let a = s.active;
    assert_eq!(s.controller, after(a, 1));
    assert_eq!(s.lives, lives(a, &[(0, 18), (1, 26), (2, 18), (3, 18)]));
    let order = [after(a, 0), after(a, 2), after(a, 3)];
    assert_eq!(s.lost, order, "from the active seat, not the controller");
}

/// CR 800.4a: a seat that has left is skipped, and the gain counts only the two left to lose.
#[test]
fn levy_skips_a_departed_seat() {
    let s = run(LEVY, true, |_| 0);
    let a = s.active;
    assert_eq!(s.lives, lives(a, &[(0, 18), (1, 24), (3, 18)]));
    assert_eq!(s.lost, [after(a, 0), after(a, 3)]);
}

/// CR 101.4, 608.2c: "each player draws a card" draws once at each seat in turn order from
/// the active player, the controller's included.
#[test]
fn each_player_draws_in_turn_order() {
    let s = run(ROUND, false, |_| 0);
    let a = s.active;
    assert_eq!(s.drew, [after(a, 0), after(a, 1), after(a, 2), after(a, 3)]);
    assert_eq!(s.hands, [1, 1, 1, 1]);
}

/// CR 101.4, 608.2d: a body that asks a question poses one decision per seat, in turn order
/// from the active player, and the loop resumes after each answer: the second and fourth
/// seats from the active one say yes.
#[test]
fn a_question_per_seat_in_turn_order() {
    let mut yes = [false; 4];
    let first = run(TOLL, false, |_| 0).active;
    yes[usize::from(after(first, 1))] = true;
    yes[usize::from(after(first, 3))] = true;
    let s = run(TOLL, false, |seat| u16::from(yes[usize::from(seat)]));
    let a = s.active;
    assert_eq!(
        s.asked,
        [after(a, 0), after(a, 1), after(a, 2), after(a, 3)]
    );
    assert_eq!(s.lost, [after(a, 1), after(a, 3)]);
    assert_eq!(s.lives, lives(a, &[(1, 19), (3, 19)]));
}

/// CR 800.4a: a departed seat is not asked.
#[test]
fn a_departed_seat_is_not_asked() {
    let s = run(TOLL, true, |_| 1);
    let a = s.active;
    assert_eq!(s.asked, [after(a, 0), after(a, 1), after(a, 3)]);
    assert_eq!(s.lives, lives(a, &[(0, 19), (1, 19), (3, 19)]));
}

/// D6: a rollback across the whole resolution (cast, loop, every answer) restores the store
/// byte for byte.
#[test]
fn a_rollback_across_the_loop_restores_the_store() {
    let mut w = World::new(LEVY);
    let armed = gx_alloc::check::arm();
    let mut d = w.first_priority(false);
    for _ in 0..200 {
        if d.kind == DecisionKind::Priority && d.seat != w.active() && d.count > 1 {
            break;
        }
        d = w.apply(&d, 0);
    }
    assert_ne!(d.seat, w.active());
    assert_eq!(armed.disarm(), 0, "no allocation");
    let before = Box::new(*w.g);
    let armed = gx_alloc::check::arm();
    let h = open_mark::<J, Rec, St>(&mut *w.g, &w.log).unwrap();
    d = w.apply(&d, 1);
    for _ in 0..100 {
        if w.stack_len() == 0 && d.kind == DecisionKind::Priority && w.lives() != [20; 4] {
            break;
        }
        d = w.apply(&d, 0);
    }
    assert_ne!(w.lives(), [20; 4], "the loop ran");
    let mut keeps = [Event::ZERO; 4];
    rollback::<J, Rec, St>(&mut w.g, &mut w.d, &mut w.log, h, &mut keeps, &[]).unwrap();
    assert!(*w.g == *before, "byte-equal after the rollback");
    assert_eq!(armed.disarm(), 0, "no allocation");
}
