//! `gx-compile::layout::riders`: the mana riders a face adds (CR 106.6, 603.7a).
//!
//! A rider's class (`Subtypes::rider_class`) names a row of the program's table; its
//! trigger is a granted row of the face (`effects::table_with`). [`finish`] records the
//! row, its spells and the trigger's index, for `gx-bench` to make the routine id.

use super::Row;
use crate::filter::{Refusal, RiderKey, Subtypes};
use gx_ir::mana::{Gives, RiderUntil, SpentOn};
use gx_prog::mana_rider::{ROW_MASK, gives};

/// One rider of a face.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rider {
    /// Its row of `Program::mana_riders`.
    pub row: u8,
    /// `gx_prog::mana_rider::Row::spells`.
    pub spells: Option<gx_prog::filter::Filter>,
    /// `gx_prog::mana_rider::Row::gives`.
    pub gives: u8,
    /// The trigger's index among the face's triggers, the printed ones first; a
    /// row that gives the spell something has none.
    pub trigger: Option<u8>,
}

/// The face's riders, once its granted triggers are rebased (`granted::finish`).
pub(super) fn finish(st: &Subtypes, row: &mut Row) -> Result<(), Refusal> {
    for (key, k) in st.rider_take() {
        let RiderKey::Mark(mark) = &key else { continue };
        let spells = match &mark.spells {
            SpentOn::Passes(f) => Some(crate::routine::mana::spells(f, st)?),
            SpentOn::SharesCommanderType => None,
        };
        let gives = match &mark.gives {
            Gives::Trigger(_) => gives::NONE,
            Gives::Haste(RiderUntil::EndOfTurn) => gives::HASTE_EOT,
            Gives::Haste(RiderUntil::Indefinite) => gives::HASTE_INDEF,
            Gives::Counter => gives::COUNTER,
            Gives::CounterPerCommandCast => gives::COUNTER_PER_CAST,
            Gives::CantBeCountered => gives::CANT_BE_COUNTERED,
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
            row: st.rider_class(&key)? & ROW_MASK,
            spells,
            gives,
            trigger,
        });
    }
    Ok(())
}

/// A face with mana of the type its source chose must choose a creature type as it enters
/// (CR 614.12, 607.2d): else the mana is never made, so the face is refused. So is one that reads a number its
/// source chose or paid as it entered, when it does neither.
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
    let code = crate::routine::choose_type::kept_code(gx_prog::chosen::kind::NUMBER);
    let numbered = |ops: &[Op]| {
        ops.iter().any(|&op| {
            let ins = Instr::decode(op).ok().filter(|i| i.op == Opcode::Get);
            ins.is_some_and(|i| matches!(i.args.get(2), Some(Arg::Imm(k)) if *k == code))
        })
    };
    let texts = || {
        let own = (&row.ops[..], row.adds.len(), &row.words[..]);
        let abilities = row.abilities.iter();
        let triggers = row.triggers.iter();
        core::iter::once(own)
            .chain(abilities.map(|a| (&a.ops[..], a.adds.len(), &a.words[..])))
            .chain(triggers.map(|t| (&t.ops[..], t.adds.len(), &t.words[..])))
    };
    use gx_ir::enter::Choose::{AnyLife, CreatureType, Number, TypeAmong};
    let e = &row.enter;
    if texts().any(|(ops, adds, words)| typed(ops, adds, words))
        && !matches!(e.choose, Some(CreatureType | TypeAmong(_)))
    {
        return Err("compile:mana chosen type without an entry choice".into());
    }
    let number = |c| matches!(c, Some(AnyLife | Number(..)));
    if texts().any(|(ops, ..)| numbered(ops)) && !(number(e.choose) || number(e.choose_also)) {
        return Err(crate::filter::CHOSEN_SITE.into());
    }
    Ok(())
}
