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
    RET_OPS, TRIGGER_ROUTINE, assert_chars_overflow, assert_view_stall, base_world, create_in,
    create_on_bf, free_slot,
};
use gx_core::act::{self, Acted};
use gx_core::control::cast::stage;
use gx_core::control::{
    Ctx, Decision, DecisionKind, Env, FrameKind, Outcome, apply, choose, sba, step,
};
use gx_core::exec::zone_code;
use gx_core::legal::{Sink, class, clear_tag, code, enumerate as legal_enumerate};
use gx_core::replace::DECLINE;
use gx_prog::filter::Subtypes;
use gx_prog::spell::{Ability, ModePick, Spell, Target, Timing, Trigger};
use gx_state::event::push_ability;
use gx_state::event::{EmitDerived, Event, EventKind as K, facet};
use gx_state::journal::Full;
use gx_state::scratch::n4::Scratch;
use gx_state::store::d04_control_stack::FrameHeader;
use gx_state::store::d05_cast_resolve::CastFrame;
use gx_state::store::d07_replacement::Shield;
use gx_state::store::{ObjRef, n4};
use gx_state::zone;
use gx_view::ce::part::{Face, Part, Program, Static};
use gx_view::derive::{DeriveError, PullCx, ViewId};
use gx_view::repl_index::{self, ReplDef};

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

// ---------------------------------------------------------------- #1459 item 31

/// An X spell castable for `{0}` (CR 107.3a, 601.2b).
const X_SPELL_CARD: u16 = 20;
/// A "choose one" modal spell whose mode 0 has no targets and mode 1 targets
/// a permanent on the battlefield (needs `Chars`, CR 601.2b, 601.2c).
const MODAL_SPELL_CARD: u16 = 21;
/// A "choose one or two" modal spell with the same modes, exercising
/// `modes::several::list` (CR 700.2d).
const MULTI_MODAL_CARD: u16 = 22;
/// A permanent with an optional life-gain replacement effect (CR 614.1, 616.1).
const OPT_REPL_CARD: u16 = 23;

const X_SPELL_ROUTINE: u16 = 60;
const MODAL_ROUTINE: u16 = 61;
const MULTI_MODAL_ROUTINE: u16 = 62;

const BF_TARGET: [Target; 1] = [Target::plain(1 << zone_code::BATTLEFIELD, 0, false)];
const MODE_OFFSETS: [u8; 3] = [0, 0, 1];
const OPT_REPL_DEFS: [ReplDef; 1] = [ReplDef {
    kind: K::GainLife,
    zq: 0,
    qualifier: 0,
    class: repl_index::class::OTHER,
    flags: repl_index::flags::OPTIONAL,
    routine: repl_index::routine::code(repl_index::routine::MULTIPLY, 2),
    affected: repl_index::filter::ANY,
    source: repl_index::filter::ANY,
}];

fn x_spell() -> Spell<'static> {
    Spell {
        cost: [0; 8],
        timing: Timing::Instant,
        x: 1,
        ops: &RET_OPS,
        routine: X_SPELL_ROUTINE,
        ..Spell::EMPTY
    }
}

fn modal_spell(routine: u16) -> Spell<'static> {
    Spell {
        cost: [0; 8],
        timing: Timing::Instant,
        modes: 2,
        targets: &BF_TARGET,
        ops: &RET_OPS,
        routine,
        ..Spell::EMPTY
    }
}

/// Extends [`OverflowProgram`] with an X spell, two modal spells and an
/// optional-replacement permanent for the announce and replacement listing
/// stall tests (#1459 item 31).
struct AnnounceReplProgram;

impl Program for AnnounceReplProgram {
    fn face(&self, card: u16, face: u8) -> Face {
        match card {
            X_SPELL_CARD | MODAL_SPELL_CARD | MULTI_MODAL_CARD => Face {
                types: gx_compile::layout::types::INSTANT,
                name: u32::from(card),
                ..Face::default()
            },
            _ => OverflowProgram.face(card, face),
        }
    }

    fn subtypes(&self, card: u16, face: u8) -> Subtypes {
        OverflowProgram.subtypes(card, face)
    }

    fn statics(&self, card: u16, face: u8) -> &[Static] {
        OverflowProgram.statics(card, face)
    }

