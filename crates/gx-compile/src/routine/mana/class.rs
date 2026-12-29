//! `gx-compile::routine::mana::class`: the class byte of a unit of restricted mana (CR 106.6): what an [`Only`] of the
//! typed IR says, as the engine tests it (`gx-core` `control::admit`).
//!
//! | `Only` | class |
//! |---|---|
//! | spells and permanents by card type ([`code`]) | the pair of codes: spells in bits 3 to 5, sources in bits 0 to 2 |
//! | the same with the sources in any zone | a place of the program's list, `64 + k` (`Subtypes::mana_pair_class`) |
//! | spells of a subtype, or creature spells of it; with the first, sources of it too | a place (`mana_class`) |
//! | spells that are colourless, multicoloured or have devoid | a place (`mana_prop_class`) |
//! | not: spells outside one card type | a place (`mana_prohibit_class`) |
//! | creature spells of the type the source chose, and maybe such sources | the attribute bits ([`chosen`]) |
//!
//! Any other is refused `engine:mana restriction`.
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md).

use crate::filter::{Refusal, Subtypes};
use gx_ir::filter::{CardType, Filter};
use gx_ir::keyword::Keyword;
use gx_ir::mana::{Only, Sources};

use super::{OF_TYPE, OF_TYPE_ABILITY};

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

/// The code of a property of a spell (`gx_prog::spell::MANA_SUB_PROP`).
fn property(f: &Filter) -> Option<u8> {
    match f {
        Filter::Colourless => Some(1),
        Filter::Multicoloured => Some(2),
        Filter::Keyword(Keyword::Devoid) => Some(3),
        _ => None,
    }
}

/// The attribute bits of mana for creature spells of the type its source chose as it entered (CR 205.3m, 607.2d),
/// and for abilities of such creatures too; `None` for any other restriction.
pub(super) fn chosen(o: &Only) -> Option<u16> {
    let of_type = |f: &Filter| creature_and(f) == Some(&Filter::ChosenType);
    if o.not || o.purpose.is_some() || !o.spells.as_ref().is_some_and(of_type) {
        return None;
    }
    // An ability in any zone is `OF_TYPE_ABILITY` alone; on the battlefield it goes with `OF_TYPE`.
    match &o.abilities {
        None => Some(OF_TYPE),
        Some(s) if !of_type(&s.of) => None,
        Some(s) if s.any_zone => Some(OF_TYPE_ABILITY),
        Some(_) => Some(OF_TYPE | OF_TYPE_ABILITY),
    }
}

/// The class of `only`, 0 for mana that pays anything.
pub(super) fn of(only: Option<&Only>, st: &Subtypes) -> Result<u8, Refusal> {
    let Some(o) = only else {
        return Ok(0);
    };
    let place = placed(o)?;
    // Wrong compile (scenario mutant): the mana pays anything.
    if crate::toggle::on("mana-restriction-ignored") {
        return Ok(0);
    }
    match place {
        Place::Pair(c) => Ok(c),
        Place::PairAnyZone(c) => st.mana_pair_class(c),
        Place::Subtype {
            name,
            creature,
            sources,
            any_zone,
        } => st.mana_class(name, creature, sources, any_zone),
        Place::Property(p) => st.mana_prop_class(p),
        Place::AllBut(c) => st.mana_prohibit_class(c),
    }
}

/// Where the engine has a class for a restriction.
enum Place<'a> {
    /// The pair of codes.
    Pair(u8),
    /// The pair of codes, the sources being in any zone.
    PairAnyZone(u8),
    /// Spells of a subtype.
    Subtype {
        name: &'a str,
        creature: bool,
        sources: bool,
        any_zone: bool,
    },
    /// Spells with a property.
    Property(u8),
    /// All but the spells without a code.
    AllBut(u8),
}

/// The place of the restriction `o`.
fn placed(o: &Only) -> Result<Place<'_>, Refusal> {
    if o.purpose.is_some() {
        return Err(refused());
    }
    if o.not {
        return match (&o.spells, &o.abilities) {
            (Some(Filter::Not(f)), None) if matches!(**f, Filter::Type(_)) => {
                code(f).map(Place::AllBut).ok_or_else(refused)
            }
            _ => Err(refused()),
        };
    }
    match (&o.spells, &o.abilities) {
        (None, None) => Err(refused()),
        (Some(Filter::Subtype(name)), None) => Ok(Place::Subtype {
            name,
            creature: false,
            sources: false,
            any_zone: false,
        }),
        (Some(Filter::Subtype(name)), Some(Sources { of, any_zone }))
            if *of == Filter::Subtype(name.clone()) =>
        {
            Ok(Place::Subtype {
                name,
                creature: false,
                sources: true,
                any_zone: *any_zone,
            })
        }
        (Some(f), None) => match (creature_and(f), property(f)) {
            (Some(Filter::Subtype(name)), _) => Ok(Place::Subtype {
                name,
                creature: true,
                sources: false,
                any_zone: false,
            }),
            (_, Some(p)) => Ok(Place::Property(p)),
            _ => code(f).map(|c| Place::Pair(c << 3)).ok_or_else(refused),
        },
        (spells, Some(s)) => pair(spells.as_ref(), s),
    }
}

/// The pair of the codes of `spells` and of the sources `s`.
fn pair<'a>(spells: Option<&Filter>, s: &Sources) -> Result<Place<'a>, Refusal> {
    let spell = spells.map_or(Some(0), code).ok_or_else(refused)?;
    let of = code(&s.of).ok_or_else(refused)?;
    match (&s.of, s.any_zone) {
        // The code of any source is one of any zone.
        (Filter::Any, false) => Err(refused()),
        (Filter::Any, true) | (_, false) => Ok(Place::Pair(spell << 3 | of)),
        (_, true) => Ok(Place::PairAnyZone(spell << 3 | of)),
    }
}
