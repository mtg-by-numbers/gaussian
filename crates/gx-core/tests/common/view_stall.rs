//! The view-pool capacity stall harness: a two-seat `n4::Store` whose
//! battlefield permanent carries a layer-4 `AddSubtypes` static that
//! overflows `ChEntry`'s subtype cells, so any stale `pull(ViewId::Chars)`
//! fails with `DeriveError::Capacity(ViewId::Chars)`
//! (`docs/hld/04-control-stack.md` "Failure modes"; D5, D6).
//!
//! A test creates the overflow permanent, asserts the stale pull fails
//! ([`assert_chars_overflow`]), then runs one `step` armed with zero
//! allocations and asserts a counted stall ([`assert_view_stall`]: an
//! `Err(StepError::Stall(_))` with `env.stalls == 1`).

use gx_compile::layout::types::CREATURE;
use gx_core::control::{Outcome, StepError, is_stall};
use gx_core::exec::zone_code;
use gx_prog::filter::{Filter, SUBTYPE_CELLS, Subtypes};
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Ability, Leg, On, Spell, Target, Timing, Trigger, leg, seat, this};
use gx_state::event::{Event, Purpose, SourceFlag, emit};
use gx_state::journal::{Capacity, CapacityExceeded, Full, FullLog, FullLogError, FullMark};
use gx_state::rng::{ChanceError, ChanceSource};
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::{Face, Filter as CeFilter, Op as CeOp, Part, Program, Static, layer};
use gx_view::derive::{DeriveError, ViewId};

pub const OVERFLOW_CARD: u16 = 1;
pub const PLAIN_CARD: u16 = 2;
pub const SICK_TAP_CARD: u16 = 3;
/// A spell card with one target (601.2c).
pub const TARGET_SPELL_CARD: u16 = 4;
/// A permanent with one targeted activated ability (602.2b).
pub const TARGET_ABILITY_CARD: u16 = 5;
/// A permanent whose activated ability sacrifices one permanent (602.2b).
pub const SAC_ABILITY_CARD: u16 = 6;
/// A legendary creature: two of them open a 704.5j legend choice.
pub const LEGEND_CARD: u16 = 7;
/// A legendary sorcery castable for `{0}` (CR 205.4e).
pub const LEGEND_SORCERY_CARD: u16 = 8;

pub const TAP_ROUTINE: u16 = 41;
pub const TARGET_SPELL_ROUTINE: u16 = 42;
pub const TARGET_ABILITY_ROUTINE: u16 = 43;
pub const SAC_ROUTINE: u16 = 44;
/// A triggered ability with one target (CR 603.3d, 601.2c).
pub const TRIGGER_ROUTINE: u16 = 45;
/// The legendary sorcery's effect routine.
pub const LEGEND_ROUTINE: u16 = 46;

pub const RET_OPS: [Op; 1] = [Op::ZERO];

const OVERFLOW_STATICS: [Static; 1] = [Static {
    routine: 1,
    parts: 2,
    zones: 0,
}];

/// The battlefield body each target may name.
const A_CREATURE: [Target; 1] = [Target::plain(1 << zone_code::BATTLEFIELD, 0, false)];

/// "Sacrifice a permanent" (CR 118.3, 701.21a).
const SAC_LEGS: [Leg; 1] = [Leg {
    kind: leg::SACRIFICE,
    n: 1,
    filter: Filter::ANY,
}];

fn tap_ability() -> Ability<'static> {
    Ability {
        any_player: false,
        cost: [0; 8],
        tap: true,
        mana: true,
        effect: Spell {
            timing: Timing::Instant,
            ops: &RET_OPS,
            routine: TAP_ROUTINE,
            ..Spell::EMPTY
        },
        costs: &[],
        identity: 0,
        zone: 0,
    }
}

/// An instant activated ability with one target (602.2b, 601.2c).
fn target_ability() -> Ability<'static> {
    Ability {
        any_player: false,
        cost: [0; 8],
        tap: false,
        mana: false,
        effect: Spell {
            timing: Timing::Instant,
            targets: &A_CREATURE,
            ops: &RET_OPS,
            routine: TARGET_ABILITY_ROUTINE,
            ..Spell::EMPTY
        },
        costs: &[],
        identity: 0,
        zone: 0,
    }
}

