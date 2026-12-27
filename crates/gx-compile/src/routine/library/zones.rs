//! `gx-compile::routine::library::zones`: [`Library::SearchZones`], one search of several zones
//! of a player (CR 701.23a, 701.23b, 701.24a).
//!
//! The op is `SEARCH rK, #head, seat`: `head` is a header word with the zones (`LIBRARY`, `GRAVEYARD`,
//! `HAND`), and the filter follows, or the `n` filters of a pair search. For "and/or" the routine
//! asks first (`CHOOSE_MAY`) and runs one of two such ops, the second without the library:
//!
//! ```text
//! LOAD rK, #max; CHOOSE_MAY rL, seat; JUMP_IF rL, #yes; SEARCH rK, #others, seat; JUMP #end;
//! yes: SEARCH rK, #all, seat; end:
//! ```
//!
//! `rL` stays: `Cond::LibrarySearched` reads it ([`library_searched`]).

use super::super::{Compiled, Text, filter_ref, player};
use super::pair::{PAIR_HEAD, row};
use super::{guards, looked};
use crate::filter::Refusal;
use gx_ir::filter::{Filter, Zone};
use gx_ir::library::SearchZones;

/// The library is searched (`gx-core::exec::library::zones_head::LIBRARY`).
const LIBRARY: u32 = 1 << 12;
/// The graveyard is searched.
const GRAVEYARD: u32 = 1 << 13;
/// The hand is searched.
const HAND: u32 = 1 << 14;
/// The graveyard's matches count towards the fewest cards found (CR 400.2, 701.23b).
const PUBLIC: u32 = 1 << 15;

/// The register that says whether the library was searched, for `Cond::LibrarySearched`: a plain
/// search, which has none, always does it (CR 701.24a).
pub(in crate::routine) fn library_searched(t: &mut Text<'_>) -> Result<String, Refusal> {
    let Some(asked) = t.library_asked else {
        return Err("compile:library searched without search".into());
    };
    // Wrong compile (scenario mutant, CR 701.24a, 608.2c): it always was.
    if let Some(r) = asked
        && !crate::toggle::on("search-always-shuffles")
    {
        return Ok(format!("r{r}"));
    }
    let r = t.reg()?;
    t.lines.push(format!("LOAD r{r}, #1"));
    Ok(format!("r{r}"))
}

/// The controller searches the library of the op's seat (`zones_head::OTHER`).
const OTHER: u32 = 1 << 16;

/// The filter operand of a search of another player's library: a header word that says so, then
/// the filter (CR 701.23a).
pub(super) fn other(f: &Filter, c: &mut Compiled, t: &mut Text<'_>) -> Result<String, Refusal> {
    let at = c.words.len();
    c.words.push(PAIR_HEAD | OTHER);
    let f = filter_ref(c, f, t)?;
    if row(&f) != Some(at + 1) {
        return Err("compile:search filters".into());
    }
    Ok(format!("#@F{at}"))
}

/// One `SEARCH` over the zones in `head`, with counts register `k`.
fn op(
    z: &SearchZones,
    head: u32,
    (k, who): (u8, &str),
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let n = z.filters.len();
    let kinds = if n > 1 { n as u32 } else { 0 };
    let at = c.words.len();
    c.words.push(PAIR_HEAD | kinds << 8 | head);
    let mut end = c.words.len();
    for f in &z.filters {
        // Wrong compile (scenario mutant, CR 701.23a): the filter passes every card.
        let f = if crate::toggle::on("search-filter-ignored") {
            &Filter::Any
        } else {
            f
        };
        let here = row(&filter_ref(c, f, t)?).ok_or("compile:search filters")?;
        if here != end {
            return Err("compile:search filters".into());
        }
        end = c.words.len();
    }
    t.lines.push(format!("SEARCH r{k}, #@F{at}, {who}"));
    Ok(())
}

