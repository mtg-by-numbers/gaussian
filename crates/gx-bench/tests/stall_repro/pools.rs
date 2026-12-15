//! What filled a pool, and the stall texts. The pools' sizes and live rows
//! are `examples/play/pools.rs`, shared with the run's `peaks` table.

use std::collections::BTreeMap;

use gx_state::event::emit::ce_scope;
use gx_state::store::n4::{self, Store};
use gx_state::zone;
use gx_view::derive::ViewId;

#[path = "../../examples/play/pools.rs"]
mod shared;
pub use shared::{combat_rows, pools};

fn dur_name(k: u8) -> &'static str {
    match k {
        0 => "indefinite",
        1 => "end-of-turn",
        2 => "until-step",
        3 => "while-on-battlefield",
        4 => "while-controlled",
        5 => "until-your-next-turn",
        6 => "end-of-combat",
        _ => "unknown",
    }
}

/// What filled `name`: the card that made each live row (`names[card - 1]`),
/// its zone or its role.
pub fn holders(name: &str, g: &Store, names: &[String]) -> String {
    let card = |r: u32| {
        gx_state::store::resolve(&g.slots, gx_state::store::ObjRef::from_u32(r))
            .and_then(|i| g.slots.get(usize::from(i)))
            .map(|s| s.card)
            .and_then(|c| names.get(usize::from(c).checked_sub(1)?))
            .cloned()
            .unwrap_or_else(|| "gone".to_owned())
    };
    let mut tally: BTreeMap<String, usize> = BTreeMap::new();
    let mut add = |k: String| *tally.entry(k).or_default() += 1;
    match name {
        "slots" => {
            for s in g.slots.iter() {
                if s.zone == zone::NONE {
                    continue;
                }
                let token = if s.status & zone::status::TOKEN != 0 {
                    " token"
                } else {
                    ""
                };
                add(format!("{:?}{token}", zone::kind(s.zone, n4::N)));
            }
        }
        "ce records" => {
            for (k, r) in g.ce.iter().enumerate() {
                if !row_free(&g.ce_free, k) {
                    add(format!("{} ({})", card(r.src), dur_name(r.dur_kind)));
                }
            }
        }
        "locked sets" => {
            for (k, r) in g.ce.iter().enumerate() {
                if ce_scope::set(r.scope).is_some() && !row_free(&g.ce_free, k) {
                    add(card(r.src));
                }
            }
        }
        "pending triggers" => {
            for (k, p) in g.pending.iter().enumerate() {
                if !row_free(&g.pending_free, k) {
                    add(card(p.source));
                }
            }
        }
        "combatants" => {
            for c in g.combatants.iter().take(combat_rows(g)) {
                add(match c.flags & 0b11 {
                    1 => "attacker",
                    2 => "blocker",
                    3 => "attacked permanent",
                    _ => "none",
                }
                .to_owned());
            }
        }
        _ => add("not readable from the test".to_owned()),
    }
    format!("{tally:?}")
}

fn row_free(free: &[u32], k: usize) -> bool {
    free.get(k / 32).is_some_and(|w| w & (1 << (k % 32)) != 0)
}

/// The capacity and its numbers from a stall's debug text:
/// `Stall(CapacityExceeded { what: Staging, need: 1, free: 0 })`.
pub fn capacity_of(msg: &str) -> Option<(String, u32, u32)> {
    fn field<'a>(msg: &'a str, key: &str) -> Option<&'a str> {
        let at = msg.find(key)? + key.len();
        let rest = &msg[at..];
        let end = rest.find([',', '}']).unwrap_or(rest.len());
        Some(rest[..end].trim())
    }
    Some((
        field(msg, "what: ")?.to_owned(),
        field(msg, "need: ")?.parse().ok()?,
        field(msg, "free: ")?.parse().ok()?,
    ))
}

/// The name of `derived` view `id`.
pub fn view_name(id: u32) -> String {
    match ViewId::ALL.get(id as usize) {
        Some(v) => format!("{v:?}").to_lowercase(),
        None => format!("view {id}"),
    }
}

/// How a game stopped by engine error `msg` spells its `end` line:
/// `"capacity stall"` only when `msg` names a capacity, else `"error (<msg>)"`
/// so a non-capacity engine error fails the recorder rather than reading as `Ends`.
pub fn error_end(msg: &str) -> String {
    if capacity_of(msg).is_some() {
        "capacity stall".to_owned()
    } else {
        format!("error ({msg})")
    }
}

/// What a game did, as an `Expect` spells it (`Error(<msg>)` for a non-capacity
/// engine error, never `Ends`).
pub fn outcome_of(stall: Option<&str>, full: Option<&'static str>) -> String {
    let Some(msg) = stall else {
        return "Ends".to_owned();
    };
    let Some((what, need, _)) = capacity_of(msg) else {
        return format!("Error({msg})");
    };
    if what == "View" {
        return format!("View({})", view_name(need));
    }
    match full {
        Some(name) => format!("Full({name})"),
        None => format!("Unseen({what})"),
    }
}
