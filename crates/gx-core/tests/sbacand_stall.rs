//! `SbaCand`-only and `activate::pay` `Chars` view-pool capacity stalls
//! (#1376 item 26; `docs/hld/04-control-stack.md` "Failure modes"; D5, D6).
//!
//! When `Chars` stays fresh while `SbaCand` overflows its legend-group table
//! (`S / 8 = 80` groups at `n4`), taxed combat declarations and payment windows
//! must return a counted `Err(StepError::Stall(_))` (`env.stalls == 1`), never
//! read 0 mana sources, silently hide an affordable attack, or accept
//! `DONE | ABANDON`. Likewise, `activate::pay` with a non-tap mana cost must
//! pull `Chars` (and `admit` must propagate `Chars` stalls) rather than reading
//! a stale view.
//!
//! Every engine call under test runs armed with zero allocations.

gx_alloc::install!();

mod common;

use core::mem::offset_of;

use common::view_stall::{
    Never, OVERFLOW_CARD, OverflowProgram, PLAIN_CARD, Quiet, assert_chars_overflow,
    assert_view_stall, base_world, create_on_bf,
};
use gx_compile::layout::types::{CREATURE, ENCHANTMENT, LAND};
use gx_core::control::combat::attack;
use gx_core::control::{
    Ctx, Decision, DecisionKind, Env, FrameKind, Outcome, activate, combat, step,
};
use gx_core::legal::{class, code};
use gx_prog::combat::{Check, Kind as CheckKind, Scope as CheckScope};
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::op::{Arg, Instr, Opcode};
use gx_prog::spell::{Ability, Spell, Timing};
use gx_state::event::mana as unit;
use gx_state::journal::Full;
use gx_state::scratch::n4::Scratch;
use gx_state::store::d04_control_stack::FrameHeader;
use gx_state::store::d05_cast_resolve::CastFrame;
use gx_state::store::d10_combat::FrameAttackers;
use gx_state::store::n4;
use gx_view::ce::part::{Face, Program};
use gx_view::derive::{DeriveError, ViewId};

/// Land with `{T}: Add {W}` (a mechanical mana source).
const MANA_LAND: u16 = 20;
/// Enchantment imposing an attack cost of `{1}` per creature attacking you.
const TAX_ENCHANT: u16 = 21;
/// Creature with a non-tap `{1}` activated ability (exercises `activate::pay` + `admit`).
const COST_ABILITY_CARD: u16 = 22;
/// First of 81 distinct-name legendary creatures (`S/8 + 1` overflows `SbaCand`).
const LEGEND_BASE: u16 = 100;
const LEGEND_COUNT: u16 = (n4::S / 8 + 1) as u16;

const MANA_ROUTINE: u16 = 60;
const COST_ABILITY_ROUTINE: u16 = 61;

const RET_OPS: [Op; 1] = [Op::ZERO];
const ADD_W_WORD: u32 = unit::word(unit::key(0, 0, unit::GENERIC), 1);
const ADD_W_CONSTS: [u32; 1] = [ADD_W_WORD];

const ATTACK_TAX_CHECKS: [Check; 1] = [Check {
    kind: CheckKind::AttackCost,
    scope: CheckScope::AttackingYou,
    flags: 0,
    pips: [0, 0, 0, 0, 0, 0, 1, 0],
    who: gx_prog::filter::Filter::ANY,
    by: gx_prog::filter::Filter::ANY,
    ..Check::NONE
}];

fn add_w_ops() -> [Op; 2] {
    let add = Instr {
        op: Opcode::AddMana,
        args: [Arg::Reg(0), Arg::Const(0), Arg::None],
    }
    .encode()
    .expect("encode AddMana");
    [add, Op::ZERO]
}

fn mana_ability(ops: &'static [Op]) -> Ability<'static> {
    Ability {
        any_player: false,
        cost: [0; 8],
        tap: true,
        mana: true,
        effect: Spell {
            timing: Timing::Instant,
            ops,
            consts: &ADD_W_CONSTS,
            routine: MANA_ROUTINE,
            ..Spell::EMPTY
        },
        costs: &[],
        identity: 0,
        zone: 0,
    }
}

fn cost_ability() -> Ability<'static> {
    Ability {
        any_player: false,
        cost: [0, 0, 0, 0, 0, 0, 1, 0],
        tap: false,
        mana: false,
        effect: Spell {
            timing: Timing::Instant,
            ops: &RET_OPS,
            routine: COST_ABILITY_ROUTINE,
            ..Spell::EMPTY
        },
        costs: &[],
        identity: 0,
        zone: 0,
    }
}

struct StallProg {
    add_w: &'static [Op],
}

impl StallProg {
    fn new() -> Self {
        static OPS: std::sync::OnceLock<[Op; 2]> = std::sync::OnceLock::new();
        let ops = OPS.get_or_init(add_w_ops);
        Self { add_w: ops }
    }
}

