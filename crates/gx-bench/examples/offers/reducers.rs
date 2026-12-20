//! The reducer boards of `offers --boards` (#6525; CR 601.2f, 118.7): a cost reducer or increaser
//! on the battlefield beside the mana sources, dealt on one seed in sixteen. The cards are cut
//! from `offers --boards-corpus` by their compiled shape (the `reducer` role: a permanent with a
//! cost modifier row), never by name.

use gx_compile::layout;
use gx_prog::costmod::{CostMod, flag};

use super::{Corpus, next, pick};

/// The shape of a compiled permanent's cost modifier rows: one tag per row, in printed order
/// (who it changes, reduce or increase, how it scales, a granted tap payment, the pips it moves);
/// `None` for a card that has no row.
pub fn shape(row: &layout::Row) -> Option<String> {
    let mods = &row.cost_mods.mods;
    if mods.is_empty() {
        return None;
    }
    let tags: Vec<String> = mods.iter().map(tag).collect();
    Some(tags.join(","))
}

fn tag(m: &CostMod) -> String {
    let on = |bit: u16, s: &'static str| if m.flags & bit != 0 { s } else { "" };
    let pips: u32 = m.pips.iter().map(|&p| u32::from(p)).sum();
    format!(
        "{}{}{}{}{}{}{}{}g{}p{}",
        if m.flags & flag::INCREASE != 0 {
            "inc"
        } else {
            "red"
        },
        on(flag::YOU, ".you"),
        on(flag::OPPONENTS, ".opp"),
        on(flag::COLOURED_ONLY, ".col"),
        on(flag::PER_FILTER, ".per"),
        on(flag::TARGETING, ".tgt"),
        if m.per_counter != 0 || m.per_type != 0 {
            ".scaled"
        } else {
            ""
        },
        if m.grant != 0 { ".grant" } else { "" },
        m.grant,
        pips.min(3)
    )
}

/// Puts one or two reducers or increasers of `c` on the battlefield `bf`, on one seed in sixteen
/// (drawn last, so every other board is the one it was before).
pub fn deal(s: &mut u64, c: &Corpus, bf: &mut Vec<&'static str>) {
    if c.reducers.is_empty() || !next(s).is_multiple_of(16) {
        return;
    }
    let n = 1 + next(s) % 2;
    pick(s, c.reducers, n, bf);
}

#[cfg(test)]
mod tests {
    use super::super::super::corpus::CORPUS;

    /// A dealt board holds a reducer one time in sixteen or so, and a reducer is on the
    /// battlefield, beside the sources.
    #[test]
    fn a_dealt_board_holds_a_reducer() {
        let is = |id: &&str| CORPUS.reducers.contains(id);
        let with = (1..=2000)
            .map(|seed| super::super::board(seed, &CORPUS))
            .filter(|([bf, _, _], _)| bf.iter().any(is))
            .count();
        assert!(
            (60..=200).contains(&with),
            "{with} of 2000 boards hold a reducer"
        );
    }
}
