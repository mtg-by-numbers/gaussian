//! Two cards whose text the pinned grammar release reads without a word the
//! text has (#5109). The decoded abilities of the named Oracle id are corrected
//! before they are lowered; a face whose data no longer has the shape is left
//! alone. From g0.22.4 the data reads both right, so the correction is inert;
//! under the `CardMisreadKept` wrong engine the old readings are put back.
//!
//! | Text | Read as | Corrected to |
//! |---|---|---|
//! | "one or more permanent cards are put into your graveyard" | cards you own, not tokens | and of one of the six permanent types (CR 110.4a, 603.2c) |
//! | "Sacrifice another nontoken creature: Return that card" | the source returns | the object cost part 1 moved returns (CR 400.7j, 608.2k, 603.7c) |

use crate::json::{Value, parse};
use crate::lower::kind;
use crate::ogram::FaceRec;

/// The card that lost "permanent" from its graveyard trigger.
pub const PERMANENT_CARDS: &str = "a3635b3f-839c-4fe5-83a5-7c70e8630184";
/// The card whose "that card" is read as its source.
pub const THAT_CARD: &str = "5144361a-0308-49b8-96e6-c948d4beae09";

/// "A permanent card", as the release reads it where it does (CR 110.4a).
const PERMANENT: &str = r#"{"kind":"AnyOf","args":[{"kind":"CardType","args":"Artifact"},{"kind":"CardType","args":"Battle"},{"kind":"CardType","args":"Creature"},{"kind":"CardType","args":"Enchantment"},{"kind":"CardType","args":"Land"},{"kind":"CardType","args":"Planeswalker"}]}"#;
/// What paying cost part 1 of this activation made of the object it moved.
const PAID: &str = r#"{"kind":"One","args":{"kind":"Query","args":{"index":0,"objects":{"kind":"CostObjects","args":{"component":[1],"payment":"Activation","phase":"After","view":"Performed"}}}}}"#;

/// Member `k` of object `v`.
fn at<'a>(v: &'a mut Value, k: &str) -> Option<&'a mut Value> {
    let Value::Obj(kv) = v else { return None };
    kv.iter_mut().find(|(n, _)| n == k).map(|(_, x)| x)
}

/// Adds the permanent types to the filter of a move of any card to a
/// graveyard; `None` when `v` is not one, or its filter names a card type.
fn permanent(v: &mut Value) -> Option<()> {
    let z = at(v, "ZoneChange")?;
    if at(z, "to")?.str() != Some("Graveyard") {
        return None;
    }
    let Value::Arr(all) = at(at(z, "objects")?, "args")? else {
        return None;
    };
    let typed = |x: &Value| matches!(kind(x), Some("CardType" | "AnyOf"));
    (!all.iter().any(typed)).then_some(())?;
    all.insert(0, parse(PERMANENT.as_bytes()).ok()?);
    Some(())
}

/// Makes a move of the source one of the sacrificed card.
fn that_card(v: &mut Value) -> Option<()> {
    if kind(v) != Some("Move") {
        return None;
    }
    let o = at(at(v, "args")?, "objects")?;
    if kind(o) != Some("One") || kind(at(o, "args")?) != Some("Source") {
        return None;
    }
    *o = parse(PAID.as_bytes()).ok()?;
    Some(())
}

/// Takes the permanent types back out of the filter of a move to a graveyard:
/// the reading to g0.22.0, for the wrong engine of `CardMisreadKept`.
fn unpermanent(v: &mut Value) -> Option<()> {
    let z = at(v, "ZoneChange")?;
    if at(z, "to")?.str() != Some("Graveyard") {
        return None;
    }
    let Value::Arr(all) = at(at(z, "objects")?, "args")? else {
        return None;
    };
    let six = |x: &Value| {
        kind(x) == Some("AnyOf")
            && x.get("args")
                .and_then(Value::arr)
                .is_some_and(|m| m.len() == 6)
    };
    let i = all.iter().position(six)?;
    all.remove(i);
    Some(())
}

/// Makes a move of the sacrificed card one of the source again: the reading to
/// g0.22.0, for the wrong engine of `CardMisreadKept`.
fn unthat_card(v: &mut Value) -> Option<()> {
    if kind(v) != Some("Move") {
        return None;
    }
    let o = at(at(v, "args")?, "objects")?;
    let paid = o
        .get("args")
        .and_then(|q| crate::lower::filter::paid_object(q, ("After", "Performed")));
    if kind(o) != Some("One") || paid != Some(1) {
        return None;
    }
    *o = parse(br#"{"kind":"One","args":{"kind":"Source"}}"#).ok()?;
    Some(())
}

/// Applies `f` to every node under `v`; how many it corrected.
fn walk(v: &mut Value, f: fn(&mut Value) -> Option<()>) -> usize {
    if f(v).is_some() {
        return 1;
    }
    match v {
        Value::Arr(xs) => xs.iter_mut().map(|x| walk(x, f)).sum(),
        Value::Obj(kv) => kv.iter_mut().map(|(_, x)| walk(x, f)).sum(),
        _ => 0,
    }
}

/// The face with its misread words corrected, when it is one of the two and
/// its data still has the shape; `None` when nothing is to be corrected.
pub fn fix(f: &FaceRec) -> Option<FaceRec> {
    // The wrong engine of `CardMisreadKept`: the two cards are lowered as the
    // data read them to g0.22.0, which reads them right from g0.22.4.
    let wrong = crate::toggle::on("card-misread-kept");
    let correct = match f.oracle_id.as_str() {
        PERMANENT_CARDS if wrong => unpermanent,
        THAT_CARD if wrong => unthat_card,
        _ if wrong => return None,
        PERMANENT_CARDS => permanent,
        THAT_CARD => that_card,
        _ => return None,
    };
    let mut card = f.card.clone();
    (walk(at(&mut card, "abilities")?, correct) > 0).then(|| FaceRec { card, ..f.clone() })
}
