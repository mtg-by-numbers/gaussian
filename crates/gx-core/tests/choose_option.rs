//! `CHOOSE_VALUE dst, #(OPTION_BASE + n), seat` and `Choose` frame
//! `kind::OPTION` (CR 608.2d, 700.2, 800.4a).
//!
//! 1. It poses `CHOOSE | 0` to `CHOOSE | n - 1` with no `DONE`, so a reader
//!    sees `n` numbered options and the decision count is `n`.
//! 2. Picking `CHOOSE | i` delivers `i` into `dst`, which the routine reads,
//!    and the run replays byte-equal.
//! 3. A choosing seat that has left picks nothing and `dst` stays 0.
//! 4. A count outside `2..=OPTION_MAX` is an operand error.
//!
//! Every engine call runs armed with zero allocations.

gx_alloc::install!();

use gx_compile::layout::types::INSTANT;
use gx_core::control::game::{self, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::exec::{Context, Exec, ExecError, Routine, Work};
use gx_core::legal::{class, code};
use gx_log::replay::{Record, verify_into};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::op::{Arg, Instr, Opcode};
use gx_prog::spell::{Spell, Timing};
use gx_state::event::{EmitStore, Event, Purpose, SourceFlag};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark};
use gx_state::rng::{ChanceError, ChanceSource, Xoshiro256};
use gx_state::scratch::n4::Scratch;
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
}

const BASE: u16 = gx_prog::op::OPTION_BASE;

/// Three options pose exactly `CHOOSE | 0..3`, with no `DONE` and no yes or no.
#[test]
fn three_options_pose_three_numbered_actions() {
    let text = format!("CHOOSE_VALUE r0, #{}, ctx.controller\nRET", BASE + 3);
    let mut w = World::start(Book::new(&text, &[]), 11, NoLog);
    let spell = w.create_in_hand(CARD_SPELL, 0);
    let mut picks = Vec::new();
    let ch = w.cast_and_resolve(spell, &mut picks);
    assert_eq!(ch.kind, DecisionKind::Choose);
    assert_eq!(ch.seat, 0);
    assert_eq!(ch.count, 3, "the decision count is the option count");
    assert_eq!(
        w.offered(&ch),
        vec![
            code(class::CHOOSE, 0),
            code(class::CHOOSE, 1),
            code(class::CHOOSE, 2)
        ]
    );
}

/// The chosen index lands in `r0` and the routine reads it; the run replays
/// byte-equal from the decision log.
#[test]
fn the_chosen_index_is_delivered_and_replays() {
    let routine = format!(
        "CHOOSE_VALUE r0, #{}, ctx.controller\nGAIN_LIFE ctx.controller, r0\nRET",
        BASE + 3
    );
    let seed = 19u64;
    let mut base = Box::new(St::EMPTY);
    base.set_rng(&Xoshiro256::from_seed(seed));
    let mut w = World::start(Book::new(&routine, &[]), seed, Rec::new(*base));
    let spell = w.create_in_hand(CARD_SPELL, 0);
    let mut picks = Vec::new();
    let ch = w.cast_and_resolve(spell, &mut picks);
    let i = w
        .find(&ch, code(class::CHOOSE, 2))
        .expect("CHOOSE|2 offered");
    picks.push(i);
    let Outcome::Decision(done) = w.apply_armed(&ch, i) else {
        panic!("expected priority after resolution");
    };
    assert_eq!(done.kind, DecisionKind::Priority);
    assert_eq!(w.g.seats[0].life, 42, "r0 == 2 gained 2 life");

    let mut replayed = Box::new(St::EMPTY);
    let mut rd = Box::new(Dv::ZERO);
    verify_into(&w.log, &*w.g, &mut *replayed, &mut *rd).unwrap();

    let mut base2 = Box::new(St::EMPTY);
    base2.set_rng(&Xoshiro256::from_seed(seed));
    let mut w2 = World::start(Book::new(&routine, &[]), seed, Rec::new(*base2));
    let _ = w2.create_in_hand(CARD_SPELL, 0);
    let mut o = w2.step_armed();
    for &i in &picks {
        let Outcome::Decision(d) = o else {
            panic!("replay stopped early: {o:?}");
        };
        o = w2.apply_armed(&d, i);
    }
    assert!(*w2.g == *w.g, "replay store must be byte-equal");
    assert_eq!(w2.log.log.hash(), w.log.log.hash());
}

