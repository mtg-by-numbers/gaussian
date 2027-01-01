//! Conspire (CR 702.78a): an optional additional cost to cast the spell, the
//! tap of two untapped creatures its caster controls that share a colour with
//! the spell, and a trigger of the spell itself when it is cast that copies it
//! if the cost was paid. One printed ability is two: the cost, in the kicker
//! family's shape (`Casting::KickerCost` with a tap leg, paid before the mana,
//! whose bits the trigger reads back as `Cond::Kicked`), and the cast trigger.
//! The colours are the printed mana cost's, read as the face is lowered (a
//! spell whose colour changes on the stack is not followed; a colourless face
//! has no creature to tap and refuses). A face that prints another keyword
//! holding kick bits beside it (CR 702.33d) refuses `engine:mechanic Conspire`.
//! The wrong compile (`cr_keywords_3`) taps creatures of any colour.

use crate::json::Value;
use crate::lower::{Refusal, args, kind, null};
use crate::toggle;
use gx_ir::ability::{Ability, TriggerEvent};
use gx_ir::casting::Casting;
use gx_ir::cost::{Cost, CostPart, ManaCost};
use gx_ir::effect::{Body, CopySpell, Effect};
use gx_ir::filter::{CardType, Colour, Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Zone};
use gx_ir::flow::Cond;
use gx_ir::value::Value as Num;

const REFUSED: &str = "engine:mechanic Conspire";

/// The printed keyword at the head of the ability `a`.
fn name(a: &Value) -> Option<&str> {
    let mut a = a;
    while kind(a) == Some("WithPresentation") {
        a = args(a).get("ability")?;
    }
    let x = args(a);
    match kind(a)? {
        "Mechanic" => x.get("mechanic").and_then(Value::str),
        "CostBranch" => x.get("keyword").and_then(Value::str),
        _ => None,
    }
}

/// Refuses a face that prints conspire twice or beside another keyword that
/// holds kick bits (CR 702.33d).
pub fn check_face(abs: &[Value]) -> Result<(), Refusal> {
    let names: Vec<&str> = abs.iter().filter_map(name).collect();
    let own = names.iter().filter(|n| **n == "Conspire").count();
    let holds = |n: &&str| {
        matches!(
            *n,
            "Kicker"
                | "Multikicker"
                | "Entwine"
                | "Buyback"
                | "Squad"
                | "Offspring"
                | "Casualty"
                | "Bargain"
                | "Replicate"
        )
    };
    if own > 1 || (own == 1 && names.iter().any(holds)) {
        return Err(REFUSED.to_owned());
    }
    Ok(())
}

/// The abilities a printed conspire ability `a` lowers to on a face with mana
/// cost `face`, or `None` when `a` is not one.
pub fn abilities(a: &Value, face: Option<&ManaCost>) -> Option<Result<Vec<Ability>, Refusal>> {
    let mut a = a;
    while kind(a) == Some("WithPresentation") {
        a = args(a).get("ability")?;
    }
    let x = args(a);
    if kind(a) != Some("Mechanic") || x.get("mechanic").and_then(Value::str) != Some("Conspire") {
        return None;
    }
    let plain = null(x.get("amount")) && null(x.get("cost")) && null(x.get("filter"));
    let mask = face.map_or(0, ManaCost::colour_mask);
    Some(if plain && mask != 0 {
        Ok(conspire(mask))
    } else {
        Err(REFUSED.to_owned())
    })
}

/// The cost record and the cast trigger of a conspire spell whose colours are
/// the WUBRG bits `mask`.
fn conspire(mask: u8) -> Vec<Ability> {
    let colours = [Colour::W, Colour::U, Colour::B, Colour::R, Colour::G];
    let shares = Filter::AnyOf(
        colours
            .iter()
            .enumerate()
            .filter(|(i, _)| mask & (1 << i) != 0)
            .map(|(_, c)| Filter::Colour(*c))
            .collect(),
    );
    let creature = Filter::Type(CardType::Creature);
    let filter = if toggle::on("conspire-any-colour") {
        creature
    } else {
        Filter::AllOf(vec![creature, shares])
    };
    let cost = Cost {
        parts: vec![CostPart::TapUntapped {
            count: 2,
            set: ObjSet::Zone {
                zone: Zone::Battlefield,
                players: None,
                filter,
            },
        }],
    };
    let mut effects = vec![Effect::Intervening(Cond::Kicked)];
    if !toggle::on("conspire-never-copies") {
        effects.push(Effect::CopySpell(Box::new(CopySpell {
            spell: ObjRef::Source,
            controller: PlayerRef::You,
            times: Num::Fixed(1),
            retarget: true,
            except: gx_ir::tokens::CopyExcept::default(),
        })));
    }
    vec![
        Ability::Casting(Box::new(Casting::KickerCost(Box::new(cost)))),
        Ability::Triggered {
            event: TriggerEvent::Cast {
                players: PlayerSet::One(PlayerRef::You),
                spells: Filter::SameObject(ObjRef::Source),
            },
            body: Body {
                targets: Vec::new(),
                effects,
                ..Default::default()
            },
        },
    ]
}
