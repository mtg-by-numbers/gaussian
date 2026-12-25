//! `gx-scenario::run::engine::mutant::cr_701_search`: deliberately wrong
//! engines for CR 701.23a to 701.23d (searching a library looks at every card
//! of the zone, offers only matching cards, may find nothing when the search
//! names a quality, and must find a named quantity).
//! Only this group's hooks run while one of its mutations is active.

// Every wrong engine here breaks a search, and its bare name is the ledger's
// and the rule maps' name for it (`Mutation::by_name`), so the shared
// `Search` prefix stays.
#![allow(clippy::enum_variant_names)]

use super::Before;
use crate::run::Refusal;
use crate::run::engine::{Game, Layout};
use gx_core::legal::{class, code};
use gx_prog::op::Opcode;
use gx_state::zone;
use std::any::Any;

group! {
    Cr701Search;
    /// A `SEARCH` instruction does nothing: no library choice is posed
    /// (CR 701.23, 701.23a).
    SearchIgnored,
    /// A search's filter words are ignored: every card in the zone matches
    /// (CR 701.23a).
    SearchFilterIgnored,
    /// A search for a card with a stated quality must find one: its minimum
    /// is one, so `DONE` is not offered before a pick (CR 701.23b).
    SearchMustFind,
    /// The searcher looks only at the cards that pass the search's filter:
    /// the others of the library stay unknown to them (CR 701.23a).
    SearchLooksAtMatchesOnly,
    /// A search for a quantity of cards may find fewer: its minimum is zero,
    /// so `DONE` is offered before the quantity is found (CR 701.23c, 701.23d).
    SearchQuantityMayFail,
}

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[
    (M::SearchIgnored, &["701.23", "701.23a"]),
    (M::SearchFilterIgnored, &["701.23a"]),
    (M::SearchMustFind, &["701.23b"]),
    (M::SearchLooksAtMatchesOnly, &["701.23a"]),
    (M::SearchQuantityMayFail, &["701.23c", "701.23d"]),
];

/// `t` with each `SEARCH rK, ...` counts register loaded by a `LOAD rK, #N`
/// before it given a minimum of one find (`exec::library` counts: `max` in
/// the low byte, `min` in bits 8 to 14); `None` when nothing changed.
fn must_find(t: &str) -> Option<String> {
    let mut parts: Vec<String> = t.split(';').map(str::to_string).collect();
    let mut changed = false;
    for i in 0..parts.len() {
        let Some(reg) = parts[i]
            .trim_start()
            .strip_prefix("SEARCH ")
            .and_then(|r| r.split(',').next())
            .map(|r| r.trim().to_string())
        else {
            continue;
        };
        let prefix = format!("LOAD {reg}, #");
        let Some((j, n)) = (0..i).rev().find_map(|j| {
            let n = parts[j].trim().strip_prefix(&prefix)?.parse::<u32>().ok()?;
            Some((j, n))
        }) else {
            continue;
        };
        if n & 0xff == 0 || n >> 8 != 0 {
            continue;
        }
        let lead = parts[j].len() - parts[j].trim_start().len();
        parts[j] = format!("{}{prefix}{}", &parts[j][..lead], n | 1 << 8);
        changed = true;
    }
    changed.then(|| parts.join(";"))
}

/// `t` with each search's minimum lowered to zero: a search for a quantity of
/// cards may stop early (CR 701.23c, 701.23d broken). `None` when nothing
/// changed.
fn may_fail(t: &str) -> Option<String> {
    let mut parts: Vec<String> = t.split(';').map(str::to_string).collect();
    let mut changed = false;
    for i in 0..parts.len() {
        let Some(reg) = parts[i]
            .trim_start()
            .strip_prefix("SEARCH ")
            .and_then(|r| r.split(',').next())
            .map(|r| r.trim().to_string())
        else {
            continue;
        };
        let prefix = format!("LOAD {reg}, #");
        let Some((j, n)) = (0..i).rev().find_map(|j| {
            let n = parts[j].trim().strip_prefix(&prefix)?.parse::<u32>().ok()?;
            Some((j, n))
        }) else {
            continue;
        };
        if n >> 8 == 0 {
            continue;
        }
        let lead = parts[j].len() - parts[j].trim_start().len();
        parts[j] = format!("{}{prefix}{}", &parts[j][..lead], n & 0xff);
        changed = true;
    }
    changed.then(|| parts.join(";"))
}

