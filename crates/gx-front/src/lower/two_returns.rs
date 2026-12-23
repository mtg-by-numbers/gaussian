//! `gx-front::lower::two_returns`: one card's "return up to one creature card
//! and up to one land card from your graveyard to your hand" (CR 608.2c, 608.2d).
//!
//! **Known wrong: two moves instead of one (#6988).** The words return both
//! cards together. The IR's card pick (`ChooseCards`) moves what it picks at
//! once, so "pick, pick, then one move" has no form, and this reads the
//! instruction as two optional returns, one after the other: an ability that
//! triggers when cards leave the graveyard together sees two events. It is
//! kept so the card plays as it did before the release that read it as one
//! move. Do not copy it: only this shape is matched, whole, and any other pair
//! of picks with one move keeps its refusal (`Operation::ChooseObjects`).
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::lanes::Answer;
use super::lanes::m1_thisway::{lowered_copy, own_ins, with};
use super::{args, kind};
use crate::json::{self, Value};
use gx_ir::ability::Ability;

/// The three instructions, as the release writes them.
const TOGETHER: &str = r#"[
{"kind":"Effect","args":{"result":0,"operation":{"kind":"ChooseObjects","args":{"constraints":[],"count":{"UpTo":{"kind":"Constant","args":1}},"objects":{"kind":"Zone","args":{"filter":{"kind":"CardType","args":"Creature"},"kind":"Card","scope":{"Players":{"players":{"kind":"One","args":{"kind":"AbilityController"}},"zone":"Graveyard"}}}},"player":{"kind":"AbilityController"}}}}},
{"kind":"Effect","args":{"result":1,"operation":{"kind":"ChooseObjects","args":{"constraints":[],"count":{"UpTo":{"kind":"Constant","args":1}},"objects":{"kind":"Zone","args":{"filter":{"kind":"AllOf","args":[{"kind":"CardType","args":"Land"},{"kind":"Not","args":{"kind":"InSet","args":{"kind":"Selected","args":0}}}]},"kind":"Card","scope":{"Players":{"players":{"kind":"One","args":{"kind":"AbilityController"}},"zone":"Graveyard"}}}},"player":{"kind":"AbilityController"}}}}},
{"kind":"Effect","args":{"result":4294967294,"operation":{"kind":"Move","args":{"destination":{"OwnersHand":{"counters":[],"states":[]}},"objects":{"kind":"Union","args":[{"kind":"Selected","args":0},{"kind":"Selected","args":1}]},"qualifiers":[]}}}}
]"#;

/// The same picks, each with a move of its own (#6988).
const APART: &str = r#"[
{"kind":"Optional","args":{"decider":{"kind":"AbilityController"},"body":{"instructions":[
{"kind":"Effect","args":{"result":0,"operation":{"kind":"ChooseObjects","args":{"constraints":[],"count":{"AsManyAsCan":{"kind":"Constant","args":1}},"objects":{"kind":"Zone","args":{"filter":{"kind":"CardType","args":"Creature"},"kind":"Card","scope":{"Players":{"players":{"kind":"One","args":{"kind":"AbilityController"}},"zone":"Graveyard"}}}},"player":{"kind":"AbilityController"}}}}},
{"kind":"Effect","args":{"result":4294967294,"operation":{"kind":"Move","args":{"destination":{"OwnersHand":{"counters":[],"states":[]}},"objects":{"kind":"Selected","args":0},"qualifiers":[]}}}}]}}},
{"kind":"Optional","args":{"decider":{"kind":"AbilityController"},"body":{"instructions":[
{"kind":"Effect","args":{"result":1,"operation":{"kind":"ChooseObjects","args":{"constraints":[],"count":{"AsManyAsCan":{"kind":"Constant","args":1}},"objects":{"kind":"Zone","args":{"filter":{"kind":"CardType","args":"Land"},"kind":"Card","scope":{"Players":{"players":{"kind":"One","args":{"kind":"AbilityController"}},"zone":"Graveyard"}}}},"player":{"kind":"AbilityController"}}}}},
{"kind":"Effect","args":{"result":4294967293,"operation":{"kind":"Move","args":{"destination":{"OwnersHand":{"counters":[],"states":[]}},"objects":{"kind":"Selected","args":1},"qualifiers":[]}}}}]}}}
]"#;

/// The optional mill `a` starts with and the three instructions after it, when
/// they are [`TOGETHER`] and nothing else is there.
fn matched(a: &Value) -> Option<(&Value, &[Value])> {
    let [mill, last @ ..] = own_ins(a) else {
        return None;
    };
    if last.len() != 3 || kind(mill) != Some("Optional") {
        return None;
    }
    let together = json::parse(TOGETHER.as_bytes()).ok()?;
    let whole = together.arr()?.iter().zip(last).all(|(x, y)| same(x, y));
    whole.then_some((mill, last))
}

/// Whether `a`'s `ChooseObjects` are the two this module reads (`lanes::exempt`).
pub(super) fn exempt(a: &Value) -> bool {
    matched(a).is_some()
}

/// `a` lowered with its two returns apart, when it is the shape of [`matched`].
pub(super) fn ability(a: &Value) -> Answer<Ability> {
    let (mill, last) = matched(a)?;
    let apart = json::parse(APART.as_bytes()).ok()?;
    let mut ins = vec![mill.clone()];
    ins.extend(apart.arr()?.iter().cloned());
    let lowered = lowered_copy(a, &with_ins(a, ins));
    if lowered.is_ok() {
        for i in last {
            crate::fields::consume(i, "#6988: matched whole, read as two returns");
        }
    }
    Some(lowered)
}

/// `a` with its own body's instructions replaced (through a presentation wrapper).
fn with_ins(a: &Value, ins: Vec<Value>) -> Value {
    let x = args(a);
    let (k, inner) = if kind(a) == Some("WithPresentation") {
        (
            "ability",
            with_ins(x.get("ability").unwrap_or(&Value::Null), ins),
        )
    } else {
        let body = x.get("body").unwrap_or(&Value::Null);
        ("body", with(body, "instructions", Value::Arr(ins)))
    };
    with(a, "args", with(x, k, inner))
}

/// Whether two values are equal, whatever order their members come in.
fn same(x: &Value, y: &Value) -> bool {
    match (x, y) {
        (Value::Obj(p), Value::Obj(q)) => {
            p.len() == q.len() && p.iter().all(|(k, v)| y.get(k).is_some_and(|w| same(v, w)))
        }
        (Value::Arr(p), Value::Arr(q)) => {
            p.len() == q.len() && p.iter().zip(q).all(|(v, w)| same(v, w))
        }
        _ => x == y,
    }
}
