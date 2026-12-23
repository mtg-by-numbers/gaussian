//! A source and ability that make a layer-4 effect identical to one they
//! already made on the same object drop the older record, unless another
//! effect in a layer it writes stands in the way (stamped between the two, or
//! a static that may read what it adds; CR 613.7, 613.8c, 611.2a; the effect is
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
use gx_state::event::{Event, EventKind as K, open_mark, rollback};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::d06_layers::CeRecord;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Filter, Op, Part, Program, Rel, Static, layer};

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
/// A static that reads the type the shaper adds and sets types (layer 4).
const RT_READER: u16 = 202;
/// A static that grants a keyword to every permanent (layer 6, not written by
/// the shaper's record).
const RT_QUIET: u16 = 203;
/// Permanents whose one static is `RT_READER` and `RT_QUIET`.
const G_READER: u16 = 4;
const G_QUIET: u16 = 5;
/// A stand-in permanent: "{0}: gets +0/+0 until end of turn" (layer 7c no-op).
const G_ZERO_PUMP: u16 = 6;
/// A stand-in permanent: "{0}: gets +X/+0 until end of turn" via `from_regs` with X = 0.
const G_ZERO_REGS_PUMP: u16 = 7;
/// Routines for single-part `+0/+0` `Op::ModPt` (literal and `from_regs`).
const RT_ZERO_PUMP: u16 = 204;
const RT_ZERO_REGS_PUMP: u16 = 205;
const READER: [Static; 1] = [Static { routine: RT_READER, parts: 1, zones: 0 }];
const QUIET: [Static; 1] = [Static { routine: RT_QUIET, parts: 1, zones: 0 }];

const DECK: [u16; 20] = [G_FILLER; 20];

struct Book {
    ops: [Instr; 2],
    zero_ops: [Instr; 2],
}

impl Book {
    fn new() -> Self {
        let mut ops = [Instr::ZERO; 2];
        assemble(
            &format!("ADD_EFFECT #0, ctx.self, #{}\nRET", dur::INDEFINITE),
            &mut ops,
        )
        .expect("assembles");
        let mut zero_ops = [Instr::ZERO; 2];
        assemble(
            &format!("ADD_EFFECT #0, ctx.self, #{}\nRET", dur::END_OF_TURN),
            &mut zero_ops,
        )
        .expect("assembles");
        Self { ops, zero_ops }
    }