    fn part(&self, routine: u16, part: u8) -> Option<Part> {
        OverflowProgram.part(routine, part)
    }

    fn spell(&self, card: u16, face: u8) -> Option<Spell<'_>> {
        if face != 0 {
            return None;
        }
        match card {
            X_SPELL_CARD => Some(x_spell()),
            MODAL_SPELL_CARD => Some(modal_spell(MODAL_ROUTINE)),
            MULTI_MODAL_CARD => Some(modal_spell(MULTI_MODAL_ROUTINE)),
            _ => OverflowProgram.spell(card, face),
        }
    }

    fn mode_targets(&self, routine: u16) -> &[u8] {
        match routine {
            MODAL_ROUTINE | MULTI_MODAL_ROUTINE => &MODE_OFFSETS,
            _ => &[],
        }
    }

    fn mode_pick(&self, routine: u16) -> ModePick {
        if routine == MULTI_MODAL_ROUTINE {
            ModePick {
                min: 1,
                max: 2,
                by: gx_prog::spell::PickBy::Choice,
                surcharge: [0; 8],
                budget: 0,
            }
        } else {
            ModePick::ONE
        }
    }

    fn trigger_by_routine(&self, routine: u16) -> Option<Trigger<'_>> {
        OverflowProgram.trigger_by_routine(routine)
    }

    fn ability(&self, card: u16, face: u8, i: u8) -> Option<Ability<'_>> {
        OverflowProgram.ability(card, face, i)
    }

    fn ability_by_routine(&self, routine: u16) -> Option<Ability<'_>> {
        OverflowProgram.ability_by_routine(routine)
    }

    fn has_repl_defs(&self) -> bool {
        true
    }

    fn repl_defs(&self, card: u16, face: u8) -> &[ReplDef] {
        if card == OPT_REPL_CARD && face == 0 {
            &OPT_REPL_DEFS
        } else {
            &[]
        }
    }
}

fn pose_ext(g: &mut n4::Store, d: &mut n4::Derived, x: &mut Scratch) -> Decision {
    let mut log = Quiet;
    let mut rng = Never;
    let mut env = Env::new(&mut rng, &AnnounceReplProgram, x);
    match step::<Full, _, _, _>(g, d, &mut log, &mut env) {
        Ok(Outcome::Decision(dec)) => dec,
        other => panic!("expected a posed decision, got {other:?}"),
    }
}

fn assert_chars_overflow_ext(g: &n4::Store, d: &mut n4::Derived, x: &mut Scratch) {
    assert_eq!(
        gx_view::derive::pull(g, d, &AnnounceReplProgram, x, ViewId::Chars),
        Err(DeriveError::Capacity(ViewId::Chars)),
    );
}

/// Checks the flattened-list prefix law: codes pushed into a `Sink` before the
/// stall are in canonical order and form a prefix of `unstalled`.
fn assert_prefix_before_stall(
    g: &mut n4::Store,
    d: &mut n4::Derived,
    x: &mut Scratch,
    unstalled: &[u32],
    want_prefix: &[u32],
    label: &str,
) {
    let mut log = Quiet;
    let mut rng = Never;
    let mut env = Env::new(&mut rng, &AnnounceReplProgram, x);
    let mut cx = Ctx::<Full, _, _, _>::new(g, d, &mut log, &mut env);
    let top = cx.top().expect("posing frame on stack");
    let mut buf = [0u32; 8];
    let mut sink = Sink::all(&mut buf);
    legal_enumerate(&mut cx, top, DecisionKind::Choose, &mut sink);
    assert_eq!(sink.disorder(), 0, "{label}: disorder before stall");
    let n = sink.count() as usize;
    let pushed = &buf[..n];
    assert_eq!(pushed, want_prefix, "{label}: codes pushed before stall");
    assert!(
        unstalled.starts_with(pushed),
        "{label}: pushed {pushed:?} is not a prefix of unstalled {unstalled:?}",
    );
}