/// A mana ability paying "sacrifice a permanent" (605.3a, 118.3).
fn sac_ability() -> Ability<'static> {
    Ability {
        any_player: false,
        cost: [0; 8],
        tap: false,
        mana: true,
        effect: Spell {
            timing: Timing::Instant,
            ops: &RET_OPS,
            routine: SAC_ROUTINE,
            ..Spell::EMPTY
        },
        costs: &SAC_LEGS,
        identity: 0,
        zone: 0,
    }
}

/// A legendary sorcery with no target (601.2e reads its slot).
fn legend_sorcery() -> Spell<'static> {
    Spell {
        cost: [0; 8],
        timing: Timing::Sorcery,
        ops: &RET_OPS,
        routine: LEGEND_ROUTINE,
        ..Spell::EMPTY
    }
}

/// A triggered ability with one target (CR 603.3d).
fn trigger_one_target() -> Trigger<'static> {
    Trigger {
        on: On::Enter,
        seat: seat::ANY,
        this: this::ANY,
        filter: Filter::ANY,
        effect: Spell {
            targets: &A_CREATURE,
            ops: &RET_OPS,
            routine: TRIGGER_ROUTINE,
            ..Spell::EMPTY
        },
    }
}

/// An instant with one target (601.2c).
fn target_spell() -> Spell<'static> {
    Spell {
        timing: Timing::Instant,
        targets: &A_CREATURE,
        ops: &RET_OPS,
        routine: TARGET_SPELL_ROUTINE,
        ..Spell::EMPTY
    }
}

/// Program whose `OVERFLOW_CARD` fills all subtype cells on its base face and
/// carries a layer-4 `AddSubtypes` static adding one more subtype, provoking
/// `DeriveError::Capacity(ViewId::Chars)` on any stale `chars` pull.
pub struct OverflowProgram;

impl Program for OverflowProgram {
    fn face(&self, card: u16, _: u8) -> Face {
        let (types, supertypes) = match card {
            LEGEND_CARD => (CREATURE, gx_view::sba_cand::ty::LEGENDARY),
            LEGEND_SORCERY_CARD => (
                gx_compile::layout::types::SORCERY,
                gx_view::sba_cand::ty::LEGENDARY,
            ),
            _ => (CREATURE, 0),
        };
        let permanent = types & CREATURE != 0;
        Face {
            types,
            supertypes,
            power: if permanent { 2 } else { 0 },
            toughness: if permanent { 2 } else { 0 },
            name: u32::from(card),
            ..Face::default()
        }
    }

    fn subtypes(&self, card: u16, _: u8) -> Subtypes {
        if card == OVERFLOW_CARD {
            core::array::from_fn(|i| (i + 1) as u16)
        } else {
            [0; SUBTYPE_CELLS]
        }
    }

    fn statics(&self, card: u16, _: u8) -> &[Static] {
        if card == OVERFLOW_CARD {
            &OVERFLOW_STATICS
        } else {
            &[]
        }
    }

    fn part(&self, routine: u16, part: u8) -> Option<Part> {
        if routine == 1 && part < 2 {
            Some(Part {
                ext: 0,
                layer: layer::L4,
                op: CeOp::AddSubtypes,
                arg: if part == 0 {
                    5 | 6 << 16 | 7 << 32 | 8 << 48
                } else {
                    9
                },
                p: 0,
                t: 0,
                from_regs: false,
                cda: false,
                filter: CeFilter::SELF,
            })
        } else {
            None
        }
    }

