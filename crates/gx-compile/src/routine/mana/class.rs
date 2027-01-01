//! `gx-compile::routine::mana::class`: the class byte of a unit of restricted mana (CR 106.6): what an [`Only`] of the
//! typed IR says, as the engine tests it (`gx-core` `control::admit`).
//!
//! | `Only` | class |
//! |---|---|
//! | spells and permanents by card type ([`code`]) | the pair of codes: spells in bits 3 to 5, sources in bits 0 to 2 |
//! | creature spells of the type the source chose, and maybe such sources | the attribute bits ([`chosen`]) |
//! | spells of the type the source chose under other words | the attribute bits of row `k` of `Program::typed_mana` ([`chosen`]) |
//! | any other | `64 + k`, for row `k` of the program's table ([`row`], `Subtypes::mana_row`) |
//!
//! A row is a filter of the spells and one of the sources, so the engine tests whatever a filter can ask of a
//! spell as it is cast (`Site::SpellCost`). What it can't ask refuses under the filter's name. A cost it
//! names besides is a bit of the row ([`cost_of`]); one the engine does not tell refuses `engine:mana restriction`.
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md).

use crate::filter::{Refusal, Site, Subtypes, compile_with, fills};
use gx_ir::filter::{CardType, Filter};
use gx_ir::mana::{Only, Purpose, Sources};
use gx_prog::filter as pf;
use gx_prog::mana_only::{Row, Typed, cost};
use gx_prog::mana_rider::gives;

use super::{GENERIC, OF_TYPE, OF_TYPE_ABILITY};

fn refused() -> Refusal {
    "engine:mana restriction".into()
}

/// The three-bit code of a use by card type: 0 is none and 1 any object.
fn code(f: &Filter) -> Option<u8> {
    Some(match f {
        Filter::Any => 1,
        Filter::Type(CardType::Creature) => 2,
        Filter::Type(CardType::Artifact) => 3,
        Filter::Type(CardType::Planeswalker) => 4,
        Filter::AnyOf(v) => match v.as_slice() {
            [
                Filter::Type(CardType::Instant),
                Filter::Type(CardType::Sorcery),
            ]
            | [
                Filter::Type(CardType::Sorcery),
                Filter::Type(CardType::Instant),
            ] => 5,
            _ => return None,
        },
        Filter::Not(x) if **x == Filter::Type(CardType::Creature) => 6,
        Filter::Type(CardType::Land) => 7,
        _ => return None,
    })
}

/// The other filter of "a creature that is ...".
pub(super) fn creature_and(f: &Filter) -> Option<&Filter> {
    let Filter::AllOf(v) = f else {
        return None;
    };
    let creature = Filter::Type(CardType::Creature);
    match v.as_slice() {
        [t, x] | [x, t] if *t == creature => Some(x),
        _ => None,
    }
}

/// The attribute nibble of mana for spells of the type its source chose as it entered (CR 205.3m, 607.2d);
/// `None` for any other restriction. Creature spells, and maybe abilities of such creatures, have bits of their
/// own, any other words a row ([`Subtypes::typed_mana_row`]).
pub(super) fn chosen(o: &Only, st: &Subtypes) -> Result<Option<u16>, Refusal> {
    let of_type = |f: &Filter| creature_and(f) == Some(&Filter::ChosenType);
    let plain = !o.not && !o.uncounterable && o.purposes.is_empty();
    if plain && o.spells.as_ref().is_some_and(of_type) {
        // An ability in any zone is `OF_TYPE_ABILITY` alone; on the battlefield it goes with `OF_TYPE`.
        let bits = match &o.abilities {
            None => Some(OF_TYPE),
            Some(s) if !of_type(&s.of) => None,
            Some(s) if s.any_zone => Some(OF_TYPE_ABILITY),
            Some(_) => Some(OF_TYPE | OF_TYPE_ABILITY),
        };
        if let Some(bits) = bits {
            return Ok(Some(GENERIC | bits));
        }
    }
    let Some(only) = typed_row(o, st)? else {
        return Ok(None);
    };
    let k = st.typed_mana_row(only)?;
    Ok(Some(gx_prog::mana_only::typed_attr(k)))
}

/// What the filter `f` of objects of the type the source chose says of them besides; `None` for one of no such type.
fn besides(f: &Filter) -> Option<Filter> {
    match f {
        Filter::ChosenType => Some(Filter::Any),
        Filter::AllOf(v) if v.contains(&Filter::ChosenType) => {
            let rest = v.iter().filter(|x| **x != Filter::ChosenType);
            Some(Filter::AllOf(rest.cloned().collect()))
        }
        _ => None,
    }
}

/// The row of `Program::typed_mana` that says `o`: spells and sources of the type the source chose, and maybe
/// other spells of any type (CR 106.6). `None` where the type is not read so.
fn typed_row(o: &Only, st: &Subtypes) -> Result<Option<Typed>, Refusal> {
    let Some(f) = &o.spells else {
        return Ok(None);
    };
    let ways = match f {
        Filter::AnyOf(v) => v.as_slice(),
        f => core::slice::from_ref(f),
    };
    let mut of_type = ways.iter().filter_map(besides);
    let (Some(of), None) = (of_type.next(), of_type.next()) else {
        return Ok(None);
    };
    let abilities = match &o.abilities {
        None => None,
        Some(s) => match besides(&s.of) {
            Some(of) => Some(Sources { of, ..s.clone() }),
            None => return Ok(None),
        },
    };
    let other: Vec<Filter> = ways
        .iter()
        .filter(|w| besides(w).is_none())
        .cloned()
        .collect();
    let other = (!other.is_empty()).then_some(Filter::AnyOf(other));
    let of_type = row(
        &Only {
            spells: Some(of),
            abilities,
            ..o.clone()
        },
        st,
    )?;
    Ok(Some(Typed {
        of_type,
        any: other.map(|f| spells(&f, st)).transpose()?,
    }))
}