fn apply_index_after_break(
    g: &mut n4::Store,
    d: &mut n4::Derived,
    x: &mut Scratch,
    dec: &Decision,
    index: u16,
    label: &str,
) {
    let mut log = Quiet;
    let mut rng = Never;
    let mut env = Env::new(&mut rng, &AnnounceReplProgram, x);
    let armed = gx_alloc::check::arm();
    let res = apply::<Full, _, _, _>(g, d, &mut log, &mut env, dec.tag, index);
    assert_eq!(armed.disarm(), 0, "{label}: apply must not allocate");
    assert_view_stall(res, env.stalls, label);
}

fn suspend_optional_replace(
    g: &mut n4::Store,
    d: &mut n4::Derived,
    x: &mut Scratch,
    with_shield: bool,
) {
    let _repl = create_on_bf(g, d, OPT_REPL_CARD, 0, false);
    if with_shield {
        g.shields[0] = Shield {
            recipient: 0,
            remaining: 2,
            ..Shield::ZERO
        };
        g.shields_free[0] &= !1;
        EmitDerived::regions(d).bump(facet::SHIELDS);
    }
    let mut log = Quiet;
    let ev = Event::new(K::GainLife, 1).with_seat(0).with_b(1);
    let acted = act::act::<Full, _, _>(
        g,
        d,
        &mut log,
        &mut PullCx::new(&AnnounceReplProgram, x),
        &[ev],
        &[],
        &[],
    )
    .expect("act suspends optional replacement");
    assert!(
        matches!(acted, Acted::Suspended { .. }),
        "expected Replace frame suspension, got {acted:?}",
    );
}

/// #1459 item 31: `announce_list` at `stage::ANNOUNCE` with an X spell whose
/// `x_max` view pull overflows returns a counted stall, not `OutOfRange`.
#[test]
fn announce_x_max_stall_is_counted() {
    let (mut g, mut d, mut x) = base_world();
    let spell = create_in(&mut g, &mut d, X_SPELL_CARD, 0, zone::stack(4));
    {
        let mut log = Quiet;
        let mut rng = Never;
        let mut env = Env::new(&mut rng, &AnnounceReplProgram, &mut *x);
        let mut cx = Ctx::<Full, _, _, _>::new(&mut *g, &mut *d, &mut log, &mut env);
        let body = cast_body(spell.to_u32(), 0);
        cx.push(FrameKind::Cast, stage::ANNOUNCE, &body)
            .expect("push Cast at ANNOUNCE");
    }
    let dec = pose_ext(&mut g, &mut d, &mut x);
    assert_eq!((dec.kind, dec.count), (DecisionKind::Choose, 1));
    let unstalled = [x.legal[0]];
    assert_eq!(unstalled, [code(class::CHOOSE, 0)]);

    let _overflow = create_on_bf(&mut g, &mut d, OVERFLOW_CARD, 0, false);
    assert_chars_overflow_ext(&g, &mut d, &mut x);
    assert_prefix_before_stall(&mut g, &mut d, &mut x, &unstalled, &[], "announce_x_max");

    clear_tag(&mut x.legal_tag);
    apply_index_after_break(&mut g, &mut d, &mut x, &dec, 0, "announce_x_max");
}

/// #1459 item 31: `announce_list` and `modes::several::list` for modal spells
/// whose mode feasibility needs `Chars` return a counted stall, preserving
/// modes already pushed as a prefix of the un-stalled list.
#[test]
fn announce_mode_stall_is_counted() {
    for (card, label) in [
        (MODAL_SPELL_CARD, "announce_mode_one"),
        (MULTI_MODAL_CARD, "announce_mode_several"),
    ] {
        let (mut g, mut d, mut x) = base_world();
        let _body = create_on_bf(&mut g, &mut d, PLAIN_CARD, 0, false);
        let spell = create_in(&mut g, &mut d, card, 0, zone::stack(4));
        {
            let mut log = Quiet;
            let mut rng = Never;
            let mut env = Env::new(&mut rng, &AnnounceReplProgram, &mut *x);
            let mut cx = Ctx::<Full, _, _, _>::new(&mut *g, &mut *d, &mut log, &mut env);
            let body = cast_body(spell.to_u32(), 0);
            cx.push(FrameKind::Cast, stage::ANNOUNCE, &body)
                .expect("push Cast at ANNOUNCE");
        }
        let dec = pose_ext(&mut g, &mut d, &mut x);
        assert_eq!((dec.kind, dec.count), (DecisionKind::Choose, 2), "{label}");
        let unstalled = [x.legal[0], x.legal[1]];
        assert_eq!(
            unstalled,
            [code(class::CHOOSE, 0), code(class::CHOOSE, 1)],
            "{label}",
        );

        let _overflow = create_on_bf(&mut g, &mut d, OVERFLOW_CARD, 0, false);
        assert_chars_overflow_ext(&g, &mut d, &mut x);
        // Mode 0 has no targets and pushes before mode 1 pulls `Chars`.
        assert_prefix_before_stall(
            &mut g,
            &mut d,
            &mut x,
            &unstalled,
            &[code(class::CHOOSE, 0)],
            label,
        );

        clear_tag(&mut x.legal_tag);
        apply_index_after_break(&mut g, &mut d, &mut x, &dec, 1, label);
    }
}

