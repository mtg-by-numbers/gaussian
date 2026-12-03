//! View-pool capacity stalls in the decision listings (`docs/hld/04-control-stack.md`
//! "Failure modes"; D5, FU-I481d; issue #1376 items 25 and 27).
//!
//! A listing that cannot pull `chars` must fail as a counted
//! `Err(StepError::Stall(_))`, never as a 0-option list, a silent `false` or
//! an `OutOfRange`. Each test poses a real decision over the harness's
//! overflow permanent (`common::view_stall`), then breaks the view and
//! answers it: `apply` re-lists the decision through `legal::try_nth`
//! because the held list's tag was dropped (a fork or an import has none),
//! so the enumerator's own pull decides the outcome.
//!
//! Every engine call runs armed with zero allocations.

gx_alloc::install!();

mod common;

use core::mem::offset_of;

use common::view_stall::{
    LEGEND_CARD, LEGEND_SORCERY_CARD, Never, OVERFLOW_CARD, OverflowProgram, PLAIN_CARD, Quiet,
    TRIGGER_ROUTINE, assert_chars_overflow, assert_view_stall, base_world, create_in, create_on_bf,
    free_slot,
};
use gx_core::control::cast::stage;
use gx_core::control::{
    Ctx, Decision, DecisionKind, Env, FrameKind, Outcome, apply, choose, sba, step,
};
use gx_core::legal::clear_tag;
use gx_state::event::push_ability;
use gx_state::event::{Event, EventKind as K};
use gx_state::journal::Full;
use gx_state::scratch::n4::Scratch;
use gx_state::store::d04_control_stack::FrameHeader;
use gx_state::store::d05_cast_resolve::CastFrame;
use gx_state::store::{ObjRef, n4};
use gx_state::zone;

/// `TriggerOrder`'s pc at target 0 (`control/trigger/targets.rs` `BASE`).
const TARGET_PC: u16 = 0x100;

/// The body below the header of a `Cast` frame at 601.2e for `obj`, its
/// mark left at 0: this build poses no target decision and pays nothing.
fn cast_body(obj: u32, seat: u8) -> [u8; CastFrame::SIZE - FrameHeader::SIZE] {
    const H: usize = FrameHeader::SIZE;
    let mut body = [0u8; CastFrame::SIZE - H];
    let obj_at = offset_of!(CastFrame, obj) - H;
    body[obj_at..obj_at + 4].copy_from_slice(&obj.to_le_bytes());
    body[offset_of!(CastFrame, seat) - H] = seat;
    body
}

/// Poses `step` once and returns its decision.
fn pose(g: &mut n4::Store, d: &mut n4::Derived, x: &mut Scratch) -> Decision {
    let mut log = Quiet;
    let mut rng = Never;
    let mut env = Env::new(&mut rng, &OverflowProgram, x);
    match step::<Full, _, _, _>(g, d, &mut log, &mut env) {
        Ok(Outcome::Decision(dec)) => dec,
        other => panic!("expected a posed decision, got {other:?}"),
    }
}

/// Answers `dec` entry 0 after the view breaks: `apply` must re-list the
/// decision and return the enumerator's counted stall.
fn apply_after_break(g: &mut n4::Store, d: &mut n4::Derived, x: &mut Scratch, dec: &Decision) {
    let mut log = Quiet;
    let mut rng = Never;
    let mut env = Env::new(&mut rng, &OverflowProgram, x);
    let armed = gx_alloc::check::arm();
    let res = apply::<Full, _, _, _>(g, d, &mut log, &mut env, dec.tag, 0);
    assert_eq!(armed.disarm(), 0, "apply must not allocate");
    assert_view_stall(res, env.stalls, "listing");
}

/// Item 25: a pending `Choose` decision whose answer re-lists it through
/// `choose::enumerate` returns a counted stall, not `OutOfRange`.
#[test]
fn choose_listing_view_stall_is_counted() {
    let (mut g, mut d, mut x) = base_world();
    let _perm = create_on_bf(&mut g, &mut d, PLAIN_CARD, 0, false);
    {
        let mut log = Quiet;
        let mut rng = Never;
        let mut env = Env::new(&mut rng, &OverflowProgram, &mut *x);
        let mut cx = Ctx::<Full, _, _, _>::new(&mut *g, &mut *d, &mut log, &mut env);
        choose::push(
            &mut cx,
            &choose::Spec {
                kind: choose::kind::PERMANENT,
                seat: 0,
                min: 1,
                max: 1,
                apnap: false,
                dest: 0,
                reg: 0,
            },
        )
        .expect("push Choose");
    }
    let dec = pose(&mut g, &mut d, &mut x);
    assert_eq!((dec.kind, dec.count), (DecisionKind::Choose, 1));

    let _overflow = create_on_bf(&mut g, &mut d, OVERFLOW_CARD, 0, false);
    assert_chars_overflow(&g, &mut d, &mut x);
    clear_tag(&mut x.legal_tag);
    apply_after_break(&mut g, &mut d, &mut x, &dec);
}

