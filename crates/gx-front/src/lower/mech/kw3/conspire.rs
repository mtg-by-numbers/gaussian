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
use gx_ir::ability::Ability;
use gx_ir::casting::Casting;
use gx_ir::cost::{Cost, CostPart, ManaCost};
use gx_ir::filter::{CardType, Colour, Filter, ObjSet, Zone};
use gx_ir::value::Value as Num;

const REFUSED: &str = "engine:mechanic Conspire";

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
    vec![
        Ability::Casting(Box::new(Casting::KickerCost(Box::new(cost)))),
        super::copy_on_cast(Num::Fixed(1), !toggle::on("conspire-never-copies")),
    ]
}
