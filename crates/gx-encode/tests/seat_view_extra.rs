//! Tests for the extended read-only `SeatView` API (`view/extra.rs`):
//! - [`SeatView::object_extra`] (supertypes, subtypes, `ch_flags`,
//!   `all_creature_types`, `stack_kind` / `stack_source` / `stack_ability` /
//!   `cast_x`, and redaction of `face`, `status_full`, `facts_word`, chars);
//! - [`SeatView::spill_counters`] (spill chain emission and cycle guard);
//! - [`SeatView::revealed_hand_objects`] and [`SeatView::known_library_objects`]
//!   (hidden cards never yielded, known cards yielded with `at = u16::MAX` and
//!   top-first library positions);
//! - [`SeatView::turn_history`] (relative seat mapping across all seats);
//! - [`SeatView::posing_context`] (Cast, Activate, Resolve, Choose -> parent
//!   Resolve/Cast/CombatDamage/nested Choose, CombatDamage, TriggerOrder, and
//!   no-panic across every `FrameKind` and corrupt/out-of-range offsets);
//! - `PosingContext::{min, max, role}`, one fixture per pick role (#6263);
//! - zero-alloc verification under `gx_alloc::check::arm()`.

gx_alloc::install!();

use gx_core::control::{DecisionKind, FrameKind, Topic};
use gx_encode::view::Pending;
use gx_state::event::emit::frame;
use gx_state::event::{EmitStore, Event, emit};
use gx_state::journal::NoJournal;
use gx_state::store::n4;
use gx_state::zone::{Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Filter, Op, Part, Program, Static, layer};
use gx_view::sba_cand::ty;

#[path = "seat_view_extra/object_and_zones.rs"]
mod object_and_zones;
#[path = "seat_view_extra/pick_role.rs"]
mod pick_role;
#[path = "seat_view_extra/posing_and_alloc.rs"]
mod posing_and_alloc;
#[path = "seat_view_extra/replace_source.rs"]
mod replace_source;

pub(crate) type St = n4::Store;
pub(crate) type Dv = n4::Derived;
pub(crate) const N: usize = n4::N;

pub(crate) const LEGEND_CREATURE: u16 = 10;
pub(crate) const SUBTYPE_LORD: u16 = 11;
pub(crate) const EXILED_CARD: u16 = 12;
pub(crate) const SUB_GOBLIN: u16 = 41;
pub(crate) const SUB_WARRIOR: u16 = 42;
pub(crate) const SUB_SHAMAN: u16 = 43;

const LORD_STATICS: [Static; 3] = [
    Static {
        routine: 300,
        parts: 1,
        zones: 0,
    },
    Static {
        routine: 301,
        parts: 1,
        zones: 0,
    },
    Static {
        routine: 302,
        parts: 1,
        zones: 0,
    },
];

pub(crate) struct TestProg;

impl Program for TestProg {
    fn face(&self, card: u16, _: u8) -> Face {
        match card {
            LEGEND_CREATURE => Face {
                types: ty::CREATURE,
                supertypes: ty::LEGENDARY,
                power: 3,
                toughness: 3,
                name: u32::from(card),
                mana_value: 3,
                ..Face::default()
            },
            SUBTYPE_LORD => Face {
                types: ty::ENCHANTMENT,
                name: u32::from(card),
                mana_value: 2,
                ..Face::default()
            },
            EXILED_CARD => Face {
                types: ty::CREATURE,
                supertypes: ty::LEGENDARY | ty::WORLD,
                power: 5,
                toughness: 5,
                name: u32::from(card),
                mana_value: 5,
                ..Face::default()
            },
            _ => Face {
                types: ty::CREATURE,
                power: 2,
                toughness: 2,
                name: u32::from(card),
                mana_value: 2,
                ..Face::default()
            },
        }
    }