/// CR 800.4g: an option choice whose chooser has left is made by a player the
/// resolving spell's controller picks, so the departed seat is asked nothing
/// (CR 800.4a) and the proxy's option is the answer the choice delivers.
#[test]
fn a_departed_choosers_option_choice_passes_to_a_picked_player() {
    let routine = format!(
        "ADD r1, #1, #0\nADD r0, #5, #0\nCHOOSE_VALUE r0, #{}, r1\nGAIN_LIFE ctx.controller, r0\nRET",
        BASE + 2
    );
    let mut w = World::start(Book::new(&routine, &[]), 29, NoLog);
    let spell = w.create_in_hand(CARD_SPELL, 0);
    let mut picks = Vec::new();
    let ch = w.cast_and_resolve(spell, &mut picks);
    assert_eq!((ch.kind, ch.seat), (DecisionKind::Choose, 1));
    w.concede_armed(1);
    let Outcome::Decision(pick) = w.step_armed() else {
        panic!("expected the proxy decision after seat 1 conceded");
    };
    assert_eq!(pick.answerer, 0, "the spell's controller picks the proxy");
    assert_eq!(
        w.offered(&pick),
        vec![code(class::CHOOSE, 2), code(class::CHOOSE, 3)],
        "every live seat but the controller, ascending (CR 800.4g, 102.3)"
    );
    let two = w
        .find(&pick, code(class::CHOOSE, 2))
        .expect("seat 2 offered");
    let Outcome::Decision(option) = w.apply_armed(&pick, two) else {
        panic!("expected the option choice once the proxy is picked");
    };
    assert_eq!(option.answerer, 2, "the picked player makes the choice");
    assert_eq!(
        w.offered(&option),
        vec![code(class::CHOOSE, 0), code(class::CHOOSE, 1)],
        "the same options seat 1 would have seen"
    );
    let last = w
        .find(&option, code(class::CHOOSE, 1))
        .expect("CHOOSE|1 offered");
    let Outcome::Decision(after) = w.apply_armed(&option, last) else {
        panic!("expected priority after the proxy answered");
    };
    assert_eq!(after.kind, DecisionKind::Priority);
    assert_eq!(w.stack_len(), 0);
    assert_eq!(w.g.seats[0].life, 41, "r0 == 1 gained 1 life");
}

/// An option count of 1 or past the maximum is an operand error, not a choice.
#[test]
fn a_count_outside_the_range_is_refused() {
    for n in [1u16, 9] {
        let ins = Instr::new(
            Opcode::ChooseValue,
            Arg::Reg(0),
            Arg::Imm(BASE + n),
            Arg::Ctx(gx_prog::op::Ctx::Controller),
        )
        .encode()
        .unwrap();
        let mut g = Box::new(n4::Store::EMPTY);
        g.header.seat_fields[0] = 4;
        let mut d = Box::new(n4::Derived::ZERO);
        let mut x = Box::new(Scratch::ZERO);
        let mut staged = [Event::ZERO; 8];
        let mut payload = [0u16; 8];
        let ops = [ins, Op::ZERO];
        let routine = Routine {
            ops: &ops,
            consts: &[],
        };
        let mut ex = Exec::new(
            Context::seats(0, 0),
            Work {
                staged: &mut staged,
                payload: &mut payload,
                derive: PullCx::new(&NoProgram, &mut *x),
            },
        );
        let r =
            ex.run::<Full, NoLog, St, Never>(&mut g, &mut d, &mut NoLog, &mut Never, &routine, 16);
        assert_eq!(
            r.map(|_| ()),
            Err(ExecError::Operand {
                pc: 0,
                op: Opcode::ChooseValue
            }),
            "count {n}"
        );
    }
}
