//! `gx-scenario::run::engine::program::mana`: `mana-choice` compiled to one
//! mana ability per colour (w7-mana; CR 106.1, 605.1a), the table's
//! flexible-mana flag (`Features::flex_mana`), and its restricted-mana
//! flag (`Program::has_restricted_mana`, CR 106.6).

use super::super::mutant::Mutation;
use super::ability::{AbilityRow, mana_ability, mana_word, mana_word_with};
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

/// The first restriction class of a spell subtype (CR 106.6): class `64 + k`
/// is the subtype at index `k` of `Program::mana_only`.
pub(super) const SUBTYPE_CLASS: u8 = 64;

/// The scenario's `spend-only-subtype` names, in `def` order, each once
/// (`Program::mana_only` numbers them `64 + k`).
pub(super) fn def_subtypes(defs: &[&crate::dsl::Def]) -> Result<Vec<(String, bool)>, String> {
    let mut out: Vec<(String, bool)> = Vec::new();
    for d in defs {
        if let Some(n) = &d.mana.subtype {
            let e = (n.clone(), d.mana.subtype_ability);
            if !out.contains(&e) {
                out.push(e);
            }
        }
    }
    if out.len() > 64 {
        return Err("a scenario has at most 64 spend-only-subtype names".to_string());
    }
    Ok(out)
}

/// The row of `def_subtypes` entry `(name, ability)` in the program's table (`Program::mana_only`, CR 106.6): the
/// spells of a subtype, with `ability` the abilities of its permanents too, or for a `ban-spells-except` name
/// (`!T`) everything but the spells that are not of card type `T` (CR 118.12).
pub(super) fn only_row(name: &str, ability: bool, ids: &mut super::Ids) -> gx_prog::mana_only::Row {
    use gx_prog::filter::{Clause, Filter, patch, sig};
    use gx_prog::mana_only::{Row, of_subtype};
    if let Some(name) = name.strip_prefix('!') {
        use gx_prog::subtype_kinds::ty;
        let of = match name {
            "Creature" => ty::CREATURE,
            "Artifact" => ty::ARTIFACT,
            "Planeswalker" => ty::PLANESWALKER,
            _ => ty::LAND,
        };
        let mut f = Filter::ANY;
        let bits = u128::from(of) << sig::TYPES;
        f.clauses[0] = Clause {
            mask: bits,
            want: bits,
            patch: patch::NONE,
        };
        f.n = 1;
        return Row::all_but(Some(f));
    }
    let of = of_subtype(ids.id(name));
    Row {
        abilities: ability.then_some(of),
        ..Row::spells(of)
    }
}

/// This def's place in `def_subtypes`, when it names one.
pub(super) fn def_subtype(d: &crate::dsl::Def, subs: &[(String, bool)]) -> Option<u8> {
    let n = d.mana.subtype.as_ref()?;
    let k = subs
        .iter()
        .position(|(x, a)| x == n && *a == d.mana.subtype_ability)?;
    u8::try_from(k).ok()
}

/// A `spend-only-subtype "S"` def's ability (CR 106.6, 205.3): `{T}`: add
/// `{W}`, one unit of the class of subtype `k` in the program's subtype list.
fn subtype_row(k: u8, word: &str, mutation: Mutation) -> Result<AbilityRow, String> {
    let text = "ADD_MANA ctx.controller, k0; RET";
    let ops = routine(Some(text))?;
    // Under `SubtypeManaPaysAnything` the unit carries no restriction, so it
    // pays any spell (CR 106.6 broken).
    let class = match mutation {
        Mutation::SubtypeManaPaysAnything | Mutation::RestrictionIgnored => 0,
        _ => SUBTYPE_CLASS.saturating_add(k),
    };
    Ok(AbilityRow {
        tap: true,
        mana: mana_ability(&ops, false, mutation),
        consts: vec![mana_word_with(word, class)?],
        regs: 1,
        ops,
        ..AbilityRow::default()
    })
}

