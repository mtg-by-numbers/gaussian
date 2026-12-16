//! The `mana` of a step of `gx-known` ([docs/compliance.md](../../../../docs/compliance.md), "Known results").
//!
//! ```text
//! {"op": "cast", "seat": 0, "card": "Spark", "mana": "R"}
//! {"op": "mana", "seat": 0, "mana": "GG"}
//! ```
//!
//! A `cast`, `activate` or `mana` step may carry `mana`: letters of `WUBRGC`, each one unit
//! added to the seat's pool at that step, before the step's own action (CR 106.4: mana is
//! added to a pool as the step begins to use it, and empties when the step ends). A setup's
//! `mana` is the pool at the start of the case; this is the pool a later step holds.

use super::{Handles, Res};
use gx_front::json::Value;
use gx_state::event::mana;
use std::fmt::Write;

/// The types a letter names, in the engine's order (CR 106.1b).
const TYPES: &str = "WUBRGC";

/// One `op ADD_MANA` line for each type of the step's `mana`; nothing when it has none.
pub(super) fn lines(step: &Value, h: &Handles, t: &mut String) -> Res<()> {
    let Some(m) = step.get("mana") else {
        return Ok(());
    };
    let m = m.str().ok_or("`mana` is not a word of colours")?;
    let seat = h.seat(step, "seat")?;
    let mut n = [0u8; TYPES.len()];
    for c in m.chars() {
        let i = TYPES
            .find(c)
            .ok_or_else(|| format!("mana `{c}` is not a colour"))?;
        n[i] = n[i]
            .checked_add(1)
            .ok_or("a step's mana is past 255 units")?;
    }
    for (ty, &k) in n.iter().enumerate().filter(|(_, k)| **k > 0) {
        let word = mana::word(mana::key(0, ty as u8, mana::GENERIC), k);
        writeln!(t, "{seat} op ADD_MANA {seat} {word}").unwrap();
    }
    Ok(())
}
