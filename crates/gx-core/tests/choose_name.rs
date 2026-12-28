//! `CHOOSE_VALUE` and `Choose` frame `kind::NAME` (CR 201.4 bounded
//! approximation, CR 101.3, CR 608.2d, CR 800.4a).
//!
//! 1. `CHOOSE_VALUE r0, #0, seat` poses one `CHOOSE | idx` action per entry of
//!    `Program::choosable_names()` in ascending index order, with no `DONE`.
//! 2. Picking `CHOOSE | idx` delivers `choosable_names()[idx]` into register
//!    `r0` of the destination `Resolve` frame, persists through resolution,
//!    logs `CHOOSE | idx` in the decision log, and replays byte-equal with the
//!    same state hash.
//! 3. With zero choosable names, no decision is posed and `r0` stays 0
//!    (CR 101.3).
//! 4. A choosing seat that has left (before or while choosing) picks nothing
//!    and `r0` stays 0 (CR 800.4a).
//! 5. `CHOOSE_VALUE` inside an open batch fails with `BatchNested`, and a
//!    non-zero choice kind operand fails with `Operand`.
//!
//! Every engine call runs armed with zero allocations.

gx_alloc::install!();

use core::mem::offset_of;

use gx_compile::layout::types::INSTANT;
use gx_core::control::game::{self, Setup};
use gx_core::control::{
    Ctx, Decision, DecisionKind, Env, FrameKind, Outcome, StoreRng, apply, frame_at, step,
};
use gx_core::exec::{Context, Exec, ExecError, Routine, Work};
use gx_core::legal::{class, code};
use gx_log::replay::{Record, verify_into};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::op::{Arg, Instr, Opcode};
use gx_prog::spell::{Spell, Timing};
use gx_prog::subtype_kinds::ty;
use gx_state::event::{EmitStore, Event, EventKind as K, Purpose, SourceFlag};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark};
use gx_state::rng::{ChanceError, ChanceSource, Xoshiro256};
use gx_state::scratch::n4::Scratch;
use gx_state::store::d04_control_stack::FrameResolve;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Part, Program, Static};
use gx_view::derive::{NoProgram, PullCx};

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

struct Never;
impl ChanceSource for Never {
    const FLAG: SourceFlag = SourceFlag::Tape;
    fn chance(&mut self, _: Purpose, _: u32) -> Result<u32, ChanceError> {
        Err(ChanceError::BadResult { draw: 0 })
    }
    fn shuffle(&mut self, _: &mut [u16]) -> Result<(), ChanceError> {
        Err(ChanceError::BadResult { draw: 0 })
    }
}

struct Book {
    ops: Vec<Op>,
    names: Vec<u32>,
}

