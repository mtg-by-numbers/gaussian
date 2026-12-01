//! A copy's new-targets `Cast` frame (CR 707.10, 707.10c; 05 "Resolve",
//! `begin_new_targets`), driven through `step` and `apply` with real
//! decisions. The frame starts at 601.2c over the copy's run, opens its own
//! undo mark, asks no payment, emits no `CastCommitted` (the copy is not
//! cast, 707.10), and pops back to the `Resolve` frame. Every run armed:
//! zero allocations.

gx_alloc::install!();

use gx_core::control::game::{self, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::exec::zone_code;
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Spell, Target, Timing};
use gx_state::event::Event;
use gx_state::journal::{FullLog, FullLogError, FullMark, NoJournal};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::n4;
use gx_state::zone::{self, status};
use gx_view::ce::part::{Face, Part, Program, Static};

type St = n4::Store;
type Dv = n4::Derived;
type J = NoJournal;

const JAB: u16 = 1;
const ECHO: u16 = 2;
const JAB_ROUTINE: u16 = 7;
const ECHO_ROUTINE: u16 = 8;

const PLAYER: [Target; 1] = [Target::plain(0, 0, true)];
const A_SPELL: [Target; 1] = [Target::plain(1 << zone_code::STACK, 0, false)];

/// Card 1: "target player loses 3 life". Card 2: "copy target spell; its
/// controller may choose new targets". Both cost nothing.
struct Book {
    jab: [Op; 4],
    jab_n: usize,
    echo: [Op; 4],
    echo_n: usize,
}

impl Book {
    fn new() -> Self {
        let mut jab = [Op::ZERO; 4];
        let jab_n = assemble("LOSE_LIFE r0, #3\nRET", &mut jab).unwrap() + 1;
        let mut echo = [Op::ZERO; 4];
        let echo_n =
            assemble("COPY_STACK_OBJECT r1, r0, ctx.controller\nRET", &mut echo).unwrap() + 1;
        Self {
            jab,
            jab_n,
            echo,
            echo_n,
        }
    }
    fn jab(&self) -> Spell<'_> {
        Spell {
            targets: &PLAYER,
            timing: Timing::Instant,
            ops: &self.jab[..self.jab_n],
            regs: 2,
            routine: JAB_ROUTINE,
            ..Spell::EMPTY
        }
    }
    fn echo(&self) -> Spell<'_> {
        Spell {
            targets: &A_SPELL,
            timing: Timing::Instant,
            ops: &self.echo[..self.echo_n],
            regs: 2,
            routine: ECHO_ROUTINE,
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
        match card {
            JAB => Some(self.jab()),
            ECHO => Some(self.echo()),
            _ => None,
        }
    }
    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        match r {
            JAB_ROUTINE => Some(self.jab()),
            ECHO_ROUTINE => Some(self.echo()),
            _ => None,
        }
    }
}

struct NoLog;
impl FullLog for NoLog {
    fn append(&mut self, _: &Event) {}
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
    book: Book,
}

impl World {
    /// Seat 0 holds only jabs, seat 1 only echoes; the others jabs.
    fn new() -> Self {
        let mut w = Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            book: Book::new(),
        };
        w.g.set_rng(&Xoshiro256::from_seed(3));
        let (a, b) = ([JAB; 20], [ECHO; 20]);
        let decks: [&[u16]; 4] = [&a, &b, &a, &a];
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &w.book, &mut *w.x);
        let mut log = NoLog;
        let mut cx = Ctx::<J, NoLog, St, StoreRng>::new(&mut *w.g, &mut *w.d, &mut log, &mut env);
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
    fn step(&mut self) -> Decision {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        decision(
            step::<J, NoLog, St, StoreRng>(&mut self.g, &mut self.d, &mut NoLog, &mut env).unwrap(),
        )
    }
    fn apply(&mut self, d: &Decision, i: u16) -> Decision {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        decision(
            apply::<J, NoLog, St, StoreRng>(
                &mut self.g,
                &mut self.d,
                &mut NoLog,
                &mut env,
                d.tag,
                i,
            )
            .unwrap(),
        )
    }
    fn stack(&self) -> u16 {
        self.g.zones[zone::stack(4) as usize].len
    }
    /// Slots on the stack, bottom first.
    fn stack_slots(&self) -> Vec<u16> {
        let r = &*self.g;
        (0..r.slots.len() as u16)
            .filter(|&s| r.slots[s as usize].zone == zone::stack(4))
            .collect()
    }
}

fn decision(o: Outcome) -> Decision {
    match o {
        Outcome::Decision(d) => d,
        other => panic!("{other:?}"),
    }
}

/// Answers priority (entry 0 passes) until seat `seat` is offered a cast
/// (more than one entry); returns that decision. Other seats pass.
fn until_cast_by(w: &mut World, mut d: Decision, seat: u8) -> Decision {
    for _ in 0..200 {
        if d.kind == DecisionKind::Priority && d.seat == seat && d.count > 1 {
            return d;
        }
        d = w.apply(&d, 0);
    }
    panic!("no cast offered to seat {seat}");
}

