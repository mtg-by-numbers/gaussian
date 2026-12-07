//! A source and ability that make a layer-4 effect identical to one they
//! already made on the same object drop the older record, unless another
//! layer-4 effect was stamped between the two (CR 613.7, 611.2a; the effect is
//! idempotent, so the result is unchanged). The p11 canon-random game 33
//! activated one "becomes a creature" ability 33 times and stalled the view
//! at `chars::dep::MAX` records (a counted capacity stall).
//!
//! The world is built as `turn_start_ends.rs` does: the invented card is a
//! Rust constant, a permanent whose `{0}` ability is one `ADD_EFFECT` on
//! itself with the indefinite duration and one layer-4 part.

gx_alloc::install!();

use gx_core::control::game::{self, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::legal::{class, code};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op as Instr;
use gx_prog::spell::{Ability, Spell, Timing};
use gx_state::event::emit::{RECORD_WORDS, ce_flag, dur, record_to_words};
use gx_state::event::{Event, EventKind as K};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::d06_layers::CeRecord;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Filter, Op, Part, Program, layer};

type St = n4::Store;
type Dv = n4::Derived;
type J = Full;

/// A stand-in land-like permanent: "{0}: becomes legendary" (layer 4).
const G_SHAPER: u16 = 2;
/// A filler card the decks hold (no spell, nothing to cast).
const G_FILLER: u16 = 3;

const RT_BECOME: u16 = 200;
/// A routine only the test's own records use: another layer-4 effect.
const RT_OTHER: u16 = 201;

const DECK: [u16; 20] = [G_FILLER; 20];

struct Book {
    ops: [Instr; 2],
}

impl Book {
    fn new() -> Self {
        let mut ops = [Instr::ZERO; 2];
        assemble(
            &format!("ADD_EFFECT #0, ctx.self, #{}\nRET", dur::INDEFINITE),
            &mut ops,
        )
        .expect("assembles");
        Self { ops }
    }

    fn shape(&self) -> Ability<'_> {
        Ability {
            any_player: false,
            cost: [0; 8],
            tap: false,
            mana: false,
            effect: Spell {
                ops: &self.ops,
                consts: &[],
                timing: Timing::Instant,
                routine: RT_BECOME,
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
            ..Face::default()
        }
    }

    fn ability(&self, card: u16, _face: u8, i: u8) -> Option<Ability<'_>> {
        (card == G_SHAPER && i == 0).then(|| self.shape())
    }

    fn ability_by_routine(&self, routine: u16) -> Option<Ability<'_>> {
        (routine == RT_BECOME).then(|| self.shape())
    }

    fn part(&self, routine: u16, i: u8) -> Option<Part> {
        (matches!(routine, RT_BECOME | RT_OTHER) && i == 0).then_some(Part {
            ext: 0,
            layer: layer::L4,
            op: Op::AddTypes,
            arg: u64::from(1u8 << 1) << 16,
            p: 0,
            t: 0,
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

    fn with<R>(&mut self, f: impl FnOnce(&mut Ctx<'_, '_, J, Log, St, StoreRng>) -> R) -> R {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut cx =
            Ctx::<J, Log, St, StoreRng>::new(&mut *self.g, &mut *self.d, &mut self.log, &mut env);
        f(&mut cx)
    }

    fn step(&mut self) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        step::<J, Log, St, StoreRng>(&mut self.g, &mut self.d, &mut self.log, &mut env).unwrap()
    }

    fn apply(&mut self, d: &Decision, i: u16) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        apply::<J, Log, St, StoreRng>(&mut self.g, &mut self.d, &mut self.log, &mut env, d.tag, i)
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

    /// Activates the ability once and answers until it has resolved.
    fn activate(&mut self) {
        let d = self.until_activation();
        let mut o = self.apply(&d, 1);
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

    /// A raw layer-4 record of routine `RT_OTHER` on `scope` (another source).
    fn add_other(&mut self, scope: ObjRef) {
        let k = (0..self.g.ce.len())
            .find(|&k| self.g.ce_free[k / 32] & (1 << (k % 32)) != 0)
            .expect("a free record");
        let mut r = CeRecord {
            src: scope.to_u32(),
            scope: scope.to_u32(),
            routine: RT_OTHER,
            part: 0,
            dur_kind: dur::INDEFINITE,
            ..CeRecord::ZERO
        };
        r.set_flags(ce_flag::LOCKED);
        let mut payload = [0u16; RECORD_WORDS];
        assert!(record_to_words(&r, &mut payload));
        let ev = Event::new(K::CeAdd, 0).with_a(0).with_c(k as u32);
        self.with(|cx| cx.emit_with(&ev, &payload).unwrap());
    }

    /// Live records of `routine`.
    fn live(&self, routine: u16) -> usize {
        let r = &*self.g;
        r.ce.iter()
            .enumerate()
            .filter(|&(k, rec)| rec.routine == routine && r.ce_free[k / 32] & (1 << (k % 32)) == 0)
            .count()
    }
}

/// The 33rd identical activation with nothing between: one record, no stall.
#[test]
fn identical_repeats_with_nothing_between_collapse_to_one_record() {
    let mut w = World::new();
    w.put(G_SHAPER, 0);
    for _ in 0..40 {
        w.activate();
    }
    assert_eq!(w.live(RT_BECOME), 1, "one record after 40 identical runs");
}

/// Another layer-4 effect stamped between two repeats keeps both (CR 613.7).
#[test]
fn another_layer_four_effect_between_two_repeats_keeps_both() {
    let mut w = World::new();
    let shaper = w.put(G_SHAPER, 0);
    w.activate();
    w.add_other(shaper);
    w.activate();
    assert_eq!(w.live(RT_BECOME), 2, "both stay");
    assert_eq!(w.live(RT_OTHER), 1);
}
