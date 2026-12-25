//! `EXCHANGE_CONTROL` op (CR 701.12, 701.12a, 701.12b; #841).
//!
//! Tests exchanging control of two battlefield permanents via two indefinite
//! layer-2 continuous control effects (701.12b) that survive subsequent `chars`
//! refreshes, `control::follow::sync`, and turn boundaries; no-ops when either
//! permanent left the battlefield, is phased out (701.12a, 702.26b), or shares
//! a controller (701.12b); reading layer-2 controllers rather than stale store
//! controllers (613.1b); atomicity when fewer than two `CeRecord` slots are
//! free; and byte-equal rollback and replay with zero allocations while armed.

gx_alloc::install!();

use gx_compile::layout::types::{CREATURE, INSTANT};
use gx_core::control::game::{self, Setup};
use gx_core::control::step::id;
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::exec::{Context, Exec, ExecError, Routine, Work};
use gx_core::legal::{self, class, code};
use gx_log::replay::{Record, verify_into};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op as Instr;
use gx_prog::spell::{Ability, Spell, Target, Timing};
use gx_state::event::emit::{RECORD_WORDS, ce_flag, dur, record_to_words};
use gx_state::event::{Event, EventKind as K, emit, next_batch, open_mark, rollback};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark, Journal, Undo};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::d06_layers::CeRecord;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::{Face, Filter, Op, Part, Program, Static, layer};
use gx_view::derive::{Buffer, PullCx, ViewId};

type St = n4::Store;
type Dv = n4::Derived;
type Rec = Record<St>;

const FILL: u16 = 1;
const HOUND: u16 = 10;
const SWAP_CARD: u16 = 20;

const RT_SWAP: u16 = 1;
const RT_STEAL: u16 = 7;

const DECK: [u16; 30] = [FILL; 30];
const TWO_CREATURES: [Target; 2] = [
    Target::plain(1 << 2, CREATURE, false),
    Target::plain(1 << 2, CREATURE, false),
];

struct Book {
    swap: [Instr; 3],
}

impl Book {
    fn new() -> Self {
        let mut swap = [Instr::ZERO; 3];
        assemble("EXCHANGE_CONTROL r0, r1\nRET", &mut swap).unwrap();
        Self { swap }
    }

    fn spell_of(&self, r: u16) -> Option<Spell<'_>> {
        (r == RT_SWAP).then_some(Spell {
            timing: Timing::Instant,
            ops: &self.swap,
            targets: &TWO_CREATURES,
            routine: RT_SWAP,
            ..Spell::EMPTY
        })
    }
}

impl Program for Book {
    fn face(&self, card: u16, _face: u8) -> Face {
        let (types, power, toughness) = match card {
            HOUND => (CREATURE, 2, 2),
            SWAP_CARD => (INSTANT, 0, 0),
            _ => return Face::default(),
        };
        Face {
            types,
            power,
            toughness,
            name: u32::from(card),
            ..Face::default()
        }
    }

    fn statics(&self, _card: u16, _face: u8) -> &[Static] {
        &[]
    }

    fn part(&self, routine: u16, part: u8) -> Option<Part> {
        (routine == RT_STEAL && part == 0).then_some(Part {
            ext: 0,
            layer: layer::L2,
            op: Op::Control,
            arg: Part::EFFECT_CONTROLLER,
            p: 0,
            t: 0,
            from_regs: false,
            cda: false,
            filter: Filter::SELF,
        })
    }

    fn spell(&self, card: u16, _face: u8) -> Option<Spell<'_>> {
        (card == SWAP_CARD)
            .then(|| self.spell_of(RT_SWAP))
            .flatten()
    }

    fn spell_by_routine(&self, routine: u16) -> Option<Spell<'_>> {
        self.spell_of(routine)
    }

    fn ability(&self, _card: u16, _face: u8, _i: u8) -> Option<Ability<'_>> {
        None
    }
}

struct CountLog {
    kinds: [u32; 128],
}

