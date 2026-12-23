//! Phasing an attachment at the untap step (CR 502.1, 702.26a, 702.26g): an
//! attachment that phased out on its own phases in at its controller's untap
//! step even while its host is still phased out, and one that phased out with
//! its host waits for the host's untap step, which brings it in with the host.
//! Every run is armed and allocates nothing.

gx_alloc::install!();

use gx_compile::layout::types::{ARTIFACT, CREATURE};
use gx_core::control::game::{self, Setup};
use gx_core::control::step::{self as cstep, id};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::exec::{Context, Exec, Routine, Work};
use gx_prog::op::Ctx as Reg;
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_state::event::{Event, EventKind as K, Purpose, SourceFlag, emit};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark};
use gx_state::rng::{ChanceError, ChanceSource, Xoshiro256};
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::{Face, Part, Program, Static, attach};
use gx_view::derive::PullCx;

type St = n4::Store;
type Dv = n4::Derived;

const HOUND: u16 = 101;
const SPUR: u16 = 102;

/// Invented cards: a 2/2 creature (the host) and an Equipment.
struct Cards;

impl Program for Cards {
    fn face(&self, card: u16, _face: u8) -> Face {
        match card {
            HOUND => Face {
                types: CREATURE,
                power: 2,
                toughness: 2,
                name: card as u32,
                ..Face::default()
            },
            SPUR => Face {
                types: ARTIFACT,
                attach: attach::EQUIPMENT,
                name: card as u32,
                ..Face::default()
            },
            _ => Face::default(),
        }
    }
    fn statics(&self, _card: u16, _face: u8) -> &[Static] {
        &[]
    }
    fn part(&self, _routine: u16, _part: u8) -> Option<Part> {
        None
    }
}

static PROG: Cards = Cards;

/// A `Full` log of fixed size.
struct Log {
    ev: [Event; 8192],
    n: usize,
}

impl FullLog for Log {
    fn append(&mut self, ev: &Event) {
        if let Some(e) = self.ev.get_mut(self.n) {
            *e = *ev;
        }
        self.n += 1;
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

/// A chance source nothing draws from.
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

struct W {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    log: Box<Log>,
    next: u16,
}

const DECK: [u16; 12] = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12];

impl W {
    /// A four-seat game at its first priority decision.
    fn new(seed: u64) -> W {
        let mut g = Box::new(St::EMPTY);
        g.set_rng(&Xoshiro256::from_seed(seed));
        let mut w = W {
            g,
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            log: Box::new(Log {
                ev: [Event::ZERO; 8192],
                n: 0,
            }),
            next: 500,
        };
        let decks: [&[u16]; 4] = [&DECK; 4];
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &PROG, &mut *w.x);
        let mut cx = Ctx::<Full, dyn FullLog, St, StoreRng>::new(&mut w.g, &mut w.d, &mut *w.log, &mut env);
        game::start(
            &mut cx,
            &Setup {
                decks: &decks,
                life: 20,
                format: 0,
            },
        )
        .unwrap();
        let mut o = w.step();
        for _ in 0..2000 {
            let Outcome::Decision(d) = o else { break };
            if d.kind == DecisionKind::Priority {
                break;
            }
            o = w.apply(&d, 0);
        }
        w
    }