    fn spell(&self, card: u16, face: u8) -> Option<Spell<'_>> {
        if face != 0 {
            return None;
        }
        match card {
            TARGET_SPELL_CARD => Some(target_spell()),
            LEGEND_SORCERY_CARD => Some(legend_sorcery()),
            _ => None,
        }
    }

    fn trigger_by_routine(&self, routine: u16) -> Option<Trigger<'_>> {
        (routine == TRIGGER_ROUTINE).then(trigger_one_target)
    }

    fn ability(&self, card: u16, face: u8, i: u8) -> Option<Ability<'_>> {
        if face != 0 {
            return None;
        }
        match (card, i) {
            (SICK_TAP_CARD, 0) => Some(tap_ability()),
            (TARGET_ABILITY_CARD, 0) => Some(target_ability()),
            (SAC_ABILITY_CARD, 0) => Some(sac_ability()),
            _ => None,
        }
    }

    fn ability_by_routine(&self, routine: u16) -> Option<Ability<'_>> {
        match routine {
            TAP_ROUTINE => Some(tap_ability()),
            TARGET_ABILITY_ROUTINE => Some(target_ability()),
            SAC_ROUTINE => Some(sac_ability()),
            _ => None,
        }
    }
}

/// A log that records nothing, for a step that must not need undo.
pub struct Quiet;

impl FullLog for Quiet {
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

/// A chance source that never answers: these tests take no random choice.
pub struct Never;

impl ChanceSource for Never {
    const FLAG: SourceFlag = SourceFlag::Tape;
    fn chance(&mut self, _: Purpose, _: u32) -> Result<u32, ChanceError> {
        Err(ChanceError::BadResult { draw: 0 })
    }
    fn shuffle(&mut self, _: &mut [u16]) -> Result<(), ChanceError> {
        Err(ChanceError::BadResult { draw: 0 })
    }
}

pub fn create_on_bf(
    g: &mut n4::Store,
    d: &mut n4::Derived,
    card: u16,
    seat: u8,
    sick: bool,
) -> ObjRef {
    let o = create_in(g, d, card, seat, zone::battlefield(4));
    let s = &mut g.slots[o.slot as usize];
    if sick {
        s.status |= status::SICK;
    } else {
        s.status &= !status::SICK;
    }
    o
}

/// Creates `card` in zone `z` for `seat`, controller set, no sickness flag.
pub fn create_in(g: &mut n4::Store, d: &mut n4::Derived, card: u16, seat: u8, z: u8) -> ObjRef {
    let slot = (0..g.slots.len())
        .find(|&i| zone::bit(&g.free, i))
        .expect("a free slot") as u32;
    let to = pack_dest(z, Pos::Top);
    let ev = Event::zone_move(1, slot, to, Cause::Create)
        .with_b(u32::from(card) | (u32::from(seat) << 24));
    let mut log = Quiet;
    let o = emit::<Full, _, _>(g, d, &mut log, &ev, &[]).expect("create emits");
    g.slots[o.slot as usize].set_controller(seat);
    o
}

pub fn base_world() -> (Box<n4::Store>, Box<n4::Derived>, Box<Scratch>) {
    let mut g = Box::new(n4::Store::EMPTY);
    let d = Box::new(n4::Derived::ZERO);
    let x = Box::new(Scratch::ZERO);
    g.header.seat_fields[0] = 2;
    g.turn_plan.active = 0;
    (g, d, x)
}

/// The first free slot of `g`, for a stack object's slot: a slot naming no
/// permanent is never a candidate and never the `me` of a scan.
pub fn free_slot(g: &n4::Store) -> u16 {
    (0..g.slots.len())
        .find(|&i| zone::bit(&g.free, i))
        .expect("a free slot") as u16
}

pub fn assert_chars_overflow(g: &n4::Store, d: &mut n4::Derived, x: &mut Scratch) {
    assert_eq!(
        gx_view::derive::pull(g, d, &OverflowProgram, x, ViewId::Chars),
        Err(DeriveError::Capacity(ViewId::Chars)),
    );
}

/// D5: the step returned a counted `Capacity::View` stall.
pub fn assert_view_stall(res: Result<Outcome, StepError>, stalls: u32, label: &str) {
    let err = match res {
        Err(e) => e,
        Ok(out) => panic!("{label}: expected StepError::Stall, got Ok({out:?}) (stalls={stalls})"),
    };
    assert!(
        is_stall(&err),
        "{label}: expected counted stall, got {err:?}"
    );
    assert!(
        matches!(
            err,
            StepError::Stall(CapacityExceeded {
                what: Capacity::View,
                ..
            })
        ),
        "{label}: expected Capacity::View stall, got {err:?}"
    );
    assert_eq!(stalls, 1, "{label}: env.stalls must count the view stall");
}
