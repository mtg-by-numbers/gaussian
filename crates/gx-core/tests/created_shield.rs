//! `SHIELD` opcode and routine-served body shield rows (D-M1S-3; CR 614.1,
//! 615.1): a resolving routine stages a `ShieldAdd` with `shield_flag::BODY`,
//! `rider = stack_ability`, optional fixed `recipient` (`0` = none), and
//! `remaining` (`0xFFFF` = all). `repl_index` builds its entry from
//! `Program::repl_routine(rider)` when `Program::has_repl_routines()` is true
//! and writes no entry otherwise. Every engine call runs armed with zero
//! allocations.

gx_alloc::install!();

use gx_compile::layout::types::CREATURE;
use gx_core::act::{self, Acted};
use gx_core::exec::{Context, Exec, ExecError, Routine, Work};
use gx_core::replace::result;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::op::{Ctx, Opcode, assemble};
use gx_state::event::emit::{DEALT_COMBAT, shield_flag};
use gx_state::event::{Event, EventKind as K, emit};
use gx_state::journal::NoJournal;
use gx_state::rng::{Rng, Xoshiro256};
use gx_state::scratch::n4::Scratch;
use gx_state::store::d07_replacement::Shield;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Part, Program, Static};
use gx_view::derive::PullCx;
use gx_view::repl_index::{self, ReplDef, class, filter, flags, qual, routine};

type St = n4::Store;
type Dv = n4::Derived;

const R_PREVENT_COMBAT: u16 = 11;
const R_TO_AND_BY: u16 = 12;

struct Cards;

impl Program for Cards {
    fn face(&self, card: u16, _: u8) -> Face {
        Face {
            types: CREATURE,
            power: 2,
            toughness: 2,
            name: u32::from(card),
            ..Default::default()
        }
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }
    fn part(&self, _: u16, _: u8) -> Option<Part> {
        None
    }
    fn has_repl_routines(&self) -> bool {
        true
    }
    fn repl_routine(&self, r: u16) -> Option<ReplDef> {
        self.repl_routine_at(r, 0)
    }
    fn repl_routine_at(&self, r: u16, index: u16) -> Option<ReplDef> {
        let (affected, source) = match (r, index) {
            (R_PREVENT_COMBAT, 0) => (filter::ANY, filter::ANY),
            (R_TO_AND_BY, 0) => (filter::SELF, filter::ANY),
            (R_TO_AND_BY, 1) => (filter::ANY, filter::SELF),
            _ => return None,
        };
        Some(ReplDef {
            kind: K::DamageDealt,
            zq: 0,
            qualifier: qual::COMBAT,
            class: class::OTHER,
            flags: flags::PREVENTION,
            routine: routine::code(routine::SHIELD, 0),
            affected,
            source,
        })
    }
}

struct NoBodyRoutines;

impl Program for NoBodyRoutines {
    fn face(&self, card: u16, _: u8) -> Face {
        Face {
            types: CREATURE,
            power: 2,
            toughness: 2,
            name: u32::from(card),
            ..Default::default()
        }
    }
}

fn setup_two_seat() -> (Box<St>, Box<Dv>, Box<Scratch>, ObjRef, ObjRef) {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let x = Box::new(Scratch::ZERO);
    g.header.seat_fields[0] = 2;
    g.seats[0].life = 20;
    g.seats[1].life = 20;

    let bf = pack_dest(zone::battlefield(n4::N), Pos::Bottom);
    let src_perm = emit::<NoJournal, (), St>(
        &mut g,
        &mut d,
        &mut (),
        &Event::zone_move(0, 0, bf, Cause::Create).with_b(1),
        &[],
    )
    .unwrap();

    let stack = pack_dest(zone::stack(n4::N), Pos::Top);
    let spell = emit::<NoJournal, (), St>(
        &mut g,
        &mut d,
        &mut (),
        &Event::zone_move(0, 1, stack, Cause::Create).with_b(2 | (1u32 << 24)),
        &[],
    )
    .unwrap();
    g.slots[spell.slot as usize].stack_ability = R_PREVENT_COMBAT;
    (g, d, x, src_perm, spell)
}