/// #1459 item 31: `replace::enumerate` (`enumerate_plain` and
/// `enumerate_shielded`) with an optional replacement row whose `ReplIndex` /
/// `Chars` pull overflows returns a counted stall rather than a truncated list
/// of plain apply codes.
#[test]
fn replace_listing_stall_is_counted() {
    // Plain path (no shield): apply code is pushed first, then `refresh_only`
    // stalls before the decline code.
    {
        let (mut g, mut d, mut x) = base_world();
        suspend_optional_replace(&mut g, &mut d, &mut x, false);
        let dec = pose_ext(&mut g, &mut d, &mut x);
        assert_eq!((dec.kind, dec.count), (DecisionKind::Choose, 2));
        let unstalled = [x.legal[0], x.legal[1]];
        assert_eq!(
            unstalled,
            [
                code(class::CHOOSE, 0),
                code(class::CHOOSE, u32::from(DECLINE)),
            ],
        );

        let _overflow = create_on_bf(&mut g, &mut d, OVERFLOW_CARD, 0, false);
        assert_chars_overflow_ext(&g, &mut d, &mut x);
        assert_prefix_before_stall(
            &mut g,
            &mut d,
            &mut x,
            &unstalled,
            &[code(class::CHOOSE, 0)],
            "replace_plain",
        );

        clear_tag(&mut x.legal_tag);
        apply_index_after_break(&mut g, &mut d, &mut x, &dec, 1, "replace_plain");
    }

    // Shielded path (`any_shield`): must stall immediately rather than falling
    // back to `push_all_apply`.
    {
        let (mut g, mut d, mut x) = base_world();
        suspend_optional_replace(&mut g, &mut d, &mut x, true);
        let dec = pose_ext(&mut g, &mut d, &mut x);
        assert_eq!((dec.kind, dec.count), (DecisionKind::Choose, 2));
        let unstalled = [x.legal[0], x.legal[1]];
        assert_eq!(
            unstalled,
            [
                code(class::CHOOSE, 0),
                code(class::CHOOSE, u32::from(DECLINE)),
            ],
        );

        let _overflow = create_on_bf(&mut g, &mut d, OVERFLOW_CARD, 0, false);
        assert_chars_overflow_ext(&g, &mut d, &mut x);
        assert_prefix_before_stall(
            &mut g,
            &mut d,
            &mut x,
            &unstalled,
            &[],
            "replace_shielded_apply",
        );

        clear_tag(&mut x.legal_tag);
        apply_index_after_break(&mut g, &mut d, &mut x, &dec, 1, "replace_shielded_apply");
    }

    // Unposed shielded `Replace` frame: `step` itself must stall rather than
    // posing a 1-option list of plain apply codes.
    {
        let (mut g, mut d, mut x) = base_world();
        suspend_optional_replace(&mut g, &mut d, &mut x, true);
        let _overflow = create_on_bf(&mut g, &mut d, OVERFLOW_CARD, 0, false);
        assert_chars_overflow_ext(&g, &mut d, &mut x);

        let mut log = Quiet;
        let mut rng = Never;
        let mut env = Env::new(&mut rng, &AnnounceReplProgram, &mut *x);
        let armed = gx_alloc::check::arm();
        let res = step::<Full, _, _, _>(&mut *g, &mut *d, &mut log, &mut env);
        assert_eq!(armed.disarm(), 0, "replace_shielded_step must not allocate");
        assert_view_stall(res, env.stalls, "replace_shielded_step");
    }
}
