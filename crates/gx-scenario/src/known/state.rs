//! The `state` expectation of `gx-known`: the expected state of each seat as
//! a case gives it, each fact one scenario line
//! ([docs/compliance.md](../../../../docs/compliance.md), "Known results").
//!
//! ```text
//! {"state": {"p0": {"life": 17, "hand": ["A"], "battlefield": ["B", "B"],
//!   "tapped": ["B"], "counters": {"B": {"+1/+1": 2}}, "pt": {"B": [4, 4]}}}}
//! ```
//!
//! A zone list is the whole zone (its size, then each name's count), so a
//! card the engine holds beyond the list is a difference. `tapped`,
//! `untapped`, `counters`, `pt` and `damage` name cards by their setup
//! handle. A key the runner cannot read (`library`, any other) refuses the
//! case by name. A seat, a zone or a life the case does not give is not
//! looked at; [`unread`] says whether a case leaves any out.

use super::{Handles, Res, only_keys};
use crate::dsl::Zone;
use gx_front::json::Value;
use std::collections::BTreeMap;
use std::fmt::Write;

/// The zones of a seat a state may list.
const ZONES: [&str; 5] = ["battlefield", "hand", "graveyard", "exile", "stack"];
/// Every key a seat of a state may carry.
const KEYS: [&str; 9] = [
    "life",
    "battlefield",
    "hand",
    "graveyard",
    "exile",
    "stack",
    "tapped",
    "untapped",
    "counters",
];
const CARD_FACTS: [&str; 2] = ["pt", "damage"];

fn seat_value(e: &Value, p: u8) -> Option<&Value> {
    e.get("state")?.get(&format!("p{p}"))
}

pub(super) fn lines(e: &Value, h: &Handles, t: &mut String) -> Res<()> {
    let state = e.get("state").and_then(Value::obj);
    let state = state.ok_or("`state` is not an object of seats")?;
    let seats: Vec<String> = (0..h.1).map(|p| format!("p{p}")).collect();
    let seats: Vec<&str> = seats.iter().map(String::as_str).collect();
    only_keys(e.get("state").unwrap(), &seats, "the state")?;
    if state.is_empty() {
        return Err("a `state` expectation names no seat".into());
    }
    for p in 0..h.1 {
        if let Some(s) = seat_value(e, p) {
            seat(s, p, h, t)?;
        }
    }
    Ok(())
}

fn seat(s: &Value, p: u8, h: &Handles, t: &mut String) -> Res<()> {
    let mut ok = KEYS.to_vec();
    ok.extend(CARD_FACTS);
    only_keys(s, &ok, &format!("the state of p{p}"))?;
    let who = format!("p{}", p + 1);
    if let Some(v) = s.get("life") {
        let n = v.int().ok_or("`life` is not a number")?;
        writeln!(t, "life {who} {n}").unwrap();
    }
    for z in ZONES {
        if let Some(v) = s.get(z) {
            zone(&who, z, v, h, t)?;
        }
    }
    for (key, word) in [("tapped", "tapped"), ("untapped", "untapped")] {
        for n in names(s, key)? {
            writeln!(t, "{word} {}", h.get(n)?).unwrap();
        }
    }
    for (card, kinds) in obj(s, "counters")? {
        for (kind, n) in kinds.obj().ok_or("`counters` holds a non-object")? {
            let word = !kind.is_empty()
                && kind
                    .chars()
                    .all(|c| c.is_alphanumeric() || "+-/".contains(c));
            let n = n.int().filter(|n| *n >= 0).filter(|_| word);
            let n = n.ok_or("a counter is not a kind and a number")?;
            writeln!(t, "counter {} {kind} {n}", h.get(card)?).unwrap();
        }
    }
    for (card, pt) in obj(s, "pt")? {
        let pt = pt.arr().unwrap_or(&[]);
        let [a, b] = [0, 1].map(|i| pt.get(i).and_then(Value::int));
        let (Some(a), Some(b), 2) = (a, b, pt.len()) else {
            return Err("`pt` is not a power and a toughness".into());
        };
        writeln!(t, "power {0} {a}\ntoughness {0} {b}", h.get(card)?).unwrap();
    }
    for (card, n) in obj(s, "damage")? {
        let n = n
            .int()
            .filter(|n| *n >= 0)
            .ok_or("`damage` is not a number")?;
        writeln!(t, "damage {} {n}", h.get(card)?).unwrap();
    }
    Ok(())
}

fn names<'v>(s: &'v Value, k: &str) -> Res<Vec<&'v str>> {
    s.get(k).map_or(Ok(vec![]), |v| words(v, k))
}

fn words<'v>(v: &'v Value, k: &str) -> Res<Vec<&'v str>> {
    let a = v.arr().ok_or(format!("`{k}` is not a list"))?;
    a.iter()
        .map(|w| w.str().ok_or(format!("`{k}` holds a non-word")))
        .collect()
}

fn obj<'v>(s: &'v Value, k: &str) -> Res<&'v [(String, Value)]> {
    match s.get(k) {
        None => Ok(&[]),
        Some(v) => v.obj().ok_or(format!("`{k}` is not an object")),
    }
}

/// A zone list as the whole zone: its size, then the count of each name.
fn zone(who: &str, z: &str, v: &Value, h: &Handles, t: &mut String) -> Res<()> {
    let list = words(v, z)?;
    let zn = Zone::parse(z).ok_or("not a zone")?;
    let zn = format!("{zn:?}").to_lowercase();
    writeln!(t, "count {who} {zn} {}", list.len()).unwrap();
    let mut each: BTreeMap<&str, usize> = BTreeMap::new();
    for n in &list {
        *each.entry(n).or_default() += 1;
    }
    for (n, k) in each {
        if !h.2.iter().any(|d| d == n) {
            return Err(format!("`{n}` in `{z}` is no card of the case"));
        }
        writeln!(t, "count-named {who} {zn} \"{n}\" {k}").unwrap();
    }
    Ok(())
}

/// Whether a case with a `state` leaves a seat, a life or a zone out: the
/// engine holds such facts and the case does not give them, so they are not
/// looked at. A case with no `state` expectation is not counted.
pub(super) fn unread(case: &Value) -> bool {
    let inline = case
        .get("steps")
        .and_then(Value::arr)
        .unwrap_or(&[])
        .iter()
        .filter(|s| s.get("op").and_then(Value::str) == Some("expect"))
        .flat_map(|s| s.get("facts").and_then(Value::arr).unwrap_or(&[]));
    let top = case
        .get("expect")
        .and_then(Value::arr)
        .unwrap_or(&[])
        .iter();
    let states: Vec<&Value> = inline
        .chain(top)
        .filter(|e| e.get("state").is_some())
        .collect();
    let seats = case.get("seats").and_then(Value::int).unwrap_or(2);
    !states.is_empty()
        && (0..seats as u8).any(|p| {
            ["life", "battlefield", "hand", "graveyard", "exile", "stack"]
                .iter()
                .any(|k| {
                    !states
                        .iter()
                        .any(|e| seat_value(e, p).is_some_and(|s| s.get(k).is_some()))
                })
        })
}