fn run_routine<P: Program>(
    g: &mut St,
    d: &mut Dv,
    x: &mut Scratch,
    prog: &P,
    spell: ObjRef,
    controller: u8,
    text: &str,
) -> Result<(), ExecError> {
    let mut ops = [Op::ZERO; 16];
    let n = assemble(text, &mut ops).expect("assembles");
    let rt = Routine {
        ops: &ops[..n],
        consts: &[],
    };
    let mut staged = [Event::ZERO; 16];
    let mut payload = [0u16; 64];
    let mut ctx = Context::seats(controller, 0);
    ctx.slots[Ctx::Source as usize] = spell.to_u32();
    let mut ex = Exec::new(
        ctx,
        Work {
            staged: &mut staged,
            payload: &mut payload,
            derive: PullCx::new(prog, x),
        },
    );
    let mut rng = Rng::new(Xoshiro256::from_seed(1));
    ex.run::<NoJournal, (), St, Rng>(g, d, &mut (), &mut rng, &rt, 100)
        .map(|_| ())
}

/// D-M1S-3, CR 614.1, 615.1: `SHIELD` stages a body row carrying the stack
/// object's routine id; combat damage is prevented while non-combat damage is
/// not, and a program with `has_repl_routines() == false` leaves the row
/// unindexed.
#[test]
fn shield_op_creates_body_row_that_prevents_combat_damage_only() {
    let (mut g, mut d, mut x, src_perm, spell) = setup_two_seat();
    let mut d2 = Box::new(Dv::ZERO);

    let armed = gx_alloc::check::arm();

    run_routine(
        &mut g,
        &mut d,
        &mut x,
        &Cards,
        spell,
        1,
        "LOAD r0, #0\nLOAD r1, #65535\nSHIELD r0, r1, #0\nRET",
    )
    .expect("SHIELD runs");

    // Exactly one used shield row (row 0).
    let used: usize = (0..g.shields.len())
        .filter(|&i| g.shields_free[i / 32] & (1 << (i % 32)) == 0)
        .count();
    assert_eq!(used, 1);
    assert_eq!(g.shields_free[0] & 1, 0);
    let sh = g.shields[0];
    assert_ne!(sh.flags & shield_flag::BODY, 0);
    assert_eq!(sh.remaining, 0xFFFF);
    assert_eq!(sh.recipient, 0);
    assert_eq!(sh.rider, R_PREVENT_COMBAT);
    assert_eq!(sh.source, spell.to_u32());
    assert_eq!(sh.bits_controller & 0x0F, 1);
    assert_eq!(sh.bits_controller >> 4, 0);

    // Combat damage to seat 1 (and seat 0) is fully prevented (affected: ANY).
    let combat_hit = Event::new(K::DamageDealt, 0)
        .with_a(src_perm.to_u32())
        .with_b(1)
        .with_c(4)
        .with_flags(DEALT_COMBAT);
    let mut pcx = PullCx::new(&Cards, &mut *x);
    let out =
        act::act::<NoJournal, (), St>(&mut g, &mut d, &mut (), &mut pcx, &[combat_hit], &[], &[])
            .expect("act combat hit");
    assert!(matches!(out, Acted::Done { result: r, .. } if r & result::PREVENTED != 0));
    assert_eq!(g.seats[1].life, 20, "combat damage prevented");
    assert_eq!(g.shields[0].remaining, 0xFFFF, "all-shield stays intact");

    // Non-combat damage to seat 1 is not prevented (qualifier: COMBAT).
    let noncombat_hit = Event::new(K::DamageDealt, 0)
        .with_a(src_perm.to_u32())
        .with_b(1)
        .with_c(3);
    let out = act::act::<NoJournal, (), St>(
        &mut g,
        &mut d,
        &mut (),
        &mut pcx,
        &[noncombat_hit],
        &[],
        &[],
    )
    .expect("act non-combat hit");
    assert!(matches!(out, Acted::Done { result: r, .. } if r & result::PREVENTED == 0));
    assert_eq!(g.seats[1].life, 17, "non-combat damage dealt");

    // A program with `has_repl_routines() == false` leaves the body row unindexed.
    let idx = repl_index::pull(&*g, &mut *d2, &NoBodyRoutines, &mut *x).unwrap();
    assert_eq!(repl_index::count(&idx.live()), 0);
    assert!(repl_index::numbering_in_order(&*g, &*d2, &NoBodyRoutines));

    assert_eq!(armed.disarm(), 0);
}

