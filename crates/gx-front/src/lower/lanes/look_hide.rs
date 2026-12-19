//! `gx-front::lower::lanes::look_hide`: an activated ability whose whole body
//! looks at its controller's top card and exiles that card face down (CR
//! 701.20e, 406.3, 607.2a).
//!
//! | Body (its instructions, nothing else) | Lowers to | CR |
//! |---|---|---|
//! | `LookAt(you, Take(1, Top, your library))`, then `Move(the same Take -> Exile, face down)` | `Library::Hideaway { n: 1, link: 0 }` | 701.20e, 406.3, 607.2a |
//!
//! Hideaway with one card is the same instruction: the controller looks at
//! their top card and exiles it face down, linked to the ability's source, so
//! that only they know it (CR 406.3) and another ability of the source reads
//! it as a card exiled with it (`ExiledWith(Source)`, link 0, CR 607.2a); an
//! empty library exiles nothing. With one card there is no rest to put on the
//! bottom. Any other count, library, destination, visibility, arrival,
//! qualifier or further instruction keeps the shared refusal by kind. Wrong
//! lowering (scenario mutant `look-hide-exiles-face-up`): the card is exiled
//! face up, read by no link.
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use super::m1_thisway::body_map_with;
use super::{Answer, Hooks};
use crate::json::Value;
use crate::lower::ability::ability as lower_ability;
use crate::lower::{args, empty, kind};
use gx_ir::ability::Ability;
use gx_ir::effect::Effect;
use gx_ir::filter::PlayerRef;
use gx_ir::library::Library;
use gx_ir::value::Value as Num;

/// The parser kinds this lane lowers everywhere they appear: none (each is
/// lowered only inside a matched body, [`exempt`]).
pub const KINDS: &[&str] = &[];

/// The kinds a matched body holds that the shared lowering refuses.
const BODY_KINDS: [&str; 3] = ["Operation::LookAt", "ObjectSet::Take", "SequenceEnd::Top"];

/// This lane's hooks.
pub const HOOKS: Hooks = Hooks {
    ability: Some(ability),
    effect: Some(effect),
    exempt: Some(exempt),
    ..Hooks::NONE
};

fn field<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

/// The operation kind and arguments of an `Effect` instruction.
fn op(inst: &Value) -> Option<(&str, &Value)> {
    if kind(inst) != Some("Effect") {
        return None;
    }
    let o = field(args(inst), "operation");
    Some((kind(o)?, args(o)))
}

/// `Take(1, Top, the cards of your library)`.
fn top_card_of_yours(v: &Value) -> bool {
    let a = args(v);
    let n = field(a, "count");
    let z = field(a, "objects");
    let za = args(z);
    let scope = field(field(za, "scope"), "Players");
    let who = field(scope, "players");
    kind(v) == Some("Take")
        && field(a, "from").str() == Some("Top")
        && kind(n) == Some("Constant")
        && args(n).int() == Some(1)
        && kind(z) == Some("Zone")
        && field(za, "kind").str() == Some("Card")
        && kind(field(za, "filter")) == Some("Any")
        && field(scope, "zone").str() == Some("Library")
        && kind(who) == Some("One")
        && kind(args(who)) == Some("AbilityController")
}

/// Whether `ins` is exactly the look and the face-down exile of the same card.
fn matched(ins: &[Value]) -> bool {
    let [look, exile] = ins else {
        return false;
    };
    let (Some(("LookAt", l)), Some(("Move", m))) = (op(look), op(exile)) else {
        return false;
    };
    let took = field(l, "objects");
    let to = field(field(m, "destination"), "Exile");
    let arrival = field(to, "arrival");
    kind(field(l, "player")) == Some("AbilityController")
        && top_card_of_yours(took)
        && field(m, "objects") == took
        && field(to, "visibility").str() == Some("FaceDown")
        && empty(arrival.get("counters"))
        && empty(arrival.get("states"))
        && empty(m.get("qualifiers"))
}

/// The synthetic operation a matched body becomes.
const OP: &str = "GxLookHide";

/// Whether `a` (under any presentation wrapper) is an activated ability.
fn activated(a: &Value) -> bool {
    let mut a = a;
    while kind(a) == Some("WithPresentation") {
        a = field(args(a), "ability");
    }
    kind(a) == Some("Activated")
}

/// `a` with its matched body rewritten to the one synthetic instruction.
fn rewritten(a: &Value) -> Option<Value> {
    if !activated(a) {
        return None;
    }
    let one = |ins: &[Value], _: usize| -> Result<Option<Vec<Value>>, crate::lower::Refusal> {
        if !matched(ins) {
            return Ok(None);
        }
        let o = Value::Obj(vec![
            ("kind".to_owned(), Value::Str(OP.into())),
            ("args".to_owned(), Value::Obj(Vec::new())),
        ]);
        let x = Value::Obj(vec![
            ("result".to_owned(), Value::Int(0xffff_ffff)),
            ("operation".to_owned(), o),
        ]);
        Ok(Some(vec![Value::Obj(vec![
            ("kind".to_owned(), Value::Str("Effect".into())),
            ("args".to_owned(), x),
        ])]))
    };
    body_map_with(a, &one).ok().flatten()
}

/// CR 701.20e, 406.3, 607.2a: the ability with its body as one instruction.
fn ability(a: &Value) -> Answer<Ability> {
    rewritten(a).map(|copy| lower_ability(&copy))
}

/// The synthetic instruction: hideaway of one card under link 0. Wrong
/// lowering (scenario mutant): the card is exiled face up, under no link.
fn effect(k: &str, _: &Value) -> Answer<Effect> {
    if k != OP {
        return None;
    }
    Some(Ok(Effect::Library(Box::new(
        if crate::toggle::on("look-hide-exiles-face-up") {
            Library::ExileTop {
                player: PlayerRef::You,
                n: Num::Fixed(1),
            }
        } else {
            Library::Hideaway { n: 1, link: 0 }
        },
    ))))
}

/// Whether kind `k` inside ability `a` is lowered by this lane's body.
fn exempt(a: &Value, k: &str) -> bool {
    BODY_KINDS.contains(&k) && rewritten(a).is_some()
}
