//! The store's pools as the stall report and the `[run] peaks` table read
//! them: each pool's size and live rows. Shared with `tests/stall_repro`.

use gx_state::event::emit::combat_at;
use gx_state::store::n4::Store;
use gx_state::zone;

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
