//! `gx-front::lower::lanes::while_source`: a continuous effect for as long as
//! its source stays on the battlefield (CR 611.2b, 400.7).
//!
//! | Parser kind | IR | CR |
//! |---|---|---|
//! | `CreateContinuousEffect { duration: WhileOnBattlefield(Source), .. }` | `Continuous { duration: WhileSourceOnBattlefield, .. }` | 611.2b |
//! | `CreateContinuousEffect { duration: WhileControlled(Source, AbilityController), .. }` | `Continuous { duration: WhileYouControlSource, .. }` | 611.2b, 800.4a |
//!
//! The shared `check_effect` reads the duration. The census names it by kind,
//! `Duration::WhileOnBattlefield`, which also stands for other containers
//! (a replacement, a phase-out, an exile until a target leaves) that are not
//! lowered; [`exempt`] spares the kind only inside an ability whose every
//! `WhileOnBattlefield` is the duration of a `CreateContinuousEffect` of the
//! source, so the other containers keep their refusal.
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use super::Hooks;
use crate::json::Value;
use crate::lower::effects::{while_source, while_you_control_source};
use crate::lower::{args, kind};

/// The parser kinds this lane lowers: none of its own (the kind is shared).
pub const KINDS: &[&str] = &[];

/// This lane's hooks: it only spares a refusal; the lowering is shared.
pub const HOOKS: Hooks = Hooks {
    exempt: Some(exempt),
    ..Hooks::NONE
};

/// `Duration::WhileOnBattlefield` or `Duration::WhileControlled` inside an
/// ability whose every such duration belongs to a `CreateContinuousEffect` of
/// the source (CR 611.2b).
fn exempt(a: &Value, k: &str) -> bool {
    let (key, ours): (&str, fn(&Value) -> bool) = match k {
        "Duration::WhileOnBattlefield" => ("WhileOnBattlefield", while_source),
        "Duration::WhileControlled" => ("WhileControlled", while_you_control_source),
        _ => return false,
    };
    let (all, own) = count(a, key, ours);
    own > 0 && all == own
}

/// How many `key` values `v` holds, and how many of them are the duration of
/// a `CreateContinuousEffect` that `ours` accepts.
fn count(v: &Value, key: &str, ours: fn(&Value) -> bool) -> (usize, usize) {
    match v {
        Value::Obj(m) => {
            let mut t = (0, 0);
            for (name, x) in m.iter() {
                if name == key {
                    t.0 += 1;
                }
                let (a, b) = count(x, key, ours);
                t = (t.0 + a, t.1 + b);
            }
            if kind(v) == Some("CreateContinuousEffect")
                && args(v).get("duration").is_some_and(ours)
            {
                t.1 += 1;
            }
            t
        }
        Value::Arr(xs) => xs.iter().map(|x| count(x, key, ours)).fold((0, 0), |s, c| (s.0 + c.0, s.1 + c.1)),
        _ => (0, 0),
    }
}
