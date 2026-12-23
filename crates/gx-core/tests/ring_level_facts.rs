//! The Ring's temptation level is the seat fact `ring_level` (D-ARCH1, CR
//! 701.54c), not a link row on the emblem: two tempts of one seat leave level 2,
//! one emblem in the command zone and no link row of the retired id 0x7F54.

gx_alloc::install!();

use gx_core::control::combat::require::{any_ring_emblem, ring_level};
use gx_core::exec::{Context, Exec, ExecError, Routine, Work};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_state::event::{Event, Purpose, SourceFlag};
use gx_state::journal::{Full, FullLog, FullMark};
use gx_state::rng::{ChanceError, ChanceSource};
use gx_state::store::n4;
use gx_state::zone;
use gx_view::derive::{NoProgram, PullCx};

type St = n4::Store;
type Dv = n4::Derived;

/// Face id the emblem is created from.
const EMBLEM: u16 = 14;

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
        }
    }

    fn tempt(&mut self, seat: u32) -> Result<(), ExecError> {
        let text = format!(
            "DESIGNATE r0, #{}, #{}\nRET",
            gx_core::control::combat::require::RING_TEMPT_STEP,
            EMBLEM
        );
        self.run(&text, &[seat])
    }

    fn run(&mut self, text: &str, regs: &[u32]) -> Result<(), ExecError> {
        self.run_ctx(Context::seats(0, 0), text, regs, 0)
    }

    fn run_ctx(
        &mut self,
        ctx: Context,
        text: &str,
        regs: &[u32],
        dead: u8,
    ) -> Result<(), ExecError> {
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
            ctx,
            Work {
                staged: &mut staged,
                payload: &mut payload,
                derive: PullCx::new(&NoProgram, &mut *self.x),
            },
        );
        ex.regs.r[..regs.len()].copy_from_slice(regs);
        ex.regs.dead = dead;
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

/// CR 701.54c: two tempts of seat 1 leave `seat_facts[1].ring_level == 2`, one
/// emblem in the command zone, no link row, and the other seats untouched.
#[test]
fn two_tempts_leave_ring_level_two_in_the_seat_facts() {
    let mut t = Game::new();
    assert!(!any_ring_emblem(&mut *t.g));
    t.tempt(1).unwrap();
    assert_eq!(t.g.seat_facts[1].ring_level, 1);
    t.tempt(1).unwrap();
    assert_eq!(
        t.g.seat_facts[1].ring_level, 2,
        "ring_level counts the tempts"
    );
    assert_eq!(ring_level(&mut *t.g, 1), 2);
    assert_eq!(ring_level(&mut *t.g, 0), 0);
    assert!(any_ring_emblem(&mut *t.g));
    let cmd = zone::command(4);
    let emblems =
        t.g.slots
            .iter()
            .enumerate()
            .filter(|&(i, s)| s.zone == cmd && !zone::bit(&t.g.free, i))
            .count();
    assert_eq!(emblems, 1, "the emblem is created once");
    let live = (0..t.g.links.len())
        .filter(|&i| !zone::bit(&t.g.links_free, i))
        .filter(|&i| t.g.links[i].link == 0x7F54)
        .count();
    assert_eq!(live, 0, "no RING_LEVEL link row");
}