impl Program for StallProg {
    fn face(&self, card: u16, face: u8) -> Face {
        if card == MANA_LAND {
            return Face {
                types: LAND,
                name: u32::from(card),
                ..Face::default()
            };
        }
        if card == TAX_ENCHANT {
            return Face {
                types: ENCHANTMENT,
                name: u32::from(card),
                ..Face::default()
            };
        }
        if card == COST_ABILITY_CARD {
            return Face {
                types: CREATURE,
                power: 2,
                toughness: 2,
                name: u32::from(card),
                ..Face::default()
            };
        }
        if (LEGEND_BASE..LEGEND_BASE + LEGEND_COUNT).contains(&card) {
            return Face {
                types: CREATURE,
                supertypes: gx_view::sba_cand::ty::LEGENDARY,
                power: 1,
                toughness: 1,
                name: u32::from(card),
                ..Face::default()
            };
        }
        OverflowProgram.face(card, face)
    }

    fn subtypes(&self, card: u16, face: u8) -> gx_prog::filter::Subtypes {
        OverflowProgram.subtypes(card, face)
    }

    fn statics(&self, card: u16, face: u8) -> &[gx_view::ce::part::Static] {
        OverflowProgram.statics(card, face)
    }

    fn part(&self, routine: u16, part: u8) -> Option<gx_view::ce::part::Part> {
        OverflowProgram.part(routine, part)
    }

    fn ability(&self, card: u16, face: u8, i: u8) -> Option<Ability<'_>> {
        if face != 0 {
            return None;
        }
        match (card, i) {
            (MANA_LAND, 0) => Some(mana_ability(self.add_w)),
            (COST_ABILITY_CARD, 0) => Some(cost_ability()),
            _ => OverflowProgram.ability(card, face, i),
        }
    }

    fn ability_by_routine(&self, routine: u16) -> Option<Ability<'_>> {
        match routine {
            MANA_ROUTINE => Some(mana_ability(self.add_w)),
            COST_ABILITY_ROUTINE => Some(cost_ability()),
            _ => OverflowProgram.ability_by_routine(routine),
        }
    }

    fn has_combat_checks(&self) -> bool {
        true
    }

    fn combat_checks(&self, card: u16, face: u8) -> &[Check] {
        if card == TAX_ENCHANT && face == 0 {
            &ATTACK_TAX_CHECKS
        } else {
            &[]
        }
    }

    fn has_restricted_mana(&self) -> bool {
        true
    }
}

/// Breaks `SbaCand` (81 distinct legendary permanents on seat 1's battlefield)
/// while leaving `Chars` fresh and valid.
fn break_sbacand_only(g: &mut n4::Store, d: &mut n4::Derived, prog: &StallProg, x: &mut Scratch) {
    for i in 0..LEGEND_COUNT {
        create_on_bf(g, d, LEGEND_BASE + i, 1, false);
    }
    gx_view::derive::pull(&*g, d, prog, x, ViewId::Chars)
        .expect("Chars must stay fresh and succeed");
    assert_eq!(
        gx_view::derive::pull(&*g, d, prog, x, ViewId::SbaCand),
        Err(DeriveError::Capacity(ViewId::SbaCand)),
        "SbaCand must overflow its legend-group table"
    );
}

/// #1376 item 26: with `Chars` fresh and `SbaCand` overflowing on a taxed attack
/// board (seat 0 has an attacker and an untapped mana land; seat 1 has an
/// `{1}` attack tax), `step` must return a counted `StepError::Stall(_)` with
/// `env.stalls == 1` instead of swallowing `SbaCand`, seeing 0 mana sources,
/// and silently skipping the affordable attack.
#[test]
fn sbacand_only_stall_is_counted() {
    let prog = StallProg::new();
    let (mut g, mut d, mut x) = base_world();
    let _attacker = create_on_bf(&mut g, &mut d, PLAIN_CARD, 0, false);
    let _land = create_on_bf(&mut g, &mut d, MANA_LAND, 0, false);
    let _tax = create_on_bf(&mut g, &mut d, TAX_ENCHANT, 1, false);
    gx_view::derive::pull(&*g, &mut *d, &prog, &mut *x, ViewId::SbaCand)
        .expect("initial SbaCand pull succeeds");

    {
        let mut log = Quiet;
        let mut rng = Never;
        let mut env = Env::new(&mut rng, &prog, &mut *x);
        let mut cx = Ctx::<Full, _, _, _>::new(&mut *g, &mut *d, &mut log, &mut env);
        combat::attack::push(&mut cx, 0).expect("push DeclareAttackers");
    }

    break_sbacand_only(&mut g, &mut d, &prog, &mut x);

    let mut log = Quiet;
    let mut rng = Never;
    let mut env = Env::new(&mut rng, &prog, &mut *x);
    let armed = gx_alloc::check::arm();
    let res = step::<Full, _, _, _>(&mut *g, &mut *d, &mut log, &mut env);
    assert_eq!(armed.disarm(), 0, "step must not allocate");
    assert_view_stall(res, env.stalls, "sbacand_only_taxed_attack");
}

