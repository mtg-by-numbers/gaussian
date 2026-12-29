//! `gx-front::lower::other_made`: "each other" in an instant or sorcery (CR 109.2, 608.2c).
//!
//! The release writes "other" as "not the source". A spell is no permanent (CR 110.1), so among
//! permanents that leaves nothing out: a spell that creates a token and then acts on "each other"
//! one means other than the token it just created. [`spell`] says so in the words the release has
//! for it (`InSet(Created(k))`), which `filter::beside` reads for every kind of source.
//! With nothing created before it, "other" names nobody known and is refused by name.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md).

use super::lanes::m1_t4::{field_mut, node, raw};
use super::{Refusal, shape};
use crate::json::Value;

/// Members with abilities of another object: "the source" there is that object.
const NOT_ITS_OWN: [&str; 3] = ["recipe", "abilities", "changes"];

/// Whether `v` is of kind `k`. Every look here is [`raw`]: this module only asks, so a member no
/// lowering reads still counts as unread.
fn is(v: &Value, k: &str) -> bool {
    raw(v, "kind").and_then(Value::str) == Some(k)
}

/// Whether `f` is "not the source".
fn is_other(f: &Value) -> bool {
    let same = raw(f, "args").filter(|_| is(f, "Not"));
    let one = same.filter(|s| is(s, "SameObject"));
    one.and_then(|s| raw(s, "args"))
        .is_some_and(|o| is(o, "Source"))
}

/// The clauses of the filter of a set of permanents `v`, `None` for every other node.
fn clauses(v: &mut Value) -> Option<&mut [Value]> {
    let scope = raw(v, "args").and_then(|a| raw(a, "scope"));
    let zone = scope.and_then(|s| raw(s, "Shared")).and_then(Value::str);
    if !is(v, "Zone") || zone != Some("Battlefield") {
        return None;
    }
    let f = field_mut(field_mut(v, "args")?, "filter")?;
    if !is(f, "AllOf") {
        return Some(std::slice::from_mut(f));
    }
    match field_mut(f, "args")? {
        Value::Arr(xs) => Some(xs),
        _ => None,
    }
}

/// Puts `made`, the objects created before, in the place of the source in each "other" under `v`;
/// how many there were.
fn put(v: &mut Value, made: &Value) -> usize {
    let mut n = 0;
    for f in clauses(v).into_iter().flatten().filter(|f| is_other(f)) {
        *f = node("Not", node("InSet", made.clone()));
        n += 1;
    }
    n + match v {
        Value::Arr(xs) => xs.iter_mut().map(|x| put(x, made)).sum::<usize>(),
        Value::Obj(kv) => kv
            .iter_mut()
            .filter(|(k, _)| !NOT_ITS_OWN.contains(&k.as_str()))
            .map(|(_, x)| put(x, made))
            .sum(),
        _ => 0,
    }
}

/// The spell ability `x` with each "other" permanent read as other than what the instruction before
/// it created; `None` when it says no such thing.
pub(super) fn spell(x: &Value) -> Option<Result<Value, Refusal>> {
    let mut copy = x.clone();
    let mut made: Option<Result<Value, Refusal>> = None;
    let mut unknown = 0;
    let mut n = 0;
    if let Some(Value::Arr(list)) =
        field_mut(&mut copy, "body").and_then(|b| field_mut(b, "instructions"))
    {
        for at in 0..list.len() {
            match &made {
                Some(Ok(m)) => n += put(&mut list[at], m),
                // A place that has no number is refused only where an "other" asks for it.
                Some(Err(e)) => {
                    if put(&mut list[at], &Value::Null) > 0 {
                        return Some(Err(e.clone()));
                    }
                }
                None => unknown += put(&mut list[at], &Value::Null),
            }
            let does = raw(&list[at], "args").and_then(|d| raw(d, "operation"));
            if does.is_some_and(|o| is(o, "CreateTokens")) {
                // The set is named by the effect that makes it, as every reader of it does.
                let k = super::results::start(&list[..at])
                    .and_then(|k| i64::try_from(k).map_err(|_| shape("created objects")));
                made = Some(k.map(|k| node("Created", Value::Int(k))));
            }
        }
    }
    // The modes of a modal spell: none creates a token and then names the others.
    if let Some(a) = field_mut(&mut copy, "announcement") {
        unknown += put(a, &Value::Null);
    }
    match (unknown, n) {
        (0, 0) => None,
        (0, _) => Some(Ok(copy)),
        _ => Some(Err(shape("other than a spell"))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// "[Create a token, then] put a counter on each other permanent."
    fn said(first: &str) -> Value {
        let on = r#"{"kind":"Zone","args":{"scope":{"Shared":"Battlefield"},"filter":{"kind":"AllOf","args":[{"kind":"Token"},{"kind":"Not","args":{"kind":"SameObject","args":{"kind":"Source"}}}]}}}"#;
        let text = format!(
            r#"{{"body":{{"instructions":[{first}{{"kind":"Effect","args":{{"result":9,"operation":{{"kind":"PutCounters","args":{on}}}}}}}]}}}}"#
        );
        crate::json::parse(text.as_bytes()).unwrap()
    }

    #[test]
    fn other_is_other_than_the_created_and_refused_without_one() {
        let make = r#"{"kind":"Effect","args":{"result":3,"operation":{"kind":"CreateTokens"}}},"#;
        let mut copy = spell(&said(make)).unwrap().unwrap();
        // No "other" is left to put anything in the place of.
        assert_eq!(put(&mut copy, &Value::Null), 0);
        assert_eq!(
            spell(&said("")),
            Some(Err("shape:other than a spell".into()))
        );
        assert_eq!(spell(&Value::Null), None);
    }
}
