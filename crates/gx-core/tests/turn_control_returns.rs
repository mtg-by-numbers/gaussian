//! A permanent whose control returns as its controller's turn begins
//! (CR 611.2b, 302.6; #426, owner row D-B2). #1531 reordered the turn start:
//! `turn::begin` now follows layer 2 (`follow::sync`) before it proposes
//! `TurnBegin`, and ends the seat's "until your next turn" durations only
//! after the turn is known to have begun (`ended`). A control effect that ends
//! there returns the permanent *after* `TurnBegin`'s `clear_sick` pass, so the
//! `ControlChange` back to the base controller would stamp `status::SICK` on a
//! permanent that has been its controller's since before the turn's first
//! step; CR 302.6 lets it attack in that turn. Before #426's fix (a551ded7) the
//! seat's attack step offered only the other creature and DONE. The turn start
//! now follows layer 2 a second time, as the turn begins
//! (`follow::sync_as_turn_begins`), and its `ControlChange` rows carry the
//! flag that clears the sickness (`control_flag::AS_TURN_BEGINS`); the guard
//! below also pins that the return lands before the turn's first step.
//!
//! The scenario DSL can express a control change to another seat only "until
//! end of turn" (`effect control pN ... eot`) and a "your next turn" duration
//! only for pumps (`lasting next-turn pump`), so the invented cards live here
//! as Rust constants. Every run is armed: the harness allocates nothing.

gx_alloc::install!();

use gx_compile::layout::types::CREATURE;
use gx_core::control::game::{self, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::legal::{arg_of, class, class_of, code, operand::OBJECT_BASE};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op as Instr;
use gx_prog::spell::{Spell, Target, Timing};
use gx_state::event::emit::dur;
use gx_state::event::{Event, EventKind as K};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::{Face, Filter, Op, Part, Program, layer};

type St = n4::Store;
type Dv = n4::Derived;
type J = Full;

/// A stand-in sorcery `{0}`, "seat `to` gains control of target creature until
/// your next turn" (CR 611.2b, 613.1b).
const G_SEIZE: u16 = 2;
/// A stand-in creature the spell takes: a 2/2.
const G_BEAR: u16 = 3;

const RT_SEIZE: u16 = 200;

const DECK: [u16; 20] = [G_SEIZE; 20];
/// The battlefield's zone code is 2 (02 "Target specs").
const G_BATTLEFIELD: u8 = 1 << 2;
const G_ONE_CREATURE: [Target; 1] = [Target::plain(G_BATTLEFIELD, CREATURE, false)];

struct Book {
    /// The seat the seize gives control to: filled in once the starting seat
    /// is known (the deal picks it, CR 103.1).
    to: u8,
    seize_ops: [Instr; 2],
}

impl Book {
    fn new() -> Self {
        let mut seize_ops = [Instr::ZERO; 2];
        assemble(
            &format!("ADD_EFFECT #0, r0, #{}\nRET", dur::UNTIL_YOUR_NEXT_TURN),
            &mut seize_ops,
        )
        .expect("assembles");
        Self { to: 0, seize_ops }
    }

    fn seize(&self) -> Spell<'_> {
        Spell {
            cost: [0; 8],
            targets: &G_ONE_CREATURE,
            timing: Timing::Sorcery,
            ops: &self.seize_ops,
            regs: 1,
            routine: RT_SEIZE,
            ..Spell::EMPTY
        }
    }
}

impl Program for Book {
    fn face(&self, card: u16, _face: u8) -> Face {
        match card {
            G_SEIZE => Face {
                types: gx_compile::layout::types::SORCERY,
                name: u32::from(card),
                ..Face::default()
            },
            G_BEAR => Face {
                types: CREATURE,
                power: 2,
                toughness: 2,
                name: u32::from(card),
                ..Face::default()
            },
            _ => Face::default(),
        }
    }

