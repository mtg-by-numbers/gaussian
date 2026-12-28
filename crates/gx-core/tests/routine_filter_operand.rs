//! A routine's filter reads the value the routine computed into a register
//! before its op (CR 608.2h): the op copies it into the filter context. A
//! dead register (CR 608.2b) makes the atom fail, never hold. The filters are
//! compiled by `gx-compile` from the IR; the routine text is hand-written.

gx_alloc::install!();

use gx_compile::filter::{Subtypes, compile_regs};
use gx_core::exec::{Context, Exec, Routine, Work};
use gx_ir::filter::{CardType, Filter, ObjSet, Prop, Zone};
use gx_ir::value::{Cmp, Value};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_state::event::{Event, emit};
use gx_state::journal::{Full, FullLog, FullMark};
use gx_state::rng::Xoshiro256;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Part, Program, Static};
use gx_view::derive::PullCx;

type St = n4::Store;
type Dv = n4::Derived;

struct Book;

impl Program for Book {
    /// Card `n` is a creature with power `n` and toughness 1.
    fn face(&self, card: u16, _face: u8) -> Face {
        Face {
            types: gx_compile::layout::types::CREATURE,
            power: card as i16,
            toughness: 1,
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

struct Nop;
impl FullLog for Nop {
    fn append(&mut self, _: &Event) {}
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

struct Game {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<gx_state::scratch::n4::Scratch>,
    next: u16,
}

impl Game {
    fn new() -> Self {
        let mut g = Box::new(St::EMPTY);
        g.header.seat_fields[0] = 2;
        for s in 0..2 {
            g.seats[s].life = 20;
        }
        g.set_rng(&Xoshiro256::from_seed(1));
        Self {
            g,
            d: Box::new(Dv::ZERO),
            x: Box::new(gx_state::scratch::n4::Scratch::ZERO),
            next: 0,
        }
    }

    /// A creature of power `power` on seat 0's battlefield.
    fn creature(&mut self, power: u16) -> ObjRef {
        let slot = self.next;
        self.next += 1;
        let ev = Event::zone_move(
            0,
            u32::from(slot),
            pack_dest(zone::battlefield(4), Pos::Bottom),
            Cause::Create,
        )
        .with_b(u32::from(power));
        emit::<Full, dyn FullLog, St>(&mut self.g, &mut self.d, &mut Nop, &ev, &[]).unwrap()
    }

    /// Runs `text` with filter `f` as constant 0, registers `regs` and the
    /// dead mask `dead`; returns the registers after.
    fn run(&mut self, f: &gx_prog::filter::Filter, text: &str, regs: &[u32], dead: u8) -> [u32; 8] {
        let mut ops = [Op::ZERO; 32];
        let n = assemble(text, &mut ops).expect("assembles");
        let mut words = vec![0u32; f.words()];
        f.encode(&mut words);
        let routine = Routine {
            ops: &ops[..=n],
            consts: &words,
        };
        let (mut staged, mut payload) = ([Event::ZERO; 64], [0u16; 128]);
        let mut ex = Exec::new(
            Context::seats(0, 0),
            Work {
                staged: &mut staged,
                payload: &mut payload,
                derive: PullCx::new(&Book, &mut *self.x),
            },
        );
        ex.regs.r[..regs.len()].copy_from_slice(regs);
        ex.regs.dead = dead;
        let mut chance = gx_core::control::StoreRng;
        ex.run::<Full, dyn FullLog, St, _>(
            &mut self.g,
            &mut self.d,
            &mut Nop,
            &mut chance,
            &routine,
            1000,
        )
        .expect("runs");
        ex.regs.r
    }
}

/// "Creatures with power less than or equal to the number in register 1":
/// the right side is the number of battlefield objects, computed by the
/// routine into register 1.
fn power_le_reg1() -> gx_prog::filter::Filter {
    let n = Value::Count(Box::new(ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter: Filter::Type(CardType::Creature),
    }));
    let f = Filter::AllOf(vec![
        Filter::Type(CardType::Creature),
        Filter::Compare(Prop::Power, Cmp::Le, n.clone()),
    ]);
    compile_regs(&f, &Subtypes::default(), &[(n, 1)], None).expect("compiles")
}

/// `TEST r2, #0, r0`: whether the object in `r0` passes.
const TEST: &str = "TEST r2, #0, r0\nRET";

/// CR 608.2h: the filter reads the number the routine computed.
#[test]
fn a_live_register_is_the_operand() {
    let mut t = Game::new();
    let (a, b) = (t.creature(2), t.creature(4));
    let f = power_le_reg1();
    assert_eq!(t.run(&f, TEST, &[a.to_u32(), 3], 0)[2], 1, "2 <= 3");
    assert_eq!(t.run(&f, TEST, &[b.to_u32(), 3], 0)[2], 0, "4 <= 3 fails");
    assert_eq!(t.run(&f, TEST, &[b.to_u32(), 4], 0)[2], 1, "4 <= 4");
}

/// CR 608.2b: a dead register is no information; its atom fails, for every
/// comparison, and never holds.
#[test]
fn a_dead_register_fails_the_atom() {
    let mut t = Game::new();
    let a = t.creature(2);
    let f = power_le_reg1();
    // Register 1 holds 9 but is dead: a value that would pass is not read.
    assert_eq!(t.run(&f, TEST, &[a.to_u32(), 9], 0b10)[2], 0);
    // The same register live passes.
    assert_eq!(t.run(&f, TEST, &[a.to_u32(), 9], 0)[2], 1);
}

/// A computed number outside `i16` is clamped, not wrapped into a failure or
/// the dead value.
#[test]
fn a_large_register_clamps() {
    let mut t = Game::new();
    let a = t.creature(2);
    let f = power_le_reg1();
    assert_eq!(t.run(&f, TEST, &[a.to_u32(), 1 << 20], 0)[2], 1);
    assert_eq!(t.run(&f, TEST, &[a.to_u32(), u32::MAX], 0)[2], 0, "-1 < 2");
}

/// `FOR_EACH_OBJ` fills the same way: it counts the creatures the live
/// register admits, and none when it is dead.
#[test]
fn a_loop_reads_the_register_too() {
    let mut t = Game::new();
    t.creature(1);
    t.creature(2);
    t.creature(5);
    let f = power_le_reg1();
    let text = "FOR_EACH_OBJ r0, #0, #4\nADD r2, r2, #1\nNEXT #0\nRET";
    assert_eq!(t.run(&f, text, &[0, 2], 0)[2], 2);
    assert_eq!(t.run(&f, text, &[0, 2], 0b10)[2], 0);
}

/// `COUNT` fills the same way: the creatures the live register admits, none
/// when it is dead.
#[test]
fn a_count_reads_the_register_too() {
    let mut t = Game::new();
    t.creature(1);
    t.creature(2);
    t.creature(5);
    let f = power_le_reg1();
    assert_eq!(t.run(&f, "COUNT r2, #0\nRET", &[0, 2], 0)[2], 2);
    assert_eq!(t.run(&f, "COUNT r2, #0\nRET", &[0, 2], 0b10)[2], 0);
}