/// The class of `only`, 0 for mana that pays anything.
pub(super) fn of(only: Option<&Only>, st: &Subtypes) -> Result<u8, Refusal> {
    let Some(o) = only else {
        return Ok(0);
    };
    let class = match pair(o) {
        Some(c) => c,
        None => st.mana_row(row(o, st)?)?,
    };
    // Wrong compile (scenario mutant): the mana pays anything.
    if crate::toggle::on("mana-restriction-ignored") {
        return Ok(0);
    }
    Ok(class)
}

/// The use by card type that has code `n` ([`code`]).
fn of_code(n: u8) -> Option<Filter> {
    let ty = Filter::Type;
    Some(match n {
        1 => Filter::Any,
        2 => ty(CardType::Creature),
        3 => ty(CardType::Artifact),
        4 => ty(CardType::Planeswalker),
        5 => Filter::AnyOf(vec![ty(CardType::Instant), ty(CardType::Sorcery)]),
        6 => Filter::Not(Box::new(ty(CardType::Creature))),
        7 => ty(CardType::Land),
        _ => return None,
    })
}

/// What the mana of class `c`, one of card types alone, may be spent on, as a row of the program's table: for
/// the units that say more than such a class can ([`gx_prog::mana_rider::Mark`]).
pub(crate) fn as_row(c: u8, st: &Subtypes) -> Result<Row, Refusal> {
    let source = c & 7;
    let only = Only {
        spells: of_code(c >> 3),
        abilities: of_code(source).map(|of| Sources {
            of,
            any_zone: source == 1,
        }),
        ..Only::default()
    };
    row(&only, st)
}

/// The pair of the codes of the spells and of the sources of `o`, for one that they say.
fn pair(o: &Only) -> Option<u8> {
    if o.not || o.uncounterable || !o.purposes.is_empty() {
        return None;
    }
    let spell = o.spells.as_ref().map_or(Some(0), code)?;
    let source = match &o.abilities {
        None => 0,
        // The code of any source is one of any zone, and every other one of a permanent.
        Some(s) => code(&s.of).filter(|&c| (c == 1) == s.any_zone)?,
    };
    // Neither is a class of mana: 0 pays anything, and no spell is a land.
    Some(spell << 3 | source).filter(|&c| c != 0 && c != 7 << 3)
}

/// The spells or sources `f` that mana is for, or that it does something to (CR 106.6), as the engine's one judge reads
/// them (`gx-core::control::admit::masks`).
pub(crate) fn spells(f: &Filter, st: &Subtypes) -> Result<pf::Filter, Refusal> {
    let f = compile_with(f, Site::SpellCost, st, fills::MANA_ONLY)?;
    // The filter is of the program and has no source: "another" would be of nothing.
    let source = |a: &pf::Atom| a.kind == pf::atom::SOURCE;
    match f.atoms.iter().take(usize::from(f.atoms_n)).any(source) {
        true => Err("engine:mana restriction".into()),
        false => Ok(f),
    }
}

/// The row of the program's table that says `o`.
fn row(o: &Only, st: &Subtypes) -> Result<Row, Refusal> {
    let costs = o
        .purposes
        .iter()
        .try_fold(0, |m, p| cost_of(p).map(|c| m | c));
    let costs = costs.ok_or_else(refused)?;
    if o.uncounterable && (o.not || o.spells.is_none()) {
        return Err(refused());
    }
    if costs == 0 && (&o.spells, &o.abilities) == (&None, &None) || costs != 0 && o.not {
        return Err(refused());
    }
    let compiled = |f: &Filter| spells(f, st);
    if o.not {
        return match (&o.spells, &o.abilities) {
            (Some(Filter::Any), None) => Ok(Row::all_but(None)),
            // CR 106.6: what the mana can't be spent on is these spells and nothing else.
            (Some(Filter::Not(f)), None) => Ok(Row::all_but(Some(compiled(f)?))),
            (Some(f), None) => {
                let others = Filter::Not(Box::new(f.clone()));
                Ok(Row::all_but(Some(compiled(&others)?)))
            }
            _ => Err(refused()),
        };
    }
    Ok(Row {
        spells: o.spells.as_ref().map(compiled).transpose()?,
        abilities: (o.abilities.as_ref().map(|Sources { of, .. }| compiled(of))).transpose()?,
        any_zone: o.abilities.as_ref().is_some_and(|s| s.any_zone),
        // Wrong compile (scenario mutant): the costs it names besides are lost.
        costs: if crate::toggle::on("mana-named-cost-lost") {
            0
        } else {
            costs
        },
        gives: if o.uncounterable {
            gives::CANT_BE_COUNTERED
        } else {
            gives::NONE
        },
        ..Row::NONE
    })
}

/// The cost bit of a purpose (CR 106.6); `None` for one the engine does not tell.
fn cost_of(p: &Purpose) -> Option<u16> {
    Some(match p {
        Purpose::Foretell => cost::FORETELL,
        Purpose::Disturb => cost::DISTURB,
        Purpose::ClassLevel => cost::CLASS_LEVEL,
        Purpose::UnlockDoor => cost::DOOR,
        Purpose::TurnFaceUp(Filter::Any) => cost::TURN_UP,
        Purpose::TurnFaceUp(Filter::Type(CardType::Creature)) => cost::TURN_CREATURE_UP,
        Purpose::Equip => cost::EQUIP,
        Purpose::PowerUp => cost::POWER_UP,
        Purpose::CostWithColourless => cost::COLOURLESS,
        Purpose::XCost | Purpose::CumulativeUpkeep | Purpose::TurnFaceUp(_) => return None,
    })
}