impl CountLog {
    fn new() -> Self {
        Self { kinds: [0; 128] }
    }

    fn of(&self, k: K) -> u32 {
        self.kinds[k as usize]
    }
}

impl FullLog for CountLog {
    fn append(&mut self, ev: &Event) {
        self.kinds[(ev.kind & 0x7f) as usize] += 1;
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

struct World<'a, J, L> {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    log: L,
    book: &'a Book,
    _j: core::marker::PhantomData<J>,
}

impl<'a, J: Journal, L: FullLog + 'static> World<'a, J, L> {
    fn new(seed: u64, book: &'a Book, mut log: L) -> Self {
        let mut g = Box::new(St::EMPTY);
        g.set_rng(&Xoshiro256::from_seed(seed));
        let mut d = Box::new(Dv::ZERO);
        let mut x = Box::new(Scratch::ZERO);
        let decks: [&[u16]; 4] = [&DECK, &DECK, &DECK, &DECK];
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, book, &mut *x);
        let mut cx = Ctx::<J, dyn FullLog, St, StoreRng>::new(&mut g, &mut d, &mut log, &mut env);
        game::start(
            &mut cx,
            &Setup {
                decks: &decks,
                life: 40,
                format: 0,
            },
        )
        .unwrap();
        Self {
            g,
            d,
            x,
            log,
            book,
            _j: core::marker::PhantomData,
        }
    }

    fn pick(&mut self, dec: Decision, want: u32) -> Decision {
        let mut buf = [0u32; 64];
        let mut sink = legal::Sink::all(&mut buf);
        {
            let mut src = StoreRng;
            let mut env = Env::new(&mut src, self.book, &mut *self.x);
            let mut cx =
                Ctx::<J, dyn FullLog, St, StoreRng>::new(&mut self.g, &mut self.d, &mut self.log, &mut env);
            let f = cx.frame(dec.frame).expect("posing frame");
            legal::enumerate(&mut cx, f, dec.kind, &mut sink);
        }
        let n = (sink.count() as usize).min(buf.len());
        let idx = buf[..n]
            .iter()
            .position(|&c| c == want)
            .unwrap_or_else(|| panic!("code {want:#x} not in {:?}", &buf[..n]));
        match apply::<J, dyn FullLog, St, StoreRng>(
            &mut *self.g,
            &mut *self.d,
            &mut self.log,
            &mut Env::new(&mut StoreRng, self.book, &mut *self.x),
            dec.tag,
            idx as u16,
        )
        .unwrap()
        {
            Outcome::Decision(next) => next,
            other => panic!("expected decision, got {other:?}"),
        }
    }

    fn drive(&mut self, mut stop: impl FnMut(&St, &Decision) -> bool) -> Decision {
        let mut o = step::<J, dyn FullLog, St, StoreRng>(
            &mut self.g,
            &mut self.d,
            &mut self.log,
            &mut Env::new(&mut StoreRng, self.book, &mut *self.x),
        )
        .unwrap();
        for _ in 0..20_000 {
            let Outcome::Decision(d) = o else {
                panic!("unexpected outcome {o:?}");
            };
            if stop(&self.g, &d) {
                return d;
            }
            o = apply::<J, dyn FullLog, St, StoreRng>(
                &mut *self.g,
                &mut *self.d,
                &mut self.log,
                &mut Env::new(&mut StoreRng, self.book, &mut *self.x),
                d.tag,
                0,
            )
            .unwrap();
        }
        panic!("drive did not reach stop");
    }

    fn put(&mut self, card: u16, owner: u8, to: u8) -> ObjRef {
        let slot = (0..self.g.slots.len())
            .find(|&i| zone::bit(&self.g.free, i))
            .expect("free slot");
        let b = next_batch(&mut *self.g).unwrap();
        let ev = Event::zone_move(
            b,
            slot as u32 | (u32::from(card) << 16),
            pack_dest(to, Pos::Top),
            Cause::Create,
        )
        .with_b(u32::from(card) | (u32::from(owner) << 24));
        emit::<J, dyn FullLog, St>(&mut *self.g, &mut *self.d, &mut self.log, &ev, &[]).unwrap()
    }

    fn cast_two(&mut self, dec: Decision, spell: ObjRef, a: ObjRef, b: ObjRef) -> Decision {
        let d = self.pick(dec, code(class::CAST, u32::from(spell.slot) << 8));
        assert_eq!(d.kind, DecisionKind::Choose);
        let d = self.pick(
            d,
            code(
                class::CHOOSE,
                legal::operand::OBJECT_BASE + u32::from(a.slot),
            ),
        );
        assert_eq!(d.kind, DecisionKind::Choose);
        self.pick(
            d,
            code(
                class::CHOOSE,
                legal::operand::OBJECT_BASE + u32::from(b.slot),
            ),
        )
    }

    fn pass_round(&mut self, mut dec: Decision) -> Decision {
        for _ in 0..4 {
            assert_eq!(dec.kind, DecisionKind::Priority);
            dec = self.pick(dec, code(class::PASS, 0));
        }
        dec
    }

    fn chars_controller(&mut self, o: ObjRef) -> u8 {
        let mut pcx = PullCx::new(self.book, &mut *self.x);
        pcx.pull(&*self.g, &mut *self.d, ViewId::Chars).unwrap();
        gx_view::chars::get(&self.d.view(), usize::from(o.slot))
            .unwrap()
            .controller()
    }

    fn exec_swap(&mut self, a: u32, b: u32) -> Result<(), ExecError> {
        let routine = Routine {
            ops: &self.book.swap,
            consts: &[],
        };
        let mut staged = [Event::ZERO; 16];
        let mut payload = [0u16; 64];
        let mut src = StoreRng;
        let mut ex = Exec::new(
            Context::seats(0, 0),
            Work {
                staged: &mut staged,
                payload: &mut payload,
                derive: PullCx::new(self.book, &mut *self.x),
            },
        );
        ex.regs.r[0] = a;
        ex.regs.r[1] = b;
        ex.run::<J, dyn FullLog, St, StoreRng>(
            &mut *self.g,
            &mut *self.d,
            &mut self.log,
            &mut src,
            &routine,
            64,
        )
        .map(|_| ())
    }

    fn end_all_check(&mut self) -> usize {
        let mut ended = 0;
        loop {
            let mut pcx = PullCx::new(self.book, &mut *self.x);
            pcx.pull(&*self.g, &mut *self.d, ViewId::Chars).unwrap();
            let mut out = [0u16; 2];
            let r = gx_view::ce::watch(
                &*self.g,
                &self.d.view(),
                gx_view::ce::Point::Check,
                &|_| false,
                &mut out,
            );
            for &k in &out[..r.written] {
                let ev = Event::new(K::CeEnd, 0).with_c(k as u32);
                emit::<J, dyn FullLog, St>(&mut *self.g, &mut *self.d, &mut self.log, &ev, &[]).unwrap();
            }
            ended += r.written;
            if r.total == r.written {
                return ended;
            }
        }
    }
}

