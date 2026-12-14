//! The expectation words of `gx-known`: each case's `expect` entry as one
//! scenario `[expect]` line, or the reason it cannot be said
//! ([docs/compliance.md](../../../../docs/compliance.md), "Known results").
//! A word half understood is refused by name here, never guessed.

use super::{EXPECT_KEYS, Handles, Res, only_keys, state, str_of};
use crate::dsl::Zone;
use gx_front::json::Value;
use std::fmt::Write;

pub(super) fn line(e: &Value, h: &Handles, t: &mut String) -> Res<()> {
    let Some((key, extra)) = EXPECT_KEYS.iter().find(|(k, _)| e.get(k).is_some()) else {
        let first = e.obj().and_then(|o| o.first());
        return Err(
            first.map_or("an expectation names no fact".into(), |(k, _)| {
                format!("unknown key `{k}` in an expectation")
            }),
        );
    };
    let mut ok = vec![*key];
    ok.extend_from_slice(extra);
    only_keys(e, &ok, &format!("a `{key}` expectation"))?;
    let n = || {
        e.get("is")
            .and_then(Value::int)
            .ok_or("`is` is not a number")
    };
    let name = || h.get(str_of(e, key));
    match *key {
        "zone" => {
            let z = Zone::parse(str_of(e, "is")).ok_or("`is` is not a zone")?;
            writeln!(t, "zone {} {}", name()?, format!("{z:?}").to_lowercase()).unwrap();
        }
        "count" => count(e, h, n()?, t)?,
        "state" => state::lines(e, h, t)?,
        "life" | "pool" => writeln!(t, "{key} {} {}", h.seat(e, key)?, n()?).unwrap(),
        "power" | "toughness" | "damage" => writeln!(t, "{key} {} {}", name()?, n()?).unwrap(),
        "pt" => {
            let pt = e.get("is").and_then(Value::arr).unwrap_or(&[]);
            let [p, q] = [0, 1].map(|i| pt.get(i).and_then(Value::int));
            let (Some(p), Some(q), 2) = (p, q, pt.len()) else {
                return Err("`is` is not a power and a toughness".into());
            };
            writeln!(t, "power {0} {p}\ntoughness {0} {q}", name()?).unwrap();
        }
        "keywords" | "types" => has_lacks(e, key, &name()?, t)?,
        "counter" => {
            let kind = str_of(e, "kind");
            if kind.is_empty()
                || !kind
                    .chars()
                    .all(|c| c.is_alphanumeric() || "+-/".contains(c))
            {
                return Err("`kind` is not a counter kind".into());
            }
            writeln!(t, "counter {} {kind} {}", name()?, n()?).unwrap();
        }
        _ => writeln!(t, "{key} {}", name()?).unwrap(),
    }
    Ok(())
}

/// The words of a list under `k` (a missing list is empty; a non-word entry refuses).
fn words<'v>(e: &'v Value, k: &str) -> Res<Vec<&'v str>> {
    let Some(v) = e.get(k) else { return Ok(vec![]) };
    let a = v.arr().ok_or(format!("`{k}` is not a list"))?;
    a.iter()
        .map(|w| w.str().ok_or(format!("`{k}` holds a non-word")))
        .collect()
}

/// A card type the scenario language says (CR 205.1).
fn type_word(w: &str) -> Res<&str> {
    crate::dsl::TYPES
        .contains(&w)
        .then_some(w)
        .ok_or_else(|| format!("`{w}` is not a card type of this runner"))
}

/// A keyword the engine's characteristics hold a bit for: the scenario word,
/// lower case and hyphenated. A name with no bit would read as absent
/// (a guess), so it is refused by name.
fn keyword_word(w: &str) -> Res<&str> {
    let known = gx_view::chars::kw::NAMES
        .iter()
        .any(|n| n.replace('_', "-") == w);
    known
        .then_some(w)
        .ok_or_else(|| format!("`{w}` is not a keyword of this runner"))
}

/// `count`: the seat's cards in a zone, by name when `named` is given (the
/// name must be a card of the case, or the engine would read it as absent).
fn count(e: &Value, h: &Handles, n: i64, t: &mut String) -> Res<()> {
    let z = Zone::parse(str_of(e, "zone")).ok_or("`zone` is not a zone")?;
    let z = format!("{z:?}").to_lowercase();
    let seat = h.seat(e, "count")?;
    match e.get("named") {
        None => writeln!(t, "count {seat} {z} {n}").unwrap(),
        Some(name) => {
            let name = name.str().ok_or("`named` is not a card name")?;
            if !h.2.iter().any(|d| d == name) {
                return Err(format!("`named` `{name}` is no card of the case"));
            }
            writeln!(t, "count-named {seat} {z} \"{name}\" {n}").unwrap();
        }
    }
    Ok(())
}

/// `keywords` or `types` of a permanent now: one claim line for each word of
/// `has` and of `lacks`.
fn has_lacks(e: &Value, key: &str, handle: &str, t: &mut String) -> Res<()> {
    let (has, lacks) = (words(e, "has")?, words(e, "lacks")?);
    if has.is_empty() && lacks.is_empty() {
        return Err(format!("a `{key}` expectation names nothing"));
    }
    for (list, yes) in [(has, true), (lacks, false)] {
        for w in list {
            let (verb, w) = if key == "types" {
                (if yes { "has-type" } else { "not-type" }, type_word(w)?)
            } else {
                (
                    if yes { "has-keyword" } else { "not-keyword" },
                    keyword_word(w)?,
                )
            };
            writeln!(t, "{verb} {handle} {w}").unwrap();
        }
    }
    Ok(())
}