    fn spell(&self, card: u16, _face: u8) -> Option<Spell<'_>> {
        (card == G_SEIZE).then(|| self.seize())
    }

    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        (r == RT_SEIZE).then(|| self.seize())
    }

    /// Layer 2 (CR 613.1b): the literal seat `to` controls the record's
    /// object, while the record's own controller stays the caster (the "you"
    /// of "until your next turn", CR 611.2b).
    fn part(&self, routine: u16, i: u8) -> Option<Part> {
        (routine == RT_SEIZE && i == 0).then_some(Part {
            ext: 0,
            layer: layer::L2,
            op: Op::Control,
            arg: u64::from(self.to),
            p: 0,
            t: 0,
            from_regs: false,
            cda: false,
            filter: Filter::default(),
        })
    }
}

/// A `Full` log that keeps every row (allocated before any arming).
struct Log {
    ev: Box<[Event; 8192]>,
    n: usize,
}

impl Log {
    fn new() -> Self {
        Self {
            ev: Box::new([Event::ZERO; 8192]),
            n: 0,
        }
    }
    fn rows(&self) -> &[Event] {
        &self.ev[..self.n]
    }
}

impl FullLog for Log {
    fn append(&mut self, ev: &Event) {
        if self.n < self.ev.len() {
            self.ev[self.n] = *ev;
            self.n += 1;
        }
    }
    fn mark(&self) -> FullMark {
        FullMark::ZERO
    }
    fn check(&self, _m: FullMark) -> Result<(), FullLogError> {
        Ok(())
    }
    fn restore(&mut self, _m: FullMark) -> Result<(), FullLogError> {
        Ok(())
    }
}

struct World {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    log: Log,
    book: Book,
}

