//! `gx-front::lower::lanes::m1_z6`: the M1Z-6 lane's lowering (CR 607.2a,
//! 611.3a, 613.4b, 613.1d).
//!
//! The imprint creature's one conditional static, "as long as a card exiled
//! with this is a creature card, its power and toughness and creature types
//! are those of the last creature card exiled with it":
//! `Conditional { condition: CountObjects(creature cards exiled with the
//! source) > 0, then: [Static over the source: SetBasePowerToughness (power
//! of `LastLinkedExile`), SetBasePowerToughness (toughness of it),
//! CreatureTypesOf { Add, LastLinkedExile }] }` lowers to one static over the
//! source with `StaticCond::LinkedCreatureCard(0)` and the changes
//! `SetPtFromLinked(0)`, `AddTypesFromLinked(0)` (link 0: the face's first link,
//! the one `core_link` and `gx-compile::routine::linked` use).
//!
//! Only that exact shape lowers; the same condition over any other changes
//! (another mode, another object, another property) refuses as
//! `shape:linked creature static`. The kinds the shape carries are exempted
//! inside that one ability ([`exempt`]); a card with them anywhere else is
//! still refused.

use super::super::{args, kind, shape};
use super::{Answer, Hooks};
use crate::json::Value;
use gx_ir::ability::Ability;
use gx_ir::change::Change;
use gx_ir::statics::{Scope, StaticAbility, StaticCond};

/// The parser kinds this lane lowers (joined to `lower::lowered`): none
/// globally, the ones it reads are exempted per ability ([`exempt`]).
pub const KINDS: &[&str] = &[];

/// This lane's hooks: the `Conditional` ability and its kind exemption.
pub const HOOKS: Hooks = Hooks {
    ability: Some(conditional),
    exempt: Some(exempt),
    ..Hooks::NONE
};

fn str_of<'a>(v: &'a Value, key: &str) -> Option<&'a str> {
    v.get(key).and_then(Value::str)
}

/// `v` is `{kind, args: <a string>}` of kind `k` with that string.
fn tagged(v: &Value, k: &str, a: &str) -> bool {
    kind(v) == Some(k) && args(v).str() == Some(a)
}

/// `v` is the source object.
fn source(v: &Value) -> bool {
    kind(v) == Some("Source")
}

/// "A creature card exiled with this" as a zone: creature cards in exile
/// linked to the source.
fn creature_cards_exiled_with(z: &Value) -> bool {
    let a = args(z);
    let f = args(a.get("filter").unwrap_or(&Value::Null));
    kind(z) == Some("Zone")
        && str_of(a, "kind") == Some("Card")
        && a.get("scope")
            .and_then(|s| s.get("Shared"))
            .and_then(Value::str)
            == Some("Exile")
        && kind(a.get("filter").unwrap_or(&Value::Null)) == Some("AllOf")
        && matches!(f.arr(), Some([t, w])
            if tagged(t, "CardType", "Creature")
                && kind(w) == Some("ExiledWith")
                && source(args(w)))
}

/// "A card exiled with this is a creature card": the count of them is above 0.
fn condition(c: &Value) -> bool {
    let a = args(c);
    let (Some(left), Some(test)) = (a.get("left"), a.get("test")) else {
        return false;
    };
    let t = args(test);
    kind(c) == Some("Compare")
        && kind(left) == Some("CountObjects")
        && creature_cards_exiled_with(args(left))
        && kind(test) == Some("Compare")
        && str_of(t, "comparison") == Some("Greater")
        && t.get("value").is_some_and(|v| {
            kind(v) == Some("Constant") && args(v) == &Value::Int(0)
        })
}

/// The last creature card exiled with the source.
fn last_linked(o: &Value) -> bool {
    let a = args(o);
    kind(o) == Some("LastLinkedExile")
        && a.get("source").is_some_and(source)
        && a.get("filter").is_some_and(|f| tagged(f, "CardType", "Creature"))
}

/// `v` is that card's `property` as it last existed.
fn property(v: Option<&Value>, property: &str) -> bool {
    let Some(v) = v else { return false };
    let a = args(v);
    kind(v) == Some("ObjectProperty")
        && str_of(a, "property") == Some(property)
        && str_of(a, "information") == Some("CurrentOrLastKnown")
        && a.get("object").is_some_and(last_linked)
}

/// The three changes, in printed order: power, toughness, creature types.
fn changes(cs: &[Value]) -> bool {
    let [p, t, ty] = cs else { return false };
    let (pa, ta, tya) = (args(p), args(t), args(ty));
    kind(p) == Some("SetBasePowerToughness")
        && property(pa.get("power"), "Power")
        && crate::lower::null(pa.get("toughness"))
        && kind(t) == Some("SetBasePowerToughness")
        && crate::lower::null(ta.get("power"))
        && property(ta.get("toughness"), "Toughness")
        && kind(ty) == Some("CreatureTypesOf")
        && str_of(tya, "mode") == Some("Add")
        && tya.get("object").is_some_and(last_linked)
}

/// The one static of the `then` list when it is this lane's shape.
fn then_shape(then: &[Value]) -> bool {
    let [one] = then else { return false };
    let a = args(one);
    kind(one) == Some("Static")
        && str_of(a, "kind") == Some("Ordinary")
        && a.get("affected")
            .and_then(|s| s.get("Objects"))
            .is_some_and(|o| kind(o) == Some("One") && source(args(o)))
        && a.get("changes").and_then(Value::arr).is_some_and(changes)
}

/// The `Conditional` argument object of `a` when its condition is this
/// lane's.
fn shaped(a: &Value) -> Option<&Value> {
    if kind(a) != Some("Conditional") {
        return None;
    }
    let x = args(a);
    condition(x.get("condition")?).then_some(x)
}

/// Exempt the kinds this shape carries inside the one ability.
fn exempt(a: &Value, k: &str) -> bool {
    matches!(k, "Change::CreatureTypesOf" | "ObjectRef::LastLinkedExile")
        && shaped(a).is_some()
}

/// One `Conditional` ability: this lane's shape lowers, any other is left to
/// the shared lowering.
fn conditional(a: &Value) -> Answer<Ability> {
    let x = shaped(a)?;
    let otherwise = x.get("otherwise").unwrap_or(&Value::Null);
    if !matches!(otherwise, Value::Null) && otherwise.arr().is_none_or(|o| !o.is_empty()) {
        return Some(Err(shape("conditional otherwise")));
    }
    let then = x.get("then").and_then(Value::arr).unwrap_or(&[]);
    if !then_shape(then) {
        return Some(Err(shape("linked creature static")));
    }
    Some(Ok(Ability::Static(StaticAbility {
        scope: Scope::This,
        changes: vec![Change::SetPtFromLinked(0), Change::AddTypesFromLinked(0)],
        cond: Some(StaticCond::LinkedCreatureCard(0)),
    })))
}
