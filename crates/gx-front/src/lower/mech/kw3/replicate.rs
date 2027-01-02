//! Replicate (CR 702.56a): an optional additional cost payable any number of
//! times, and a trigger of the spell itself when it is cast that copies it once
//! for each payment. One printed ability is two: the repeatable cost, in the
//! multikicker record's shape (the trigger reads its count back as
//! `Value::Kicks`), and the cast trigger. A copy is never cast, so it reads no
//! payments and makes none more. Only a mana cost lowers; any other cost
//! (a tap, energy, the card's own mana cost), an amount or a filter refuses
//! `engine:mechanic Replicate`. A face that prints another keyword holding kick
//! bits beside it (CR 702.33d) refuses too, so the bits never mean two things.
//! The wrong compiles (`cr_keywords_3`) copy once however often it was paid, or
//! never copy.

use crate::json::Value;
use crate::lower::{Refusal, args, kind, null};
use crate::toggle;
use gx_ir::ability::Ability;
use gx_ir::casting::Casting;
use gx_ir::value::Value as Num;

const REFUSED: &str = "engine:mechanic Replicate";

/// The abilities a printed replicate ability `a` lowers to, or `None` when `a`
/// is not one.
pub fn abilities(a: &Value) -> Option<Result<Vec<Ability>, Refusal>> {
    let mut a = a;
    while kind(a) == Some("WithPresentation") {
        a = args(a).get("ability")?;
    }
    let x = args(a);
    if kind(a) != Some("Mechanic") || x.get("mechanic").and_then(Value::str) != Some("Replicate") {
        return None;
    }
    if !null(x.get("amount")) || !null(x.get("filter")) || null(x.get("cost")) {
        return Some(Err(REFUSED.to_owned()));
    }
    Some(match crate::lower::kicker_branch::kicker(x) {
        Ok(Casting::Kicker(p)) => Ok(vec![
            Ability::Casting(Box::new(Casting::Multikicker(p))),
            trigger(),
        ]),
        _ => Err(REFUSED.to_owned()),
    })
}

/// The cast trigger: if the cost was paid, copy the spell once per payment.
fn trigger() -> Ability {
    let times = if toggle::on("replicate-copies-once") {
        Num::Fixed(1)
    } else {
        Num::Kicks
    };
    super::copy_on_cast(times, !toggle::on("replicate-never-copies"))
}