impl Book {
    fn new(text: &str, names: &[u32]) -> Self {
        let mut buf = [Op::ZERO; 16];
        let n = assemble(text, &mut buf).expect("routine assembles") + 1;
        Self {
            ops: buf[..n].to_vec(),
            names: names.to_vec(),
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
    /// The card named 3 is a land, any other an artifact.
    fn named_face(&self, id: u32) -> Option<Face> {
        let types = if id == 3 { ty::LAND } else { ty::ARTIFACT };
        Some(Face {
            types,
            name: id,
            ..Face::default()
        })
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

    fn concede_armed(&mut self, seat: u8) {
        let armed = gx_alloc::check::arm();
        self.with(|cx| {
            assert!(game::leave(cx, 1 << seat).unwrap());
        });
        assert_eq!(armed.disarm(), 0);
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

    /// Drives entry 0 until seat 0 can cast `spell`, recording each index in `picks`.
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

    /// Casts `spell` from seat 0 and passes all live seats until a non-Priority
    /// decision is reached or the stack empties.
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

    /// Reads register `reg` from the `Resolve` frame currently on the stack.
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

/// `CHOOSE_VALUE` with `choosable_names() = [3, 7, 9]` poses a `Choose`
/// decision whose legal list is exactly `CHOOSE|0`, `CHOOSE|1`, `CHOOSE|2`
/// (ascending index order, no `DONE`).
#[test]
fn choose_value_poses_one_action_per_name() {
    let book = Book::new("CHOOSE_VALUE r0, #0, ctx.controller\nRET", &[3, 7, 9]);
    let mut w = World::start(book, 11, NoLog);
    let spell = w.create_in_hand(CARD_SPELL, 0);
    let mut picks = Vec::new();
    let ch = w.cast_and_resolve(spell, &mut picks);

    assert_eq!(ch.kind, DecisionKind::Choose);
    assert_eq!(ch.seat, 0);
    assert_eq!(
        w.offered(&ch),
        vec![
            code(class::CHOOSE, 0),
            code(class::CHOOSE, 1),
            code(class::CHOOSE, 2),
        ],
        "legal list must be exactly CHOOSE|0, CHOOSE|1, CHOOSE|2 with no DONE"
    );
}

/// Answering `CHOOSE|1` delivers `choosable_names()[1] == 7` into `r0` of the
/// destination `Resolve` frame, persists into the following ops, records
/// `CHOOSE|1` in the decision log, and replays byte-equal with the same hash.
#[test]
fn chosen_name_persists_in_register_and_replays_byte_equal() {
    let routine = "\
        CHOOSE_VALUE r0, #0, ctx.controller\n\
        CHOOSE_MAY r1, ctx.controller\n\
        GAIN_LIFE ctx.controller, r0\n\
        RET";
    let seed = 19u64;
    let mut base = Box::new(St::EMPTY);
    base.set_rng(&Xoshiro256::from_seed(seed));
    let mut w = World::start(Book::new(routine, &[3, 7, 9]), seed, Rec::new(*base));
    let spell = w.create_in_hand(CARD_SPELL, 0);

    let mut picks = Vec::new();
    let ch = w.cast_and_resolve(spell, &mut picks);
    assert_eq!(ch.kind, DecisionKind::Choose);
    assert_eq!(ch.seat, 0);

    // Pick index 1 -> name id 7.
    let idx1 = w
        .find(&ch, code(class::CHOOSE, 1))
        .expect("CHOOSE|1 offered");
    picks.push(idx1);
    let Outcome::Decision(may) = w.apply_armed(&ch, idx1) else {
        panic!("expected CHOOSE_MAY after CHOOSE_VALUE");
    };
    assert_eq!(may.kind, DecisionKind::Choose);
    assert_eq!(
        w.resolve_reg(0),
        7,
        "register r0 in the Resolve frame must hold choosable_names()[1] == 7"
    );

    // Finish the resolution so GAIN_LIFE observes r0 == 7 as well.
    picks.push(0);
    let Outcome::Decision(done) = w.apply_armed(&may, 0) else {
        panic!("expected priority after resolution");
    };
    assert_eq!(done.kind, DecisionKind::Priority);
    assert_eq!(w.g.seats[0].life, 47, "r0 == 7 gained 7 life");

    // The decision log records CHOOSE|1 as the ChoiceMade action code.
    let want_choice = code(class::CHOOSE, 1);
    assert!(
        w.log
            .log
            .rows()
            .map(Event::from_bytes)
            .any(|ev| ev.kind == K::ChoiceMade as u8 && ev.a == want_choice),
        "decision log must record ChoiceMade with CHOOSE|1"
    );

    // Full event log replay is byte-equal with matching chain hash.
    let mut replayed = Box::new(St::EMPTY);
    let mut rd = Box::new(Dv::ZERO);
    verify_into(&w.log, &*w.g, &mut *replayed, &mut *rd).unwrap();

    // Decision-log replay from the same seed yields byte-equal state and hash.
    let mut base2 = Box::new(St::EMPTY);
    base2.set_rng(&Xoshiro256::from_seed(seed));
    let mut w2 = World::start(Book::new(routine, &[3, 7, 9]), seed, Rec::new(*base2));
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

/// CR 201.4a: a choice of a nonland card name leaves the land's name out, and every other code keeps
/// its number: `CHOOSE|2` delivers `choosable_names()[2]`.
#[test]
fn a_nonland_name_choice_leaves_out_the_land() {
    let rule = gx_prog::op::choose::name_choice(1);
    let text =
        format!("CHOOSE_VALUE r0, #{rule}, ctx.controller\nGAIN_LIFE ctx.controller, r0\nRET");
    let mut w = World::start(Book::new(&text, &[3, 7, 9]), 11, NoLog);
    let spell = w.create_in_hand(CARD_SPELL, 0);
    let ch = w.cast_and_resolve(spell, &mut Vec::new());
    assert_eq!(
        w.offered(&ch),
        vec![code(class::CHOOSE, 1), code(class::CHOOSE, 2)]
    );
    w.apply_armed(&ch, 1);
    assert_eq!(w.g.seats[0].life, 49, "r0 == 9 gained 9 life");
}

/// CR 101.3: a nonland name is asked for and the game has only the land: nothing is chosen.
#[test]
fn a_nonland_name_choice_among_lands_is_skipped() {
    let rule = gx_prog::op::choose::name_choice(1);
    let text = format!("CHOOSE_VALUE r0, #{rule}, ctx.controller\nRET");
    let mut w = World::start(Book::new(&text, &[3]), 11, NoLog);
    let spell = w.create_in_hand(CARD_SPELL, 0);
    let next = w.cast_and_resolve(spell, &mut Vec::new());
    assert_eq!(next.kind, DecisionKind::Priority);
}

/// CR 101.3: with zero choosable names, no decision is posed and `r0` stays 0.
#[test]
fn no_names_skips_the_choice() {
    let routine = "\
        ADD r0, #5, #0\n\
        CHOOSE_VALUE r0, #0, ctx.controller\n\
        GAIN_LIFE ctx.controller, r0\n\
        RET";
    let mut w = World::start(Book::new(routine, &[]), 23, NoLog);
    let spell = w.create_in_hand(CARD_SPELL, 0);
    let mut picks = Vec::new();
    let after = w.cast_and_resolve(spell, &mut picks);

    assert_eq!(
        after.kind,
        DecisionKind::Priority,
        "no Choose decision should be posed when choosable_names is empty"
    );
    assert_eq!(w.stack_len(), 0);
    assert_eq!(w.g.seats[0].life, 40, "r0 must stay 0 when choice skipped");
}

/// CR 800.4g: a name choice whose chooser has left is made by a player the
/// resolving spell's controller picks, both when seat 1 leaves while the
/// choice is pending and when it left before the spell resolved; the
/// departed seat is never asked (CR 800.4a) and the proxy's name is the one
/// delivered into `r0`.
#[test]
fn a_departed_choosers_name_choice_passes_to_a_picked_player() {
    let routine = "\
        ADD r1, #1, #0\n\
        ADD r0, #5, #0\n\
        CHOOSE_VALUE r0, #0, r1\n\
        GAIN_LIFE ctx.controller, r0\n\
        RET";

    // Case 1: seat 1 concedes while its NAME choice is pending.
    let mut w = World::start(Book::new(routine, &[3, 7, 9]), 29, NoLog);
    let spell = w.create_in_hand(CARD_SPELL, 0);
    let mut picks = Vec::new();
    let ch = w.cast_and_resolve(spell, &mut picks);
    assert_eq!(ch.kind, DecisionKind::Choose);
    assert_eq!(ch.seat, 1);

    w.concede_armed(1);
    let Outcome::Decision(pick) = w.step_armed() else {
        panic!("expected the proxy decision after seat 1 conceded");
    };
    let after = proxy_names(&mut w, pick);
    assert_eq!(after.kind, DecisionKind::Priority);
    assert_eq!(w.stack_len(), 0);
    assert_eq!(w.g.seats[0].life, 43, "r0 holds the proxy's name, 3");

    // Case 2: seat 1 concedes before the spell resolves.
    let mut w2 = World::start(Book::new(routine, &[3, 7, 9]), 31, NoLog);
    let spell2 = w2.create_in_hand(CARD_SPELL, 0);
    let mut picks2 = Vec::new();
    let (d, cast_idx) = w2.until_castable(spell2, &mut picks2);
    let Outcome::Decision(_) = w2.apply_armed(&d, cast_idx) else {
        panic!("expected priority after cast");
    };
    w2.concede_armed(1);
    let mut o = w2.step_armed();
    let pick = loop {
        let Outcome::Decision(cur) = o else {
            panic!("unexpected outcome: {o:?}");
        };
        assert_ne!(cur.answerer, 1, "a departed seat is asked nothing");
        if cur.kind != DecisionKind::Priority {
            break cur;
        }
        let pass = w2.find(&cur, code(class::PASS, 0)).expect("pass offered");
        o = w2.apply_armed(&cur, pass);
    };
    let after = proxy_names(&mut w2, pick);
    assert_eq!(after.kind, DecisionKind::Priority);
    assert_eq!(w2.stack_len(), 0);
    assert_eq!(w2.g.seats[0].life, 43, "r0 holds the proxy's name, 3");
}

/// Answers the proxy decision `pick` with seat 2 and seat 2's name choice with
/// `CHOOSE | 0` (the name 3); returns the decision after the answer. The
/// spell's controller is seat 0 and seats 2 and 3 are the live seats it may
/// pick, so the legal list is `CHOOSE | 2`, `CHOOSE | 3`.
fn proxy_names(w: &mut World<NoLog>, pick: Decision) -> Decision {
    assert_eq!(
        pick.kind,
        DecisionKind::Choose,
        "the controller picks a proxy"
    );
    assert_eq!(pick.answerer, 0);
    assert_eq!(
        w.offered(&pick),
        vec![code(class::CHOOSE, 2), code(class::CHOOSE, 3)],
        "every live seat but the controller, ascending (CR 800.4g, 102.3)"
    );
    let two = w
        .find(&pick, code(class::CHOOSE, 2))
        .expect("seat 2 offered");
    let Outcome::Decision(name) = w.apply_armed(&pick, two) else {
        panic!("expected the name choice once the proxy is picked");
    };
    assert_eq!(name.kind, DecisionKind::Choose);
    assert_eq!(name.answerer, 2, "the picked player makes the choice");
    assert_eq!(
        w.offered(&name),
        vec![
            code(class::CHOOSE, 0),
            code(class::CHOOSE, 1),
            code(class::CHOOSE, 2),
        ],
        "the same name list seat 1 would have seen"
    );
    let first = w
        .find(&name, code(class::CHOOSE, 0))
        .expect("index 0 offered");
    let Outcome::Decision(after) = w.apply_armed(&name, first) else {
        panic!("expected priority after the proxy answered");
    };
    after
}

/// A number is offered from the lowest to the highest the register holds, no other, and the one picked is
/// what the register holds then (CR 107.1, 608.2d).
#[test]
fn a_number_choice_offers_the_numbers_of_its_range() {
    use gx_prog::op::{CHOICE_NUMBER, number_range};
    for (lo, hi) in [(0u8, 13u8), (1, 10), (8, 31), (0, 32), (0, 250)] {
        for n in [lo, lo + 1, hi] {
            let range = number_range(lo, hi).expect("a range");
            let text = format!(
                "LOAD r0, #{range}\nCHOOSE_VALUE r0, #{CHOICE_NUMBER}, ctx.controller\nLOAD r1, #{range}\nCHOOSE_VALUE r1, #{CHOICE_NUMBER}, ctx.controller\nRET"
            );
            let mut w = World::start(Book::new(&text, &[]), 11, NoLog);
            let spell = w.create_in_hand(CARD_SPELL, 0);
            let ch = w.cast_and_resolve(spell, &mut Vec::new());
            let all: Vec<u32> = (lo..=hi).map(|i| code(class::CHOOSE, i.into())).collect();
            assert_eq!(w.offered(&ch), all, "{lo} to {hi}");
            let i = w.find(&ch, code(class::CHOOSE, n.into())).expect("offered");
            let _ = w.apply_armed(&ch, i);
            assert_eq!(w.resolve_reg(0), u32::from(n), "{lo} to {hi}");
        }
    }
    for (lo, hi) in [(3, 3), (4, 2), (0, 251), (1, 32), (9, 12)] {
        assert_eq!(number_range(lo, hi), None);
    }
}

/// `CHOOSE_VALUE` inside an open batch fails with `BatchNested`, and a
/// Choice slot immediate past the name (`#0`) and the creature type
/// (`#CHOICE_TYPE`, `#CHOICE_TYPE_EXCEPT`, `#CHOICE_NUMBER`) fails with `Operand`.
#[test]
fn choose_value_rejects_batch_nested_and_non_name_choice() {
    let run_ops = |ops: &[Op]| -> Result<(), ExecError> {
        let mut g = Box::new(n4::Store::EMPTY);
        g.header.seat_fields[0] = 4;
        let mut d = Box::new(n4::Derived::ZERO);
        let mut x = Box::new(Scratch::ZERO);
        let mut staged = [Event::ZERO; 8];
        let mut payload = [0u16; 8];
        let routine = Routine { ops, consts: &[] };
        let mut ex = Exec::new(
            Context::seats(0, 0),
            Work {
                staged: &mut staged,
                payload: &mut payload,
                derive: PullCx::new(&NoProgram, &mut *x),
            },
        );
        ex.run::<Full, dyn FullLog, St, Never>(&mut g, &mut d, &mut NoLog, &mut Never, &routine, 16)
            .map(|_| ())
    };

    // A Choice immediate no choice kind builds (3) -> Operand.
    let bad_kind = Instr::new(
        Opcode::ChooseValue,
        Arg::Reg(0),
        Arg::Imm(gx_prog::op::CHOICE_NUMBER + 1),
        Arg::Ctx(gx_prog::op::Ctx::Controller),
    )
    .encode()
    .unwrap();
    assert_eq!(
        run_ops(&[bad_kind, Op::ZERO]),
        Err(ExecError::Operand {
            pc: 0,
            op: Opcode::ChooseValue
        })
    );

    // Open batch -> BatchNested(1).
    let open = Instr::new(Opcode::BatchOpen, Arg::None, Arg::None, Arg::None)
        .encode()
        .unwrap();
    let choose = Instr::new(
        Opcode::ChooseValue,
        Arg::Reg(0),
        Arg::Imm(0),
        Arg::Ctx(gx_prog::op::Ctx::Controller),
    )
    .encode()
    .unwrap();
    assert_eq!(
        run_ops(&[open, choose, Op::ZERO]),
        Err(ExecError::BatchNested(1))
    );
}