/// CR 608.2b, 400.7: a stale ObjRef recipient makes no shield row, an
/// out-of-range remaining value is `ExecError::Operand`, and a body row with
/// `remaining == 0` (bound value for a non-prevention replacement) commits.
#[test]
fn shield_op_handles_stale_recipient_overflow_and_zero_bound() {
    let (mut g, mut d, mut x, src_perm, spell) = setup_two_seat();

    // Move src_perm to graveyard so its old ObjRef is stale (CR 400.7).
    let gy = pack_dest(zone::graveyard(0), Pos::Top);
    emit::<NoJournal, (), St>(
        &mut g,
        &mut d,
        &mut (),
        &Event::zone_move(0, src_perm.to_u32(), gy, Cause::Destroy),
        &[],
    )
    .unwrap();

    let armed = gx_alloc::check::arm();

    // Stale ObjRef recipient produces no row.
    let mut ops = [Op::ZERO; 8];
    let n = assemble("SHIELD r0, #5, #0\nRET", &mut ops).unwrap();
    let rt = Routine {
        ops: &ops[..n],
        consts: &[],
    };
    let mut staged = [Event::ZERO; 16];
    let mut payload = [0u16; 64];
    let mut ctx = Context::seats(0, 0);
    ctx.slots[Ctx::Source as usize] = spell.to_u32();
    let mut ex = Exec::new(
        ctx,
        Work {
            staged: &mut staged,
            payload: &mut payload,
            derive: PullCx::new(&Cards, &mut *x),
        },
    );
    ex.regs.r[0] = src_perm.to_u32();
    let mut rng = Rng::new(Xoshiro256::from_seed(1));
    ex.run::<NoJournal, (), St, Rng>(&mut g, &mut d, &mut (), &mut rng, &rt, 100)
        .unwrap();
    assert_ne!(g.shields_free[0] & 1, 0, "stale recipient creates no row");

    // Out-of-range remaining (> u16::MAX) fails with ExecError::Operand.
    let mut ops = [Op::ZERO; 8];
    let n = assemble("SHIELD #0, k0, #0\nRET", &mut ops).unwrap();
    let rt = Routine {
        ops: &ops[..n],
        consts: &[70_000],
    };
    let mut ex = Exec::new(
        ctx,
        Work {
            staged: &mut staged,
            payload: &mut payload,
            derive: PullCx::new(&Cards, &mut *x),
        },
    );
    assert_eq!(
        ex.run::<NoJournal, (), St, Rng>(&mut g, &mut d, &mut (), &mut rng, &rt, 100)
            .unwrap_err(),
        ExecError::Operand {
            pc: 0,
            op: Opcode::Shield,
        }
    );

    // Remaining 0 succeeds for a body row (bound value for non-prevention rows).
    run_routine(
        &mut g,
        &mut d,
        &mut x,
        &Cards,
        spell,
        0,
        "SHIELD #0, #0, #0\nRET",
    )
    .expect("body row with bound value 0 commits");
    assert_eq!(g.shields_free[0] & 1, 0);
    assert_eq!(
        g.shields[0],
        Shield {
            recipient: 0,
            source: spell.to_u32(),
            remaining: 0,
            source_filter: 0,
            rider: R_PREVENT_COMBAT,
            bits_controller: 0,
            flags: shield_flag::BODY,
        }
    );

    assert_eq!(armed.disarm(), 0);
}