/// CR 701.12, 701.12b: exchanging control creates two indefinite layer-2
/// control effects; both permanents swap controllers and stay swapped across
/// `chars` refreshes, `control::follow::sync`, priority passes, and a turn
/// boundary.
#[test]
fn exchange_control_swaps_controllers_permanently_through_layer_2() {
    let book = Book::new();
    let bf = zone::battlefield(n4::N);
    let mut w = World::<Full, CountLog>::new(7, &book, CountLog::new());
    let _ = w.drive(|g, d| d.kind == DecisionKind::Priority && g.turn_plan.cursor == id::UPKEEP);
    let s0 = w.g.turn_plan.active;
    let s1 = (s0 + 1) % 4;
    let a = w.put(HOUND, s0, bf);
    let b = w.put(HOUND, s1, bf);
    let spell = w.put(SWAP_CARD, s0, zone::hand(s0 as usize));
    let dec = w.drive(|g, d| d.kind == DecisionKind::Priority && g.turn_plan.cursor == id::MAIN1);

    let ce_before = w.log.of(K::CeAdd);
    let cc_before = w.log.of(K::ControlChange);
    let dec = w.cast_two(dec, spell, a, b);
    let dec = w.pass_round(dec);

    assert_eq!(w.log.of(K::CeAdd) - ce_before, 2, "two layer-2 CeAdd rows");
    assert_eq!(
        w.log.of(K::ControlChange) - cc_before,
        2,
        "follow::sync updates both store controllers"
    );
    assert_eq!(w.chars_controller(a), s1);
    assert_eq!(w.chars_controller(b), s0);
    assert_eq!(w.g.slots[a.slot as usize].controller(), s1);
    assert_eq!(w.g.slots[b.slot as usize].controller(), s0);

    // Stay swapped across a full turn boundary (cleanup does not end indefinite effects).
    let _ = w.pick(dec, code(class::PASS, 0));
    let _ = w.drive(|g, d| {
        d.kind == DecisionKind::Priority
            && g.turn_plan.cursor == id::MAIN1
            && g.turn_plan.active == s1
    });
    assert_eq!(w.chars_controller(a), s1);
    assert_eq!(w.chars_controller(b), s0);
    assert_eq!(w.g.slots[a.slot as usize].controller(), s1);
    assert_eq!(w.g.slots[b.slot as usize].controller(), s0);
}