impl World {
    fn new() -> Self {
        let mut w = Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            log: Log::new(),
            book: Book::new(),
        };
        w.g.set_rng(&Xoshiro256::from_seed(426));
        let decks: [&[u16]; 4] = [&DECK; 4];
        w.with(|cx| {
            game::start(
                cx,
                &Setup {
                    decks: &decks,
                    life: 40,
                    format: 0,
                },
            )
            .unwrap()
        });
        w
    }

    fn with<R>(&mut self, f: impl FnOnce(&mut Ctx<'_, '_, J, dyn FullLog, St, StoreRng>) -> R) -> R {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut cx =
            Ctx::<J, dyn FullLog, St, StoreRng>::new(&mut *self.g, &mut *self.d, &mut self.log, &mut env);
        f(&mut cx)
    }

    fn step(&mut self) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        step::<J, dyn FullLog, St, StoreRng>(&mut self.g, &mut self.d, &mut self.log, &mut env).unwrap()
    }

    fn apply(&mut self, d: &Decision, i: u16) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        apply::<J, dyn FullLog, St, StoreRng>(&mut self.g, &mut self.d, &mut self.log, &mut env, d.tag, i)
            .unwrap()
    }

    /// The decision's legal codes.
    fn codes(&mut self, d: &Decision) -> Vec<u32> {
        let posing = d.frame;
        let kind = d.kind;
        let n = d.count;
        self.with(|cx| {
            let f = cx.frame(posing).unwrap();
            (0..n)
                .map(|i| gx_core::legal::nth(cx, f, kind, u32::from(i)).unwrap())
                .collect()
        })
    }

    /// Answers every decision with entry 0 (at a declare-attackers decision,
    /// with DONE, so no creature ever attacks) until a priority decision that
    /// offers a cast.
    fn until_cast(&mut self) -> Decision {
        let mut o = self.step();
        for _ in 0..20_000 {
            let d = decision(o);
            if d.kind == DecisionKind::Priority && d.count > 1 {
                return d;
            }
            o = self.answer(&d);
        }
        panic!("no cast offered");
    }

    /// Answers `d` the way the walk above does: DONE at declare attackers,
    /// entry 0 anywhere else.
    fn answer(&mut self, d: &Decision) -> Outcome {
        if d.kind == DecisionKind::DeclareAttackers {
            let done = code(class::DONE, 0);
            let i = self
                .codes(d)
                .iter()
                .position(|&c| c == done)
                .expect("DONE is always offered");
            return self.apply(d, i as u16);
        }
        self.apply(d, 0)
    }

    /// The candidate of `t` whose operand is `want` (`OBJECT_BASE` plus a slot).
    fn choose(&mut self, t: &Decision, want: u32) -> u16 {
        let posing = t.frame;
        let kind = t.kind;
        (0..t.count)
            .find(|&i| {
                self.with(|cx| {
                    let f = cx.frame(posing).unwrap();
                    arg_of(gx_core::legal::nth(cx, f, kind, u32::from(i)).unwrap())
                }) == want
            })
            .unwrap_or_else(|| panic!("no candidate {want}"))
    }

    /// Casts the offered sorcery at `target` and answers entry 0 until priority
    /// on an empty stack: the cast's resolution ended.
    fn cast_at(&mut self, d: Decision, target: ObjRef) {
        let t = decision(self.apply(&d, 1));
        let i = self.choose(&t, OBJECT_BASE + u32::from(target.slot));
        let mut o = self.apply(&t, i);
        for _ in 0..200 {
            let d = decision(o);
            if d.kind == DecisionKind::Priority && self.stack_len() == 0 {
                return;
            }
            o = self.answer(&d);
        }
        panic!("the resolution never ended");
    }

    fn stack_len(&self) -> usize {
        self.g.zones[zone::stack(4) as usize].len as usize
    }

    /// Puts `card` onto the battlefield controlled by `seat`.
    fn put(&mut self, card: u16, seat: u8) -> ObjRef {
        let bf = zone::battlefield(4);
        let slot = (0..self.g.slots.len())
            .find(|&i| zone::bit(&self.g.free, i))
            .expect("free slot");
        let o = self.with(|cx| {
            let b = cx.batch().unwrap();
            let ev = Event::zone_move(b, slot as u32, pack_dest(bf, Pos::Bottom), Cause::Create)
                .with_b(u32::from(card) | u32::from(seat) << 24);
            cx.emit_with(&ev, &[]).unwrap()
        });
        let s = &mut self.g.slots[usize::from(o.slot)];
        s.set_owner(seat);
        s.set_controller(seat);
        o
    }

    /// The live `UNTIL_YOUR_NEXT_TURN` records.
    fn live_until_next_turn(&self) -> usize {
        let r = &*self.g;
        r.ce.iter()
            .enumerate()
            .filter(|&(k, rec)| {
                rec.dur_kind == dur::UNTIL_YOUR_NEXT_TURN
                    && r.ce_free[k / 32] & (1 << (k % 32)) == 0
            })
            .count()
    }

    /// The store controller of `o`.
    fn controller(&self, o: ObjRef) -> u8 {
        self.g.slots[usize::from(o.slot)].controller()
    }

    /// The status bits of `o`.
    fn status(&self, o: ObjRef) -> u16 {
        self.g.slots[usize::from(o.slot)].status
    }

    /// Answers every decision with entry 0 (DONE at declare attackers) until
    /// `seat`'s next turn reaches its declare-attackers step, which is
    /// returned unanswered.
    fn drive_to_next_attack_step(&mut self, seat: u8) -> Decision {
        let first = self.g.turn_plan.turn_no;
        let mut o = self.step();
        for _ in 0..20_000 {
            let d = decision(o);
            if d.kind == DecisionKind::DeclareAttackers
                && self.g.turn_plan.active == seat
                && self.g.turn_plan.turn_no > first
            {
                return d;
            }
            o = self.answer(&d);
        }
        panic!("no attack step for seat {seat}");
    }
}

fn decision(o: Outcome) -> Decision {
    match o {
        Outcome::Decision(d) => d,
        other => panic!("{other:?}"),
    }
}