/// #1376 item 26: answering `DONE | ABANDON` in a taxed combat payment window
/// while `Chars` is fresh and `SbaCand` overflows must return a counted stall,
/// never treat the stalled `SbaCand` as 0 mana sources and accept `ABANDON`.
#[test]
fn combat_pay_abandon_sbacand_stall_is_counted() {
    let prog = StallProg::new();
    let (mut g, mut d, mut x) = base_world();
    let _land = create_on_bf(&mut g, &mut d, MANA_LAND, 0, false);
    gx_view::derive::pull(&*g, &mut *d, &prog, &mut *x, ViewId::SbaCand)
        .expect("initial SbaCand pull succeeds");

    // Push a DeclareAttackers frame at pc::MANA with locked cost {1}.
    let frame_at = {
        let mut log = Quiet;
        let mut rng = Never;
        let mut env = Env::new(&mut rng, &prog, &mut *x);
        let mut cx = Ctx::<Full, _, _, _>::new(&mut *g, &mut *d, &mut log, &mut env);
        const H: usize = FrameHeader::SIZE;
        let mut body = [0u8; FrameAttackers::SIZE - H];
        body[offset_of!(FrameAttackers, seat) - H] = 0;
        let plan_at = offset_of!(FrameAttackers, reserve) - H;
        body[plan_at..plan_at + 8].copy_from_slice(&[0, 0, 0, 0, 0, 0, 1, 0]);
        cx.push(FrameKind::DeclareAttackers, attack::pc::MANA, &body)
            .expect("push DeclareAttackers at MANA")
    };

    // Break SbaCand while keeping Chars fresh, then call `attack::resume`
    // directly with `DONE | ABANDON`: `combat::pay::answer` must propagate the
    // `SbaCand` capacity stall from `stuck()` instead of accepting `ABANDON`.
    break_sbacand_only(&mut g, &mut d, &prog, &mut x);

    let mut log = Quiet;
    let mut rng = Never;
    let mut env = Env::new(&mut rng, &prog, &mut *x);
    let dec = Decision {
        seat: 0,
        answerer: 0,
        kind: DecisionKind::Choose,
        frame: frame_at,
        count: 1,
        tag: 0,
        topic: gx_core::control::Topic::Mana,
    };
    let armed = gx_alloc::check::arm();
    let res = {
        let mut cx = Ctx::<Full, _, _, _>::new(&mut *g, &mut *d, &mut log, &mut env);
        let f = cx.frame(frame_at).expect("frame");
        attack::resume(
            &mut cx,
            f,
            dec,
            code(class::DONE, gx_core::control::cast::ABANDON),
        )
    };
    assert_eq!(armed.disarm(), 0, "resume must not allocate");
    let res = res.map(|()| Outcome::Over);
    assert_view_stall(res, 1, "combat_pay_abandon_sbacand");
}

/// #1376 item 26: `activate::pay` with a non-tap mana cost (`ab.tap == false`,
/// `ab.cost != [0; 8]`) under `has_restricted_mana() == true` must pull `Chars`
/// and propagate a `Chars` capacity stall instead of reading a stale view or
/// returning `0` from `admit::source_types` and abandoning the activation.
#[test]
fn activate_pay_non_tap_chars_stall_is_counted() {
    let prog = StallProg::new();
    let (mut g, mut d, mut x) = base_world();
    let src = create_on_bf(&mut g, &mut d, COST_ABILITY_CARD, 0, false);
    gx_view::derive::pull(&*g, &mut *d, &prog, &mut *x, ViewId::Chars)
        .expect("initial Chars pull succeeds");
    let _overflow = create_on_bf(&mut g, &mut d, OVERFLOW_CARD, 0, false);
    assert_chars_overflow(&g, &mut d, &mut x);

    let mut log = Quiet;
    let mut rng = Never;
    let mut env = Env::new(&mut rng, &prog, &mut *x);
    {
        let mut cx = Ctx::<Full, _, _, _>::new(&mut *g, &mut *d, &mut log, &mut env);
        const H: usize = FrameHeader::SIZE;
        let mut body = [0u8; CastFrame::SIZE - H];
        let obj_at = offset_of!(CastFrame, obj) - H;
        body[obj_at..obj_at + 4].copy_from_slice(&src.to_u32().to_le_bytes());
        let ab_at = offset_of!(CastFrame, ability) - H;
        body[ab_at..ab_at + 2].copy_from_slice(&COST_ABILITY_ROUTINE.to_le_bytes());
        body[offset_of!(CastFrame, seat) - H] = 0;
        body[offset_of!(CastFrame, flags) - H] = activate::flag::NO_STACK;
        let plan_at = offset_of!(CastFrame, plan) - H;
        body[plan_at..plan_at + 8].copy_from_slice(&[0, 0, 0, 0, 0, 0, 1, 0]);
        cx.push(FrameKind::Activate, activate::stage::PAY, &body)
            .expect("push Activate at PAY");
    }
    let (top, depth) = (g.control.top, g.control.depth);

    let armed = gx_alloc::check::arm();
    let res = step::<Full, _, _, _>(&mut *g, &mut *d, &mut log, &mut env);
    assert_eq!(armed.disarm(), 0, "step must not allocate");
    assert_view_stall(res, env.stalls, "activate_pay_non_tap_chars");
    assert_eq!(
        (g.control.top, g.control.depth),
        (top, depth),
        "a view stall must keep the Activate frame on the stack"
    );
}