/// A `mana chosen` def's ability (CR 607.2, 106.1): `{T}`: add one mana of the
/// colour the permanent chose as it entered. The word's type nibble is
/// `mana::CHOSEN`, which `ADD_MANA` resolves when it runs and the mana
/// potential resolves when it builds the plane; under `ChosenManaColourless`
/// the unit is `{C}` instead (CR 106.1 broken).
fn chosen_row(mutation: Mutation) -> Result<AbilityRow, String> {
    let text = "ADD_MANA ctx.controller, k0; RET";
    let ops = routine(Some(text))?;
    // `{C}` is the last of `W U B R G C`.
    let colourless = (mana::TYPES - 1) as u8;
    let word = match mutation {
        Mutation::ChosenManaColourless => mana::word(mana::key(0, colourless, mana::GENERIC), 1),
        _ => mana::word(mana::key(0, mana::CHOSEN, mana::GENERIC), 1),
    };
    Ok(AbilityRow {
        tap: true,
        mana: mana_ability(&ops, false, mutation),
        consts: vec![word],
        regs: 1,
        ops,
        ..AbilityRow::default()
    })
}

/// A `mana chosen-type` def's ability (CR 607.2d, 106.6): `{T}`: add `{C}`,
/// spent only to cast a creature spell of the type the permanent chose as it
/// entered (and, with `ability`, to activate an ability of a creature of it).
/// The word's class byte 1 is the placeholder `ADD_MANA` replaces with the
/// rank of that type (`gx_state::event::mana::OF_TYPE`).
fn chosen_type_row(ability: bool, mutation: Mutation) -> Result<AbilityRow, String> {
    let ops = routine(Some("ADD_MANA ctx.controller, k0; RET"))?;
    let attr = mana::GENERIC | mana::OF_TYPE | if ability { mana::OF_TYPE_ABILITY } else { 0 };
    let word = mana::word(mana::key(1, (mana::TYPES - 1) as u8, attr), 1);
    Ok(AbilityRow {
        tap: true,
        mana: mana_ability(&ops, false, mutation),
        consts: vec![word],
        regs: 1,
        ops,
        ..AbilityRow::default()
    })
}

/// The program's mana of the chosen creature type (`Program::chosen_type_mana`,
/// `creature_rank`): whether any ability adds it, and the rank, from 1, of each
/// creature subtype id (CR 205.3m).
#[derive(Default)]
pub(super) struct Typed {
    on: bool,
    ranks: Vec<u8>,
}

impl Typed {
    /// Reads the table once built: a program with such mana ranks its creature
    /// types, at most 127, and keeps at most 23 restricted-mana subtypes beside
    /// it, else `compile:chosen mana types`.
    pub(super) fn build(p: &ScenarioProgram) -> Result<Self, String> {
        let typed = |ops: &[Op], consts: &[u32]| {
            ops.iter().any(|&op| {
                let ins = Instr::decode(op).ok().filter(|i| i.op == Opcode::AddMana);
                matches!(ins.as_ref().and_then(|i| i.args.get(1)),
                    Some(Arg::Const(k)) if consts.get(usize::from(*k)).is_some_and(
                        |w| mana::of_type(mana::attr(mana::key_of(*w)))))
            })
        };
        let on = p.rows.iter().any(|r| {
            typed(&r.ops, &r.consts) || r.abilities.iter().any(|a| typed(&a.ops, &a.consts))
        });
        let mut out = Self::default();
        if !on {
            return Ok(out);
        }
        out.on = true;
        if p.mana_only.len() > gx_core::mana::typed::FIXED_MAX {
            return Err("compile:chosen mana types: more than 23 restrictions".into());
        }
        out.ranks = vec![0; usize::from(p.ids.end())];
        let mut n = 0u8;
        for id in 1..p.ids.end() {
            if p.ids.is_creature_subtype(id) {
                n += 1;
                if n >= mana::MAX_RANK {
                    return Err("compile:chosen mana types: more than 126 creature types".into());
                }
                out.ranks[usize::from(id)] = n;
            }
        }
        Ok(out)
    }

    /// Whether the program has such mana.
    pub(super) fn on(&self) -> bool {
        self.on
    }

    /// The rank of creature subtype `id`, 0 for none.
    pub(super) fn rank(&self, id: u16) -> u8 {
        self.ranks.get(usize::from(id)).copied().unwrap_or(0)
    }
}

/// The program's one mana rider: the haste rider of
/// `mana-spent-on-a-creature-spell-gives-it-haste` (`Program::mana_riders`).
pub(super) fn riders() -> &'static [gx_prog::mana_rider::Row] {
    use gx_prog::mana_rider::{Row, gives};
    const R: Row = Row {
        spells: Some(gx_prog::mana_only::of_types(
            gx_prog::subtype_kinds::ty::CREATURE,
        )),
        gives: gives::HASTE_EOT,
        routine: 0,
        mark: gx_prog::mana_rider::Mark { of: 0, from: 0 },
    };
    std::slice::from_ref(&R)
}