/// CR 615.1, 615.7, 608.2b: `SHIELD recipient, amount, #128` stages a plain
/// prevention shield (`flags == 0`, `rider == 0`) served by `shield_def()`.
/// A 3-point shield on a seat prevents 2 then 1 across two damage events and
/// frees when spent; a creature recipient prevents marked damage without
/// touching other recipients; a stale ObjRef target or a zero plain amount
/// creates no row; an unknown form operand is `ExecError::Operand`.
#[test]
fn plain_shield_prevents_across_events_on_seat_and_creature_and_skips_stale() {
    let (mut g, mut d, mut x, src_perm, spell) = setup_two_seat();

    let armed = gx_alloc::check::arm();

    // 1. 3-point plain shield on seat 1 (works even with NoBodyRoutines).
    run_routine(
        &mut g,
        &mut d,
        &mut x,
        &NoBodyRoutines,
        spell,
        1,
        "SHIELD #1, #3, #128\nRET",
    )
    .expect("plain SHIELD on seat runs");
    assert_eq!(g.shields_free[0] & 1, 0, "row 0 allocated");
    assert_eq!(
        g.shields[0],
        Shield {
            recipient: 1,
            source: spell.to_u32(),
            remaining: 3,
            source_filter: 0,
            rider: 0,
            bits_controller: 1,
            flags: 0,
        }
    );

    let mut pcx = PullCx::new(&NoBodyRoutines, &mut *x);
    // First hit: 2 damage to seat 1 -> all 2 prevented, 1 remaining.
    let hit1 = Event::new(K::DamageDealt, 0)
        .with_a(src_perm.to_u32())
        .with_b(1)
        .with_c(2);
    let out = act::act::<NoJournal, (), St>(&mut g, &mut d, &mut (), &mut pcx, &[hit1], &[], &[])
        .expect("hit 1");
    assert!(matches!(out, Acted::Done { result: r, .. } if r & result::PREVENTED != 0));
    assert_eq!(g.seats[1].life, 20);
    assert_eq!(g.shields_free[0] & 1, 0, "row 0 still live");
    assert_eq!(g.shields[0].remaining, 1);

    // Second hit: 4 damage to seat 1 -> 1 prevented, 3 dealt, row freed.
    let hit2 = Event::new(K::DamageDealt, 0)
        .with_a(src_perm.to_u32())
        .with_b(1)
        .with_c(4);
    let out = act::act::<NoJournal, (), St>(&mut g, &mut d, &mut (), &mut pcx, &[hit2], &[], &[])
        .expect("hit 2");
    assert!(matches!(out, Acted::Done { result: r, .. } if r & result::PREVENTED != 0));
    assert_eq!(g.seats[1].life, 17);
    assert_ne!(g.shields_free[0] & 1, 0, "spent plain row freed");

    // Third hit: 2 damage to seat 1 -> no shield left, full 2 dealt.
    let hit3 = Event::new(K::DamageDealt, 0)
        .with_a(src_perm.to_u32())
        .with_b(1)
        .with_c(2);
    let out = act::act::<NoJournal, (), St>(&mut g, &mut d, &mut (), &mut pcx, &[hit3], &[], &[])
        .expect("hit 3");
    assert!(matches!(out, Acted::Done { result: r, .. } if r & result::PREVENTED == 0));
    assert_eq!(g.seats[1].life, 15);

    // 2. Creature recipient: 3-point plain shield on src_perm.
    let mut ops = [Op::ZERO; 8];
    let n = assemble("SHIELD r0, #3, #128\nRET", &mut ops).unwrap();
    let rt = Routine {
        ops: &ops[..n],
        consts: &[],
    };
    let mut staged = [Event::ZERO; 16];
    let mut payload = [0u16; 64];
    let mut ctx = Context::seats(0, 0);
    ctx.slots[Ctx::Source as usize] = spell.to_u32();
    let mut ex = Exec::new(
        ctx,
        Work {
            staged: &mut staged,
            payload: &mut payload,
            derive: PullCx::new(&NoBodyRoutines, &mut *x),
        },
    );
    ex.regs.r[0] = src_perm.to_u32();
    let mut rng = Rng::new(Xoshiro256::from_seed(1));
    ex.run::<NoJournal, (), St, Rng>(&mut g, &mut d, &mut (), &mut rng, &rt, 100)
        .expect("plain SHIELD on creature runs");
    assert_eq!(g.shields_free[0] & 1, 0);
    assert_eq!(g.shields[0].recipient, src_perm.to_u32());
    assert_eq!(g.shields[0].remaining, 3);
    assert_eq!(g.shields[0].flags, 0);
    assert_eq!(g.shields[0].rider, 0);

    let mut pcx = PullCx::new(&NoBodyRoutines, &mut *x);
    // Damage to seat 1 is untouched by the creature's shield.
    let other_hit = Event::new(K::DamageDealt, 0)
        .with_a(src_perm.to_u32())
        .with_b(1)
        .with_c(1);
    act::act::<NoJournal, (), St>(&mut g, &mut d, &mut (), &mut pcx, &[other_hit], &[], &[])
        .expect("hit seat");
    assert_eq!(g.seats[1].life, 14);
    assert_eq!(g.shields[0].remaining, 3);

    // 2 then 2 to src_perm: first prevented (1 left), second marks 1 and frees.
    let c_hit = Event::new(K::DamageDealt, 0)
        .with_a(src_perm.to_u32())
        .with_b(src_perm.to_u32())
        .with_c(2);
    act::act::<NoJournal, (), St>(&mut g, &mut d, &mut (), &mut pcx, &[c_hit], &[], &[])
        .expect("creature hit 1");
    assert_eq!(g.slots[src_perm.slot as usize].damage, 0);
    assert_eq!(g.shields[0].remaining, 1);

    act::act::<NoJournal, (), St>(&mut g, &mut d, &mut (), &mut pcx, &[c_hit], &[], &[])
        .expect("creature hit 2");
    assert_eq!(g.slots[src_perm.slot as usize].damage, 1);
    assert_ne!(g.shields_free[0] & 1, 0, "creature shield freed");

    // 3. Plain shield with remaining 0 makes no row (CR 615.7).
    run_routine(
        &mut g,
        &mut d,
        &mut x,
        &NoBodyRoutines,
        spell,
        0,
        "SHIELD #1, #0, #128\nRET",
    )
    .expect("zero plain shield is a no-op");
    assert_ne!(g.shields_free[0] & 1, 0);

    // 4. Unknown form operand fails with ExecError::Operand.
    assert_eq!(
        run_routine(
            &mut g,
            &mut d,
            &mut x,
            &NoBodyRoutines,
            spell,
            0,
            "SHIELD #1, #3, #131\nRET",
        )
        .unwrap_err(),
        ExecError::Operand {
            pc: 0,
            op: Opcode::Shield,
        }
    );

    // 5. Stale target ObjRef makes no plain row (CR 608.2b, 400.7).
    let gy = pack_dest(zone::graveyard(0), Pos::Top);
    emit::<NoJournal, (), St>(
        &mut g,
        &mut d,
        &mut (),
        &Event::zone_move(0, src_perm.to_u32(), gy, Cause::Destroy),
        &[],
    )
    .unwrap();
    let mut ex = Exec::new(
        ctx,
        Work {
            staged: &mut staged,
            payload: &mut payload,
            derive: PullCx::new(&NoBodyRoutines, &mut *x),
        },
    );
    ex.regs.r[0] = src_perm.to_u32();
    ex.run::<NoJournal, (), St, Rng>(&mut g, &mut d, &mut (), &mut rng, &rt, 100)
        .expect("stale plain shield skips");
    assert_ne!(g.shields_free[0] & 1, 0, "stale target creates no row");
    assert_eq!(armed.disarm(), 0);
}

