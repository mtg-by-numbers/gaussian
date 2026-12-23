//! A turn start pays the duration watch and a second control sync only when a
//! record of its seat can end (CR 611.2b; #469 item 2). The `ce` header keeps
//! the seats that control a live "until your next turn" record, and the turn
//! start skips its watch and its second layer-2 follow on that mask and the
//! record-write count. Every run is armed where it says so.
//!
//! The world is built as `turn_control_returns.rs` does: the invented cards
//! are Rust constants because the scenario DSL cannot express a control change
//! "until your next turn".

gx_alloc::install!();

use gx_compile::layout::types::CREATURE;
use gx_core::control::game::{self, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::legal::{arg_of, class, code, operand::OBJECT_BASE};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op as Instr;
use gx_prog::spell::{Spell, Target, Timing};
use gx_state::event::emit::dur;
use gx_state::event::emit::{RECORD_WORDS, ce_flag, record_to_words};
use gx_state::event::{Event, EventKind as K};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::d06_layers::CeRecord;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Filter, Op, Part, Program, layer};
use gx_view::derive::{Buffer, ViewId};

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

/// A `ce` record of duration `kind` controlled by `ctl`, written as `CeAdd`.
fn add_record(w: &mut World, kind: u8, ctl: u8) -> usize {
    let k = (0..w.g.ce.len())
        .find(|&k| w.g.ce_free[k / 32] & (1 << (k % 32)) != 0)
        .expect("free ce record");
    let mut r = CeRecord {
        dur_kind: kind,
        ..CeRecord::ZERO
    };
    r.set_controller(ctl);
    r.set_flags(ce_flag::LOCKED);
    let mut payload = [0u16; RECORD_WORDS];
    assert!(record_to_words(&r, &mut payload));
    w.with(|cx| {
        let b = cx.batch().unwrap();
        cx.emit_with(
            &Event::new(K::CeAdd, b).with_a(0).with_c(k as u32),
            &payload,
        )
        .unwrap();
    });
    k
}

fn end_record(w: &mut World, k: usize) {
    w.with(|cx| {
        let b = cx.batch().unwrap();
        cx.emit_with(&Event::new(K::CeEnd, b).with_c(k as u32), &[])
            .unwrap();
    });
}

/// The seat mask after a `ce` pull, allocating nothing.
fn mask(w: &mut World) -> u8 {
    let armed = gx_alloc::check::arm();
    w.with(|cx| cx.pull(ViewId::Ce).unwrap());
    let m = gx_view::ce::next_turn_seats(&w.d.view());
    assert_eq!(armed.disarm(), 0, "the pull allocated");
    m
}

/// CR 611.2b: the `ce` header keeps the seats that control a live "until your
/// next turn" record, across adds, ends, a rollback and a cold rebuild.
#[test]
fn the_ce_header_keeps_the_next_turn_seat_mask() {
    let mut w = World::new();
    assert_eq!(mask(&mut w), 0);
    let one = add_record(&mut w, dur::UNTIL_YOUR_NEXT_TURN, 1);
    assert_eq!(mask(&mut w), 0b0010);
    let _three = add_record(&mut w, dur::UNTIL_YOUR_NEXT_TURN, 3);
    assert_eq!(mask(&mut w), 0b1010);
    add_record(&mut w, dur::END_OF_TURN, 2);
    assert_eq!(
        mask(&mut w),
        0b1010,
        "a clock record of another kind adds none"
    );
    // Roll back across the end of seat 1's record.
    let m = Some(gx_state::event::open_mark::<J, dyn FullLog, St>(&mut w.g, &w.log).unwrap());
    end_record(&mut w, one);
    assert_eq!(mask(&mut w), 0b1000);
    if let Some(m) = m {
        let mut staged = [];
        gx_state::event::rollback::<J, dyn FullLog, St>(
            &mut w.g,
            &mut w.d,
            &mut w.log,
            m,
            &mut staged,
            &[],
        )
        .unwrap();
        assert_eq!(mask(&mut w), 0b1010, "the rollback brings the record back");
    }
    // A cold `derived` rebuilds the same mask.
    let warm = mask(&mut w);
    *w.d = Dv::ZERO;
    assert_eq!(mask(&mut w), warm);
}

/// CR 611.2b: a turn start of a seat with no "until your next turn" record of
/// its own ends nothing: an "until end of turn" record and another seat's
/// "until your next turn" record both stay live, and no `CeEnd` row is written.
#[test]
fn a_turn_start_of_a_seat_with_no_record_skips_the_watch() {
    let mut w = World::new();
    let active = w.g.turn_plan.active;
    let other = (active + 2) % 4;
    add_record(&mut w, dur::END_OF_TURN, active);
    add_record(&mut w, dur::UNTIL_YOUR_NEXT_TURN, other);
    let from = w.log.rows().len();
    let mut o = w.step();
    for _ in 0..200 {
        let d = decision(o);
        if d.kind == DecisionKind::Priority {
            break;
        }
        o = w.answer(&d);
    }
    let rows = &w.log.rows()[from..];
    assert!(
        rows.iter().any(|e| e.event_kind() == Some(K::TurnBegin)),
        "the turn began"
    );
    assert!(
        rows.iter().all(|e| e.event_kind() != Some(K::CeEnd)),
        "nothing ended at the turn start"
    );
    let live = (0..w.g.ce.len())
        .filter(|&k| w.g.ce_free[k / 32] & (1 << (k % 32)) == 0)
        .count();
    assert_eq!(live, 2, "both records are still live");
}

/// CR 611.2b, 302.6, 613.1b: the guard that the skips never skip a needed end
/// or return. Another seat's turn starts leave the record alone; the
/// caster's next turn ends it, and the returned permanent's `ControlChange`
/// row carries `AS_TURN_BEGINS`, so it is not summoning sick.
#[test]
fn a_returned_control_follows_as_the_turn_begins() {
    let mut w = World::new();
    let bear = w.put(G_BEAR, 0);
    w.put(G_BEAR, 0);
    let cast = w.until_cast();
    let a = cast.seat;
    w.book.to = (a + 1) % 4;
    w.cast_at(cast, bear);
    assert_eq!(w.live_until_next_turn(), 1, "the record is live");
    let from = w.log.rows().len();
    w.drive_to_next_attack_step(a);
    assert_eq!(w.live_until_next_turn(), 0, "the record ended");
    let rows = &w.log.rows()[from..];
    let begin = rows
        .iter()
        .rposition(|e| e.event_kind() == Some(K::TurnBegin) && e.seat() == a)
        .expect("a's TurnBegin");
    assert!(
        rows[..begin]
            .iter()
            .all(|e| e.event_kind() != Some(K::CeEnd)),
        "no other seat's turn start ended the record"
    );
    assert!(
        rows[begin..]
            .iter()
            .any(|e| e.event_kind() == Some(K::CeEnd)),
        "a's turn start ended it"
    );
    let back = rows[begin..]
        .iter()
        .find(|e| e.event_kind() == Some(K::ControlChange) && e.a == bear.to_u32())
        .expect("the return");
    assert_eq!(
        back.flags(),
        gx_state::event::emit::control_flag::AS_TURN_BEGINS
    );
    assert_eq!(w.controller(bear), a);
    assert_eq!(w.status(bear) & gx_state::zone::status::SICK, 0, "not sick");
}
