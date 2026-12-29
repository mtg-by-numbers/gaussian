//! `gx-bench::real::mana`: the real-card program's mana with a restriction on how it is spent (CR 106.6)
//! as `Program::has_restricted_mana` and `Program::mana_only` of
//! [`super::RealBook`] read them.
//!
//! One flag, built once with the program from each row's routines (an
//! ability's, a trigger's, and the spell's): some `ADD_MANA` whose constant word carries a
//! restriction class (the key's low byte, `gx_state::event::mana::class`). The
//! card-type classes themselves are structural (`gx-compile::routine::mana::class`,
//! decoded by `gx-core` `control/admit.rs`), so the program holds no table of
//! them; any other (`64 + k`) is a row of the table the compile numbered
//! (`gx_compile::filter::Subtypes::mana_only`), passed in here.
//!
//! Cost: built once with the program; a read is one flag.

use gx_compile::layout::Row;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::op::{Arg, Instr, Opcode};
use gx_state::event::mana;

/// Whether the program has any mana fact, and what its restricted mana may be spent on.
pub struct RestrictedMana {
    any: bool,
    /// The rows of what restricted mana may be spent on (`Program::mana_only`): class `64 + k` is `only[k]`.
    only: Vec<gx_prog::mana_only::Row>,
    /// Whether one of them may pay for one copy of a card and not for another.
    apart: bool,
    /// The program's mana riders (`Program::mana_riders`, CR 106.6, 603.7a).
    riders: Vec<gx_prog::mana_rider::Row>,
    /// The rank, from 1, of each creature subtype id, empty when no card adds mana of the
    /// type its source chose (`Program::creature_rank`, `chosen_type_mana`; CR 106.6).
    ranks: Vec<u8>,
}

/// Whether a routine's `ops` add a unit of a restriction class: an
/// `ADD_MANA` whose constant is past the `adds` pairs (always class 0) and
/// is a word with a class byte, or whose counted amount may be made of one.
fn restricted(ops: &[Op], adds: usize, words: &[u32]) -> bool {
    ops.iter().any(|&op| {
        let Some(ins) = Instr::decode(op).ok().filter(|i| i.op == Opcode::AddMana) else {
            return false;
        };
        let classed = |w: &u32| mana::class(mana::key_of(*w)) != 0;
        match ins.args.get(1) {
            Some(Arg::Const(k)) => usize::from(*k)
                .checked_sub(adds)
                .and_then(|i| words.get(i))
                .is_some_and(classed),
            // A counted amount is made of the routine's words: one of them carries the class.
            Some(Arg::Reg(_)) => words.iter().any(classed),
            _ => false,
        }
    })
}

impl RestrictedMana {
    /// The mana facts of `rows`: whether any routine adds a restricted unit,
    /// and what it may be spent on (`only`).
    pub fn of(rows: &[Row], only: Vec<gx_prog::mana_only::Row>) -> Self {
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
        // `trigger_routine(face + 1, index)` (`RealBook::trigger_by_routine`).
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
                    .and_then(|k| super::trigger_routine(k, t))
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
            apart: only.iter().any(gx_prog::mana_only::Row::tells_copies_apart),
            only,
            riders,
            ranks: Vec::new(),
        }
    }

    /// Ranks the creature types the program names when some card adds mana of the type its source
    /// chose (CR 106.6, 205.3m): from 1 to 126, in id order. The types no card or filter
    /// names share the last rank ([`mana::MAX_RANK`]): a player may choose one, and then only an
    /// object of every creature type is of it (CR 702.73a). A program of more than 126 named types
    /// (the whole pool, no game's program) leaves the rest unranked, and their mana is a capacity
    /// stall. At most 26 rows of restricted mana beside them, else
    /// `compile:chosen mana types`. `mech` names each subtype id's card types and the basic lands.
    pub fn typed(mut self, rows: &[Row], mech: &super::mech::Facts) -> Result<Self, String> {
        let typed = |ops: &[Op], adds: usize, words: &[u32]| {
            ops.iter().any(|&op| {
                let ins = Instr::decode(op).ok().filter(|i| i.op == Opcode::AddMana);
                matches!(ins.as_ref().and_then(|i| i.args.get(1)), Some(Arg::Const(k))
                    if usize::from(*k).checked_sub(adds).and_then(|i| words.get(i))
                        .is_some_and(|w| mana::of_type(mana::attr(mana::key_of(*w)))))
            })
        };
        let on = rows.iter().any(|r| {
            typed(&r.ops, r.adds.len(), &r.words)
                || r.abilities
                    .iter()
                    .any(|a| typed(&a.ops, a.adds.len(), &a.words))
                || r.triggers
                    .iter()
                    .any(|t| typed(&t.ops, t.adds.len(), &t.words))
        });
        if !on {
            return Ok(self);
        }
        if self.only.len() > gx_core::mana::typed::FIXED_MAX {
            return Err("compile:chosen mana types: more than 26 restrictions".into());
        }
        self.ranks = vec![0; usize::from(mech.subtype_id_end())];
        let basics = mech.basics();
        let mut n = 0u8;
        for id in 1..mech.subtype_id_end() {
            // The default test of `Program::is_creature_subtype`.
            let kind = mech.subtype_types(id);
            let creature = if kind != 0 {
                kind & (gx_prog::subtype_kinds::ty::CREATURE | gx_prog::subtype_kinds::ty::KINDRED)
                    != 0
            } else {
                !basics.contains(&id)
            };
            let rank = match creature {
                true if id >= mech.named_end() => mana::MAX_RANK,
                true if n < mana::MAX_RANK - 1 => {
                    n += 1;
                    n
                }
                _ => 0,
            };
            if let Some(r) = self.ranks.get_mut(usize::from(id)) {
                *r = rank;
            }
        }
        Ok(self)
    }

    /// The rank of creature subtype `id`, 0 for none (`Program::creature_rank`).
    pub fn rank(&self, id: u16) -> u8 {
        self.ranks.get(usize::from(id)).copied().unwrap_or(0)
    }

    /// Whether some card adds mana of the type its source chose (`Program::chosen_type_mana`).
    pub fn chosen_type(&self) -> bool {
        !self.ranks.is_empty()
    }

    /// Whether some card has one (`Program::has_restricted_mana`).
    pub fn any(&self) -> bool {
        self.any
    }

    /// The program's mana riders (`Program::mana_riders`).
    pub fn riders(&self) -> &[gx_prog::mana_rider::Row] {
        &self.riders
    }

    /// What the program's restricted mana may be spent on (`Program::mana_only`).
    pub fn only(&self) -> &[gx_prog::mana_only::Row] {
        &self.only
    }

    /// Whether some row may pay for one copy of a card and not for another (`Program::mana_tells_copies_apart`).
    pub fn tells_copies_apart(&self) -> bool {
        self.apart
    }
}

/// The two `Program` methods of mana limited to the creature type its source chose (CR 106.6),
/// read from `$s.mana`.
macro_rules! typed_methods {
    ($s:ident) => {
        fn creature_rank(&$s, id: u16) -> u8 {
            $s.mana.rank(id)
        }
        fn chosen_type_mana(&$s) -> bool {
            $s.mana.chosen_type()
        }
    };
}
pub(crate) use typed_methods;
