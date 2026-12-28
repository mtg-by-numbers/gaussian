//! Card-name choice universe (`Choose` kind `NAME`, CR 201.4, D-AP7):
//! `S = Program::choosable_names().len()` shortlist entries followed by
//! `U = Program::name_count()` release-table entries (name ids `1..=U`, 0 is the no-name sentinel).
//!
//! 1. With `S = 3, U = 5`, the legal list is `S + U = 8` ascending `CHOOSE`
//!    codes (`CHOOSE|0`..`CHOOSE|7`), with no `DONE`.
//! 2. `Sink::nth(6)` stops at entry 6 (7 pushes total) and returns `CHOOSE|6`.
//! 3. `idx >= S` delivers `idx - S + 1` into the destination `Resolve` register;
//!    replay from the decision log and event log is byte-equal.
//! 4. `S + U == 0` skips cleanly with `r0 = 0`; `S == 0, U > 0` still poses
//!    the universe choice.
//! 5. A full-size universe (`S = 3, U = 30_000`, larger than `legal::LIST`)
//!    poses `count = 30_003`, drops the scratch cache, and answers via
//!    `legal::nth` with zero allocations.

gx_alloc::install!();

use core::mem::offset_of;

use gx_compile::layout::types::INSTANT;
use gx_core::control::choose::name::NAME_MAX;
use gx_core::control::game::{self, Setup};
use gx_core::control::{
    Ctx, Decision, DecisionKind, Env, FrameKind, Outcome, StepError, StoreRng, apply, frame_at,
    step,
};
use gx_core::legal::{self, Sink, class, code};
use gx_log::replay::{Record, verify_into};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Spell, Timing};
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::d04_control_stack::FrameResolve;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Part, Program, Static};

type St = n4::Store;
type Dv = n4::Derived;
type J = Full;
type Rec = Record<St>;

const CARD_FILLER: u16 = 1;
const CARD_SPELL: u16 = 2;
const ROUTINE: u16 = 17;
const DECK: [u16; 16] = [CARD_FILLER; 16];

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

struct Book {
    ops: Vec<Op>,
    names: Vec<u32>,
    universe: u32,
    /// The number of a card that has the name of card 1, 0 for none.
    twin: u32,
}

impl Book {
    fn new(text: &str, names: &[u32], universe: u32) -> Self {
        let mut buf = [Op::ZERO; 16];
        let n = assemble(text, &mut buf).expect("routine assembles") + 1;
        Self {
            ops: buf[..n].to_vec(),
            names: names.to_vec(),
            universe,
            twin: 0,
        }
    }

    fn spell(&self) -> Spell<'_> {
        Spell {
            timing: Timing::Instant,
            ops: &self.ops,
            consts: &[],
            regs: 2,
            routine: ROUTINE,
            ..Spell::EMPTY
        }
    }
}

impl Program for Book {
    fn face(&self, card: u16, _: u8) -> Face {
        match card {
            CARD_SPELL => Face {
                types: INSTANT,
                name: 100,
                ..Face::default()
            },
            _ => Face {
                types: 0,
                name: u32::from(card),
                ..Face::default()
            },
        }
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }
    fn part(&self, _: u16, _: u8) -> Option<Part> {
        None
    }
    fn spell(&self, card: u16, _: u8) -> Option<Spell<'_>> {
        (card == CARD_SPELL).then(|| self.spell())
    }
    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        (r == ROUTINE).then(|| self.spell())
    }
    fn choosable_names(&self) -> &[u32] {
        &self.names
    }
    fn name_count(&self) -> u32 {
        self.universe
    }
    fn numbered_name(&self, number: u32) -> u32 {
        if number == self.twin { 1 } else { number }
    }
}

struct World<L> {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    log: L,
    book: Book,
}

impl<L: FullLog> World<L> {
    fn start(book: Book, seed: u64, mut log: L) -> Self {
        let mut g = Box::new(St::EMPTY);
        g.set_rng(&Xoshiro256::from_seed(seed));
        let mut d = Box::new(Dv::ZERO);
        let mut x = Box::new(Scratch::ZERO);
        let decks: [&[u16]; 4] = [&DECK; 4];
        {
            let mut src = StoreRng;
            let mut env = Env::new(&mut src, &book, &mut *x);
            let mut cx = Ctx::<J, L, St, StoreRng>::new(&mut *g, &mut *d, &mut log, &mut env);
            game::start(
                &mut cx,
                &Setup {
                    decks: &decks,
                    life: 40,
                    format: 0,
                },
            )
            .unwrap();
        }
        Self { g, d, x, log, book }
    }

