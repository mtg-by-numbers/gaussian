//! `gx-scenario::dsl::words::ability::cost_counters`: the `cost add-counter KIND N`
//! and `cost remove-counter KIND N` words' counter kinds and counts (CR 118.3,
//! 602.2b, 122.6). The kind names the ids the checks read
//! (`gx_view::sba_cand::counter`); the count is 1 to 255, the leg's one byte.

use super::LegWord;
use crate::dsl::{Cur, Problem, err};

/// The counter kind a cost word names (CR 122.1): the ids the checks read
/// (`gx_view::sba_cand::counter`).
fn kind(name: &str) -> Option<u8> {
    use gx_view::sba_cand::counter as c;
    Some(match name {
        "+1/+1" => c::PLUS_ONE,
        "-1/-1" => c::MINUS_ONE,
        "loyalty" => c::LOYALTY,
        "defense" => c::DEFENSE,
        "stun" => c::STUN,
        "page" => c::PAGE,
        "gold" => c::GOLD,
        _ => return None,
    })
}

/// The kind and count of a `cost add-counter KIND N` / `remove-counter KIND N`
/// word (CR 118.3, 602.2b): the count is 1 to 255, the kind a name [`kind`]
/// knows.
fn counter_cost(c: &mut Cur<'_>) -> Result<(u8, u8), Problem> {
    let line = c.line;
    let w = c.word("a counter kind")?;
    let Some(kind) = kind(w) else {
        return err(
            line,
            format!("cost counter kind {w:?}: +1/+1, -1/-1, loyalty, defense, stun, page or gold"),
        );
    };
    let n = u8::try_from(c.uint("a counter count")?)
        .ok()
        .filter(|&n| n >= 1)
        .ok_or_else(|| Problem {
            line,
            msg: "cost counter count: 1 to 255".into(),
        })?;
    Ok((kind, n))
}

/// The leg word of `cost add-counter KIND N` (`add`) or `cost remove-counter
/// KIND N` (CR 118.3, 602.2b, 122.6).
pub(super) fn leg(c: &mut Cur<'_>, add: bool) -> Result<LegWord, Problem> {
    // CR 122.8: "remove all", the number there as the cost is paid.
    if !add && matches!(c.toks.get(c.i + 1), Some(crate::dsl::Tok::Word(w)) if *w == "all") {
        let all = kind(c.word("a counter kind")?).map(LegWord::RemoveAllCounters);
        c.i += 1;
        return all.ok_or_else(|| Problem {
            line: c.line,
            msg: "cost remove-counter KIND all: no such kind".into(),
        });
    }
    let (kind, n) = counter_cost(c)?;
    Ok(if add {
        LegWord::AddCountersSelf(kind, n)
    } else {
        LegWord::RemoveCountersSelf(kind, n)
    })
}
