//! The expectation words of `gx-known`: each case's `expect` entry as one
//! scenario `[expect]` line, or the reason it cannot be said
//! ([docs/compliance.md](../../../../docs/compliance.md), "Known results").
//! A word half understood is refused by name here, never guessed.

use super::{CAST_AS, EXPECT_KEYS, Handles, Res, only_keys, state, str_of};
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
        "castable" | "not-castable" => castable(e, key, h, t)?,
        "offered" | "not-offered" => offered(e, key, h, t)?,
        "attached" => attached(e, h, t)?,
        "controller" => writeln!(t, "controller {} {}", name()?, h.seat(e, "is")?).unwrap(),
        "colours" => colours(e, &name()?, t)?,
        "mana-value" => {
            let v = n()?;
            if v < 0 {
                return Err("`is` is not a mana value".into());
            }
            writeln!(t, "mana-value {} {v}", name()?).unwrap();
        }
        "stack" => {
            let v = e
                .get("stack")
                .and_then(Value::int)
                .filter(|n| *n >= 0)
                .ok_or("`stack` is not a count")?;
            writeln!(t, "stack {v}").unwrap();
        }
        "lost" => writeln!(t, "lost {}", h.seat(e, "lost")?).unwrap(),
        "won" if matches!(e.get("won"), Some(Value::Null)) => {
            writeln!(t, "winner none").unwrap();
        }
        "won" => writeln!(t, "winner {}", h.seat(e, "won")?).unwrap(),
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
        "keywords" | "types" | "subtypes" => has_lacks(e, key, &name()?, t)?,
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

/// A subtype the CR lists (CR 205.3g to 205.3q) and the scenario grammar can
/// read as one word. An unknown name would read as absent, so it is refused.
fn subtype_word(w: &str) -> Res<&str> {
    let ok = !w.contains([' ', '\t', '"', '#']) && gx_prog::subtype_kinds::kind_of(w) != 0;
    ok.then_some(w)
        .ok_or_else(|| format!("`{w}` is not a subtype of this runner"))
}

/// `castable` / `not-castable`, plain or with `as` (`CAST_AS`).
fn castable(e: &Value, key: &str, h: &Handles, t: &mut String) -> Res<()> {
    let card = h.get(str_of(e, key))?;
    let as_ = match e.get("as") {
        None => None,
        Some(v) => {
            let w = v.str().filter(|w| CAST_AS.contains(w));
            Some(w.ok_or("`as` is not a way to cast")?)
        }
    };
    castable_line(key == "castable", &card, as_, t);
    Ok(())
}

fn castable_line(want: bool, card: &str, as_: Option<&str>, t: &mut String) {
    let p = if want { "" } else { "not-" };
    match as_ {
        None => writeln!(t, "{p}castable {card}").unwrap(),
        Some(w @ ("yard" | "turn" | "impulse")) => writeln!(t, "{p}castable-{w} {card}").unwrap(),
        Some(w @ ("free" | "top")) => writeln!(t, "{p}castable-as {card} {w}").unwrap(),
        Some(w) => writeln!(t, "{p}offered cast {card} as {w}").unwrap(),
    }
}

/// `offered` / `not-offered`: whether the pending decision lists an action.
fn offered(e: &Value, key: &str, h: &Handles, t: &mut String) -> Res<()> {
    let want = key == "offered";
    let verb = e
        .get(key)
        .and_then(Value::str)
        .ok_or_else(|| format!("`{key}` is not an action"))?;
    let extra: &[&str] = match verb {
        "cast" => &["card", "as"],
        "activate" => &["card", "ability"],
        "attack" => &["card", "at"],
        "block" => &["card", "blocks"],
        "play" => &["card"],
        "target" => &["card", "seat"],
        "choose" => &["card", "seat", "answer"],
        "mode" => &["answer"],
        _ => return Err(format!("offered `{verb}` has no scenario word")),
    };
    let mut ok = vec![key];
    ok.extend_from_slice(extra);
    only_keys(e, &ok, &format!("an `{key} {verb}` expectation"))?;
    let card = |k: &str| h.get(str_of(e, k));
    match verb {
        "cast" => offered_cast(e, want, &card("card")?, t)?,
        "activate" => match e.get("ability") {
            None => writeln!(t, "{key} activate {}", card("card")?).unwrap(),
            Some(a) => {
                let i = a
                    .int()
                    .filter(|n| *n >= 0)
                    .ok_or("`ability` is not an index")?;
                writeln!(t, "{key} activate {} {i}", card("card")?).unwrap();
            }
        },
        "attack" => {
            let at = match e.get("at") {
                Some(Value::Int(_)) => h.seat(e, "at")?,
                Some(Value::Str(s)) => h.get(s)?,
                _ => return Err("`at` is not a seat or card".into()),
            };
            writeln!(t, "{key} attack {} {at}", card("card")?).unwrap();
        }
        "block" => writeln!(t, "{key} block {} {}", card("card")?, card("blocks")?).unwrap(),
        "play" => {
            let w = if want { "playable" } else { "not-playable" };
            writeln!(t, "{w} {}", card("card")?).unwrap();
        }
        "target" => match (e.get("card"), e.get("seat")) {
            (Some(_), None) => writeln!(t, "{key} target {}", card("card")?).unwrap(),
            (None, Some(_)) => writeln!(t, "{key} choose {}", h.seat(e, "seat")?).unwrap(),
            _ => return Err("`target` needs either `card` or `seat`".into()),
        },
        "choose" => offered_choose(e, key, h, t)?,
        "mode" => match e.get("answer") {
            Some(Value::Int(i)) if *i >= 0 => writeln!(t, "{key} mode {i}").unwrap(),
            Some(Value::Str(s)) if s == "done" => writeln!(t, "{key} mode done").unwrap(),
            _ => return Err("`answer` is not a mode index or `done`".into()),
        },
        _ => unreachable!(),
    }
    Ok(())
}