impl super::hooks::Hooks for M {
    fn op<G: Layout>(self, _g: &mut Game<G>, code: Opcode, _regs: &[u32; 8]) -> Option<u32> {
        match self {
            M::SearchIgnored if code == Opcode::Search => Some(1),
            _ => None,
        }
    }

    fn text(self, t: &str) -> Option<String> {
        match self {
            M::SearchIgnored => {
                let mut changed = false;
                let parts: Vec<&str> = t
                    .split(';')
                    .filter(|s| {
                        let drop = s.trim_start().starts_with("SEARCH ");
                        changed |= drop;
                        !drop
                    })
                    .collect();
                changed.then(|| parts.join(";"))
            }
            M::SearchMustFind => must_find(t),
            M::SearchQuantityMayFail => may_fail(t),
            M::SearchFilterIgnored | M::SearchLooksAtMatchesOnly => None,
        }
    }

    /// `SearchLooksAtMatchesOnly`: a library card the action made known to
    /// a seat that the pending choice does not offer is unknown again.
    fn after<G: Layout>(
        self,
        g: &mut Game<G>,
        b: &Before,
        _saved: Option<&dyn Any>,
    ) -> Result<(), Refusal> {
        if self != M::SearchLooksAtMatchesOnly {
            return Ok(());
        }
        let looked: Vec<(usize, u8)> = {
            let now = g.g.regions().slots;
            b.slots
                .iter()
                .zip(now.iter())
                .enumerate()
                .filter(|(_, (was, is))| {
                    is.zone == was.zone
                        && is.zone == zone::library(usize::from(is.owner()))
                        && is.known & !was.known != 0
                })
                .map(|(i, (was, _))| (i, was.known))
                .collect()
        };
        for (si, known) in looked {
            if !g.listed(code(class::CHOOSE, si as u32))? {
                g.write_slot(si, |s| s.known = known);
            }
        }
        Ok(())
    }
}

/// The wrong-compile toggle a search mutant turns on while the oracle card
/// table is built (`None` for the others).
pub const fn compile_toggle(m: M) -> Option<&'static str> {
    match m {
        M::SearchIgnored => Some("search-ignored"),
        M::SearchFilterIgnored => Some("search-filter-ignored"),
        M::SearchMustFind => Some("search-must-find"),
        M::SearchQuantityMayFail => Some("search-a-card-may-fail"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::{may_fail, must_find};

    #[test]
    fn must_find_raises_the_minimum_of_a_loaded_search() {
        let t = "LOAD r0, #1; SEARCH r0, #0, ctx.controller; RET";
        assert_eq!(
            must_find(t).as_deref(),
            Some("LOAD r0, #257; SEARCH r0, #0, ctx.controller; RET")
        );
        assert_eq!(must_find("LOAD r0, #257; SEARCH r0, #0, ctx.controller"), None);
        assert_eq!(must_find("DRAW ctx.controller, #1; RET"), None);
    }

    #[test]
    fn may_fail_lowers_the_minimum_of_a_loaded_search() {
        let t = "LOAD r0, #257; SEARCH r0, #0, ctx.controller; RET";
        assert_eq!(
            may_fail(t).as_deref(),
            Some("LOAD r0, #1; SEARCH r0, #0, ctx.controller; RET")
        );
        assert_eq!(may_fail("LOAD r0, #1; SEARCH r0, #0, ctx.controller"), None);
        assert_eq!(may_fail("DRAW ctx.controller, #1; RET"), None);
    }
}