/// Item 25: the same through `trigger::enumerate`'s target stage
/// (`control/trigger/targets.rs` `enumerate`), whose candidate scan is a
/// `Result`.
#[test]
fn trigger_target_listing_view_stall_is_counted() {
    let (mut g, mut d, mut x) = base_world();
    let _body = create_on_bf(&mut g, &mut d, PLAIN_CARD, 0, false);
    {
        let mut log = Quiet;
        let mut rng = Never;
        let mut env = Env::new(&mut rng, &OverflowProgram, &mut *x);
        let mut cx = Ctx::<Full, _, _, _>::new(&mut *g, &mut *d, &mut log, &mut env);
        // A triggered ability with one target on the stack, seated at 0.
        let slot = free_slot(cx.g);
        let b = cx.batch().expect("batch");
        let push = Event::new(K::PushAbility, b)
            .with_seat(0)
            .with_a(
                ObjRef {
                    slot,
                    incarnation: 0,
                }
                .to_u32(),
            )
            .with_b(0)
            .with_c(u32::from(TRIGGER_ROUTINE))
            .with_flags(push_ability::PROGRAM_FLAG);
        cx.emit_with(&push, &[]).expect("PushAbility");
        cx.push(FrameKind::TriggerOrder, TARGET_PC, &[])
            .expect("push TriggerOrder");
    }
    let dec = pose(&mut g, &mut d, &mut x);
    assert_eq!((dec.kind, dec.count), (DecisionKind::Choose, 1));

    let _overflow = create_on_bf(&mut g, &mut d, OVERFLOW_CARD, 0, false);
    assert_chars_overflow(&g, &mut d, &mut x);
    clear_tag(&mut x.legal_tag);
    apply_after_break(&mut g, &mut d, &mut x, &dec);
}

/// Item 27: the legend-rule `Sba` decision (704.5j) re-listed through
/// `sba::enumerate` returns a counted stall, not `OutOfRange`.
#[test]
fn sba_legend_listing_view_stall_is_counted() {
    let (mut g, mut d, mut x) = base_world();
    let _a = create_on_bf(&mut g, &mut d, LEGEND_CARD, 0, false);
    let _b = create_on_bf(&mut g, &mut d, LEGEND_CARD, 0, false);
    {
        let mut log = Quiet;
        let mut rng = Never;
        let mut env = Env::new(&mut rng, &OverflowProgram, &mut *x);
        let mut cx = Ctx::<Full, _, _, _>::new(&mut *g, &mut *d, &mut log, &mut env);
        sba::check(&mut cx).expect("gather the legend choice");
    }
    let dec = pose(&mut g, &mut d, &mut x);
    assert_eq!(
        (dec.seat, dec.kind, dec.count),
        (0, DecisionKind::Choose, 2)
    );

    let _overflow = create_on_bf(&mut g, &mut d, OVERFLOW_CARD, 0, false);
    assert_chars_overflow(&g, &mut d, &mut x);
    clear_tag(&mut x.legal_tag);
    apply_after_break(&mut g, &mut d, &mut x, &dec);
}

/// Item 27: the 601.2e check (`cast::slot_allowed` -> `controls_legend`)
/// must return a counted stall and keep the cast, not roll it back as
/// "controls no legend". The frame's object no longer resolves (a
/// replacement moved it), so `modes::targets_legal` reads no source
/// colours: the legend test's own pull is the first one.
#[test]
fn cast_check_legend_view_stall_is_counted() {
    let (mut g, mut d, mut x) = base_world();
    let spell = create_in(&mut g, &mut d, LEGEND_SORCERY_CARD, 0, zone::stack(4));
    let stale = ObjRef {
        slot: spell.slot,
        incarnation: spell.incarnation.wrapping_add(1),
    };
    {
        let mut log = Quiet;
        let mut rng = Never;
        let mut env = Env::new(&mut rng, &OverflowProgram, &mut *x);
        let mut cx = Ctx::<Full, _, _, _>::new(&mut *g, &mut *d, &mut log, &mut env);
        let body = cast_body(stale.to_u32(), 0);
        cx.push(FrameKind::Cast, stage::CHECK, &body)
            .expect("push Cast at 601.2e");
    }
    let _overflow = create_on_bf(&mut g, &mut d, OVERFLOW_CARD, 0, false);
    assert_chars_overflow(&g, &mut d, &mut x);

    let mut log = Quiet;
    let mut rng = Never;
    let mut env = Env::new(&mut rng, &OverflowProgram, &mut *x);
    let armed = gx_alloc::check::arm();
    let res = step::<Full, _, _, _>(&mut *g, &mut *d, &mut log, &mut env);
    assert_eq!(armed.disarm(), 0, "step must not allocate");
    assert_view_stall(res, env.stalls, "cast_check_legend");

    // The cast is still on the frame stack and the spell still on the
    // stack: a stall is not a rollback.
    let mut cx = Ctx::<Full, _, _, _>::new(&mut *g, &mut *d, &mut log, &mut env);
    assert_eq!(cx.top().map(|f| f.kind), Some(FrameKind::Cast));
    assert_eq!(g.slots[usize::from(spell.slot)].zone, zone::stack(4));
}
