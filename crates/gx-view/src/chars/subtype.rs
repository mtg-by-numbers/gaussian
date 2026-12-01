//! Subtypes of a `chars` entry (CR 205.3, 613.1d) and the filter
//! candidate built from an entry (02 "Subtypes in faces and filters").
//!
//! A face's subtype ids are the program's own cells
//! ([`Program::subtypes`]), read through the entry's copy value, so layer 1
//! carries them with the rest of the copiable values (CR 707.2) and a
//! face-down profile has none (708.2). The entry's own cells hold a set only
//! once a layer-4 part has changed it, marked by [`ch_flag::SUBTYPES`].
//!
//! Cost: a refresh writes nothing here unless a layer-4 subtype part
//! applies to the slot (then one program lookup and at most four compares
//! per id); a game with no such effect never reaches this module from the
//! walk. A filter test fills the candidate's cells only when the filter has
//! a subtype atom: one program lookup per candidate tested.

use super::{ChEntry, ID, ch_flag};
use crate::ce::part::{Op, Part, Program, copy_val};
use crate::derive::DeriveError;
use gx_prog::filter::{self as pf, ALL_CREATURE_TYPES, Candidate, SUBTYPE_CELLS, Subtypes};
use gx_prog::subtype_kinds::ty;

const NONE: Subtypes = [0; SUBTYPE_CELLS];

/// The subtype ids of entry `e`: its own cells after a layer-4 change,
/// else its face's through the copy value.
pub fn of(prog: &dyn Program, e: &ChEntry) -> Subtypes {
    if e.flags & ch_flag::SUBTYPES != 0 {
        return e.subtypes;
    }
    let face = copy_val::face(e.copy);
    if face & copy_val::PROFILE != 0 {
        return NONE;
    }
    prog.subtypes(copy_val::card(e.copy), face)
}

/// Whether subtype id `id` is a creature type (CR 205.3m): a list names
/// it for creatures or kindred.
pub fn creature_type(prog: &dyn Program, id: u16) -> bool {
    prog.subtype_types(id) & (ty::CREATURE | ty::KINDRED) != 0
}

/// Whether `op` is a layer-4 subtype op, which reads the program.
pub(super) fn is_op(op: Op) -> bool {
    matches!(
        op,
        Op::AddSubtypes | Op::RemoveSubtypes | Op::SetSubtypes | Op::SetCreatureSubtypes
    )
}

/// The ids packed in a part's `arg`, 16 bits each.
fn ids(arg: u64) -> [u16; 4] {
    [
        arg as u16,
        (arg >> 16) as u16,
        (arg >> 32) as u16,
        (arg >> 48) as u16,
    ]
}

/// Applies a layer-4 subtype part to `x` (CR 613.1d). More ids than the
/// cells hold is a capacity stall (the spill pool is not built; 02 "Limits").
pub(super) fn apply(prog: &dyn Program, x: &mut ChEntry, p: &Part) -> Result<(), DeriveError> {
    let mut cur = match p.op {
        Op::SetSubtypes => NONE,
        // CR 205.3m: only the creature types go.
        Op::SetCreatureSubtypes => {
            let mut c = of(prog, x);
            for id in c.iter_mut().filter(|id| creature_type(prog, **id)) {
                *id = 0;
            }
            c
        }
        _ => of(prog, x),
    };
    // Every creature type is a flag, not cells (CR 205.3m, 702.73a): a set
    // replaces it, a remove ends it only when it removes every one.
    let all = p.arg == ALL_CREATURE_TYPES;
    let ids = if all { [0; 4] } else { ids(p.arg) };
    match p.op {
        Op::AddSubtypes if all => x.flags |= ch_flag::ALL_CREATURE_TYPES,
        Op::AddSubtypes => {}
        Op::RemoveSubtypes if all => x.flags &= !ch_flag::ALL_CREATURE_TYPES,
        Op::RemoveSubtypes => {}
        _ => {
            x.flags &= !ch_flag::ALL_CREATURE_TYPES;
            if all {
                x.flags |= ch_flag::ALL_CREATURE_TYPES;
            }
        }
    }
    if p.op == Op::RemoveSubtypes {
        for c in cur.iter_mut() {
            if *c != 0 && ids.contains(c) {
                *c = 0;
            }
        }
    } else {
        for id in ids.into_iter().filter(|&i| i != 0) {
            if cur.contains(&id) {
                continue;
            }
            let free = cur.iter_mut().find(|c| **c == 0);
            *free.ok_or(DeriveError::Capacity(ID))? = id;
        }
    }
    x.subtypes = cur;
    x.flags |= ch_flag::SUBTYPES;
    Ok(())
}