/// CR 615.1, 615.3, 510.2: `SHIELD`'s form operand (`0x00..=0x7F`) records the
/// definition index in `source_filter` (07-shield.toml), serving two body rows
/// from one routine; operands above `0x7F` fail with `ExecError::Operand`.
#[test]
fn shield_op_form_index_serves_two_body_rows_and_rejects_bad_form() {
    let (mut g, mut d, mut x, target, spell) = setup_two_seat();
    g.slots[spell.slot as usize].stack_ability = R_TO_AND_BY;
    let bf = pack_dest(zone::battlefield(n4::N), Pos::Bottom);
    let ev = Event::zone_move(0, 2, bf, Cause::Create).with_b(3);
    let other = emit::<NoJournal, (), St>(&mut g, &mut d, &mut (), &ev, &[]).unwrap();

    let armed = gx_alloc::check::arm();
    let (mut ops, mut staged, mut payload) = ([Op::ZERO; 8], [Event::ZERO; 16], [0u16; 64]);
    let n = assemble("SHIELD r0, #65535, #0\nSHIELD r0, #65535, #1\nRET", &mut ops).unwrap();
    let mut ctx = Context::seats(1, 0);
    ctx.slots[Ctx::Source as usize] = spell.to_u32();
    let w = Work { staged: &mut staged, payload: &mut payload, derive: PullCx::new(&Cards, &mut *x) };
    let mut ex = Exec::new(ctx, w);
    ex.regs.r[0] = target.to_u32();
    let mut rng = Rng::new(Xoshiro256::from_seed(1));
    ex.run::<NoJournal, (), St, Rng>(&mut g, &mut d, &mut (), &mut rng, &Routine { ops: &ops[..n], consts: &[] }, 100)
        .expect("two body rows stage");
    assert_eq!((g.shields[0].source_filter, g.shields[1].source_filter), (0, 1));

    let mut pcx = PullCx::new(&Cards, &mut *x);
    let (t, o) = (target.to_u32(), other.to_u32());
    // Both rows serve the last one, and each prevents all of it: no choice (CR 616.1, 615.6).
    for (a, b) in [(o, t), (t, o), (t, t)] {
        let hit = Event::new(K::DamageDealt, 0).with_a(a).with_b(b).with_c(2).with_flags(DEALT_COMBAT);
        let out = act::act::<NoJournal, (), St>(&mut g, &mut d, &mut (), &mut pcx, &[hit], &[], &[]).unwrap();
        assert!(matches!(out, Acted::Done { result: r, .. } if r & result::PREVENTED != 0));
    }
    assert_eq!((g.slots[target.slot as usize].damage, g.slots[other.slot as usize].damage), (0, 0));

    let bad = run_routine(&mut g, &mut d, &mut x, &Cards, spell, 1, "SHIELD #0, #1, #131\nRET");
    assert_eq!(bad.unwrap_err(), ExecError::Operand { pc: 0, op: Opcode::Shield });
    assert_eq!(armed.disarm(), 0);
}
