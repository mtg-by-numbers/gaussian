//! `gx-compile::layout::riders`: the mana riders a face adds (CR 106.6, 603.7a).
//!
//! A rider's class (`Subtypes::rider_class`) names a row of the program's table; its
//! trigger is a granted row of the face (`effects::table_with`). [`finish`] records the
//! row, its test and the trigger's index, for `gx-bench` to make the routine id.

use super::Row;
use crate::filter::{Refusal, Subtypes};
use gx_ir::mana::SpentOn;
use gx_prog::mana_rider as table;

/// One rider of a face.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rider {
    /// Its row of `Program::mana_riders`.
    pub row: u8,
    /// `gx_prog::mana_rider::Row::test`.
    pub test: u8,
    /// `gx_prog::mana_rider::Row::arg`.
    pub arg: u16,
    /// The trigger's index among the face's triggers, the printed ones first.
    pub trigger: u8,
}

/// The face's riders, once its granted triggers are rebased (`granted::finish`).
pub(super) fn finish(st: &Subtypes, row: &mut Row) -> Result<(), Refusal> {
    for (w, k) in st.rider_take() {
        let SpentOn::CreatureSubtype(name) = &w.spells;
        let trigger = row.own_triggers.checked_add(k);
        row.riders.push(Rider {
            row: st.rider_class(&w)? & table::ROW_MASK,
            test: table::CREATURE_SUBTYPE,
            arg: st.id(name)?,
            trigger: trigger.ok_or_else(|| "engine:granted triggers".to_owned())?,
        });
    }
    Ok(())
}