    fn subtypes(&self, card: u16, _: u8) -> gx_prog::filter::Subtypes {
        match card {
            LEGEND_CREATURE => [SUB_GOBLIN, 0, 0, 0, 0, 0],
            EXILED_CARD => [SUB_WARRIOR, 0, 0, 0, 0, 0],
            _ => [0; gx_prog::filter::SUBTYPE_CELLS],
        }
    }

    fn subtype_types(&self, id: u16) -> u16 {
        match id {
            SUB_GOBLIN | SUB_WARRIOR | SUB_SHAMAN => ty::CREATURE,
            _ => 0,
        }
    }

    fn statics(&self, card: u16, _: u8) -> &[Static] {
        match card {
            SUBTYPE_LORD => &LORD_STATICS,
            _ => &[],
        }
    }

    fn part(&self, routine: u16, i: u8) -> Option<Part> {
        let creatures = Filter {
            types_any: ty::CREATURE,
            ..Filter::default()
        };
        let pack = |a: u16, b: u16| u64::from(a) | (u64::from(b) << 16);
        Some(match (routine, i) {
            // Layer 4: add Warrior + Shaman subtypes to all creatures.
            (300, 0) => Part {
                ext: 0,
                layer: layer::L4,
                op: Op::AddSubtypes,
                arg: pack(SUB_WARRIOR, SUB_SHAMAN),
                p: 0,
                t: 0,
                from_regs: false,
                cda: false,
                filter: creatures,
            },
            // Layer 4: grant all creature types (changeling).
            (301, 0) => Part {
                ext: 0,
                layer: layer::L4,
                op: Op::AddSubtypes,
                arg: gx_prog::filter::ALL_CREATURE_TYPES,
                p: 0,
                t: 0,
                from_regs: false,
                cda: false,
                filter: creatures,
            },
            // Layer 6: rules effect "can't attack" (sets `ch_flag::CANT_ATTACK`).
            (302, 0) => Part {
                ext: 0,
                layer: layer::L6,
                op: Op::Rule,
                arg: 1, // bit 0 -> `CANT_ATTACK` (`1 << RULE_SHIFT`)
                p: 0,
                t: 0,
                from_regs: false,
                cda: false,
                filter: creatures,
            },
            _ => return None,
        })
    }
}

pub(crate) fn em(g: &mut St, d: &mut Dv, ev: Event) {
    emit::<NoJournal, (), St>(g, d, &mut (), &ev, &[]).expect("emit");
}

pub(crate) fn create(g: &mut St, d: &mut Dv, slot: u32, z: u8, owner: u8, card: u16) {
    let ev = Event::zone_move(0, slot, pack_dest(z, Pos::Bottom), Cause::Create)
        .with_b(u32::from(card) | u32::from(owner) << 24);
    em(g, d, ev);
}

/// Writes a frame header + body into `g.frames` at `at` and updates `control`.
pub(crate) fn write_frame(
    g: &mut St,
    at: u16,
    kind: FrameKind,
    size: usize,
    pc: u16,
    below: u16,
    body: &[u8],
) {
    let r = g.regions();
    let a = usize::from(at);
    let f = &mut r.frames[a..a + size];
    f.fill(0);
    f[frame::KIND] = kind as u8;
    f[frame::SIZE..frame::SIZE + 2].copy_from_slice(&(size as u16).to_le_bytes());
    f[frame::PC..frame::PC + 2].copy_from_slice(&pc.to_le_bytes());
    f[frame::BELOW..frame::BELOW + 2].copy_from_slice(&below.to_le_bytes());
    f[frame::HEADER..frame::HEADER + body.len()].copy_from_slice(body);
    r.control.top = at;
    r.control.used = (a + size) as u16;
    r.control.depth = r.control.depth.saturating_add(1);
}

pub(crate) fn pending(frame_at: u16, topic: Topic) -> Pending<'static> {
    Pending {
        kind: DecisionKind::Choose,
        topic,
        answerer: 0,
        frame: frame_at,
        codes: &[],
        names: &[],
        name_count: 0,
        facts: None,
        wanted: None,
    }
}