fn offered_cast(e: &Value, want: bool, card: &str, t: &mut String) -> Res<()> {
    match e.get("as") {
        None => {
            let p = if want { "offered" } else { "not-offered" };
            writeln!(t, "{p} cast {card}").unwrap();
        }
        Some(v) => {
            let w = v
                .str()
                .filter(|w| CAST_AS.contains(w) || matches!(*w, "face-down" | "prototype"))
                .ok_or("`as` is not a way to cast")?;
            castable_line(want, card, Some(w), t);
        }
    }
    Ok(())
}

fn offered_choose(e: &Value, key: &str, h: &Handles, t: &mut String) -> Res<()> {
    match (e.get("card"), e.get("seat"), e.get("answer")) {
        (Some(_), None, None) => {
            writeln!(t, "{key} choose {}", h.get(str_of(e, "card"))?).unwrap();
        }
        (None, Some(_), None) => writeln!(t, "{key} choose {}", h.seat(e, "seat")?).unwrap(),
        (None, None, Some(v)) => {
            let s = v.str().ok_or("`answer` is not a word")?;
            let what = match h.get(s) {
                Ok(handle) => handle,
                Err(_) if !s.is_empty() && s.chars().all(|c| c.is_alphanumeric() || c == '-') => {
                    s.to_string()
                }
                Err(err) => return Err(err),
            };
            writeln!(t, "{key} choose {what}").unwrap();
        }
        _ => return Err("`choose` needs one of `card`, `seat` or `answer`".into()),
    }
    Ok(())
}

/// `attached`: a permanent attached to `to`, or `unattached` when `to` is null.
fn attached(e: &Value, h: &Handles, t: &mut String) -> Res<()> {
    let card = h.get(str_of(e, "attached"))?;
    match e.get("to") {
        Some(Value::Null) => writeln!(t, "unattached {card}").unwrap(),
        Some(Value::Str(s)) => writeln!(t, "attached {card} {}", h.get(s)?).unwrap(),
        _ => return Err("`to` is not a host card".into()),
    }
    Ok(())
}

/// `colours`: exact set of colours (`W`, `U`, `B`, `R`, `G`), or `colourless` when empty.
fn colours(e: &Value, handle: &str, t: &mut String) -> Res<()> {
    let list = e
        .get("is")
        .and_then(Value::arr)
        .ok_or("`is` is not a list of colours")?;
    let mut cs = Vec::with_capacity(list.len());
    for v in list {
        let c = v.str().ok_or("`is` holds a non-colour")?;
        if !["W", "U", "B", "R", "G"].contains(&c) {
            return Err(format!("`{c}` is not a colour (W, U, B, R, G)"));
        }
        cs.push(c);
    }
    if cs.is_empty() {
        writeln!(t, "colourless {handle}").unwrap();
    } else {
        writeln!(t, "colour {handle} {}", cs.join(" ")).unwrap();
    }
    Ok(())
}

/// `keywords`, `types` or `subtypes` of a permanent now: one claim line for
/// each word of `has` and of `lacks`.
fn has_lacks(e: &Value, key: &str, handle: &str, t: &mut String) -> Res<()> {
    let (has, lacks) = (words(e, "has")?, words(e, "lacks")?);
    if has.is_empty() && lacks.is_empty() {
        return Err(format!("a `{key}` expectation names nothing"));
    }
    for (list, yes) in [(has, true), (lacks, false)] {
        for w in list {
            let (verb, w) = match key {
                "types" => (if yes { "has-type" } else { "not-type" }, type_word(w)?),
                "subtypes" => (
                    if yes { "subtype" } else { "not-subtype" },
                    subtype_word(w)?,
                ),
                _ => (
                    if yes { "has-keyword" } else { "not-keyword" },
                    keyword_word(w)?,
                ),
            };
            writeln!(t, "{verb} {handle} {w}").unwrap();
        }
    }
    Ok(())
}
