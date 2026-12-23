//! `gx-core::exec::query`: REVEAL, LOOK_AT and LINK end to end (CR 701.20,
//! 607.1): each stages its event, which folds into the slot's `known` mask or
//! the linked-ability pool.

gx_alloc::install!();

use gx_core::exec::{Context, Exec, ExecError, Routine, Work};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_state::event::{Event, EventKind as K, emit};
use gx_state::event::{Purpose, SourceFlag};
use gx_state::journal::{Full, FullLog, FullMark};
use gx_state::rng::{ChanceError, ChanceSource};
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::derive::{NoProgram, PullCx};

type St = n4::Store;
type Dv = n4::Derived;

/// Counts emitted rows by kind.
struct Count([u32; 128]);

impl FullLog for Count {
    fn append(&mut self, ev: &Event) {
        self.0[(ev.kind & 0x7f) as usize] += 1;
    }
    fn mark(&self) -> FullMark {
        FullMark::ZERO
    }
    fn check(&self, _: FullMark) -> Result<(), gx_state::journal::FullLogError> {
        Ok(())
    }
    fn restore(&mut self, _: FullMark) -> Result<(), gx_state::journal::FullLogError> {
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

struct Game {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<gx_state::scratch::n4::Scratch>,
    log: Count,
    next: u16,
}

impl Game {
    fn new() -> Self {
        let mut g = Box::new(St::EMPTY);
        g.header.seat_fields[0] = 4;
        Self {
            g,
            d: Box::new(Dv::ZERO),
            x: Box::new(gx_state::scratch::n4::Scratch::ZERO),
            log: Count([0; 128]),
            next: 0,
        }
    }

    fn card(&mut self, owner: u8, to: u8) -> ObjRef {
        let slot = self.next;
        self.next += 1;
        let ev = Event::zone_move(0, slot as u32, pack_dest(to, Pos::Bottom), Cause::Create)
            .with_b(7 | (owner as u32) << 24);
        emit::<Full, dyn FullLog, St>(&mut self.g, &mut self.d, &mut Count([0; 128]), &ev, &[]).unwrap()
    }

    fn run(&mut self, text: &str, regs: &[u32]) -> Result<(), ExecError> {
        let mut ops = [Op::ZERO; 16];
        let n = assemble(text, &mut ops).expect("assembles");
        let routine = Routine {
            ops: &ops[..n + 1],
            consts: &[],
        };
        let mut staged = [Event::ZERO; 32];
        let mut payload = [0u16; 32];
        let armed = gx_alloc::check::arm();
        let mut ex = Exec::new(
            Context::seats(0, 0),
            Work {
                staged: &mut staged,
                payload: &mut payload,
                derive: PullCx::new(&NoProgram, &mut *self.x),
            },
        );
        ex.regs.r[..regs.len()].copy_from_slice(regs);
        let r = ex.run::<Full, dyn FullLog, St, Never>(
            &mut self.g,
            &mut self.d,
            &mut self.log,
            &mut Never,
            &routine,
            100,
        );
        assert_eq!(armed.disarm(), 0, "exec allocated");
        r.map(|_| ())
    }
}

/// CR 701.20a: REVEAL makes the card known to the seats in the mask.
#[test]
fn reveal_shows_the_card_to_the_mask() {
    let mut t = Game::new();
    let c = t.card(1, zone::hand(1));
    assert_eq!(t.g.slots[c.slot as usize].known, 0b0010);
    t.run("REVEAL r0, r1\nRET", &[c.to_u32(), 0b1111]).unwrap();
    assert_eq!(t.g.slots[c.slot as usize].known, 0b1111);
    assert_eq!(t.log.0[K::Reveal as usize], 1);
}

/// CR 701.20e: LOOK_AT shows it to the one seat only.
#[test]
fn look_at_shows_the_card_to_one_seat() {
    let mut t = Game::new();
    let c = t.card(1, zone::library(1));
    t.run("LOOK_AT r0, r1\nRET", &[c.to_u32(), 2]).unwrap();
    assert_eq!(t.g.slots[c.slot as usize].known, 0b0100);
    assert_eq!(t.log.0[K::LookAt as usize], 1);
}

/// A seat past the table is a bad operand; a gone object does nothing.
#[test]
fn look_at_refuses_a_bad_seat_and_skips_a_gone_object() {
    let mut t = Game::new();
    let c = t.card(1, zone::library(1));
    assert!(t.run("LOOK_AT r0, r1\nRET", &[c.to_u32(), 9]).is_err());
    t.run("REVEAL r0, r1\nRET", &[0xFFFF_0000, 1]).unwrap();
    assert_eq!(t.log.0[K::Reveal as usize], 0);
}

/// CR 607.1: LINK records the owner's link, once per link id.
#[test]
fn link_records_the_owner_and_link_id() {
    let mut t = Game::new();
    let c = t.card(0, zone::battlefield(4));
    t.run("LINK r0, #5\nLINK r0, #5\nLINK r0, #6\nRET", &[c.to_u32()])
        .unwrap();
    assert_eq!((t.g.links[0].owner, t.g.links[0].link), (c.to_u32(), 5));
    assert_eq!((t.g.links[1].owner, t.g.links[1].link), (c.to_u32(), 6));
    assert_eq!(t.g.links[2].owner, 0);
}