    fn with<R>(&mut self, f: impl FnOnce(&mut Ctx<'_, '_, J, L, St, StoreRng>) -> R) -> R {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut cx =
            Ctx::<J, L, St, StoreRng>::new(&mut *self.g, &mut *self.d, &mut self.log, &mut env);
        f(&mut cx)
    }

    fn create_in_hand(&mut self, card: u16, seat: u8) -> ObjRef {
        let slot = self
            .g
            .slots
            .iter()
            .position(|s| s.zone == zone::NONE)
            .expect("free slot") as u16;
        let o = self.with(|cx| {
            let b = cx.batch().unwrap();
            let ev = Event::zone_move(
                b,
                u32::from(slot),
                pack_dest(zone::hand(usize::from(seat)), Pos::Bottom),
                Cause::Create,
            )
            .with_b(u32::from(card) | u32::from(seat) << 24);
            cx.emit_with(&ev, &[]).unwrap()
        });
        self.g.slots[o.slot as usize].set_controller(seat);
        o
    }

    fn step_armed(&mut self) -> Outcome {
        let armed = gx_alloc::check::arm();
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let out =
            step::<J, L, St, StoreRng>(&mut self.g, &mut self.d, &mut self.log, &mut env).unwrap();
        assert_eq!(armed.disarm(), 0);
        out
    }

    fn apply_armed(&mut self, d: &Decision, i: u16) -> Outcome {
        let armed = gx_alloc::check::arm();
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let out = apply::<J, L, St, StoreRng>(
            &mut self.g,
            &mut self.d,
            &mut self.log,
            &mut env,
            d.tag,
            i,
        )
        .unwrap();
        assert_eq!(armed.disarm(), 0);
        out
    }

    fn find(&self, d: &Decision, want: u32) -> Option<u16> {
        self.x.legal[..d.count as usize]
            .iter()
            .position(|&c| c == want)
            .map(|i| i as u16)
    }

    fn offered(&self, d: &Decision) -> Vec<u32> {
        self.x.legal[..d.count as usize].to_vec()
    }

    fn stack_len(&mut self) -> usize {
        let r = self.g.regions();
        zone::segment(r.order, r.zones, r.index, zone::stack(r.n)).len()
    }

    fn until_castable(&mut self, spell: ObjRef, picks: &mut Vec<u16>) -> (Decision, u16) {
        let want = code(
            class::CAST,
            gx_core::control::cast::operand(spell.slot, 0, 0),
        );
        let mut o = self.step_armed();
        for _ in 0..2000 {
            let Outcome::Decision(d) = o else {
                panic!("unexpected outcome: {o:?}");
            };
            if d.kind == DecisionKind::Priority
                && d.seat == 0
                && let Some(i) = self.find(&d, want)
            {
                return (d, i);
            }
            picks.push(0);
            o = self.apply_armed(&d, 0);
        }
        panic!("spell never castable");
    }

    fn cast_and_resolve(&mut self, spell: ObjRef, picks: &mut Vec<u16>) -> Decision {
        let (d, cast_idx) = self.until_castable(spell, picks);
        picks.push(cast_idx);
        let mut o = self.apply_armed(&d, cast_idx);
        for _ in 0..20 {
            let Outcome::Decision(cur) = o else {
                panic!("unexpected outcome: {o:?}");
            };
            if cur.kind != DecisionKind::Priority || self.stack_len() == 0 {
                return cur;
            }
            let pass = self.find(&cur, code(class::PASS, 0)).expect("pass offered");
            picks.push(pass);
            o = self.apply_armed(&cur, pass);
        }
        panic!("spell never resolved");
    }