/// CR 701.12a: if either permanent left the battlefield (stale ObjRef or live
/// non-battlefield ObjRef), nothing happens.
#[test]
fn exchange_control_does_nothing_when_one_permanent_left_battlefield() {
    let book = Book::new();
    let bf = zone::battlefield(n4::N);
    let mut w = World::<Full, CountLog>::new(8, &book, CountLog::new());
    let a = w.put(HOUND, 0, bf);
    let b = w.put(HOUND, 1, bf);
    let gy_card = w.put(HOUND, 1, zone::graveyard(1));

    // Live graveyard object: nothing happens.
    let ce_before = w.log.of(K::CeAdd);
    w.exec_swap(a.to_u32(), gy_card.to_u32()).unwrap();
    assert_eq!(w.log.of(K::CeAdd), ce_before);
    assert_eq!(w.chars_controller(a), 0);

    // Move `b` to graveyard so `b`'s ObjRef is stale: nothing happens.
    let mv = Event::zone_move(
        0,
        b.to_u32(),
        pack_dest(zone::graveyard(1), Pos::Top),
        Cause::Destroy,
    );
    emit::<Full, dyn FullLog, St>(&mut *w.g, &mut *w.d, &mut w.log, &mv, &[]).unwrap();
    w.exec_swap(a.to_u32(), b.to_u32()).unwrap();
    assert_eq!(w.log.of(K::CeAdd), ce_before);
    assert_eq!(w.chars_controller(a), 0);
}

/// CR 701.12a, 702.26b: a phased-out permanent is treated as though it does not
/// exist, so exchanging control with it does nothing.
#[test]
fn exchange_control_does_nothing_when_phased_out() {
    let book = Book::new();
    let bf = zone::battlefield(n4::N);
    let mut w = World::<Full, CountLog>::new(9, &book, CountLog::new());
    let a = w.put(HOUND, 0, bf);
    let b = w.put(HOUND, 1, bf);
    let phase = Event::new(K::PhaseOut, 0).with_a(b.to_u32());
    emit::<Full, dyn FullLog, St>(&mut *w.g, &mut *w.d, &mut w.log, &phase, &[]).unwrap();
    assert_ne!(w.g.slots[b.slot as usize].status & status::PHASED_OUT, 0);

    let ce_before = w.log.of(K::CeAdd);
    w.exec_swap(a.to_u32(), b.to_u32()).unwrap();
    assert_eq!(w.log.of(K::CeAdd), ce_before);
    assert_eq!(w.chars_controller(a), 0);
}

