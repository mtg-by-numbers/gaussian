//! The words of a `cast` or `activate` step of `gx-known`, and the `resolve` that
//! runs until the stack is empty ([docs/compliance.md](../../../../docs/compliance.md), "Known results").

use super::{Handles, Res, list, str_of};
use gx_front::json::Value;
use std::fmt::Write;

/// The words after a `cast` or `activate`: its `x`, kicks, modes and targets.
pub(super) fn cast_args(step: &Value, h: &Handles) -> Res<String> {
    let mut out = String::new();
    // The half of a Room (or other face) the cast uses, numbered from 1 (CR 709.5).
    if let Some(f) = step.get("face") {
        let n = f.int().filter(|n| *n >= 1);
        write!(out, " face {}", n.ok_or("`face` is not a number from 1")?).unwrap();
    }
    if let Some(a) = step.get("as") {
        let w = a.str().filter(|w| CAST_AS.contains(w));
        write!(out, " as {}", w.ok_or("`as` is not a way to cast")?).unwrap();
    }
    // A label or any other value is no index: dropping it would run the first ability.
    if let Some(a) = step.get("ability") {
        let n = a.int().filter(|n| *n >= 0);
        write!(out, " ability {}", n.ok_or("`ability` is not an index")?).unwrap();
    }
    if let Some(x) = step.get("x") {
        write!(
            out,
            " x {}",
            x.int().filter(|n| *n >= 0).ok_or("`x` is not a number")?
        )
        .unwrap();
    }
    for (key, word) in [("kicks", "kick"), ("modes", "mode")] {
        for n in step.get(key).and_then(Value::arr).unwrap_or(&[]) {
            write!(
                out,
                " {word} {}",
                n.int()
                    .filter(|n| *n >= 0)
                    .ok_or(format!("`{key}` holds a non-number"))?
            )
            .unwrap();
        }
    }
    for tg in list(step.get("targets")) {
        write!(out, " target {}", h.target(tg)?).unwrap();
    }
    Ok(out)
}

/// Whether a `resolve` step runs until the stack is empty (`"all": true`).
pub(super) fn resolves_all(step: &Value) -> Res<bool> {
    match step.get("all") {
        None => Ok(false),
        Some(Value::Bool(b)) if str_of(step, "op") == "resolve" => Ok(*b),
        Some(_) => Err("`all` is not true or false on a `resolve` step".into()),
    }
}

/// The permissions a `cast` may name in `as`: the engine's own words for them.
pub(super) const CAST_AS: [&str; 7] = [
    "free",
    "flashback",
    "yard",
    "turn",
    "impulse",
    "top",
    "half",
];

/// The line of a `resolve` of `all`: until the stack is empty and this seat (default: the active seat) holds priority.
pub(super) fn resolve_all_line(step: &Value, h: &Handles, active: &str, t: &mut String) -> Res<()> {
    if !resolves_all(step)? {
        return Err("`seat` is read on a `resolve` step of `all` only".into());
    }
    let who = if step.get("seat").is_some() {
        h.seat(step, "seat")?
    } else {
        active.to_string()
    };
    writeln!(t, "{who} pass-to {who} empty").unwrap();
    Ok(())
}