/// Drives to the new-targets decision: seat 0 casts a jab at seat 2, seat 0
/// passes, seat 1 casts an echo at the jab, everyone passes, the echo
/// resolves and its copy poses the choice. Returns the decision and the
/// number of `CastCommitted` counts per seat before it.
fn reach_new_targets(w: &mut World) -> Decision {
    let d = w.step();
    let d = until_cast_by(w, d, 0);
    let t = w.apply(&d, 1);
    assert_eq!(t.kind, DecisionKind::Choose, "the jab's target");
    let p = w.apply(&t, 2);
    assert_eq!((p.kind, p.seat), (DecisionKind::Priority, 0));
    let d = w.apply(&p, 0);
    let d = until_cast_by(w, d, 1);
    let t = w.apply(&d, 1);
    assert_eq!(t.kind, DecisionKind::Choose, "the echo's target");
    assert_eq!(t.count, 1, "the jab is the only spell on the stack");
    let mut d = w.apply(&t, 0);
    assert_eq!(w.stack(), 2);
    // Every seat passes; the echo resolves.
    for _ in 0..8 {
        if d.kind == DecisionKind::Choose {
            return d;
        }
        d = w.apply(&d, 0);
    }
    panic!("the echo never posed the new targets");
}

/// CR 707.10c: the copy's controller (seat 1, who cast the copying spell)
/// is asked for a target over all four players; the copy, a new stack
/// object, exists while the choice is open; no cast is counted for it
/// (707.10), and no payment is asked.
#[test]
fn the_copys_controller_chooses_new_targets() {
    let mut w = World::new();
    let armed = gx_alloc::check::arm();
    let t = reach_new_targets(&mut w);
    assert_eq!(t.kind, DecisionKind::Choose);
    assert_eq!(
        t.seat, 1,
        "the copy's controller chooses, not the original's"
    );
    assert_eq!(t.count, 4, "all four players are legal");
    assert_eq!(w.g.history[1][3], 1, "one cast: the echo, not its copy");
    assert_eq!(w.g.history[0][3], 1);
    assert_eq!(armed.disarm(), 0);
    let stack = w.stack_slots();
    assert_eq!(stack.len(), 3, "the jab, the resolving echo and the copy");
    let copies: Vec<u16> = stack
        .iter()
        .copied()
        .filter(|&s| w.g.slots[s as usize].status & status::COPY != 0)
        .collect();
    assert_eq!(copies.len(), 1);
    assert_eq!(w.g.slots[copies[0] as usize].controller(), 1);
}

/// CR 707.10c, 608.2: the copy takes the chosen new target and resolves
/// first; the original resolves at its own target. The copy never reaches a
/// graveyard (704.5e); the spells cost no cast count beyond the two cast.
#[test]
fn the_copy_hits_the_new_target_and_the_original_its_own() {
    let mut w = World::new();
    let armed = gx_alloc::check::arm();
    let t = reach_new_targets(&mut w);
    // Entry 3: the fourth player (seat 3); the original aims at seat 2.
    let mut d = w.apply(&t, 3);
    assert_eq!(d.kind, DecisionKind::Priority, "back in the resolution");
    assert_eq!(w.stack(), 2, "the copy and the original wait");
    assert_eq!(w.g.history[1][3], 1, "choosing targets cast nothing");
    for _ in 0..16 {
        if w.stack() == 0 {
            break;
        }
        d = w.apply(&d, 0);
    }
    assert_eq!(w.stack(), 0);
    assert_eq!(w.g.seats[3].life, 17, "the copy hit the new target");
    assert_eq!(w.g.seats[2].life, 17, "the original hit its own");
    assert_eq!(w.g.seats[0].life, 20);
    assert_eq!(w.g.seats[1].life, 20);
    let gy = |s: usize| w.g.zones[zone::graveyard(s) as usize].len;
    assert_eq!(
        gy(0) + gy(1) + gy(2) + gy(3),
        2,
        "the jab and the echo only"
    );
    let _ = d;
    assert_eq!(armed.disarm(), 0);
}

/// CR 707.10c: the copy's controller may keep the copied target. The same
/// choice index that names the original's target (seat 2) leaves both
/// spells aimed at it.
#[test]
fn keeping_the_copied_target_is_allowed() {
    let mut w = World::new();
    let armed = gx_alloc::check::arm();
    let t = reach_new_targets(&mut w);
    let mut d = w.apply(&t, 2);
    for _ in 0..16 {
        if w.stack() == 0 {
            break;
        }
        d = w.apply(&d, 0);
    }
    assert_eq!(w.g.seats[2].life, 14, "both hit the same target");
    assert_eq!(w.g.seats[3].life, 20);
    let _ = d;
    assert_eq!(armed.disarm(), 0);
}
