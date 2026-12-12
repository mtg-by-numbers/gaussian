//! `gx-bench::real::mana`: the real-card program's mana with a restriction on how it is spent (CR 106.6)
//! as `Program::has_restricted_mana` and `Program::mana_subtypes` of
//! [`super::RealBook`] read them.
//!
//! One flag, built once with the program from each row's routines (an
//! ability's, a trigger's, and the spell's): some `ADD_MANA` whose constant word carries a
//! restriction class (the key's low byte, `gx_state::event::mana::class`). The
//! card-type classes themselves are structural (`gx_ir::mana::ManaMore::class`,
//! decoded by `gx-core` `control/admit.rs`), so the program holds no table of
//! them; a subtype class (`64 + k`) needs the list the compile numbered
//! (`gx_compile::filter::Subtypes::mana_subtypes`), passed in here.
//!
//! Cost: built once with the program; a read is one flag.

use gx_compile::layout::Row;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::op::{Arg, Instr, Opcode};
use gx_state::event::mana;

/// Whether the program has any mana fact, and its subtype classes.
pub struct RestrictedMana {
    any: bool,
    /// The program's restricted-mana subtype ids in class order
    /// (`Program::mana_subtypes`): class `64 + k` is `subtypes[k]`.
    subtypes: Vec<u16>,
    /// The program's mana riders (`Program::mana_riders`, CR 106.6, 603.7a).
    riders: Vec<gx_prog::mana_rider::Row>,
}

/// Whether a routine's `ops` add a unit of a restriction class: an
/// `ADD_MANA` whose constant is past the `adds` pairs (always class 0) and
/// is a word with a class byte.
fn restricted(ops: &[Op], adds: usize, words: &[u32]) -> bool {
    ops.iter().any(|&op| {
        let Some(ins) = Instr::decode(op).ok().filter(|i| i.op == Opcode::AddMana) else {
            return false;
        };
        matches!(ins.args.get(1), Some(Arg::Const(k))
            if usize::from(*k)
                .checked_sub(adds)
                .and_then(|i| words.get(i))
                .is_some_and(|w| mana::class(mana::key_of(*w)) != 0))
    })
}

impl RestrictedMana {
    /// The mana facts of `rows`: whether any routine adds a restricted unit,
    /// and the program's subtype classes (`subtypes`).
    pub fn of(rows: &[Row], subtypes: Vec<u16>) -> Self {
        let any = rows.iter().any(|r| {
            restricted(&r.ops, r.adds.len(), &r.words)
                || r.abilities
                    .iter()
                    .any(|a| restricted(&a.ops, a.adds.len(), &a.words))
                || r.triggers
                    .iter()
                    .any(|t| restricted(&t.ops, t.adds.len(), &t.words))
        });
        // Row `r` is the first face's rider of that class; its trigger's routine is
        // `TRIGGERS + (face + 1) * 8 + index` (`RealBook::trigger_by_routine`).
        let mut riders: Vec<gx_prog::mana_rider::Row> = Vec::new();
        for (k, x) in rows
            .iter()
            .enumerate()
            .flat_map(|(k, f)| f.riders.iter().map(move |x| (k, x)))
        {
            let at = usize::from(x.row);
            riders.resize(riders.len().max(at + 1), Default::default());
            // A rider whose trigger's routine id does not fit is a build error: a trigger
            // never made would be a card that silently does nothing.
            let routine = x.trigger.map_or(0, |t| {
                u16::try_from(k + 1)
                    .ok()
                    .and_then(|k| (k * 8).checked_add(u16::from(t) + super::TRIGGERS))
                    .expect("a mana rider's trigger routine id fits u16")
            });
            if let Some(r) = riders.get_mut(at).filter(|r| *r == &Default::default()) {
                *r = gx_prog::mana_rider::Row {
                    test: x.test,
                    arg: x.arg,
                    grant: x.grant,
                    routine,
                };
            }
        }
        Self {
            any,
            subtypes,
            riders,
        }
    }

    /// Whether some card has one (`Program::has_restricted_mana`).
    pub fn any(&self) -> bool {
        self.any
    }

    /// The program's mana riders (`Program::mana_riders`).
    pub fn riders(&self) -> &[gx_prog::mana_rider::Row] {
        &self.riders
    }

    /// The program's restricted-mana subtype ids, class order
    /// (`Program::mana_subtypes`).
    pub fn subtypes(&self) -> &[u16] {
        &self.subtypes
    }
}