/// CR 701.12b: exchanging control of two permanents controlled by the same
/// player does nothing and emits zero `CeAdd` rows.
#[test]
fn exchange_control_does_nothing_when_same_controller() {
    let book = Book::new();
    let bf = zone::battlefield(n4::N);
    let mut w = World::<Full, CountLog>::new(10, &book, CountLog::new());
    let a = w.put(HOUND, 0, bf);
    let b = w.put(HOUND, 0, bf);

    let ce_before = w.log.of(K::CeAdd);
    w.exec_swap(a.to_u32(), b.to_u32()).unwrap();
    w.exec_swap(a.to_u32(), a.to_u32()).unwrap();
    assert_eq!(w.log.of(K::CeAdd), ce_before);
    assert_eq!(w.chars_controller(a), 0);
    assert_eq!(w.chars_controller(b), 0);
}

/// CR 701.12b, 613.1b: `EXCHANGE_CONTROL` reads layer-2 controllers from
/// `chars`, not stale store controllers.
#[test]
fn exchange_control_reads_layer_2_controllers() {
    let book = Book::new();
    let bf = zone::battlefield(n4::N);
    let mut w = World::<Full, CountLog>::new(11, &book, CountLog::new());
    let a = w.put(HOUND, 0, bf);
    let b = w.put(HOUND, 2, bf);

    // Seat 1 steals `a` in layer 2 (store controller of `a` is still 0).
    let mut steal = CeRecord {
        src: a.to_u32(),
        scope: a.to_u32(),
        routine: RT_STEAL,
        layer: layer::L2,
        dur_kind: dur::INDEFINITE,
        ..CeRecord::ZERO
    };
    steal.set_controller(1);
    steal.set_flags(ce_flag::LOCKED);
    let mut words = [0u16; RECORD_WORDS];
    assert!(record_to_words(&steal, &mut words));
    let ev = Event::new(K::CeAdd, 0).with_c(0);
    emit::<Full, dyn FullLog, St>(&mut *w.g, &mut *w.d, &mut w.log, &ev, &words).unwrap();
    assert_eq!(w.g.slots[a.slot as usize].controller(), 0);
    assert_eq!(w.chars_controller(a), 1);

    // Exchange `a` (layer-2 controller 1) with `b` (controller 2):
    // `a` goes to 2, `b` goes to 1.
    w.exec_swap(a.to_u32(), b.to_u32()).unwrap();
    assert_eq!(w.chars_controller(a), 2);
    assert_eq!(w.chars_controller(b), 1);
}

/// CR 701.12a: atomicity when fewer than two `CeRecord` slots are free.
#[test]
fn exchange_control_atomic_when_ce_table_almost_full() {
    let book = Book::new();
    let bf = zone::battlefield(n4::N);
    let mut w = World::<Full, CountLog>::new(12, &book, CountLog::new());
    let a = w.put(HOUND, 0, bf);
    let b = w.put(HOUND, 1, bf);

    // Leave only slot 0 free in `ce_free`.
    w.g.ce_free.fill(0);
    w.g.ce_free[0] = 1;

    let ce_before = w.log.of(K::CeAdd);
    let err = w.exec_swap(a.to_u32(), b.to_u32());
    assert_eq!(err, Err(ExecError::Staging(0)));
    assert_eq!(w.log.of(K::CeAdd), ce_before, "nothing staged");
    assert_eq!(w.g.ce_free[0], 1, "last free slot untouched");
}

