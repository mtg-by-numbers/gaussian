//! Computed numbers in routines (w10-arith; CR 107.1, 107.1a, 107.1b, 107.2,
//! 119.1): the ops `gx-compile`'s arith shapes emit, run through `exec` on
//! four seats under the armed checking allocator (zero allocations).
//!
//! - "Stub Twin Bolt" deals twice X (107.1);
//! - "Stub Pack Leader" gains life equal to the greatest power among
//!   creatures you control, 0 with none (107.1);
//! - "Stub Tithe" makes each opponent lose life equal to the number of
//!   opponents, and a seat that has left is not one (102.1, 800.4a);
//! - "Stub Half Measure" loses half your life rounded up (107.1a), and a
//!   division by 0 gives 0, never a stall (107.2);
//! - a subtraction below zero deals 0 (107.1b);
//! - `GET` of a departed seat's life returns its last-known total (119.1, 800.4i).

gx_alloc::install!();

use gx_core::exec::{Context, Exec, ExecError, Routine, Work};
use gx_prog::filter::{Clause, Filter, patch, prop, sig};
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::op::{Ctx, assemble};
use gx_state::event::{Event, Purpose, SourceFlag, emit};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark};
use gx_state::rng::{ChanceError, ChanceSource};
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Part, Program, Static};
use gx_view::derive::PullCx;

type St = n4::Store;
type Dv = n4::Derived;

/// The creature card: its id is its power (a 0 to 9 power, toughness 2).
use gx_compile::layout::types::CREATURE;
/// 02-signature's zone bit of the battlefield (library 0, hand 1, ...).
const BATTLEFIELD: u128 = 1 << 2;

/// A card table where card `n` is an `n`/2 creature.
struct Book;

impl Program for Book {
    fn face(&self, card: u16, _: u8) -> Face {
        Face {
            types: CREATURE,
            power: card as i16,
            toughness: 2,
            name: u32::from(card),
            ..Face::default()
        }
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }
    fn part(&self, _: u16, _: u8) -> Option<Part> {
        None
    }
}

/// Counts nothing: the tests read the store.
struct Log;
impl FullLog for Log {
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

/// No chance is asked of these routines.
struct NoChance;
impl ChanceSource for NoChance {
    const FLAG: SourceFlag = SourceFlag::Tape;
    fn chance(&mut self, _: Purpose, _: u32) -> Result<u32, ChanceError> {
        Err(ChanceError::BadResult { draw: 0 })
    }
    fn shuffle(&mut self, _: &mut [u16]) -> Result<(), ChanceError> {
        Err(ChanceError::BadResult { draw: 0 })
    }
}

/// Creatures on the battlefield the context's controller controls (CR 109.5).
fn mine() -> Filter {
    let lit = u128::from(CREATURE) << sig::TYPES | BATTLEFIELD << sig::ZONE;
    let mut f = Filter::ANY;
    f.clauses[0] = Clause {
        mask: lit,
        want: lit,
        patch: patch::CTRL_EQ,
    };
    f.n = 1;
    f.with_reads()
}

struct World {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<gx_state::scratch::n4::Scratch>,
    next: u16,
}

impl World {
    /// Four seats at 20 life.
    fn new() -> Self {
        let mut g = Box::new(St::EMPTY);
        g.header.seat_fields[0] = 4;
        for s in 0..4 {
            g.seats[s].life = 20;
        }
        Self {
            g,
            d: Box::new(Dv::ZERO),
            x: Box::new(gx_state::scratch::n4::Scratch::ZERO),
            next: 0,
        }
    }

    /// A creature of power `power` on `owner`'s side of the battlefield.
    fn creature(&mut self, owner: u8, power: u16) -> ObjRef {
        let slot = self.next;
        self.next += 1;
        let to = pack_dest(zone::battlefield(4), Pos::Bottom);
        let ev = Event::zone_move(0, u32::from(slot), to, Cause::Create)
            .with_b(u32::from(power) | u32::from(owner) << 24);
        let r = emit::<Full, dyn FullLog, St>(&mut self.g, &mut self.d, &mut Log, &ev, &[]).unwrap();
        self.g.slots[r.slot as usize].set_controller(owner);
        r
    }

    /// Seats in `bits` have left the game (CR 800.4a).
    fn leave(&mut self, bits: u8) {
        self.g.header.seat_fields[4] = bits;
    }

