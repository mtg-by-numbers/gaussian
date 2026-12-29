//! `gx-compile::layout::riders`: the mana riders a face adds (CR 106.6, 603.7a).
//!
//! A rider's class (`Subtypes::rider_class`) names a row of the program's table; its
//! trigger is a granted row of the face (`effects::table_with`). [`finish`] records the
//! row, its test and the trigger's index, for `gx-bench` to make the routine id.

use super::Row;
use crate::filter::{Refusal, RiderKey, Subtypes};
use gx_ir::continuous::Duration;
use gx_ir::mana::{RiderUntil, SpentOn};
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
    /// `gx_prog::mana_rider::Row::grant`: haste for a haste row, else none.
    pub grant: u8,
    /// The trigger's index among the face's triggers, the printed ones first; a
    /// haste row has none.
    pub trigger: Option<u8>,
}

/// The face's riders, once its granted triggers are rebased (`granted::finish`).
pub(super) fn finish(st: &Subtypes, row: &mut Row) -> Result<(), Refusal> {
    for (key, k) in st.rider_take() {
        let (test, name, grant) = match &key {
            RiderKey::Trigger(SpentOn::CreatureSubtype(name), _) => {
                (table::CREATURE_SUBTYPE, Some(name), table::NO_GRANT)
            }
            RiderKey::Trigger(SpentOn::SharesCommanderType, _) => {
                (table::SHARES_COMMANDER_TYPE, None, table::NO_GRANT)
            }
            RiderKey::Trigger(SpentOn::ManaValueAtLeast(_), _) => {
                (table::MANA_VALUE_AT_LEAST, None, table::NO_GRANT)
            }
            RiderKey::Persist(_) => (table::PERSISTS, None, table::NO_GRANT),
            RiderKey::Haste(sub, until) => {
                let grant = match until {
                    RiderUntil::EndOfTurn => table::HASTE_EOT,
                    RiderUntil::Indefinite => table::HASTE_INDEF,
                };
                let test = if sub.is_some() {
                    table::CREATURE_SUBTYPE
                } else {
                    table::ANY_CREATURE
                };
                (test, sub.as_ref(), grant)
            }
        };
        let trigger = match k {
            Some(k) => Some(
                row.own_triggers
                    .checked_add(k)
                    .ok_or_else(|| "engine:granted triggers".to_owned())?,
            ),
            None => None,
        };
        row.riders.push(Rider {
            row: st.rider_class(&key)? & table::ROW_MASK,
            test,
            arg: match (&key, name) {
                (RiderKey::Trigger(SpentOn::ManaValueAtLeast(n), _), _) => u16::from(*n),
                (RiderKey::Persist(Duration::EndOfCombat), _) => 2,
                (RiderKey::Persist(_), _) => 1,
                (_, name) => name.map_or(Ok(0), |n| st.id(n))?,
            },
            grant,
            trigger,
        });
    }
    Ok(())
}

/// A face with mana of the type its source chose must choose a creature type as it enters
/// (CR 614.12, 607.2d): else the mana is never made, so the face is refused.
pub(super) fn chosen_type(row: &Row) -> Result<(), Refusal> {
    use gx_prog::op::d02_ir_program_filters::Op;
    use gx_prog::op::{Arg, Instr, Opcode};
    // An `ADD_MANA` whose constant, past the `adds` pairs, is such a word.
    let typed = |ops: &[Op], adds: usize, words: &[u32]| {
        ops.iter().any(|&op| {
            let ins = Instr::decode(op).ok().filter(|i| i.op == Opcode::AddMana);
            matches!(ins.as_ref().and_then(|i| i.args.get(1)), Some(Arg::Const(k))
                if usize::from(*k).checked_sub(adds).and_then(|i| words.get(i))
                    .is_some_and(|&w| crate::routine::mana::of_chosen_type(w)))
        })
    };
    let any = typed(&row.ops, row.adds.len(), &row.words)
        || row
            .abilities
            .iter()
            .any(|a| typed(&a.ops, a.adds.len(), &a.words))
        || row
            .triggers
            .iter()
            .any(|t| typed(&t.ops, t.adds.len(), &t.words));
    use gx_ir::enter::Choose::{CreatureType, TypeAmong};
    if any && !matches!(row.enter.choose, Some(CreatureType | TypeAmong(_))) {
        return Err("compile:mana chosen type without an entry choice".into());
    }
    Ok(())
}