    fn resolve_reg(&mut self, reg: usize) -> u32 {
        let r = self.g.regions();
        let mut at = r.control.top;
        for _ in 0..=u8::MAX {
            let Some(f) = frame_at(r.frames, r.control.used, at) else {
                break;
            };
            if f.kind == FrameKind::Resolve {
                let off = usize::from(f.at) + offset_of!(FrameResolve, regs) + 4 * reg;
                let mut bytes = [0u8; 4];
                bytes.copy_from_slice(&r.frames[off..off + 4]);
                return u32::from_le_bytes(bytes);
            }
            if f.below == gx_state::event::emit::frame::NONE_BELOW {
                break;
            }
            at = f.below;
        }
        panic!("no Resolve frame on stack");
    }
}

/// With `S = 3, U = 5`: legal list is `S + U = 8` ascending codes, and
/// `Sink::nth(6)` stops at entry 6 (7 pushes) returning `CHOOSE|6`.
#[test]
fn universe_legal_list_is_ascending_and_nth_stops_early() {
    let book = Book::new("CHOOSE_VALUE r0, #0, ctx.controller\nRET", &[10, 20, 30], 5);
    let mut w = World::start(book, 11, NoLog);
    let spell = w.create_in_hand(CARD_SPELL, 0);
    let mut picks = Vec::new();
    let ch = w.cast_and_resolve(spell, &mut picks);

    assert_eq!(ch.kind, DecisionKind::Choose);
    assert_eq!(ch.count, 8);
    let expected: Vec<u32> = (0..8).map(|i| code(class::CHOOSE, i)).collect();
    assert_eq!(w.offered(&ch), expected);

    // Sink::nth(6) returns CHOOSE|6 and stops after 7 pushes (never reaches 7).
    let (found, pushes, disorder) = w.with(|cx| {
        let f = cx.frame(ch.frame).expect("posing frame");
        let mut sink = Sink::nth(6);
        legal::enumerate(cx, f, ch.kind, &mut sink);
        (sink.found(), sink.count(), sink.disorder())
    });
    assert_eq!(found, Some(code(class::CHOOSE, 6)));
    assert_eq!(pushes, 7, "Sink::nth(6) must stop right after entry 6");
    assert_eq!(disorder, 0);
}

/// Picking `idx = 6 >= S = 3` delivers `idx - S = 3` into register `r0`,
/// persists across resolution, logs `CHOOSE|6`, and replays byte-equal.
#[test]
fn universe_pick_delivers_offset_name_id_and_replays_byte_equal() {
    let routine = "\
        CHOOSE_VALUE r0, #0, ctx.controller\n\
        CHOOSE_MAY r1, ctx.controller\n\
        GAIN_LIFE ctx.controller, r0\n\
        RET";
    let seed = 37u64;
    let mut base = Box::new(St::EMPTY);
    base.set_rng(&Xoshiro256::from_seed(seed));
    let mut w = World::start(Book::new(routine, &[10, 20, 30], 5), seed, Rec::new(*base));
    let spell = w.create_in_hand(CARD_SPELL, 0);

    let mut picks = Vec::new();
    let ch = w.cast_and_resolve(spell, &mut picks);
    assert_eq!(ch.kind, DecisionKind::Choose);
    assert_eq!(ch.count, 8);

    // Pick index 6 -> universe offset 6 - 3 = 3, name id 4.
    let idx6 = w
        .find(&ch, code(class::CHOOSE, 6))
        .expect("CHOOSE|6 offered");
    assert_eq!(idx6, 6);
    picks.push(idx6);
    let Outcome::Decision(may) = w.apply_armed(&ch, idx6) else {
        panic!("expected CHOOSE_MAY after CHOOSE_VALUE");
    };
    assert_eq!(
        w.resolve_reg(0),
        4,
        "idx 6 - S 3 = offset 3 must deliver name id 4 (ids 1..=U)"
    );

    picks.push(0);
    let Outcome::Decision(done) = w.apply_armed(&may, 0) else {
        panic!("expected priority after resolution");
    };
    assert_eq!(done.kind, DecisionKind::Priority);
    assert_eq!(w.g.seats[0].life, 44, "r0 == 4 gained 4 life");

    let want_choice = code(class::CHOOSE, 6);
    assert!(
        w.log
            .log
            .rows()
            .map(Event::from_bytes)
            .any(|ev| ev.kind == K::ChoiceMade as u8 && ev.a == want_choice),
        "decision log must record ChoiceMade with CHOOSE|6"
    );

    // Full event log replay is byte-equal.
    let mut replayed = Box::new(St::EMPTY);
    let mut rd = Box::new(Dv::ZERO);
    verify_into(&w.log, &*w.g, &mut *replayed, &mut *rd).unwrap();

    // Decision-log replay from the same seed yields byte-equal state and hash.
    let mut base2 = Box::new(St::EMPTY);
    base2.set_rng(&Xoshiro256::from_seed(seed));
    let mut w2 = World::start(Book::new(routine, &[10, 20, 30], 5), seed, Rec::new(*base2));
    let _spell2 = w2.create_in_hand(CARD_SPELL, 0);
    let mut o = w2.step_armed();
    for &i in &picks {
        let Outcome::Decision(d) = o else {
            panic!("replay stopped early: {o:?}");
        };
        o = w2.apply_armed(&d, i);
    }
    assert!(
        *w2.g == *w.g,
        "decision-log replay store must be byte-equal"
    );
    assert_eq!(
        w2.log.log.hash(),
        w.log.log.hash(),
        "decision-log replay chain hash must match"
    );
}

