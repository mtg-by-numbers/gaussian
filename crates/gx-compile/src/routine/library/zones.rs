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

use super::super::{Compiled, Text, each_obj, filter_ref};
use super::pair::{PAIR_HEAD, row};
use super::{guards, looked, whose};
use crate::filter::Refusal;
use gx_ir::filter::{Filter, ObjSet, PlayerRef, PlayerSet, Zone};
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

/// Refuses by name a search this module does not compile.
fn check(z: &SearchZones, c: &Compiled, t: &Text<'_>) -> Result<(), Refusal> {
    let you = z.searcher == PlayerRef::You;
    guards((&z.searcher, &z.owner), you, z.into, c, t)?;
    let n = z.filters.len();
    if z.asked && (z.owner != z.searcher || z.every) || z.every && n != 1 {
        return Err("engine:search of zones asked".into());
    }
    if t.batched || looked(t) {
        return Err("engine:search in a batch".into());
    }
    if !(1..=5).contains(&n) || z.max == 0 || !(z.graveyard || z.hand) {
        return Err("compile:search zones".into());
    }
    Ok(())
}

/// The header bits of `z`: the zones beside the library, whether a public match has to be found,
/// and the library.
fn bits(z: &SearchZones) -> [u32; 3] {
    let on = |yes: bool, bit: u32| if yes { bit } else { 0 };
    // Wrong compile (scenario mutant, CR 701.23a): the hand is left out.
    let hand = z.hand && !crate::toggle::on("search-zones-without-hand");
    // "A card" of one kind: a public match is found (CR 400.2, 701.23b).
    let one = z.filters.len() == 1 && z.max == 1;
    let public = one && !crate::toggle::on("search-graveyard-may-fail");
    // Wrong compile (scenario mutant, CR 701.23a): the graveyard alone is searched.
    let library = !crate::toggle::on("search-graveyard-only");
    let theirs = on(z.owner != z.searcher, OTHER);
    let others = on(z.graveyard && !z.every, GRAVEYARD) | on(hand, HAND) | theirs;
    [others, on(public, PUBLIC), on(library, LIBRARY)]
}

/// "All cards": a graveyard is public, so each of its matches is found with no choice
/// (CR 400.2, 701.23b).
fn public(z: &SearchZones, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    // Wrong compile (scenario mutant): they are left unfound.
    let left = crate::toggle::on("search-graveyard-may-fail");
    let Some(f) = (z.filters.first()).filter(|_| z.every && z.graveyard && !left) else {
        return Ok(());
    };
    let yard = ObjSet::Zone {
        zone: Zone::Graveyard,
        players: Some(PlayerSet::One(z.owner)),
        filter: f.clone(),
    };
    each_obj(&yard, true, false, t, c, |o| format!("SET_ADD s0, {o}, #0"))
}

/// Compiles a `Library::SearchZones` instruction into `t` (CR 701.23a, 701.23b). You may search
/// another player's zones: the op's header says so and names their seat. For "all cards" the hidden
/// zones alone are asked about ([`public`]).
pub(super) fn search(z: &SearchZones, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    check(z, c, t)?;
    let n = z.filters.len();
    let who = whose(&z.owner, z.owner != z.searcher, t)?;
    c.library = true;
    let k = t.reg()?;
    let most = if n > 1 { n as u8 } else { z.max };
    let [others, least, library] = bits(z);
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
        ask(z, (k, &who), [others, least, library], c, t)?;
    } else {
        op(z, others | least | library, (k, &who), c, t)?;
        t.library_asked = Some(None);
    }
    public(z, c, t)?;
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