/// `mana-choice`'s abilities, after `equip`'s; `subtype` is this def's place in
/// the program's restricted-mana subtypes (`Program::mana_only`).
pub(super) fn abilities(
    w: &ManaWords,
    m: Mutation,
    subtype: Option<u8>,
    out: &mut Vec<AbilityRow>,
) -> Result<(), String> {
    out.extend(choice_rows(w.choice, m)?);
    if w.chosen {
        out.push(chosen_row(m)?);
    }
    if w.chosen_type != 0 {
        out.push(chosen_type_row(w.chosen_type == 2, m)?);
    }
    if let Some(k) = subtype {
        // One ability per colour for "any colour" (CR 106.1), else `{W}`.
        let colours: &[&str] = if w.subtype.as_deref().is_some_and(|n| n.starts_with('!')) {
            &["{C}"]
        } else if w.subtype_any {
            &["{W}", "{U}", "{B}", "{R}", "{G}"]
        } else {
            &["{W}"]
        };
        for c in colours {
            out.push(subtype_row(k, c, m)?);
        }
    }
    Ok(())
}

/// CR 305.6: a land with a basic land type has `{T}`: add that type's colour,
/// one ability per such subtype, after the def's other abilities; a def whose
/// subtype is not on a land has none. Under `IntrinsicManaDropped` a basic
/// land type grants nothing (305.6 broken).
pub(super) fn basic_abilities(
    d: &crate::dsl::Def,
    m: Mutation,
    out: &mut Vec<AbilityRow>,
) -> Result<(), String> {
    // The land card type bit (`gx_compile::layout::types::LAND`).
    const LAND: u16 = 1 << 8;
    if m == Mutation::IntrinsicManaDropped || d.types & LAND == 0 {
        return Ok(());
    }
    const BASICS: [(&str, &str); 5] = [
        ("Plains", "{W}"),
        ("Island", "{U}"),
        ("Swamp", "{B}"),
        ("Mountain", "{R}"),
        ("Forest", "{G}"),
    ];
    for (name, word) in BASICS {
        if d.statics.subtypes.iter().any(|s| s == name) {
            let ops = routine(Some("ADD_MANA ctx.controller, k0; RET"))?;
            out.push(AbilityRow {
                tap: true,
                mana: mana_ability(&ops, false, m),
                consts: vec![mana_word(word)?],
                regs: 1,
                ops,
                ..AbilityRow::default()
            });
        }
    }
    Ok(())
}

/// Whether any row has two or more cost-free mana abilities.
pub(super) fn flex(p: &ScenarioProgram, m: Mutation) -> bool {
    !matches!(
        m,
        Mutation::FlexCountsFirstOnly | Mutation::MultiAltCountsFirstOnly
    ) && p.rows.iter().any(|r| {
        let free = |a: &&AbilityRow| {
            a.mana
                && a.cost == [0; 8]
                && a.legs
                    .iter()
                    .all(|l| l.kind == gx_prog::spell::leg::REQUIRES_CONTROL)
        };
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::run::engine::program::Row;
    use gx_prog::filter::Filter;
    use gx_prog::spell::{Leg, leg};

    #[test]
    fn flex_counts_requires_control_mana_abilities() {
        let req_leg = Leg {
            kind: leg::REQUIRES_CONTROL,
            n: 1,
            filter: Filter::ANY,
        };
        let plain = AbilityRow {
            tap: true,
            mana: true,
            ..AbilityRow::default()
        };
        let mk_cond = || AbilityRow {
            tap: true,
            mana: true,
            legs: vec![req_leg],
            ..AbilityRow::default()
        };
        let mut prog = ScenarioProgram::default();
        prog.rows.push(Row {
            abilities: vec![plain, mk_cond()],
            ..Row::default()
        });
        assert!(
            flex(&prog, Mutation::None),
            "program with plain + REQUIRES_CONTROL mana abilities must report Features::flex_mana"
        );

        let mut prog2 = ScenarioProgram::default();
        prog2.rows.push(Row {
            abilities: vec![mk_cond(), mk_cond()],
            ..Row::default()
        });
        assert!(
            flex(&prog2, Mutation::None),
            "program with two REQUIRES_CONTROL mana abilities must report Features::flex_mana"
        );
    }
}