    fn step(&mut self) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &PROG, &mut *self.x);
        step::<Full, dyn FullLog, St, StoreRng>(&mut self.g, &mut self.d, &mut *self.log, &mut env).unwrap()
    }

    fn apply(&mut self, d: &Decision, i: u16) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &PROG, &mut *self.x);
        apply::<Full, dyn FullLog, St, StoreRng>(
            &mut self.g,
            &mut self.d,
            &mut *self.log,
            &mut env,
            d.tag,
            i,
        )
        .unwrap()
    }

    fn em(&mut self, ev: Event) -> ObjRef {
        emit::<Full, dyn FullLog, St>(&mut self.g, &mut self.d, &mut *self.log, &ev, &[]).unwrap()
    }

    fn active(&mut self) -> u8 {
        cstep::active(&mut *self.g)
    }

    /// Puts `card` onto the battlefield under `owner`, not summoning sick.
    fn create(&mut self, card: u16, owner: u8) -> ObjRef {
        let slot = self.next;
        self.next += 1;
        let ev = Event::zone_move(
            0,
            slot as u32,
            pack_dest(zone::battlefield(n4::N), Pos::Bottom),
            Cause::Create,
        )
        .with_b(card as u32 | (owner as u32) << 24);
        let r = self.em(ev);
        self.g.slots[r.slot as usize].set_controller(owner);
        self.g.slots[r.slot as usize].status &= !status::SICK;
        r
    }

    /// Attaches `att` to `host` (CR 701.3).
    fn attach(&mut self, att: ObjRef, host: ObjRef) {
        self.em(Event::new(K::Attach, 0)
            .with_a(att.to_u32())
            .with_b(host.to_u32()));
    }

    /// Runs one routine of `text` with `regs` in `r0..`, through `exec`.
    fn run(&mut self, text: &str, regs: &[u32]) {
        let mut ops = [Op::ZERO; 16];
        let n = assemble(text, &mut ops).expect("assembles");
        let routine = Routine {
            ops: &ops[..n + 1],
            consts: &[],
        };
        let mut staged = [Event::ZERO; 32];
        let mut payload = [0u16; 32];
        let mut ctx = Context::seats(0, 0);
        ctx.slots[Reg::Source as usize] = regs.first().copied().unwrap_or(0);
        let armed = gx_alloc::check::arm();
        let mut ex = Exec::new(
            ctx,
            Work {
                staged: &mut staged,
                payload: &mut payload,
                derive: PullCx::new(&PROG, &mut *self.x),
            },
        );
        ex.regs.r[..regs.len()].copy_from_slice(regs);
        let r = ex.run::<Full, dyn FullLog, St, Never>(
            &mut self.g,
            &mut self.d,
            &mut *self.log,
            &mut Never,
            &routine,
            100,
        );
        assert_eq!(armed.disarm(), 0, "exec allocated");
        r.unwrap();
    }

    fn out(&self, o: ObjRef) -> bool {
        self.g.slots[o.slot as usize].status & status::PHASED_OUT != 0
    }

    /// Whether `seat`'s untap step began since `from`.
    fn untap_began(&self, from: usize, seat: u8) -> bool {
        self.log.ev[from..self.log.n.min(8192)].iter().any(|e| {
            e.event_kind() == Some(K::StepBegin) && e.c() as u8 == id::UNTAP && e.seat() == seat
        })
    }

    /// Answers decisions until `seat`'s untap step has run, so its phasing
    /// has happened. No player gets priority in the untap step (CR 502.2), so
    /// the next decision comes after the step's turn-based actions.
    fn untap_step(&mut self, seat: u8) {
        let from = self.log.n;
        let mut o = self.step();
        for _ in 0..4000 {
            let Outcome::Decision(d) = o else {
                panic!("the game ended before {seat}'s untap step: {o:?}");
            };
            if d.kind == DecisionKind::Priority && self.untap_began(from, seat) {
                return;
            }
            o = self.apply(&d, 0);
        }
        panic!("{seat}'s untap step never ran");
    }
}

/// CR 702.26a, 702.26g: an attachment that phased out on its own phases in at
/// its controller's untap step while its host, another seat's permanent, is
/// still phased out.
#[test]
fn a_directly_phased_out_attachment_phases_in_at_its_controllers_untap_step() {
    let mut w = W::new(3);
    let host_seat = w.active();
    let att_seat = (host_seat + 1) % 4;
    let host = w.create(HOUND, host_seat);
    let att = w.create(SPUR, att_seat);
    w.attach(att, host);
    // The attachment phases out first, directly; the host then phases out with
    // nothing left attached, so the attachment stayed directly phased out.
    w.run("PHASE_OUT r0\nRET", &[att.to_u32()]);
    w.run("PHASE_OUT r0\nRET", &[host.to_u32()]);
    assert!(w.out(att) && w.out(host));

    w.untap_step(att_seat);
    assert!(
        !w.out(att),
        "a directly phased-out attachment phases in on its own (702.26a)"
    );
    assert!(w.out(host), "its host is another seat's and stays out");
}

/// CR 702.26g: an attachment that phased out with its host waits for the
/// host: its own controller's untap step skips it, and the host's untap step
/// brings it in with the host.
#[test]
fn an_indirectly_phased_out_attachment_waits_for_its_host() {
    let mut w = W::new(5);
    let host_seat = (w.active() + 2) % 4;
    let att_seat = (w.active() + 1) % 4;
    let host = w.create(HOUND, host_seat);
    let att = w.create(SPUR, att_seat);
    w.attach(att, host);
    // The host phases out; the attachment with it, indirectly (702.26g).
    w.run("PHASE_OUT r0\nRET", &[host.to_u32()]);
    assert!(w.out(att) && w.out(host));

    w.untap_step(att_seat);
    assert!(
        w.out(att),
        "an indirectly phased-out attachment waits for its host (702.26g)"
    );
    assert!(w.out(host));

    w.untap_step(host_seat);
    assert!(!w.out(host), "the host phases in at its own untap step");
    assert!(!w.out(att), "and the attachment comes in with it (702.26g)");
    assert_eq!(
        w.g.slots[usize::from(att.slot)].attached,
        host.to_u32(),
        "it comes back attached (702.26i)"
    );
}