    fn shape(&self) -> Ability<'_> {
        self.ability_of(&self.ops, RT_BECOME, 1)
    }

    fn zero_pump(&self, routine: u16, regs: u8) -> Ability<'_> {
        self.ability_of(&self.zero_ops, routine, regs)
    }

    fn ability_of<'a>(&self, ops: &'a [Instr], routine: u16, regs: u8) -> Ability<'a> {
        Ability {
            any_player: false,
            cost: [0; 8],
            tap: false,
            mana: false,
            effect: Spell {
                ops,
                consts: &[],
                timing: Timing::Instant,
                routine,
                regs,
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
        if i != 0 {
            return None;
        }
        match card {
            G_SHAPER => Some(self.shape()),
            G_ZERO_PUMP => Some(self.zero_pump(RT_ZERO_PUMP, 1)),
            G_ZERO_REGS_PUMP => Some(self.zero_pump(RT_ZERO_REGS_PUMP, 2)),
            _ => None,
        }
    }

    fn ability_by_routine(&self, routine: u16) -> Option<Ability<'_>> {
        match routine {
            RT_BECOME => Some(self.shape()),
            RT_ZERO_PUMP => Some(self.zero_pump(RT_ZERO_PUMP, 1)),
            RT_ZERO_REGS_PUMP => Some(self.zero_pump(RT_ZERO_REGS_PUMP, 2)),
            _ => None,
        }
    }

    fn statics(&self, card: u16, _face: u8) -> &[Static] {
        match card {
            G_READER => &READER,
            G_QUIET => &QUIET,
            _ => &[],
        }
    }

    fn part(&self, routine: u16, i: u8) -> Option<Part> {
        let wide = |layer, op, arg| Part {
            ext: 0,
            layer,
            op,
            arg,
            p: 0,
            t: 0,
            from_regs: false,
            cda: false,
            filter: Filter {
                self_only: false,
                types_any: 1 << 1,
                ctl: Rel::Any,
                other: false,
                attached: false,
            },
        };
        match (routine, i) {
            (RT_READER, 0) => return Some(wide(layer::L4, Op::SetTypes, 1 << 3)),
            (RT_QUIET, 0) => return Some(wide(layer::L6, Op::AddKeywords, 1)),
            (RT_ZERO_PUMP, 0) => {
                return Some(Part {
                    ext: 0,
                    layer: layer::L7C,
                    op: Op::ModPt,
                    arg: 0,
                    p: 0,
                    t: 0,
                    from_regs: false,
                    cda: false,
                    filter: Filter::SELF,
                });
            }
            (RT_ZERO_REGS_PUMP, 0) => {
                return Some(Part {
                    ext: 0,
                    layer: layer::L7C,
                    op: Op::ModPt,
                    arg: 0,
                    p: 0,
                    t: 1,
                    from_regs: true,
                    cda: false,
                    filter: Filter::SELF,
                });
            }
            _ => {}
        }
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
        self.add_record(scope, RT_OTHER, [0; 3]);
    }

    /// A raw indefinite layer-4 record of `routine` with `regs` on `scope`.
    fn add_record(&mut self, scope: ObjRef, routine: u16, regs: [i16; 3]) {
        let k = (0..self.g.ce.len())
            .find(|&k| self.g.ce_free[k / 32] & (1 << (k % 32)) != 0)
            .expect("a free record");
        let mut r = CeRecord {
            src: scope.to_u32(),
            scope: scope.to_u32(),
            routine,
            part: 0,
            regs,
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

/// An older static that reads the added type (CR 613.8c) keeps both: the
/// second record must apply after it, as the first did before it.
#[test]
fn an_older_static_that_reads_the_added_type_keeps_both() {
    let mut w = World::new();
    w.put(G_READER, 0);
    w.put(G_SHAPER, 0);
    w.activate();
    w.activate();
    assert_eq!(w.live(RT_BECOME), 2, "both stay");
}

/// An object that is a copy of the reader has its static (CR 707.2) though its
/// own card has none, and its record is scoped to another object than the one
/// the effect changes: both stay.
#[test]
fn a_copy_of_the_reader_keeps_both() {
    let mut w = World::new();
    let copy = w.put(G_FILLER, 0);
    w.put(G_SHAPER, 0);
    let value = G_READER as i16;
    w.add_record(copy, gx_view::ce::BUILTIN_ENTRY_COPY_ROUTINE, [value, 0, 0]);
    w.activate();
    w.activate();
    assert_eq!(w.live(RT_BECOME), 2, "both stay");
}

/// A static that comes between two repeats keeps both (CR 613.7).
#[test]
fn a_static_between_two_repeats_keeps_both() {
    let mut w = World::new();
    w.put(G_SHAPER, 0);
    w.activate();
    w.put(G_READER, 0);
    w.activate();
    assert_eq!(w.live(RT_BECOME), 2, "both stay");
}

/// A static that works only in a layer the record does not write leaves the
/// collapse alone, so the pool still does not fill.
#[test]
fn a_static_in_another_layer_still_collapses() {
    let mut w = World::new();
    w.put(G_QUIET, 0);
    w.put(G_SHAPER, 0);
    for _ in 0..40 {
        w.activate();
    }
    assert_eq!(w.live(RT_BECOME), 1, "one record after 40 runs");
}

/// A live record of the same routine with other values is not the one the
/// activation makes again: both stay.
#[test]
fn other_values_keep_both() {
    let mut w = World::new();
    let shaper = w.put(G_SHAPER, 0);
    w.add_record(shaper, RT_BECOME, [5, 0, 0]);
    w.activate();
    assert_eq!(w.live(RT_BECOME), 2, "both stay");
}

/// A rollback past the second activation brings the older record back.
#[test]
fn a_rollback_restores_the_older_record() {
    let mut w = World::new();
    w.put(G_SHAPER, 0);
    w.activate();
    let snap = *w.g;
    let m = open_mark::<J, dyn FullLog, St>(&mut *w.g, &w.log).unwrap();
    w.activate();
    assert_eq!(w.live(RT_BECOME), 1);
    rollback::<J, dyn FullLog, St>(&mut w.g, &mut w.d, &mut w.log, m, &mut [], &[]).unwrap();
    assert!(*w.g == snap, "the older record is back, byte for byte");
    assert_eq!(w.live(RT_BECOME), 1);
}

/// Repeated single-part `+0/+0` `Op::ModPt` activations (literal and
/// `from_regs` with `X = 0`) stage zero `CeRecord`s and never exhaust
/// `Store.ce` past 160.
#[test]
fn zero_mod_pt_stages_no_ce_record() {
    for (card, routine) in [
        (G_ZERO_PUMP, RT_ZERO_PUMP),
        (G_ZERO_REGS_PUMP, RT_ZERO_REGS_PUMP),
    ] {
        let mut w = World::new();
        w.put(card, 0);
        for _ in 0..170 {
            w.activate();
        }
        assert_eq!(w.live(routine), 0, "no-op +0/+0 stages no record");
    }
}
