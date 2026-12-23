//! A `TurnBegin` a replacement drops (CR 614.10, 611.2; #426): the turn never
//! began, so the seat's "until your next turn" durations must not end. On
//! `origin/main` `begin` ends them before it proposes the `TurnBegin`, so the
//! drop leaves them already ended. A `CeEnd` batch that waits in a `Replace`
//! frame is the other path through the same stage: it ends once the frame pops
//! and the turn goes on, and `TurnBegin` is proposed once.

gx_alloc::install!();

use gx_compile::layout::types::{CREATURE, ENCHANTMENT, SORCERY};
use gx_core::control::game::{self, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::legal::arg_of;
use gx_core::legal::operand::OBJECT_BASE;
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op as Instr;
use gx_prog::spell::{Spell, Target, Timing};
use gx_state::event::emit::dur;
use gx_state::event::{Event, EventKind as K};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Filter, Op, Part, Program, layer};
use gx_view::chars;
use gx_view::derive::{Buffer, ViewId};
use gx_view::repl_index;

type St = n4::Store;
type Dv = n4::Derived;
type J = Full;

/// A stand-in sorcery `{0}`, "target creature gets +1/+1 until your next turn".
const G_LIFT: u16 = 2;
/// A stand-in creature the effect pumps.
const G_BANNER: u16 = 3;
/// A stand-in permanent: opponents' `TurnBegin` is dropped (CR 614.10, 500.7).
const G_HALT: u16 = 4;
/// A stand-in permanent: an optional `CeEnd` replacement, so the batch waits
/// in a `Replace` frame (CR 616.1).
const G_DELAY: u16 = 5;

const RT_LIFT: u16 = 100;

const DECK: [u16; 20] = [G_LIFT; 20];
/// The battlefield's zone code is 2 (02 "Target specs").
const G_BATTLEFIELD: u8 = 1 << 2;
const G_ONE_CREATURE: [Target; 1] = [Target::plain(G_BATTLEFIELD, CREATURE, false)];

/// Opponents' `TurnBegin` is dropped (CR 614.10): the source's controller is
/// `you`, so an affected seat other than it passes `OPPONENT`.
const G_HALT_DEFS: [repl_index::ReplDef; 1] = [repl_index::ReplDef {
    kind: K::TurnBegin,
    zq: 0,
    qualifier: 0,
    class: repl_index::class::CANT,
    flags: 0,
    routine: repl_index::routine::code(repl_index::routine::DROP, 0),
    affected: repl_index::filter::OPPONENT,
    source: repl_index::filter::ANY,
}];

/// An optional `CeEnd` replacement that keeps the row: the batch waits in a
/// `Replace` frame, and applying it changes nothing (an "instead, 1 copy").
const G_DELAY_DEFS: [repl_index::ReplDef; 1] = [repl_index::ReplDef {
    kind: K::CeEnd,
    zq: 0,
    qualifier: 0,
    class: repl_index::class::OTHER,
    flags: repl_index::flags::OPTIONAL,
    routine: repl_index::routine::code(repl_index::routine::REPEAT, 1),
    affected: repl_index::filter::ANY,
    source: repl_index::filter::ANY,
}];

struct Book {
    lift_ops: [Instr; 2],
}

impl Book {
    fn new() -> Self {
        let mut lift_ops = [Instr::ZERO; 2];
        assemble(
            &format!("ADD_EFFECT #0, r0, #{}\nRET", dur::UNTIL_YOUR_NEXT_TURN),
            &mut lift_ops,
        )
        .expect("assembles");
        Self { lift_ops }
    }

    fn lift(&self) -> Spell<'_> {
        Spell {
            cost: [0; 8],
            targets: &G_ONE_CREATURE,
            timing: Timing::Sorcery,
            ops: &self.lift_ops,
            regs: 1,
            routine: RT_LIFT,
            ..Spell::EMPTY
        }
    }
}

impl Program for Book {
    fn face(&self, card: u16, _face: u8) -> Face {
        match card {
            G_LIFT => Face {
                types: SORCERY,
                name: u32::from(card),
                ..Face::default()
            },
            G_BANNER => Face {
                types: CREATURE,
                power: 1,
                toughness: 1,
                name: u32::from(card),
                ..Face::default()
            },
            G_HALT | G_DELAY => Face {
                types: ENCHANTMENT,
                name: u32::from(card),
                ..Face::default()
            },
            _ => Face::default(),
        }
    }

