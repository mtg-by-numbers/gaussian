//! Expansion: filling a template's holes, choosing cards by shape class, seats, and mana.
//!
//! Design: [16-scenarios.md](../../../../docs/hld/16-scenarios.md), "Templates and relations".
//! Deterministic: Oracle-id order, a fixed hash, no clock and no random source.

use super::face::Face;
use std::collections::BTreeMap;

/// At most this many cards of one shape class.
pub const PER_CLASS: usize = 3;
/// At most this many cases of one template.
pub const CAP: usize = 500;

/// Hole name to its text.
pub type Bindings = BTreeMap<&'static str, String>;

/// Replaces each `{{hole}}` of `tpl`. A hole with no binding, and a binding no hole uses,
/// are errors: the template and its expander disagree.
pub fn fill(tpl: &str, b: &Bindings) -> Result<String, String> {
    let mut used: Vec<&str> = Vec::new();
    let mut out = String::with_capacity(tpl.len());
    let mut rest = tpl;
    while let Some(at) = rest.find("{{") {
        out.push_str(&rest[..at]);
        let after = &rest[at + 2..];
        let end = after.find("}}").ok_or("a hole is not closed")?;
        let name = &after[..end];
        let (key, text) = b
            .get_key_value(name)
            .ok_or_else(|| format!("unknown hole {name:?}"))?;
        used.push(key);
        out.push_str(text);
        rest = &after[end + 2..];
    }
    out.push_str(rest);
    match b.keys().find(|k| !used.contains(k)) {
        Some(k) => Err(format!("unused binding {k:?}")),
        None => Ok(out),
    }
}

/// FNV-1a over the bytes: the fixed order inside a class.
pub fn fnv1a(s: &str) -> u64 {
    s.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
    })
}

/// What a pick came to.
pub struct Picked<'a> {
    pub faces: Vec<&'a Face>,
    /// Cards met in the walk that `supported` refused.
    pub unsupported: usize,
}

/// Chooses cards: `cards` in Oracle-id order, grouped by `class`, each class walked in the order
/// of the hash of the Oracle id, keeping the first `per_class` that `supported` accepts. Classes
/// are taken round by round (every class's first card, then its second, ...) until `cap`.
pub fn pick<'a>(
    cards: impl Iterator<Item = &'a Face>,
    class: impl Fn(&Face) -> String,
    mut supported: impl FnMut(&Face) -> bool,
    per_class: usize,
    cap: usize,
) -> Picked<'a> {
    let mut groups: BTreeMap<String, Vec<&Face>> = BTreeMap::new();
    for f in cards {
        groups.entry(class(f)).or_default().push(f);
    }
    let mut unsupported = 0;
    let mut chosen: Vec<Vec<&Face>> = Vec::new();
    for (_, mut g) in groups {
        g.sort_by_key(|f| (fnv1a(&f.oracle_id), f.oracle_id.clone()));
        let mut keep = Vec::new();
        for f in g {
            if keep.len() == per_class {
                break;
            }
            if supported(f) {
                keep.push(f);
            } else {
                unsupported += 1;
            }
        }
        chosen.push(keep);
    }
    let mut faces = Vec::new();
    'rounds: for round in 0..per_class {
        for g in &chosen {
            if let Some(f) = g.get(round) {
                if faces.len() == cap {
                    break 'rounds;
                }
                faces.push(*f);
            }
        }
    }
    Picked { faces, unsupported }
}

/// The acting seat and a second seat of case `i`: `c = 1 + i % 4`, `s = (c + i / 4 % 3) % 4 + 1`.
pub fn seats(i: usize) -> (usize, usize) {
    let c = 1 + i % 4;
    (c, (c + i / 4 % 3) % 4 + 1)
}