/// `S + U == 0` skips cleanly; `S == 0, U == 5` poses the universe choice and
/// delivers `idx` directly.
#[test]
fn empty_skips_and_universe_only_poses() {
    let routine = "\
        ADD r0, #9, #0\n\
        CHOOSE_VALUE r0, #0, ctx.controller\n\
        GAIN_LIFE ctx.controller, r0\n\
        RET";

    // S = 0, U = 0 -> skipped, r0 stays 0.
    let mut w = World::start(Book::new(routine, &[], 0), 41, NoLog);
    let spell = w.create_in_hand(CARD_SPELL, 0);
    let mut picks = Vec::new();
    let after = w.cast_and_resolve(spell, &mut picks);
    assert_eq!(after.kind, DecisionKind::Priority);
    assert_eq!(w.g.seats[0].life, 40);

    // S = 0, U = 5 -> poses 5 universe options; picking 4 delivers name id 5, the last (ids 1..=U).
    let mut w2 = World::start(Book::new(routine, &[], 5), 43, NoLog);
    let spell2 = w2.create_in_hand(CARD_SPELL, 0);
    let mut picks2 = Vec::new();
    let ch = w2.cast_and_resolve(spell2, &mut picks2);
    assert_eq!(ch.kind, DecisionKind::Choose);
    assert_eq!(ch.count, 5);
    let Outcome::Decision(after2) = w2.apply_armed(&ch, 4) else {
        panic!("expected priority after resolution");
    };
    assert_eq!(after2.kind, DecisionKind::Priority);
    assert_eq!(w2.g.seats[0].life, 45);
}

/// CR 201.2a: a card whose name an earlier card of the table has too stands for that name, which is the
/// only id an object has; its own number is a name of nothing.
#[test]
fn a_second_card_of_a_name_delivers_the_name_of_the_first() {
    let routine = "\
        CHOOSE_VALUE r0, #0, ctx.controller\n\
        CHOOSE_MAY r1, ctx.controller\n\
        RET";
    for (idx, name) in [(6, 1), (5, 3)] {
        let mut book = Book::new(routine, &[10, 20, 30], 5);
        book.twin = 4;
        let mut w = World::start(book, 47, NoLog);
        let spell = w.create_in_hand(CARD_SPELL, 0);
        let ch = w.cast_and_resolve(spell, &mut Vec::new());
        assert_eq!(ch.count, 8);
        w.apply_armed(&ch, idx);
        assert_eq!(w.resolve_reg(0), name, "entry {idx}");
    }
}

