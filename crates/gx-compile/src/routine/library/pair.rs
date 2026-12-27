//! `gx-compile::routine::library::pair`: [`Library::SearchPair`], one search
//! for one card of each of `n` filters (CR 701.23b, 608.2c).
//!
//! The op is `SEARCH rK, #head, seat` with `n` in the counts; `head` is a
//! header word `PAIR_HEAD | n << 8` and the `n` filters follow in consecutive
//! rows. `SET_OP s<n>, s<n>, #0` asks for `n + 1` set registers.
//!
//! [`Pair::SharedLandType`] (CR 205.3i, 305.6) sets [`SHARED`] in the header
//! with `n` 5: a row for the filter (the candidates), then five rows, the
//! filter and one basic land type each; `LOAD rK` holds the count of cards.

use super::super::{Compiled, Text, filter_ref_regs, player};
use super::guards;
use crate::filter::Refusal;
use gx_ir::filter::Filter;
use gx_ir::library::{Library, Pair};

/// The low byte of a pair's header word (`gx-core::exec::library::PAIR_HEAD`).
pub(super) const PAIR_HEAD: u32 = 0xFF;

/// The header bit of a shared land type search: its rows are the filter
/// itself, then the filter with each basic land type (`gx-core`'s `SHARED`).
const SHARED: u32 = 0x800;

/// The basic land types, in the order of `layout::identity` (CR 205.3i).
const LAND_TYPES: [&str; 5] = ["Plains", "Island", "Swamp", "Mountain", "Forest"];

/// The rows of a shared land type search: `filter` marks the candidates, then
/// one row a basic land type (CR 305.6); a card with none is in the first row
/// only, so it is found alone.
fn shared_rows(filter: &Filter) -> Vec<Filter> {
    let mut rows = vec![filter.clone()];
    rows.extend(
        LAND_TYPES
            .iter()
            .map(|t| Filter::AllOf(vec![filter.clone(), Filter::Subtype((*t).to_string())])),
    );
    rows
}

/// The first pool row of a placed filter operand `#@F<off>`.
pub(super) fn row(f: &str) -> Option<usize> {
    f.strip_prefix("#@F")?.parse().ok()
}

/// Compiles a `Library::SearchPair` instruction into `t` (CR 701.23b).
pub(super) fn search(x: &Library, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    let Library::SearchPair {
        searcher,
        owner,
        pair,
        into,
    } = x
    else {
        return Err("compile:search".into());
    };
    guards(searcher, owner, *into, c, t)?;
    let (filters, shared) = match pair {
        Pair::OfEach(filters) => (filters.clone(), None),
        Pair::SharedLandType { filter, max } => (shared_rows(filter), Some(*max)),
    };
    // Wrong compile (scenario mutant, CR 701.23a): every filter passes every card.
    let filters = if crate::toggle::on("search-filter-ignored") {
        vec![Filter::Any; filters.len()]
    } else {
        filters
    };
    // The shared form's first row is no filter of the pair: `n` counts the rest.
    let n = filters.len() - usize::from(shared.is_some());
    if !(2..=5).contains(&n) {
        return Err("compile:search pair filters".into());
    }
    // The header, then the rows one after another: the op names the header.
    let head = c.words.len();
    c.words
        .push(PAIR_HEAD | (n as u32) << 8 | if shared.is_some() { SHARED } else { 0 });
    let mut end = c.words.len();
    for f in &filters {
        let at = row(&filter_ref_regs(c, f, t)?).ok_or("compile:search pair filters")?;
        if at != end {
            return Err("compile:search pair filters".into());
        }
        end = c.words.len();
    }
    let who = player(searcher, t)?;
    let k = t.reg()?;
    c.library = true;
    // The most cards found: one per filter, or the shared form's own count.
    let most = shared.map_or(n, usize::from);
    t.lines.push(format!("LOAD r{k}, #{most}"));
    t.lines.push(format!("SET_OP s{n}, s{n}, #0"));
    if crate::toggle::on("search-ignored") {
        // Wrong compile (scenario mutant, CR 701.23a): no search is made.
        t.lines.push("SET_OP s0, s0, #0".into());
    } else {
        t.lines.push(format!("SEARCH r{k}, #@F{head}, {who}"));
    }
    t.found_live = true;
    t.last_search = Some((most as u8, *searcher));
    super::super::results::found(t);
    t.library_asked = Some(None);
    Ok(())
}
