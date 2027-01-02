//! `gx-front::lower::lanes::craft`: craft (CR 702.167a, 602.2b, 602.5d, 406.2).
//!
//! `Craft { materials, count, cost }` is an activated ability at sorcery speed:
//! the printed mana, exile this permanent, exile the materials from among the
//! controller's permanents and the cards in their graveyard; it returns the
//! exiled card transformed under its owner (CR 400.7, 712.11a). The materials
//! are one card, land or creature type named alone (CR 702.167b), any object or a filter,
//! the count one, exactly N, or N or more (announced, CR 601.2b). Every other form refuses by shape and the
//! census keeps `Ability::Craft`. Mutant branches sit behind
//! `gx_front::toggle`.
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md).

use super::super::{Refusal, args, kind, shape};
use super::{Answer, Hooks};
use crate::json::Value;
use crate::toggle;
use gx_ir::ability::{Ability, Limits};
use gx_ir::cost::{Cost, CostPart, ManaCost, Many};
use gx_ir::effect::{Body, Destination, Effect};
use gx_ir::filter::{Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Zone};
use gx_ir::library::{Chosen, Dest, Library, Turned};

/// This lane's hooks.
pub const HOOKS: Hooks = Hooks {
    ability: Some(ability),
    ..Hooks::NONE
};

/// The craft node of `a` through any presentation wrapper.
fn craft(a: &Value) -> Option<&Value> {
    let mut a = a;
    while kind(a) == Some("WithPresentation") {
        // The reminder text and label carry no rule (CR 207.2c).
        let _ = (args(a).get("reminder"), args(a).get("label"));
        a = args(a).get("ability")?;
    }
    (kind(a) == Some("Craft")).then(|| args(a))
}

/// A craft ability: its lowering, else `None` for every other ability.
fn ability(a: &Value) -> Answer<Ability> {
    craft(a).map(lower)
}

/// `Craft` to the activated ability (CR 702.167a).
fn lower(x: &Value) -> Result<Ability, Refusal> {
    let mana = mana(x.get("cost").unwrap_or(&Value::Null))?;
    let (n, more) = count(x.get("count").unwrap_or(&Value::Null))?;
    let f = material(x.get("materials").unwrap_or(&Value::Null))?;
    let (me, exile) = (Some(PlayerSet::One(PlayerRef::You)), Destination::Exile);
    let zone = |zone, players, filter| ObjSet::Zone {
        zone,
        players,
        filter,
    };
    // CR 702.167a: the source is the cost's other part, never a material.
    let other = Filter::Not(Box::new(Filter::SameObject(ObjRef::Source)));
    let battlefield = zone(Zone::Battlefield, me, Filter::AllOf(vec![f.clone(), other]));
    let set = ObjSet::Union(vec![battlefield, zone(Zone::Graveyard, me, f)]);
    let part = |count| CostPart::Move {
        set,
        count,
        to: exile,
    };
    // CR 601.2b: "N or more" announces how many, N at least; no craft ability names an X beside it.
    let materials = match more {
        true => CostPart::Announced {
            many: Many::Least(n),
            part: Box::new(part(1)),
        },
        false => part(n),
    };
    let exiled = zone(Zone::Exile, None, Filter::SameObject(ObjRef::SourceCard));
    Ok(Ability::Activated {
        cost: Cost {
            parts: vec![
                CostPart::Mana(mana),
                CostPart::Move {
                    set: ObjSet::One(ObjRef::Source),
                    count: 1,
                    to: exile,
                },
                materials,
            ],
        },
        limits: Limits {
            // Mutant (CR 602.5d): craft may be activated any time.
            sorcery: !toggle::on("craft-any-time"),
            ..Limits::default()
        },
        body: Body {
            effects: vec![Effect::Library(Box::new(Library::Put {
                from: Chosen::Set(exiled),
                to: Dest::BattlefieldTurned(Turned::Transformed),
                tapped: false,
                controller: PlayerRef::OwnerOf(ObjRef::SourceCard),
            }))],
            ..Default::default()
        },
    })
}

/// The printed mana of a craft ability, never none.
fn mana(c: &Value) -> Result<ManaCost, Refusal> {
    let list = Some(args(c)).filter(|l| kind(c) == Some("List") && l.arr() != Some(&[]));
    let of = list.and_then(crate::lower::flow::symbols);
    let (pips, generic) = of.ok_or_else(|| shape("craft cost"))?;
    Ok(ManaCost {
        pips,
        generic,
        ..ManaCost::default()
    })
}

/// How many materials: one when the count is null, `["Equal", n]` for n; true for `["GreaterOrEqual", n]`,
/// "n or more".
fn count(c: &Value) -> Result<(u8, bool), Refusal> {
    let (op, n) = match c.arr() {
        _ if c.is_null() => return Ok((1, false)),
        Some([op, n]) => (op.str(), crate::lower::constant(n)),
        _ => return Err(shape("craft count")),
    };
    let n = n.and_then(|n| u8::try_from(n).ok()).filter(|n| *n > 0);
    match (op, n) {
        (Some("Equal"), Some(n)) => Ok((n, false)),
        // Mutant (CR 601.2b): "N or more" is exactly N.
        (Some("GreaterOrEqual"), Some(n)) => Ok((n, !toggle::on("craft-or-more-is-exact"))),
        _ => Err(shape("craft count")),
    }
}

/// The materials' filter: one card type, land type or creature type named
/// alone (CR 702.167b), any object, or a filter of its own words.
fn material(m: &Value) -> Result<Filter, Refusal> {
    let refuse = || shape("craft materials");
    let a = args(m);
    if kind(m) == Some("Filter") {
        return crate::lower::filter::filter(a);
    }
    if a.get("form").and_then(Value::str) == Some("AnyCard") {
        super::super::statics::check_keys(a, &["family", "form"])?;
        return Ok(Filter::Any);
    }
    if kind(m) != Some("Term") || a.get("family").and_then(Value::str) != Some("Craftable") {
        return Err(refuse());
    }
    let [op] = a.get("operands").and_then(Value::arr).unwrap_or(&[]) else {
        return Err(refuse());
    };
    let (o, form) = (args(op), a.get("form").and_then(Value::str));
    let (family, name) = (
        o.get("family").and_then(Value::str),
        o.get("form").and_then(Value::str).ok_or_else(refuse)?,
    );
    if kind(op) != Some("Vocabulary") {
        return Err(refuse());
    }
    match (form, family) {
        (Some("IsCardtype"), Some("CardType")) => {
            crate::lower::filter::card_type(name).map(Filter::Type)
        }
        (Some("IsLandType"), Some("LandType")) | (Some("IsCreatureType"), Some("CreatureType")) => {
            Ok(Filter::Subtype(crate::lower::filter::subtype(name).to_owned()))
        }
        _ => Err(refuse()),
    }
}