/// CR 611.2b, 302.6 (#426, owner row D-B2): a permanent whose control returns
/// "until your next turn" comes back as that turn begins, before its first
/// step, so it has been its controller's since the turn began (302.6) and is
/// not summoning sick: the seat may declare it as an attacker in that turn.
#[test]
fn a_permanent_whose_control_returns_as_the_turn_begins_can_attack() {
    let mut w = World::new();
    // Two creatures, so the attack step poses a declaration in either outcome:
    // `bear` is given away, `stay` never leaves a.
    let bear = w.put(G_BEAR, 0);
    let stay = w.put(G_BEAR, 0);
    let cast = w.until_cast();
    let first = w.g.turn_plan.turn_no;
    let a = cast.seat;
    let b = (a + 1) % 4;
    // The deal picked the starting seat; the seize gives control to the seat
    // after it (CR 103.1, 611.2b).
    w.book.to = b;
    w.cast_at(cast, bear);
    assert_eq!(w.controller(bear), b, "the spell's layer-2 part took it");
    assert_eq!(
        w.live_until_next_turn(),
        1,
        "one record, until a's next turn"
    );
    assert_ne!(
        w.status(bear) & status::SICK,
        0,
        "a control change mid-turn is summoning sick (302.6)"
    );
    let d = w.drive_to_next_attack_step(a);
    assert_eq!(
        w.g.turn_plan.turn_no,
        first + 4,
        "a's next turn is four turns on in a four-seat game"
    );
    assert_eq!(w.controller(bear), a, "the record ended: control returned");
    assert_eq!(w.live_until_next_turn(), 0, "the record ended");
    // CR 611.2b: the control returns *as the turn begins*, before the turn's
    // first step, not later in the turn.
    let rows = w.log.rows();
    let begin = rows
        .iter()
        .rposition(|e| e.event_kind() == Some(K::TurnBegin) && e.seat() == a)
        .expect("a's TurnBegin");
    let back = rows
        .iter()
        .rposition(|e| {
            e.event_kind() == Some(K::ControlChange) && e.seat() == a && e.a == bear.to_u32()
        })
        .expect("the ControlChange that returns it");
    assert!(back > begin, "the return follows a's TurnBegin");
    assert!(
        rows[begin + 1..back]
            .iter()
            .all(|e| e.event_kind() != Some(K::StepBegin)),
        "no step of the turn begins between a's TurnBegin and the return"
    );
    let codes = w.codes(&d);
    assert_eq!(
        w.status(bear) & status::SICK,
        0,
        "it has been a's since the turn began (302.6): {codes:x?}"
    );
    assert_eq!(
        codes.len(),
        7,
        "two creatures against three opponents, and DONE: {codes:x?}"
    );
    assert!(
        codes.iter().any(|&c| class_of(c) == class::ATTACK
            && gx_core::control::combat::split(arg_of(c)).0 == stay.slot),
        "the permanent that never left is offered: {codes:x?}"
    );
    // Declare it: one `DeclareAttacker` row, then attacking and tapped.
    let target = u32::from(b);
    let i = codes
        .iter()
        .position(|&c| {
            class_of(c) == class::ATTACK
                && gx_core::control::combat::split(arg_of(c)) == (bear.slot, target)
        })
        .expect("an attack with the returning permanent at the first opponent");
    let from = w.log.rows().len();
    let mut o = w.apply(&d, i as u16);
    assert!(
        matches!(o, Outcome::Decision(_)),
        "the declaration is answered by the next decision"
    );
    // The declaration finishes the attack step: stop at the next priority.
    for _ in 0..200 {
        let n = decision(o);
        if n.kind == DecisionKind::Priority {
            break;
        }
        o = w.answer(&n);
    }
    assert_eq!(
        w.log.rows()[from..]
            .iter()
            .filter(|e| e.event_kind() == Some(K::DeclareAttacker))
            .count(),
        1
    );
    assert_ne!(w.status(bear) & status::ATTACKING, 0, "it is attacking");
    assert_ne!(w.status(bear) & status::TAPPED, 0, "attacking tapped it");
}
