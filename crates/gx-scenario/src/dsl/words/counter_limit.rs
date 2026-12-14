//! `gx-scenario::dsl::words::counter_limit`: the `counter-limit` card-table word (CR 704.5r).
//!
//! - `counter-limit KIND N`: the card may carry at most N counters of KIND; a
//!   state-based action takes the rest off. KIND is `gold`, `soul`, `wish` or
//!   `page` (the plain kinds of `gx_view::sba_cand::counter`).
//!
//! `Def::counter_limit` holds it; the engine reads it in
//! `run::engine::program::counter_limit`.

use super::{Def, Problem, Word};
use crate::dsl::{Cur, err};
use gx_view::sba_cand::counter as c;

fn counter_limit(cur: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    let line = cur.line;
    let kind = match cur.word("a counter kind")? {
        "gold" => c::GOLD,
        "soul" => c::SOUL,
        "wish" => c::WISH,
        "page" => c::PAGE,
        w => {
            return err(
                line,
                format!("counter-limit {w:?}: gold, soul, wish or page"),
            );
        }
    };
    let n = u16::try_from(cur.uint("a limit")?)
        .ok()
        .filter(|&n| n <= 255)
        .ok_or_else(|| Problem {
            line,
            msg: "counter-limit: 0 to 255".into(),
        })?;
    d.counter_limit = Some((kind, n));
    Ok(())
}

/// The `counter-limit` word.
pub const WORDS: &[Word] = &[Word {
    name: "counter-limit",
    parse: counter_limit,
    help: "counter-limit KIND N: the card may carry at most N counters of KIND (gold, soul, wish or page); the rest are removed by a state-based action (CR 704.5r)",
}];