/// D1, D2, D6: `EXCHANGE_CONTROL` rolls back byte-equal under an `Undo` mark
/// with zero allocations while armed, and replays byte-equal from a `Full` log.
#[test]
fn exchange_control_rollback_and_replay_byte_equal() {
    let book = Book::new();
    let bf = zone::battlefield(n4::N);

    // 1. Undo rollback byte-equality (armed, 0 allocations).
    let mut w = World::<Undo, ()>::new(13, &book, ());
    let _ = w.drive(|g, d| d.kind == DecisionKind::Priority && g.turn_plan.cursor == id::UPKEEP);
    let s0 = w.g.turn_plan.active;
    let s1 = (s0 + 1) % 4;
    let a = w.put(HOUND, s0, bf);
    let b = w.put(HOUND, s1, bf);
    let spell = w.put(SWAP_CARD, s0, zone::hand(s0 as usize));
    let dec = w.drive(|g, d| d.kind == DecisionKind::Priority && g.turn_plan.cursor == id::MAIN1);
    let dec = w.cast_two(dec, spell, a, b);

    let snap = *w.g;
    let armed = gx_alloc::check::arm();
    let mark = open_mark::<Undo, (), St>(&mut *w.g, &()).unwrap();
    let _ = w.pass_round(dec);
    assert_eq!(w.g.slots[a.slot as usize].controller(), s1);
    assert_eq!(w.g.slots[b.slot as usize].controller(), s0);
    let mut keeps = [Event::ZERO; 16];
    rollback::<Undo, (), St>(&mut *w.g, &mut *w.d, &mut (), mark, &mut keeps, &[]).unwrap();
    assert_eq!(armed.disarm(), 0, "armed exchange and rollback allocated");
    assert!(*w.g == snap, "rollback must restore byte-equal store");

    // 2. Full log replay byte-equality.
    let mut base = Box::new(St::EMPTY);
    base.set_rng(&Xoshiro256::from_seed(13));
    let mut w2 = World::<Full, Rec>::new(13, &book, Rec::new(*base));
    let _ = w2.drive(|g, d| d.kind == DecisionKind::Priority && g.turn_plan.cursor == id::UPKEEP);
    let s0 = w2.g.turn_plan.active;
    let s1 = (s0 + 1) % 4;
    let a = w2.put(HOUND, s0, bf);
    let b = w2.put(HOUND, s1, bf);
    let spell = w2.put(SWAP_CARD, s0, zone::hand(s0 as usize));
    let dec = w2.drive(|g, d| d.kind == DecisionKind::Priority && g.turn_plan.cursor == id::MAIN1);
    let dec = w2.cast_two(dec, spell, a, b);
    let _ = w2.pass_round(dec);
    assert_eq!(w2.g.slots[a.slot as usize].controller(), s1);
    assert_eq!(w2.g.slots[b.slot as usize].controller(), s0);
    let mut replayed = Box::new(St::EMPTY);
    let mut rd = Box::new(Dv::ZERO);
    verify_into(&w2.log, &*w2.g, &mut *replayed, &mut *rd).unwrap();
}

/// CR 400.7, 611.2a, 701.12b: repeated exchanges whose permanents leave the
/// battlefield reclaim their `CeRecord` rows through the duration watch at
/// `Point::Check`, never exhausting the `ce` pool.
#[test]
fn exchange_control_reclaims_ce_rows_when_permanents_leave() {
    let book = Book::new();
    let bf = zone::battlefield(n4::N);
    let mut w = World::<Full, CountLog>::new(14, &book, CountLog::new());

    for round in 0..100 {
        let a = w.put(HOUND, 0, bf);
        let b = w.put(HOUND, 1, bf);
        w.exec_swap(a.to_u32(), b.to_u32())
            .unwrap_or_else(|e| panic!("round {round} failed: {e:?}"));
        for (obj, owner) in [(a, 0usize), (b, 1usize)] {
            let mv = Event::zone_move(
                0,
                obj.to_u32(),
                pack_dest(zone::graveyard(owner), Pos::Top),
                Cause::Destroy,
            );
            emit::<Full, dyn FullLog, St>(&mut *w.g, &mut *w.d, &mut w.log, &mv, &[]).unwrap();
        }
        w.end_all_check();
    }

    assert_eq!(w.log.of(K::CeEnd), 200);
    assert!(
        (0..w.g.ce.len()).all(|k| w.g.ce_free[k / 32] & (1 << (k % 32)) != 0),
        "every ce row must be free after all exchanged permanents leave"
    );
}
