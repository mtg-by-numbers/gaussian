//! `gx-front::lower::lanes::m1p_loyalty`: the M1P-9 lane's lowering: loyalty
//! abilities (CR 606) and a planeswalker's printed loyalty (CR 306.5b).
//!
//! - A `Loyalty` cost part of a constant `+N`, `0` or `-N` (CR 606.4, 118.3)
//!   lowers to [`CostPart::Loyalty`]; the `-X` shape (`Multiply` of `-1` and
//!   the announced X) lowers to [`CostPart::LoyaltyX`], which the compiler
//!   emits as the announced-X loyalty leg (CR 107.3a). Any other amount, or
//!   one outside `i8`, refuses `shape:loyalty cost`.
//! - A planeswalker face with a constant printed loyalty gets the intrinsic
//!   entry replacement CR 306.5b states ("This permanent enters with a number
//!   of loyalty counters on it equal to its printed loyalty number"): an
//!   [`Ability::Enter`] of that many loyalty counters, after its printed
//!   abilities. A printed loyalty that is not a constant from 0 to 255
//!   refuses `shape:printed loyalty`.
//! - The `LoyaltyCounter` counter name is [`Counter::Loyalty`] wherever a
//!   counter kind lowers (`lower::counter::kind`; CR 122.1, 306.5b).
//!
//! The once-per-turn and main-phase timing (CR 606.3) and the payability of a
//! negative cost (CR 606.6) are the engine's loyalty cost legs
//! (`gx-core::control::activate::costs::loyalty`), which the compiler emits for
//! [`CostPart::Loyalty`].

use super::Hooks;
use crate::json::Value;
use crate::lower::{Refusal, args, kind, shape};
use gx_ir::ability::Ability;
use gx_ir::card::Card;
use gx_ir::cost::CostPart;
use gx_ir::effect::Counter;
use gx_ir::enter::Entry;
use gx_ir::filter::CardType;
use gx_ir::value::Value as Num;

/// The parser kinds this lane lowers (joined to `lower::lowered`).
pub const KINDS: &[&str] = &["CostPart::Loyalty", "CounterName::LoyaltyCounter"];

/// This lane's hooks: each set hook is asked before the shared lowering,
/// and its `None` leaves today's lowering and refusal.
pub const HOOKS: Hooks = Hooks {
    cost_part: Some(cost_part),
    ..Hooks::NONE
};

/// A `Loyalty` cost part (CR 606.4); `None` for every other part.
fn cost_part(op: &str, a: &Value) -> Option<Result<CostPart, Refusal>> {
    (op == "Loyalty").then(|| loyalty_cost(a))
}

/// The loyalty cost amount `a`: a constant `+N`, `0` or `-N`, or `-X`.
fn loyalty_cost(a: &Value) -> Result<CostPart, Refusal> {
    match kind(a) {
        Some("Constant") => args(a)
            .int()
            .and_then(|n| i8::try_from(n).ok())
            .map(CostPart::Loyalty)
            .ok_or_else(|| shape("loyalty cost")),
        Some("Multiply") => match args(a).arr() {
            Some([l, r])
                if kind(l) == Some("Constant")
                    && args(l).int() == Some(-1)
                    && kind(r) == Some("AnnouncedX") =>
            {
                Ok(CostPart::LoyaltyX)
            }
            _ => Err(shape("loyalty cost")),
        },
        _ => Err(shape("loyalty cost")),
    }
}

/// CR 306.5b: a planeswalker face's intrinsic entry with its printed loyalty
/// in loyalty counters, pushed after its printed abilities; `face` is the
/// reading's card (its `characteristics.loyalty`). Not a planeswalker: no
/// change.
pub fn intrinsic(card: &mut Card, face: &Value) -> Result<(), Refusal> {
    if !card.is(CardType::Planeswalker) {
        return Ok(());
    }
    let printed = face
        .get("characteristics")
        .and_then(|c| c.get("loyalty"))
        .unwrap_or(&Value::Null);
    let n = (kind(printed) == Some("Constant"))
        .then(|| args(printed).int())
        .flatten()
        .filter(|n| (0..=255).contains(n))
        .ok_or_else(|| shape("printed loyalty"))?;
    // Wrong lowerings (scenario mutants): no loyalty entry, or one counter.
    let n = if crate::toggle::on("printed-loyalty-is-one") {
        1
    } else {
        n
    };
    if !crate::toggle::on("printed-loyalty-dropped") {
        card.abilities.push(Ability::Enter(Box::new(Entry {
            counters: vec![(Counter::Loyalty, Num::Fixed(n as i32))],
            ..Entry::default()
        })));
    }
    // Wrong lowering: the face is no planeswalker, so 0 loyalty never puts it
    // into its owner's graveyard (CR 704.5i).
    if crate::toggle::on("no-loyalty-check") {
        card.types.retain(|t| *t != CardType::Planeswalker);
    }
    Ok(())
}