/// Release-scale universe (`S = 3, U = 30_000` > `legal::LIST`): `posed` is
/// `None` (no dense copy), `apply` answers via `Sink::nth` with zero allocs.
#[test]
fn release_scale_universe_answers_lazily_without_alloc() {
    let routine = "\
        CHOOSE_VALUE r0, #0, ctx.controller\n\
        CHOOSE_MAY r1, ctx.controller\n\
        RET";
    let mut w = World::start(Book::new(routine, &[10, 20, 30], 30_000), 53, NoLog);
    let spell = w.create_in_hand(CARD_SPELL, 0);
    let mut picks = Vec::new();
    let ch = w.cast_and_resolve(spell, &mut picks);

    assert_eq!(ch.kind, DecisionKind::Choose);
    assert_eq!(ch.count, 30_003);
    assert!(
        legal::posed(&*w.x, &*w.g, &ch).is_none(),
        "count > legal::LIST must not cache a dense list"
    );

    // Pick index 25_000 -> name id 25_000 - 3 + 1 = 24_998.
    let Outcome::Decision(may) = w.apply_armed(&ch, 25_000) else {
        panic!("expected CHOOSE_MAY after CHOOSE_VALUE");
    };
    assert_eq!(may.kind, DecisionKind::Choose);
    assert_eq!(w.resolve_reg(0), 24_998);
}

/// CR 201.4: the declared limit of a `NAME` list is 65,534 entries
/// (`Decision.count` is a u16 and `u16::MAX` means no list). A universe that
/// fills it exactly is posed whole and its last name is deliverable.
#[test]
fn universe_at_the_declared_limit_poses_and_delivers_the_last_name() {
    let routine = "\
        CHOOSE_VALUE r0, #0, ctx.controller\n\
        CHOOSE_MAY r1, ctx.controller\n\
        RET";
    let s = 3u32;
    let u = NAME_MAX - s;
    let mut w = World::start(Book::new(routine, &[10, 20, 30], u), 59, NoLog);
    let spell = w.create_in_hand(CARD_SPELL, 0);
    let mut picks = Vec::new();
    let ch = w.cast_and_resolve(spell, &mut picks);
    assert_eq!(ch.kind, DecisionKind::Choose);
    assert_eq!(u32::from(ch.count), 65_534);
    assert_eq!(NAME_MAX, 65_534);

    // The last index names the last id of the table, `U`.
    let Outcome::Decision(may) = w.apply_armed(&ch, 65_533) else {
        panic!("expected CHOOSE_MAY after CHOOSE_VALUE");
    };
    assert_eq!(may.kind, DecisionKind::Choose);
    assert_eq!(w.resolve_reg(0), u);
}

/// One name past the limit, and a universe past the 24-bit operand, both stall
/// loudly at the pose: `Err(Stall)` counted in `env.stalls`, with `need` the
/// exact size (never a capped one).
#[test]
fn universe_past_the_declared_limit_stalls_with_its_exact_size() {
    for (u, need) in [(NAME_MAX - 3 + 1, 65_535u32), (0x0100_0000, 0x0100_0003)] {
        let routine = "CHOOSE_VALUE r0, #0, ctx.controller\nRET";
        let mut w = World::start(Book::new(routine, &[10, 20, 30], u), 61, NoLog);
        let spell = w.create_in_hand(CARD_SPELL, 0);
        let mut picks = Vec::new();
        let (d, cast_idx) = w.until_castable(spell, &mut picks);
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &w.book, &mut *w.x);
        let mut o = apply::<J, dyn FullLog, St, StoreRng>(
            &mut w.g, &mut w.d, &mut w.log, &mut env, d.tag, cast_idx,
        );
        let mut err = None;
        for _ in 0..20 {
            match o {
                Ok(Outcome::Decision(cur)) => {
                    let pass = {
                        let legal = &env.legal[..cur.count as usize];
                        legal.iter().position(|&c| c == code(class::PASS, 0))
                    };
                    let Some(pass) = pass else { break };
                    o = apply::<J, dyn FullLog, St, StoreRng>(
                        &mut w.g,
                        &mut w.d,
                        &mut w.log,
                        &mut env,
                        cur.tag,
                        pass as u16,
                    );
                }
                Ok(other) => panic!("unexpected outcome: {other:?}"),
                Err(e) => {
                    err = Some(e);
                    break;
                }
            }
        }
        match err {
            Some(StepError::Stall(c)) => assert_eq!(c.need, need),
            other => panic!("expected a capacity stall, got {other:?}"),
        }
        assert_eq!(env.stalls, 1, "the stall is counted");
    }
}
