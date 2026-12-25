//! A turn that makes more "gets +1/+1 until end of turn" effects than the record
//! table holds (160 at four seats): the effects on one object that add the same
//! kind of change, end together and share a source are one sum, so the table
//! frees records instead of stalling the step (CR 613.4c, 611.2a, 611.2c).
//! Search games between decks that repeat such a pump made 160 live records of
//! one effect, five or so on each of thirty-odd creatures, and stopped on the
//! full table (#4865).
//!
//! The world is built as `identical_effect_collapse.rs` does: invented cards as
//! Rust constants, a permanent whose `{0}` ability is one `ADD_EFFECT` on itself
//! with one layer-7c part.


gx_alloc::install!();

use gx_core::control::game::{self, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::legal::{class, code};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op as Instr;
use gx_prog::spell::{Ability, Spell, Timing};
use gx_state::event::Event;
use gx_state::event::emit::dur;
use gx_state::journal::{Full, FullLog, FullLogError, FullMark};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Filter, Op, Part, Program, layer};
use gx_view::chars;
use gx_view::derive::Buffer;

type St = n4::Store;
type Dv = n4::Derived;
type J = Full;

/// A stand-in creature: "{0}: gets +1/+2 until end of turn".
const G_PUMPER: u16 = 2;
/// A stand-in creature: "{0}: gets +1/+2 until end of turn, and again", two records of one batch, as a spell with two targets makes them.
const G_TWICE: u16 = 4;
/// A filler card the decks hold.
const G_FILLER: u16 = 3;
const RT_PUMP: u16 = 200;
const RT_TWICE: u16 = 201;
const DECK: [u16; 20] = [G_FILLER; 20];

/// The record table's size at four seats.
const RECORDS: usize = 160;

struct Book {
    ops: [Instr; 2],
    twice: [Instr; 5],
}

impl Book {
    fn new() -> Self {
        let mut ops = [Instr::ZERO; 2];
        assemble(
            &format!("ADD_EFFECT #0, ctx.self, #{}\nRET", dur::END_OF_TURN),
            &mut ops,
        )
        .expect("assembles");
        let mut twice = [Instr::ZERO; 5];
        let add = format!("ADD_EFFECT #0, ctx.self, #{}\n", dur::END_OF_TURN);
        assemble(&format!("BATCH_OPEN\n{add}{add}BATCH_CLOSE\nRET"), &mut twice).expect("assembles");
        Self { ops, twice }
    }

    fn pump(&self, routine: u16) -> Ability<'_> {
        Ability {
            any_player: false,
            cost: [0; 8],
            tap: false,
            mana: false,
            effect: Spell {
                ops: if routine == RT_TWICE { &self.twice } else { &self.ops },
                consts: &[],
                timing: Timing::Instant,
                routine,
                regs: 1,
                ..Spell::EMPTY
            },
            costs: &[],
            identity: 0,
            zone: 0,
        }
    }
}

impl Program for Book {
    fn face(&self, card: u16, _face: u8) -> Face {
        Face {
            name: u32::from(card),
            types: gx_compile::layout::types::CREATURE,
            power: 1,
            toughness: 1,
            ..Face::default()
        }
    }

    fn ability(&self, card: u16, _face: u8, i: u8) -> Option<Ability<'_>> {
        match (card, i) {
            (G_PUMPER, 0) => Some(self.pump(RT_PUMP)),
            (G_TWICE, 0) => Some(self.pump(RT_TWICE)),
            _ => None,
        }
    }

    fn ability_by_routine(&self, routine: u16) -> Option<Ability<'_>> {
        matches!(routine, RT_PUMP | RT_TWICE).then(|| self.pump(routine))
    }

    fn part(&self, routine: u16, i: u8) -> Option<Part> {
        (matches!(routine, RT_PUMP | RT_TWICE) && i == 0).then_some(Part {
            ext: 0,
            layer: layer::L7C,
            op: Op::ModPt,
            arg: 0,
            p: 1,
            t: 2,
            from_regs: false,
            cda: false,
            filter: Filter::SELF,
        })
    }
}

struct Log;

impl FullLog for Log {
    fn append(&mut self, _ev: &Event) {}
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

fn decision(o: Outcome) -> Decision {
    match o {
        Outcome::Decision(d) => d,
        other => panic!("{other:?}"),
    }
}

impl World {
    fn new() -> Self {
        let mut w = Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            log: Log,
            book: Book::new(),
        };
        w.g.set_rng(&Xoshiro256::from_seed(770));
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