/// CR 310.4b: a battle face's intrinsic entry with its printed defense in
/// defense counters, pushed after its printed abilities. The release writes a
/// printed defense as a bare integer in `characteristics.defense`. A battle
/// whose defense is missing or outside 0 to 255 refuses `shape:printed
/// defense`. Not a battle: no change.
pub fn intrinsic_defense(card: &mut Card, face: &Value) -> Result<(), Refusal> {
    // Wrong lowering (scenario mutant): the printed defense is never read, the
    // drop #4242 fixed; the census's field tally names it (#3536).
    if !card.is(CardType::Battle) || crate::toggle::on("printed-defense-dropped") {
        return Ok(());
    }
    let n = face
        .get("characteristics")
        .and_then(|c| c.get("defense"))
        .and_then(Value::int)
        .filter(|n| (0..=255).contains(n))
        .ok_or_else(|| shape("printed defense"))?;
    card.abilities.push(Ability::Enter(Box::new(Entry {
        counters: vec![(Counter::Defense, Num::Fixed(n as i32))],
        ..Entry::default()
    })));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(s: &str) -> Value {
        crate::json::parse(s.as_bytes()).expect("json")
    }

    #[test]
    fn constant_costs_lower_with_their_sign() {
        for (s, n) in [("1", 1), ("0", 0), ("-7", -7)] {
            let v = parse(&format!(r#"{{"args":{s},"kind":"Constant"}}"#));
            assert_eq!(cost_part("Loyalty", &v), Some(Ok(CostPart::Loyalty(n))));
        }
    }

    #[test]
    fn minus_x_lowers_and_other_shapes_refuse() {
        let x = parse(
            r#"{"args":[{"args":-1,"kind":"Constant"},{"kind":"AnnouncedX"}],"kind":"Multiply"}"#,
        );
        assert_eq!(cost_part("Loyalty", &x), Some(Ok(CostPart::LoyaltyX)));
        let big = parse(r#"{"args":300,"kind":"Constant"}"#);
        assert_eq!(
            cost_part("Loyalty", &big),
            Some(Err("shape:loyalty cost".into()))
        );
        assert_eq!(cost_part("Mana", &big), None);
    }

    #[test]
    fn a_planeswalker_enters_with_its_printed_loyalty() {
        let mut card = Card {
            types: vec![CardType::Planeswalker],
            ..Card::default()
        };
        let face = parse(r#"{"characteristics":{"loyalty":{"args":4,"kind":"Constant"}}}"#);
        intrinsic(&mut card, &face).expect("lowers");
        let [Ability::Enter(e)] = card.abilities.as_slice() else {
            panic!("one entry ability: {:?}", card.abilities);
        };
        assert_eq!(e.counters, vec![(Counter::Loyalty, Num::Fixed(4))]);
        let x = parse(r#"{"characteristics":{"loyalty":{"kind":"AnnouncedX"}}}"#);
        let mut c2 = Card {
            types: vec![CardType::Planeswalker],
            ..Card::default()
        };
        assert_eq!(
            intrinsic(&mut c2, &x),
            Err("shape:printed loyalty".to_owned())
        );
        let mut creature = Card::default();
        intrinsic(&mut creature, &face).expect("no change");
        assert!(creature.abilities.is_empty());
    }

    #[test]
    fn a_battle_enters_with_its_printed_defense() {
        let battle = || Card {
            types: vec![CardType::Battle],
            ..Card::default()
        };
        let face = parse(r#"{"characteristics":{"defense":4}}"#);
        let mut card = battle();
        intrinsic_defense(&mut card, &face).expect("lowers");
        let [Ability::Enter(e)] = card.abilities.as_slice() else {
            panic!("one entry ability: {:?}", card.abilities);
        };
        assert_eq!(e.counters, vec![(Counter::Defense, Num::Fixed(4))]);
        for bad in [
            r#"{"characteristics":{"defense":null}}"#,
            r#"{"characteristics":{}}"#,
            r#"{"characteristics":{"defense":256}}"#,
            r#"{"characteristics":{"defense":-1}}"#,
        ] {
            assert_eq!(
                intrinsic_defense(&mut battle(), &parse(bad)),
                Err("shape:printed defense".to_owned())
            );
        }
        let mut creature = Card::default();
        intrinsic_defense(&mut creature, &face).expect("no change");
        assert!(creature.abilities.is_empty());
    }
}