    fn life(&self, s: usize) -> i32 {
        self.g.seats[s].life
    }

    /// Runs `text` for controller seat 0, with `x` for X and `regs`
    /// preloaded, armed; returns the registers.
    fn run(&mut self, text: &str, x: u32, regs: &[u32]) -> Result<[u32; 8], ExecError> {
        let mut ops = [Op::ZERO; 32];
        let n = assemble(text, &mut ops).expect("assembles");
        let f = mine();
        let mut consts = [0u32; 16];
        f.encode(&mut consts[..f.words()]);
        let routine = Routine {
            ops: &ops[..n + 1],
            consts: &consts,
        };
        let mut ctx = Context::seats(0, 0);
        ctx.slots[Ctx::X as usize] = x;
        let mut staged = [Event::ZERO; 64];
        let mut payload = [0u16; 128];
        let armed = gx_alloc::check::arm();
        let mut ex = Exec::new(
            ctx,
            Work {
                staged: &mut staged,
                payload: &mut payload,
                derive: PullCx::new(&Book, &mut *self.x),
            },
        );
        ex.regs.r[..regs.len()].copy_from_slice(regs);
        let r = ex.run::<Full, dyn FullLog, St, NoChance>(
            &mut self.g,
            &mut self.d,
            &mut Log,
            &mut NoChance,
            &routine,
            1000,
        );
        let out = ex.regs.r;
        assert_eq!(armed.disarm(), 0, "exec allocated");
        r.map(|_| out)
    }
}

const POWER: u8 = prop::POWER;

/// "Stub Twin Bolt": `MUL`, then `DEAL_DAMAGE` of twice X (CR 107.1).
#[test]
fn twin_bolt_deals_twice_x() {
    let mut w = World::new();
    let src = w.creature(0, 1);
    let text = "MUL r1, #2, ctx.x\nDEAL_DAMAGE r2, r0, r1\nRET";
    w.run(text, 3, &[1, 0, src.to_u32()]).unwrap();
    assert_eq!(w.life(1), 14, "twice 3");
    w.run(text, 0, &[1, 0, src.to_u32()]).unwrap();
    assert_eq!(w.life(1), 14, "twice 0");
}

/// "Stub Pack Leader": the greatest power among creatures you control; the
/// ones other seats control do not count; none gives 0 (CR 107.1, 109.5).
#[test]
fn pack_leader_gains_the_greatest_power_you_control() {
    let gain = format!(
        "LOAD r0, #0\nFOR_EACH_OBJ r1, #0, #5\nGET r2, r1, #{POWER}\nMAX r0, r0, r2\nNEXT #1\n\
         GAIN_LIFE ctx.controller, r0\nRET"
    );
    let mut w = World::new();
    w.run(&gain, 0, &[]).unwrap();
    assert_eq!(w.life(0), 20, "no creature: 0");
    w.creature(0, 3);
    w.creature(0, 5);
    w.creature(1, 9);
    w.run(&gain, 0, &[]).unwrap();
    assert_eq!(
        w.life(0),
        25,
        "the greatest of 3 and 5; seat 1's 9 is not yours"
    );
}

/// A total over the set adds each member (CR 107.1).
#[test]
fn a_total_adds_every_member() {
    let mut w = World::new();
    w.creature(0, 3);
    w.creature(0, 4);
    w.creature(2, 8);
    let text = format!(
        "LOAD r0, #0\nFOR_EACH_OBJ r1, #0, #5\nGET r2, r1, #{POWER}\nADD r0, r0, r2\nNEXT #1\nRET"
    );
    assert_eq!(w.run(&text, 0, &[]).unwrap()[0], 7);
}

/// "Stub Tithe": each opponent loses life equal to the number of opponents,
/// counted before the batch; a seat that has left is no opponent (CR 102.1,
/// 800.4a).
#[test]
fn tithe_counts_the_opponents() {
    let text = "LOAD r0, #0\nFOR_EACH_SEAT r1, #1, #4\nADD r0, r0, #1\nNEXT #1\nBATCH_OPEN\n\
                FOR_EACH_SEAT r2, #1, #8\nLOSE_LIFE r2, r0\nNEXT #5\nBATCH_CLOSE\nRET";
    let mut w = World::new();
    w.run(text, 0, &[]).unwrap();
    assert_eq!(
        [w.life(0), w.life(1), w.life(2), w.life(3)],
        [20, 17, 17, 17]
    );
    let mut w = World::new();
    w.leave(1 << 2);
    let r = w.run(text, 0, &[]).unwrap();
    assert_eq!(r[0], 2, "two opponents remain");
    assert_eq!(
        [w.life(0), w.life(1), w.life(2), w.life(3)],
        [20, 18, 20, 18]
    );
}

/// A count of all players includes the controller (CR 102.1).
#[test]
fn all_players_include_you() {
    let mut w = World::new();
    let text = "LOAD r0, #0\nFOR_EACH_SEAT r1, #0, #4\nADD r0, r0, #1\nNEXT #1\nRET";
    assert_eq!(w.run(text, 0, &[]).unwrap()[0], 4);
}

/// "Stub Half Measure": loses half your life, rounded up (CR 107.1a).
#[test]
fn half_measure_rounds_up() {
    let text = "GET r0, ctx.controller, #6\nLOAD r1, #0\nDIV_UP r1, r0, #2\n\
                LOSE_LIFE ctx.controller, r1\nRET";
    for (life, left) in [(15, 7), (14, 7), (1, 0), (0, 0)] {
        let mut w = World::new();
        w.g.seats[0].life = life;
        w.run(text, 0, &[]).unwrap();
        assert_eq!(w.life(0), left, "from {life}");
    }
    let down = text.replace("DIV_UP", "DIV");
    let mut w = World::new();
    w.g.seats[0].life = 15;
    w.run(&down, 0, &[]).unwrap();
    assert_eq!(w.life(0), 8, "rounded down: loses 7");
}

/// CR 107.2: a number that cannot be determined is 0. A division by a
/// register holding 0 is guarded, so no stall; the raw op still stalls.
#[test]
fn a_division_by_zero_is_zero_not_a_stall() {
    let guarded = "LOAD r1, #0\nEQ r2, r0, #0\nJUMP_IF r2, #4\nDIV r1, #6, r0\n\
                   GAIN_LIFE ctx.controller, r1\nRET";
    let mut w = World::new();
    w.run(guarded, 0, &[0]).unwrap();
    assert_eq!(w.life(0), 20, "divisor 0: gains 0");
    w.run(guarded, 0, &[3]).unwrap();
    assert_eq!(w.life(0), 22, "divisor 3: 6 over 3");
    assert_eq!(
        w.run("DIV r1, #6, r0\nRET", 0, &[0]),
        Err(ExecError::DivideByZero(0))
    );
}

/// CR 107.1b: a subtraction below zero is clamped to 0, so no damage.
#[test]
fn a_subtraction_below_zero_deals_nothing() {
    let mut w = World::new();
    let src = w.creature(0, 1);
    let text = "SUB r1, ctx.x, #5\nMAX r1, r1, #0\nDEAL_DAMAGE r2, r0, r1\nRET";
    w.run(text, 3, &[1, 0, src.to_u32()]).unwrap();
    assert_eq!(w.life(1), 20, "3 minus 5 is 0");
    w.run(text, 7, &[1, 0, src.to_u32()]).unwrap();
    assert_eq!(w.life(1), 18, "7 minus 5");
}

/// CR 119.1, 800.4i: `GET` of a seat's life reads its total, negative
/// included, and a seat that has left reports its last-known life total; a
/// non-seat gives a dead register.
#[test]
fn get_life_reads_the_seat_and_a_departed_seat_last_known() {
    let mut w = World::new();
    w.g.seats[1].life = -3;
    let r = w
        .run("GET r2, r0, #6\nGET r3, r1, #6\nRET", 0, &[0, 1])
        .unwrap();
    assert_eq!((r[2], r[3] as i32), (20, -3));
    w.leave(1 << 2);
    let r = w.run("GET r2, r0, #6\nRET", 0, &[2]).unwrap();
    assert_eq!(r[2], 20, "seat 2 has left: reads last-known life");
    assert_eq!(w.life(2), 20, "its record is untouched");
    let obj = w.creature(0, 1).to_u32();
    let r = w
        .run("LOAD r2, #77\nGET r2, r0, #6\nRET", 0, &[obj])
        .unwrap();
    assert_eq!(
        r[2], 77,
        "an object has no life: the destination keeps its value"
    );
}
