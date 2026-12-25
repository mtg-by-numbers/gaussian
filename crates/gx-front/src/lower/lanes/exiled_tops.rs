//! `gx-front::lower::lanes::exiled_tops`: the top card of each library of several players, exiled
//! by one instruction (CR 406.1, 608.2c, 611.2a, 400.7).
//!
//! "Exile the top card of each player's library. You may play those cards ..." is a `Move` of
//! `LibraryTops(players)` to face-up exile (result `r`) and a permission over the cards of `r`.
//! The lane rewrites the move into the `ForEachPlayer` over the same players whose body exiles
//! the top card of the loop's player's library, the form `m1p_impulse` reads with the same
//! permission: each card gets its own mark, so one permission over all the cards and one per
//! card are the same rule. The move is rewritten only right before a permission; anything else
//! keeps the refusal of `LibraryTops` by its kind.

//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use super::m1_thisway::{Swap, body_map_with, with};
use super::m1p_reveal::obj;
use super::{Answer, Hooks};
use crate::json::Value;
use crate::lower::{args, kind};
use gx_ir::ability::Ability;

/// The parser kinds this lane lowers: none globally ([`exempt`] decides per ability).
pub const KINDS: &[&str] = &[];

/// This lane's hooks.
pub const HOOKS: Hooks = Hooks {
    ability: Some(ability),
    exempt: Some(exempt),
    ..Hooks::NONE
};

/// A loop variable no body of the release uses: ids there count from 0.
const EACH: i64 = 0xEF;

/// A member of `v`, or null.
fn field<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

/// A node of kind `k`.
fn node(k: &str, a: Value) -> Value {
    obj(&[("kind", Value::Str(k.into())), ("args", a)])
}

/// An ability with such a move: lowered from the copy with loops.
fn ability(a: &Value) -> Answer<Ability> {
    match body_map_with(a, &rewrite) {
        Ok(Some(c)) => Some(super::m1_thisway::lowered_copy(a, &c)),
        Ok(None) => None,
        Err(e) => Some(Err(e)),
    }
}

/// Whether ability `a` is one this lane rewrites: no top cards of several players are left.
fn exempt(a: &Value, k: &str) -> bool {
    k == "ObjectSet::LibraryTops"
        && matches!(body_map_with(a, &rewrite), Ok(Some(c)) if !holds(&c))
}

/// Whether `v` holds a `LibraryTops`.
fn holds(v: &Value) -> bool {
    match v {
        Value::Obj(m) => kind(v) == Some("LibraryTops") || m.iter().any(|(_, x)| holds(x)),
        Value::Arr(xs) => xs.iter().any(holds),
        _ => false,
    }
}

/// The instructions with each such move as a loop; `None` when there is none.
fn rewrite(ins: &[Value], _lead: usize) -> Swap<Vec<Value>> {
    let mut out = ins.to_vec();
    let mut changed = false;
    for i in 1..ins.len() {
        if let Some(new) = each(&ins[i - 1]).filter(|_| permits(&ins[i])) {
            out[i - 1] = new;
            changed = true;
        }
    }
    Ok(changed.then_some(out))
}

/// Whether `v` lets a player play cards.
fn permits(v: &Value) -> bool {
    let op = field(args(v), "operation");
    let changes = field(args(op), "changes").arr().unwrap_or(&[]);
    kind(op) == Some("CreateContinuousEffect")
        && changes.iter().any(|c| args(c).get("PlayPermission").is_some())
}

/// The loop of a `Move` of the top card of each library.
fn each(v: &Value) -> Option<Value> {
    let a = args(v);
    let op = a.get("operation").filter(|o| kind(o) == Some("Move"))?;
    let tops = args(op).get("objects").filter(|s| kind(s) == Some("LibraryTops"))?;
    args(op).get("destination")?.get("Exile")?;
    // The wrong engine of `ExiledTopsOfEveryPlayer`: your own library loses its top card too.
    let all = node("All", Value::Null);
    let players = match crate::toggle::on("exiled-tops-of-every-player") {
        true => &all,
        false => args(tops),
    };
    let one = node("One", node("Bound", Value::Int(EACH)));
    let scope = obj(&[("players", one), ("zone", Value::Str("Library".into()))]);
    let library = obj(&[
        ("filter", obj(&[("kind", Value::Str("Any".into()))])),
        ("kind", Value::Str("Card".into())),
        ("scope", obj(&[("Players", scope)])),
    ]);
    let top = obj(&[
        ("count", node("Constant", Value::Int(1))),
        ("from", Value::Str("Top".into())),
        ("objects", node("Zone", library)),
    ]);
    crate::fields::consume(tops, "CR 608.2c: the top card of each of these players, one each");
    let moved = node("Move", with(args(op), "objects", node("Take", top)));
    let body = with(v, "args", with(a, "operation", moved));
    let parts = [
        ("binding", Value::Int(EACH)),
        ("body", obj(&[("instructions", Value::Arr(vec![body]))])),
        ("in_chosen_direction", Value::Bool(false)),
        ("players", players.clone()),
    ];
    Some(node("ForEachPlayer", obj(&parts)))
}
