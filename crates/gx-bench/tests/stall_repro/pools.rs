//! The store's pools as the stall report reads them: each pool's size and
//! live rows, and what filled one.

use std::collections::BTreeMap;

use gx_state::event::emit::{ce_scope, combat_at};
use gx_state::store::n4::{self, Store};
use gx_state::zone;
use gx_view::derive::ViewId;

/// One store buffer: its name, its size in rows, and its live rows.
pub struct Buf {
    pub name: &'static str,
    pub size: usize,
    pub live: usize,
}

/// Live rows of a pool: its `rows` less the set bits of its free mask.
fn live(free: &[u32], rows: usize) -> usize {
    (0..rows)
        .filter(|i| !free.get(i / 32).is_some_and(|w| w & (1 << (i % 32)) != 0))
        .count()
}

/// A buffer of `rows` rows with a free mask.
fn buf(name: &'static str, rows: usize, free: &[u32]) -> Buf {
    Buf {
        name,
        size: rows,
        live: live(free, rows),
    }
}

/// The combat table's rows in use: the header's `n_combatants`, which holds
/// the count of rows written (0 for none).
pub fn combat_rows(g: &Store) -> usize {
    let at = combat_at::N_COMBATANTS;
    let raw = match g.combat.get(at..at + 2) {
        Some(&[lo, hi]) => u16::from_le_bytes([lo, hi]),
        _ => 0,
    };
    usize::from(raw).min(g.combatants.len())
}

/// Every pool of the four-seat store, and the slot table.
pub fn pools(g: &Store) -> Vec<Buf> {
    vec![
        Buf {
            name: "slots",
            size: g.slots.len(),
            live: g.slots.iter().filter(|s| s.zone != zone::NONE).count(),
        },
        Buf {
            name: "slots (bitmap)",
            size: g.slots.len(),
            live: live(&g.free, g.slots.len()),
        },
        buf("ce records", g.ce.len(), &g.ce_free),
        buf("locked sets", g.locked.len(), &g.locked_free),
        buf("pending triggers", g.pending.len(), &g.pending_free),
        buf("delayed triggers", g.delayed.len(), &g.delayed_free),
        buf("trigger records", g.trig_records.len(), &g.trig_free),
        buf("shields", g.shields.len(), &g.shields_free),
        buf("lki records", g.lki.len(), &g.lki_free),
        buf("targets", g.targets.len(), &g.targets_free),
        buf("choices", g.choices.len(), &g.choices_free),
        buf("links", g.links.len(), &g.links_free),
        buf("patches", g.patches.len(), &g.patches_free),
        buf("piles", g.piles.len(), &g.piles_free),
        buf("counter spill", g.counter_spill.len(), &g.counter_free),
        Buf {
            name: "combatants",
            size: g.combatants.len(),
            live: combat_rows(g),
        },
    ]
}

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