    fn codes(&mut self, d: &Decision) -> Vec<u32> {
        let (posing, kind, n) = (d.frame, d.kind, d.count);
        self.with(|cx| {
            let f = cx.frame(posing).unwrap();
            (0..n)
                .map(|i| gx_core::legal::nth(cx, f, kind, u32::from(i)).unwrap())
                .collect()
        })
    }

    /// Answers entry 0 (DONE at declare attackers).
    fn answer(&mut self, d: &Decision) -> Outcome {
        if d.kind == DecisionKind::DeclareAttackers {
            let done = code(class::DONE, 0);
            let i = self.codes(d).iter().position(|&c| c == done).expect("DONE");
            return self.apply(d, i as u16);
        }
        self.apply(d, 0)
    }

    /// Answers until seat 0 holds priority with an activation offered.
    fn until_activation(&mut self) -> Decision {
        let mut o = self.step();
        for _ in 0..20_000 {
            let d = decision(o);
            if d.kind == DecisionKind::Priority && d.seat == 0 && d.count > 1 {
                return d;
            }
            o = self.answer(&d);
        }
        panic!("no activation offered");
    }

    fn stack_len(&self) -> usize {
        self.g.zones[zone::stack(4) as usize].len as usize
    }

    /// Activates the `i`th offered ability (1 is the first) and answers until
    /// it has resolved.
    fn activate(&mut self, i: u16) {
        let d = self.until_activation();
        let mut o = self.apply(&d, i);
        for _ in 0..200 {
            let d = decision(o);
            if d.kind == DecisionKind::Priority && self.stack_len() == 0 {
                return;
            }
            o = self.answer(&d);
        }
        panic!("the resolution never ended");
    }

    /// Puts `card` onto the battlefield under `seat`.
    fn put(&mut self, card: u16, seat: u8) -> ObjRef {
        let slot = (0..self.g.slots.len())
            .find(|&i| zone::bit(&self.g.free, i))
            .expect("free slot");
        let bf = zone::battlefield(4);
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
}

impl World {
    /// Seat 0's creature as the layers see it.
    fn pt(&mut self, o: ObjRef) -> (i16, i16) {
        chars::pull(&*self.g, &mut *self.d, &self.book, &mut *self.x).unwrap();
        let v = self.d.view();
        let ch = chars::get(&v, usize::from(o.slot)).expect("live slot");
        (ch.power, ch.toughness)
    }

    /// Live records.
    fn live(&self) -> usize {
        let r = &*self.g;
        (0..r.ce.len())
            .filter(|&k| r.ce_free[k / 32] & (1 << (k % 32)) == 0)
            .count()
    }
}

/// One creature pumped more often in a turn than the table has records: no
/// stall, fewer live records than activations, and the same power and
/// toughness as the sum of every activation.
#[test]
fn more_pumps_in_a_turn_than_records_are_one_sum() {
    let mut w = World::new();
    let o = w.put(G_PUMPER, 0);
    let n = RECORDS + 40;
    for _ in 0..n {
        w.activate(1);
    }
    assert!(w.live() < RECORDS, "the table never filled: {}", w.live());
    assert_eq!(w.pt(o), (1 + n as i16, 1 + 2 * n as i16));
}

/// Two creatures pumped in turn: each keeps its own sum, none takes the other's.
#[test]
fn each_creature_keeps_its_own_sum() {
    let mut w = World::new();
    let a = w.put(G_PUMPER, 0);
    let b = w.put(G_PUMPER, 0);
    let each = RECORDS / 2 + 20;
    for _ in 0..each {
        w.activate(1);
        w.activate(2);
    }
    assert!(w.live() < RECORDS, "the table never filled: {}", w.live());
    let n = each as i16;
    assert_eq!(w.pt(a), (1 + n, 1 + 2 * n));
    assert_eq!(w.pt(b), (1 + n, 1 + 2 * n));
}

/// One resolution that makes two effects, with 63 to 70 live before it: each gets a record of its
/// own (CR 611.2c). With 64 live both took the same one, and the game stopped.
#[test]
fn two_effects_of_one_resolution_past_the_64th_record() {
    for before in 63..=70 {
        let mut w = World::new();
        let a = w.put(G_PUMPER, 0);
        let b = w.put(G_TWICE, 0);
        for _ in 0..before {
            w.activate(1);
        }
        assert_eq!(w.live(), before);
        w.activate(2);
        assert_eq!(w.live(), before + 2);
        let n = before as i16;
        assert_eq!(w.pt(a), (1 + n, 1 + 2 * n));
        assert_eq!(w.pt(b), (3, 5));
    }
}