/// The filter candidate of entry `e`, the object `obj` (an `ObjRef` as
/// u32): its subtype cells are filled only when `f` tests a subtype.
pub fn candidate(prog: &dyn Program, e: &ChEntry, obj: u32, f: &pf::Filter) -> Candidate {
    Candidate {
        sig: u128::from_le_bytes(e.signature),
        power: e.power,
        toughness: e.toughness,
        mana_value: e.mana_value,
        subtypes: if f.reads_subtypes() {
            with_all(prog, e, f)
        } else {
            NONE
        },
        obj,
    }
}

/// After a layer-4 part set the card types to `types` (CR 205.1b, 205.3d):
/// the subtypes that fit none of them go, and so does "every creature
/// type" once the object is no creature or kindred. A subtype no list names
/// stays.
pub(super) fn retain_fitting(prog: &dyn Program, x: &mut ChEntry, types: u16) {
    if types & (ty::CREATURE | ty::KINDRED) == 0 {
        x.flags &= !ch_flag::ALL_CREATURE_TYPES;
    }
    let mut cur = of(prog, x);
    let mut gone = false;
    for c in cur.iter_mut().filter(|c| **c != 0) {
        let kind = prog.subtype_types(*c);
        if kind != 0 && kind & types == 0 {
            *c = 0;
            gone = true;
        }
    }
    if gone {
        x.subtypes = cur;
        x.flags |= ch_flag::SUBTYPES;
    }
}

/// Whether entry `e` has subtype `id` (CR 205.3): in its cells, or any
/// creature type when it has every one (CR 205.3m, 702.73a). Every reader
/// of a subtype answers through this or [`cells_for`], never the bare cells.
pub fn has_subtype(prog: &dyn Program, e: &ChEntry, id: u16) -> bool {
    id != 0
        && (of(prog, e).contains(&id)
            || (e.flags & ch_flag::ALL_CREATURE_TYPES != 0 && creature_type(prog, id)))
}

/// The cells of `e` for filter `f` (what [`candidate`] holds). With every
/// creature type (CR 205.3m), the creature types the filter names fill the
/// cells: the ones the object has by name are implied, so their cells make
/// room.
pub fn cells_for(prog: &dyn Program, e: &ChEntry, f: &pf::Filter) -> Subtypes {
    with_all(prog, e, f)
}

fn with_all(prog: &dyn Program, e: &ChEntry, f: &pf::Filter) -> Subtypes {
    let mut cells = of(prog, e);
    if e.flags & ch_flag::ALL_CREATURE_TYPES == 0 {
        return cells;
    }
    for c in cells.iter_mut().filter(|c| creature_type(prog, **c)) {
        *c = 0;
    }
    let named = f
        .atoms
        .iter()
        .take(usize::from(f.atoms_n))
        .filter(|a| a.kind == pf::atom::SUBTYPE && a.value > 0)
        .map(|a| a.value as u16)
        .filter(|&id| creature_type(prog, id));
    for id in named {
        if let Some(c) = cells.iter_mut().find(|c| **c == 0) {
            *c = id;
        }
    }
    cells
}
