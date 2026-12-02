//! `gx-scenario::run::engine::program::mana`: `mana-choice` compiled to one
//! mana ability per colour (w7-mana; CR 106.1, 605.1a), the table's
//! flexible-mana flag (`Program::has_flex_mana`), and its restricted-mana
//! flag (`Program::has_restricted_mana`, CR 106.6).

use super::super::mutant::Mutation;
use super::ability::{AbilityRow, mana_ability, mana_word};
use super::{ScenarioProgram, routine};
use crate::dsl::ManaWords;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::op::{Arg, Instr, Opcode};
use gx_state::event::mana;

/// The mana abilities of `mana-choice` (CR 106.1, 605.1a): `{T}`: add one
/// mana of one colour, one ability per colour in W U B R G order, so the
/// player chooses the colour by choosing the ability. Under
/// `FlexPaysTwice` one ability adds every colour at once.
fn choice_rows(mask: u8, mutation: Mutation) -> Result<Vec<AbilityRow>, String> {
    let names = ["{W}", "{U}", "{B}", "{R}", "{G}"];
    let colours: Vec<&str> = (0..5)
        .filter(|i| mask & 1 << i != 0)
        .filter_map(|i| names.get(i).copied())
        .collect();
    let groups: Vec<Vec<&str>> = if mutation == Mutation::FlexPaysTwice {
        vec![colours]
    } else {
        colours.into_iter().map(|c| vec![c]).collect()
    };
    let mut out = Vec::new();
    for g in groups.into_iter().filter(|g| !g.is_empty()) {
        let text: String = (0..g.len())
            .map(|k| format!("ADD_MANA ctx.controller, k{k}; "))
            .collect::<String>()
            + "RET";
        let ops = routine(Some(&text))?;
        out.push(AbilityRow {
            tap: true,
            mana: mana_ability(&ops, false, mutation),
            consts: g.iter().map(|m| mana_word(m)).collect::<Result<_, _>>()?,
            regs: 1,
            ops,
            ..AbilityRow::default()
        });
    }
    Ok(out)
}

/// `mana-choice`'s abilities, after `equip`'s.
pub(super) fn abilities(
    w: &ManaWords,
    m: Mutation,
    out: &mut Vec<AbilityRow>,
) -> Result<(), String> {
    out.extend(choice_rows(w.choice, m)?);
    Ok(())
}

/// Whether any row has two or more cost-free mana abilities.
pub(super) fn flex(p: &ScenarioProgram, m: Mutation) -> bool {
    m != Mutation::FlexCountsFirstOnly
        && p.rows.iter().any(|r| {
            let free = |a: &&AbilityRow| a.mana && a.cost == [0; 8] && a.legs.is_empty();
            r.abilities.iter().filter(free).count() >= 2
        })
}

/// Whether a routine's `ops` add a mana unit with a non-zero restriction class
/// (CR 106.6): an `ADD_MANA` whose constant word carries a class byte.
fn ops_restricted(ops: &[Op], consts: &[u32]) -> bool {
    ops.iter().any(|&op| {
        let Some(ins) = Instr::decode(op).ok().filter(|i| i.op == Opcode::AddMana) else {
            return false;
        };
        matches!(
            ins.args.get(1),
            Some(Arg::Const(k))
                if consts
                    .get(usize::from(*k))
                    .is_some_and(|w| mana::class(mana::key_of(*w)) != 0)
        )
    })
}

/// Whether any row adds mana with a spending restriction
/// (`Program::has_restricted_mana`, CR 106.6).
pub(super) fn restricted(p: &ScenarioProgram, _m: Mutation) -> bool {
    p.rows.iter().any(|r| {
        ops_restricted(&r.ops, &r.consts)
            || r.abilities
                .iter()
                .any(|a| ops_restricted(&a.ops, &a.consts))
    })
}