/// Compiles a `Library::SearchZones` instruction into `t` (CR 701.23a, 701.23b). A player who
/// searches another's zones, and "all cards", refuse by name.
pub(super) fn search(z: &SearchZones, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    guards((&z.searcher, &z.owner), false, z.into, c, t)?;
    // CR 400.2, 701.23b: "all cards" would find each of the graveyard's matches first.
    if z.every {
        return Err("engine:search for every card".into());
    }
    if t.batched || looked(t) {
        return Err("engine:search in a batch".into());
    }
    let n = z.filters.len();
    if !(1..=5).contains(&n) || z.max == 0 || !(z.graveyard || z.hand) {
        return Err("compile:search zones".into());
    }
    let who = player(&z.searcher, t)?;
    c.library = true;
    let k = t.reg()?;
    let most = if n > 1 { n as u8 } else { z.max };
    let grave = if z.graveyard { GRAVEYARD } else { 0 };
    // Wrong compile (scenario mutant, CR 701.23a): the hand is left out.
    let hand = if z.hand && !crate::toggle::on("search-zones-without-hand") {
        HAND
    } else {
        0
    };
    let others = grave | hand;
    // "A card" of one kind: a public match is found (CR 400.2, 701.23b).
    let one = n == 1 && z.max == 1 && !crate::toggle::on("search-graveyard-may-fail");
    let public = if one { PUBLIC } else { 0 };
    // Wrong compile (scenario mutant, CR 701.23a): the graveyard alone is searched.
    let library = if crate::toggle::on("search-graveyard-only") {
        0
    } else {
        LIBRARY
    };
    // Wrong compile (rule-wide scenario mutant `SearchMustFind`, CR 701.23b): a match has to be found.
    let min = if crate::toggle::on("search-must-find") {
        1u16 << 8
    } else {
        0
    };
    t.lines
        .push(format!("LOAD r{k}, #{}", u16::from(most) | min));
    if n > 1 {
        t.lines.push(format!("SET_OP s{n}, s{n}, #0"));
    }
    if crate::toggle::on("search-ignored") {
        // Wrong compile (scenario mutant, CR 701.23a): no search is made.
        t.lines.push("SET_OP s0, s0, #0".into());
        t.library_asked = Some(None);
    } else if z.asked {
        ask(z, (k, &who), [others, public, library], c, t)?;
    } else {
        op(z, others | public | library, (k, &who), c, t)?;
        t.library_asked = Some(None);
    }
    t.found_live = true;
    t.last_search = Some((most, z.searcher));
    super::super::results::found(t);
    Ok(())
}

/// "And/or": the question about the library, then the search the answer names (CR 701.23a).
/// It is asked with an empty library too: that one can be searched, and is shuffled (CR 701.24a).
fn ask(
    z: &SearchZones,
    (k, who): (u8, &str),
    [others, public, library]: [u32; 3],
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let asked = t.reg()?;
    // Wrong compile (rule-wide scenario mutant `MayForced`, CR 608.2d): never asked.
    if crate::toggle::on("split-found-choice-skipped") {
        t.lines.push(format!("LOAD r{asked}, #1"));
    } else {
        t.lines.push(format!("CHOOSE_MAY r{asked}, {who}"));
    }
    let jump = t.pc();
    t.lines.push(String::new());
    // The hand is hidden, so a search that could be of the hand alone may find nothing.
    let least = if z.hand { 0 } else { public };
    op(z, others | least, (k, who), c, t)?;
    let skip = t.pc();
    t.lines.push(String::new());
    // After a yes nothing has to be found: the library alone is a choice too (CR 701.23b).
    let yes = t.pc();
    // Wrong compile (scenario mutant, CR 701.23b): a match has to be found.
    if crate::toggle::on("search-forced-to-find") {
        t.lines.push(format!("LOAD r{k}, #{}", 1 << 8 | 1));
    }
    op(z, others | library, (k, who), c, t)?;
    let end = t.pc();
    t.lines[jump] = format!("JUMP_IF r{asked}, #{yes}");
    t.lines[skip] = format!("JUMP #{end}");
    // Wrong compile (scenario mutant, CR 701.24a): only a card found in the library counts.
    if crate::toggle::on("search-shuffles-only-on-library-find") {
        let (o, hit) = (t.reg()?, t.reg()?);
        let f = filter_ref(c, &Filter::Zone(Zone::Library), t)?;
        t.lines.push(format!("LOAD r{asked}, #0"));
        let head = t.pc();
        t.lines.push(String::new());
        t.lines.push(format!("TEST r{hit}, {f}, r{o}"));
        t.lines.push(format!("ADD r{asked}, r{asked}, r{hit}"));
        t.lines.push(format!("NEXT #{head}"));
        t.lines[head] = format!("FOR_EACH_IN r{o}, s0, #{}", t.pc());
    }
    t.library_asked = Some(Some(asked));
    Ok(())
}
