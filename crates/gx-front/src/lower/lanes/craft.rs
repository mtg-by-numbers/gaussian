//! `gx-front::lower::lanes::craft`: craft (CR 702.167a, 602.2b, 602.5d, 406.2).
//!
//! `Craft { materials, count, cost }` is an activated ability at sorcery speed:
//! the printed mana, exile this permanent, exile the materials from among the
//! controller's permanents and the cards in their graveyard; it returns the
//! exiled card transformed under its owner (CR 400.7, 712.11a). The materials
//! are one card, land or creature type named alone (CR 702.167b), the count
//! one or exactly N. Every other form refuses by shape and the census keeps
//! `Ability::Craft`; 702.167c is not lowered. Mutant branches sit behind
//! `gx_front::toggle`.
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md).

use super::super::{Refusal, args, kind, shape};
use super::{Answer, Hooks};
use crate::json::Value;
use crate::toggle;
use gx_ir::ability::{Ability, Limits};
use gx_ir::cost::{Cost, CostPart, ManaCost};
use gx_ir::effect::{Body, Destination, Effect};
use gx_ir::filter::{Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Zone};
use gx_ir::library::{Chosen, Dest, Library};

/// None: the kinds are accepted through [`exempt`], inside the one shape.
pub const KINDS: &[&str] = &[];

/// This lane's hooks.
pub const HOOKS: Hooks = Hooks {
    ability: Some(ability),
    exempt: Some(exempt),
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

/// Whether kind `k` is one the lowered craft shape carries.
fn exempt(a: &Value, k: &str) -> bool {
    (k == "Ability::Craft" || k.starts_with("Operand::") || k.starts_with("Comparison::"))
        && craft(a).is_some_and(|x| lower(x).is_ok())
}

/// `Craft` to the activated ability (CR 702.167a).
fn lower(x: &Value) -> Result<Ability, Refusal> {
    let mana = mana(x.get("cost").unwrap_or(&Value::Null))?;
    let n = count(x.get("count").unwrap_or(&Value::Null))?;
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
                CostPart::Move {
                    set: ObjSet::Union(vec![battlefield, zone(Zone::Graveyard, me, f)]),
                    count: n,
                    to: exile,
                },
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
                to: Dest::BattlefieldTransformed,
                tapped: false,
                controller: PlayerRef::OwnerOf(ObjRef::SourceCard),
            }))],
            ..Default::default()
        },
    })
}

/// The mana cost of a list of W, U, B, R, G, C pips and one generic amount.
fn mana(c: &Value) -> Result<ManaCost, Refusal> {
    const FORMS: [&str; 6] = [
        "ManaCostW",
        "ManaCostU",
        "ManaCostB",
        "ManaCostR",
        "ManaCostG",
        "ManaCostC",
    ];
    let refuse = || shape("craft cost");
    let mut m = ManaCost::default();
    let mut generic = false;
    let terms = args(c).arr().filter(|t| kind(c) == Some("List") && !t.is_empty());
    for t in terms.ok_or_else(refuse)? {
        let a = args(t);
        if kind(t) != Some("Term") || a.get("family").and_then(Value::str) != Some("ManaSymbol") {
            return Err(refuse());
        }
        let ops = a.get("operands").and_then(Value::arr).unwrap_or(&[]);
        let form = a.get("form").and_then(Value::str).ok_or_else(refuse)?;
        match (form, ops) {
            ("ManaCostGeneric", [n]) if kind(n) == Some("Integer") && !generic => {
                let n = args(n).int().and_then(|n| u8::try_from(n).ok());
                m.generic = n.ok_or_else(refuse)?;
                generic = true;
            }
            (_, []) => {
                let i = FORMS.iter().position(|x| *x == form).ok_or_else(refuse)?;
                let p = m.pips.get_mut(i).ok_or_else(refuse)?;
                *p = p.checked_add(1).ok_or_else(refuse)?;
            }
            _ => return Err(refuse()),
        }
    }
    Ok(m)
}

/// How many materials: one when the count is null, `["Equal", n]` for n.
fn count(c: &Value) -> Result<u8, Refusal> {
    let refuse = || shape("craft count");
    if matches!(c, Value::Null) {
        return Ok(1);
    }
    let [op, n] = c.arr().ok_or_else(refuse)? else {
        return Err(refuse());
    };
    if op.str() != Some("Equal") || kind(n) != Some("Constant") {
        return Err(refuse());
    }
    args(n)
        .int()
        .and_then(|n| u8::try_from(n).ok())
        .filter(|n| *n > 0)
        .ok_or_else(refuse)
}

/// The materials' filter: one card type, land type or creature type named
/// alone (CR 702.167b).
fn material(m: &Value) -> Result<Filter, Refusal> {
    let refuse = || shape("craft materials");
    let a = args(m);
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