    fn spell(&self, card: u16, _face: u8) -> Option<Spell<'_>> {
        (card == G_LIFT).then(|| self.lift())
    }

    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        (r == RT_LIFT).then(|| self.lift())
    }

    fn part(&self, routine: u16, i: u8) -> Option<Part> {
        (routine == RT_LIFT && i == 0).then_some(Part {
            ext: 0,
            layer: layer::L7C,
            op: Op::ModPt,
            arg: 0,
            p: 1,
            t: 1,
            from_regs: false,
            cda: false,
            filter: Filter::default(),
        })
    }

    fn has_repl_defs(&self) -> bool {
        true
    }

    fn repl_defs(&self, card: u16, _face: u8) -> &[repl_index::ReplDef] {
        match card {
            G_HALT => &G_HALT_DEFS,
            G_DELAY => &G_DELAY_DEFS,
            _ => &[],
        }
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

    /// Answers every decision with entry 0 until `stop` holds at one, which is
    /// returned unanswered.
    fn drive(&mut self, mut stop: impl FnMut(&St, &Decision) -> bool) -> Decision {
        let mut o = self.step();
        for _ in 0..20_000 {
            let d = decision(o);
            if stop(&self.g, &d) {
                return d;
            }
            o = self.apply(&d, 0);
        }
        panic!("the stop never held");
    }

    /// Answers entry 0 until a priority decision that offers a cast.
    fn until_cast(&mut self) -> Decision {
        let mut o = self.step();
        for _ in 0..20_000 {
            let d = decision(o);
            if d.kind == DecisionKind::Priority && d.count > 1 {
                return d;
            }
            o = self.apply(&d, 0);
        }
        panic!("no cast offered");
    }

    /// The candidate of `t` whose operand is `want` (`OBJECT_BASE` plus a slot).
    fn choose(&mut self, t: &Decision, want: u32) -> u16 {
        (0..t.count)
            .find(|&i| {
                let posing = t.frame;
                let kind = t.kind;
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
            o = self.apply(&d, 0);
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

    /// The layer-7c power of the permanent in slot `o`.
    fn power(&mut self, o: ObjRef) -> i16 {
        self.with(|cx| {
            cx.pull(ViewId::Chars).unwrap();
            chars::power(&cx.d.view(), usize::from(o.slot)).unwrap()
        })
    }

    /// The `TurnBegin` rows for `seat` since row `from`.
    fn turn_begins(&self, seat: u8, from: usize) -> usize {
        self.log.rows()[from..]
            .iter()
            .filter(|e| e.event_kind() == Some(K::TurnBegin) && e.seat() == seat)
            .count()
    }
}

fn decision(o: Outcome) -> Decision {
    match o {
        Outcome::Decision(d) => d,
        other => panic!("{other:?}"),
    }
}

/// CR 611.2, 614.10 (#426): a `TurnBegin` a replacement drops is no beginning,
/// so the seat's "until your next turn" record and its +1/+1 survive it.
#[test]
fn a_dropped_turn_begin_keeps_the_until_your_next_turn_effect() {
    let mut w = World::new();
    let banner = w.put(G_BANNER, 0);
    let cast = w.until_cast();
    let s0 = cast.seat;
    let s1 = (s0 + 1) % 4;
    w.cast_at(cast, banner);
    assert_eq!(w.live_until_next_turn(), 1, "the lift made one record");
    assert_eq!(w.power(banner), 2, "the lift pumps the banner");
    // Seat 1's own `TurnBegin` is not affected, but seat 0's next one is.
    w.put(G_HALT, s1);
    // Seat 0's next turn is dropped: the turn number moves only for seat 1's.
    w.drive(|g, d| {
        d.kind == DecisionKind::Priority && g.turn_plan.active == s1 && g.turn_plan.turn_no == 3
    });
    assert_eq!(
        w.live_until_next_turn(),
        1,
        "the dropped TurnBegin is no beginning: the record is still live"
    );
    assert_eq!(w.power(banner), 2, "the +1/+1 is still there");
}

/// CR 616.1, 611.2 (#426): a `CeEnd` batch that waits in a `Replace` frame
/// still ends both records once the frame pops, and the turn start proposes
/// `TurnBegin` exactly once (the `BEGUN`/`PROPOSED` handshake).
#[test]
fn a_ce_end_batch_that_suspends_still_finishes_the_turn_start() {
    let mut w = World::new();
    let banner = w.put(G_BANNER, 0);
    let first = w.until_cast();
    let s0 = first.seat;
    w.cast_at(first, banner);
    let second = w.until_cast();
    w.cast_at(second, banner);
    assert_eq!(w.live_until_next_turn(), 2, "two lifts made two records");
    w.put(G_DELAY, s0);
    let from = w.log.n;
    // Seat 0's next turn is the fifth turn of a four-seat game (none dropped).
    w.drive(|g, d| {
        d.kind == DecisionKind::Priority && g.turn_plan.active == s0 && g.turn_plan.turn_no >= 5
    });
    assert_eq!(
        w.live_until_next_turn(),
        0,
        "both records end once the frame pops"
    );
    assert_eq!(
        w.turn_begins(s0, from),
        1,
        "TurnBegin is proposed exactly once"
    );
}
