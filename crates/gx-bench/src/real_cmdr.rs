//! `gx-bench::real_cmdr`: four legal Commander decks of real cards from
//! everything the pipeline compiles, and the counts of what a game of them
//! reaches (CR 903).
//!
//! The pool is every Commander-legal lowered pool card that
//! `gx_compile::layout::compile` accepts and that has a card type (CR 100.2a:
//! a sticker sheet has none and is no card of a deck), less the Attractions
//! (CR 718.2: they do not count toward the size of a deck). Decks are chosen by
//! shape and order, never by name:
//!
//! - the four colours are picked as [`crate::real`] picks them (most
//!   mono-coloured nonland cards by cost, ties in WUBRG order, a basic land
//!   of the colour needed), here over the whole compiled pool, among colours
//!   that also have a commander;
//! - the commander is the legendary creature whose colour identity is
//!   exactly that colour, lowest (mana value, Oracle id) (CR 903.3, 903.4);
//! - the [`SPELLS`] other nonland cards are singleton (903.5b), identity
//!   inside that colour (903.5c), mana value at most [`MAX_MANA_VALUE`],
//!   taken round-robin over the census families
//!   ([`gx_compile::family::family`]) in (family name, mana value, Oracle
//!   id) order, so every family that compiles is in play, leaving out the
//!   families in [`EXCLUDED`];
//! - [`BASICS`] of the colour's basic land: 100 cards with the commander
//!   (903.5a).
//!
//! The program holds only the cards in the four decks, numbered densely
//! ([`RealBook::of`]). Card names stay in memory for gitignored lists only.
//! [`lists`] reads deck lists by Oracle id from the gitignored card
//! directory and reports what blocks them; [`link`] links one game's
//! program from its deck lists.
//!
//! Design: [14-speed-alloc.md](../../../docs/hld/14-speed-alloc.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

pub mod fixed;
pub mod link;
pub mod lists;
pub mod names;
pub mod playable;
mod reach;
pub mod stamp;
pub mod standins;

pub use reach::{Reach, ReachCounts};

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use gx_compile::layout::{Row, compile, types};
use gx_front::lower::cache;
use gx_front::lower::index::Index;
use gx_front::{lower, ogram, sha256};
use gx_prog::card::{CardId, DeckFacts, Identity};
use gx_prog::format::{Deck, DeckError, Entry, FORMATS, FormatId};

use crate::real::{Missing, RealBook, colour_of, deck_facts, legality};

/// Nonland cards per deck besides the commander.
pub const SPELLS: usize = 62;
/// Basic lands per deck.
pub const BASICS: usize = 37;
/// The highest mana value a deck card may have.
pub const MAX_MANA_VALUE: u8 = 6;
/// Version of the deck picker's derived cache format and selection rule.
pub const PICKER_VERSION: u32 = 1;

/// Census families left out of the decks: each stops a game from ending
/// (a refusal, a stall or a loop) and has an ignored defect test in
/// `tests/real_commander.rs`. Families, never cards.
pub const EXCLUDED: &[&str] = &[];

/// Four Commander decks and the program they are built from.
pub struct RealCmdr {
    /// The program: only the decks' cards, ids dense from 1.
    pub book: RealBook,
    /// Each deck's 99 cards (the library), commander not included.
    pub decks: [Vec<u16>; 4],
    /// Each deck's commander.
    pub commanders: [u16; 4],
    /// Names per card id (index = id - 1), for a gitignored deck list only.
    pub names: Vec<String>,
    /// Oracle ids per card id (index = id - 1).
    pub oracle_ids: Vec<String>,
    /// The deck check's facts by card id (index 0 unused).
    pub facts: Vec<DeckFacts>,
    /// The census family per card id (index = id - 1).
    pub families: Vec<&'static str>,
}

/// One compiled pool card.
struct PoolCard<'a> {
    l: &'a lower::Lowered,
    row: Row,
    identity: u8,
    family: &'static str,
}

/// Deterministic 16-hex-character key for the derived Commander deck-list
/// cache over the given lowering key, `gx-compile` sources, and picker sources.
pub fn lists_cache_key_for(
    front_key: &str,
    compile_sources: &[(&str, &str)],
    picker_source: &str,
    real_source: &str,
) -> String {
    let mut ordered: Vec<(&str, &str)> = compile_sources.to_vec();
    ordered.sort_by_key(|(name, _)| *name);
    let mut joined = String::new();
    for (name, text) in ordered {
        joined.push_str(name);
        joined.push('=');
        joined.push_str(&sha256::hex(text.as_bytes()));
        joined.push('\n');
    }
    let compile_digest = sha256::hex(joined.as_bytes());
    let picker_digest = sha256::hex(picker_source.as_bytes());
    let real_digest = sha256::hex(real_source.as_bytes());
    let full = sha256::hex(
        format!("v{PICKER_VERSION}|{front_key}|{compile_digest}|{picker_digest}|{real_digest}")
            .as_bytes(),
    );
    full[..16].to_owned()
}

/// The 16-hex-character key of the current Commander deck-list cache: combines
/// [`PICKER_VERSION`], [`cache::key`] (release hashes, IR version and every
/// lowering source), every `gx-compile` source
/// ([`gx_compile::COMPILE_SOURCES`]) and this picker's sources, so any
/// front-end, compiler or picker change invalidates stale deck-list caches.
pub fn lists_cache_key() -> String {
    lists_cache_key_for(
        &cache::key(),
        gx_compile::COMPILE_SOURCES,
        include_str!("real_cmdr.rs"),
        include_str!("real.rs"),
    )
}

/// Path of the derived deck-list cache for the current lowering, compiler and
/// picker key and [`PICKER_VERSION`] inside a release directory (never
/// tracked).
pub fn lists_cache_path(dir: &Path) -> PathBuf {
    dir.join(format!(
        "cmdr-decks-v{PICKER_VERSION}-{}.tsv",
        lists_cache_key()
    ))
}

/// The four picked decks as [`link::List`]s by Oracle id, cached in the
/// release directory under [`lists_cache_path`]. Reads the sealed cache on
/// a hit; runs [`build`] on a miss and writes the cache atomically.
pub fn picked_lists() -> Result<[link::List; 4], Missing> {
    let dir = ogram::default_dir().ok_or(Missing::Absent)?;
    let path = lists_cache_path(&dir);
    if let Ok(bytes) = std::fs::read(&path)
        && let Some(lists) = parse_lists_cache(&bytes)
    {
        return Ok(lists);
    }
    refresh_picked_lists_at(&path)
}

/// The four decks of `real_cmdr_whole@4`, pinned by Oracle id: a card that compiles for the first
/// time never changes the game that row measures.
pub fn whole_game_lists() -> Result<[link::List; 4], Missing> {
    parse_lists(include_str!("../tables/whole_game.ids.tsv"))
        .ok_or_else(|| Missing::Broken("tables/whole_game.ids.tsv".into()))
}

fn refresh_picked_lists_at(path: &Path) -> Result<[link::List; 4], Missing> {
    let c = build(EXCLUDED)?;
    let lists = c.lists();
    if let Some(raw) = format_lists_cache(&lists) {
        cache::write_atomic(path, &cache::seal(&raw));
    }
    Ok(lists)
}

fn format_lists_cache(lists: &[link::List; 4]) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    for (k, list) in lists.iter().enumerate() {
        for cmdr in &list.commanders {
            if cmdr.is_empty() || cmdr.contains(['\t', '\n']) {
                return None;
            }
            out.extend_from_slice(format!("{k}\tC\t1\t{cmdr}\n").as_bytes());
        }
        for (oid, count) in &list.main {
            if oid.is_empty() || *count == 0 || oid.contains(['\t', '\n']) {
                return None;
            }
            out.extend_from_slice(format!("{k}\tM\t{count}\t{oid}\n").as_bytes());
        }
    }
    Some(out)
}

fn parse_lists_cache(bytes: &[u8]) -> Option<[link::List; 4]> {
    parse_lists(std::str::from_utf8(cache::unseal(bytes)?).ok()?)
}

/// Four deck lists of lines "deck, `C` or `M`, count, Oracle id".
fn parse_lists(text: &str) -> Option<[link::List; 4]> {
    let mut lists: [link::List; 4] = Default::default();
    for line in text.lines().filter(|l| !l.is_empty()) {
        let mut parts = line.split('\t');
        let deck: usize = parts.next()?.parse().ok()?;
        let section = parts.next()?;
        let count: u32 = parts.next()?.parse().ok()?;
        let oid = parts.next()?;
        if parts.next().is_some() || deck >= 4 || count == 0 || oid.is_empty() {
            return None;
        }
        match section {
            "C" if count == 1 => lists[deck].commanders.push(oid.to_owned()),
            "M" => lists[deck].main.push((oid.to_owned(), count)),
            _ => return None,
        }
    }
    let want_main = (SPELLS + BASICS) as u32;
    for list in &lists {
        let main_cards = list
            .main
            .iter()
            .try_fold(0u32, |acc, (_, n)| acc.checked_add(*n))?;
        if list.commanders.len() != 1 || main_cards != want_main {
            return None;
        }
    }
    Some(lists)
}

/// Loads the release and builds the four decks, leaving out [`EXCLUDED`].
pub fn load() -> Result<RealCmdr, Missing> {
    build(EXCLUDED)
}

/// Loads the release and builds the four pinned Commander decks from
/// [`fixed`], lowering only those cards through the release's index: a bench
/// run pays this setup twice, and reading the whole pool was nearly all of it.
pub fn load_fixed() -> Result<RealCmdr, Missing> {
    let dir = ogram::default_dir().ok_or(Missing::Absent)?;
    let broken = |e: &dyn core::fmt::Debug| Missing::Broken(format!("{e:?}"));
    let rel = ogram::Release::open(&dir).map_err(|e| broken(&e))?;
    let index = Index::open(&rel).map_err(|e| broken(&e))?;
    // An id the release lacks is left out here and named by `load_fixed_from`.
    let ids = fixed_ids();
    let held = ids.iter().filter(|id| index.position(id).is_some());
    let cards = index.lower(held).map_err(|e| broken(&e))?;
    let legal = rel.legalities().map_err(|e| broken(&e))?;
    load_fixed_from(&cards, &legal)
}

/// The distinct pinned ids of the four fixed decks, in Oracle-id order.
fn fixed_ids() -> Vec<&'static str> {
    let mut ids: Vec<&str> = fixed::COMMANDERS
        .iter()
        .chain(fixed::SPELLS.iter().flatten())
        .chain(fixed::BASICS.iter())
        .copied()
        .collect();
    ids.sort_unstable();
    ids.dedup();
    ids
}

/// [`load_fixed`] over an already-lowered slice (in Oracle-id order) and
/// legality table. Never scans, counts or sorts the rest of the pool.
pub fn load_fixed_from(
    all: &[lower::Lowered],
    legal: &BTreeMap<String, [u8; 7]>,
) -> Result<RealCmdr, Missing> {
    let ids = fixed_ids();
    let st = gx_compile::filter::Subtypes::default();
    // CR 201.2: a card's text may name a card, itself too.
    crate::real::faces::name_cards(all, &st);
    let mut pool = Vec::with_capacity(ids.len());
    for &id in &ids {
        let idx = all
            .binary_search_by(|l| l.oracle_id.as_str().cmp(id))
            .map_err(|_| Missing::Broken(format!("pinned id {id} not in the release")))?;
        let l = &all[idx];
        let row =
            compile(&l.card, &st).map_err(|e| Missing::Broken(format!("pinned id {id}: {e}")))?;
        // CR 100.2a: a pinned deck card must be a card, with at least one card type.
        if row.types == 0 {
            return Err(Missing::Broken(format!("pinned id {id}: no card type")));
        }
        pool.push(PoolCard {
            identity: gx_compile::layout::identity_of(&[&l.card]),
            family: gx_compile::family::family(&l.card, &l.kinds, &row),
            l,
            row,
        });
    }
    let pos = |oid: &str| ids.binary_search(&oid).unwrap_or(0);
    let picked: [Picked; 4] = core::array::from_fn(|k| {
        let cmdr = pos(fixed::COMMANDERS[k]);
        let spells = fixed::SPELLS[k].iter().map(|&oid| pos(oid)).collect();
        let basic = pos(fixed::BASICS[k]);
        (cmdr, spells, basic)
    });
    assemble(&pool, &picked, legal)
}

/// [`load`] leaving out the census families in `excluded`.
pub fn build(excluded: &[&str]) -> Result<RealCmdr, Missing> {
    let dir = ogram::default_dir().ok_or(Missing::Absent)?;
    let broken = |e: &dyn core::fmt::Debug| Missing::Broken(format!("{e:?}"));
    let rel = ogram::Release::open(&dir).map_err(|e| broken(&e))?;
    let all = lower::cached(&rel).map_err(|e| broken(&e))?;
    let legal = rel.legalities().map_err(|e| broken(&e))?;
    let st = gx_compile::filter::Subtypes::default();
    // CR 201.2: a card's text may name a card, itself too.
    crate::real::faces::name_cards(&all, &st);
    let pool: Vec<PoolCard<'_>> = all
        .iter()
        .filter(|l| legality::is_commander_legal(legal.get(&l.oracle_id)))
        // CR 712.1, 701.42a, 718.2: a melded card is no card of a deck, and an Attraction counts for none.
        .filter(|l| l.fills_a_deck())
        .filter_map(|l| {
            st.next_judged();
            let row = compile(&l.card, &st).ok()?;
            // CR 100.2a: a deck holds cards, and a face with no card type (a sticker sheet) is none.
            if row.types == 0 {
                return None;
            }
            Some(PoolCard {
                identity: gx_compile::layout::identity_of(&[&l.card]),
                family: gx_compile::family::family(&l.card, &l.kinds, &row),
                l,
                row,
            })
        })
        .collect();
    let picked = pick(&pool, excluded)?;
    assemble(&pool, &picked, &legal)
}

/// One deck as pool indexes: (commander, spells, basic land).
type Picked = (usize, Vec<usize>, usize);

/// The colour of a basic land whose only mana is that colour.
fn basics(pool: &[PoolCard<'_>]) -> [Option<usize>; 5] {
    let mut basic = [None::<usize>; 5];
    for (i, p) in pool.iter().enumerate() {
        let r = &p.row;
        if r.types & types::LAND != 0 && r.supertypes & 1 != 0 && r.abilities.len() == 1 {
            let c = usize::from(r.abilities[0].adds.first().map_or(u8::MAX, |a| a.0));
            if let Some(b) = basic.get_mut(c).filter(|b| b.is_none()) {
                *b = Some(i);
            }
        }
    }
    basic
}

/// The commander of colour `c`: the legendary creature of identity exactly
/// `c`, lowest (mana value, Oracle id).
fn commander_of(pool: &[PoolCard<'_>], c: u8) -> Option<usize> {
    (0..pool.len())
        .filter(|&i| {
            let r = &pool[i].row;
            r.types & types::CREATURE != 0 && r.supertypes & 2 != 0 && pool[i].identity == 1 << c
        })
        .min_by(|&a, &b| key(&pool[a]).cmp(&key(&pool[b])))
}

fn key<'a>(p: &PoolCard<'a>) -> (u8, &'a str) {
    (p.row.mana_value, p.l.oracle_id.as_str())
}

/// The four decks' pool indexes.
fn pick(pool: &[PoolCard<'_>], excluded: &[&str]) -> Result<[Picked; 4], Missing> {
    let basic = basics(pool);
    let mut count = [0usize; 5];
    for p in pool.iter().filter(|p| p.row.types & types::LAND == 0) {
        if let Some(Some(c)) = colour_of(&p.row) {
            count[usize::from(c)] += 1;
        }
    }
    let mut colours: Vec<u8> = (0..5u8)
        .filter(|&c| basic[usize::from(c)].is_some() && commander_of(pool, c).is_some())
        .collect();
    colours.sort_by_key(|&c| (core::cmp::Reverse(count[usize::from(c)]), c));
    if colours.len() < 4 {
        return Err(Missing::Broken(
            "fewer than four colours have a basic land and a commander".into(),
        ));
    }
    let mut out: Vec<Picked> = Vec::new();
    for &c in colours.iter().take(4) {
        let cmdr = commander_of(pool, c).unwrap_or(0);
        let spells = spells_of(pool, c, cmdr, excluded);
        if spells.len() < SPELLS {
            return Err(Missing::Broken(format!(
                "colour {c}: {} cards for {SPELLS}",
                spells.len()
            )));
        }
        out.push((cmdr, spells, basic[usize::from(c)].unwrap_or(0)));
    }
    out.try_into()
        .map_err(|_| Missing::Broken("four decks".into()))
}

/// The [`SPELLS`] nonland cards of colour `c`, round-robin over families.
fn spells_of(pool: &[PoolCard<'_>], c: u8, cmdr: usize, excluded: &[&str]) -> Vec<usize> {
    let mut by_family: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
    for (i, p) in pool.iter().enumerate() {
        if i != cmdr
            && p.row.types & types::LAND == 0
            && p.identity & !(1 << c) == 0
            && p.row.mana_value <= MAX_MANA_VALUE
            && !excluded.contains(&p.family)
        {
            by_family.entry(p.family).or_default().push(i);
        }
    }
    for v in by_family.values_mut() {
        v.sort_by(|&a, &b| key(&pool[a]).cmp(&key(&pool[b])));
    }
    let mut out = Vec::with_capacity(SPELLS);
    let deepest = by_family.values().map(Vec::len).max().unwrap_or(0);
    'rounds: for k in 0..deepest {
        for v in by_family.values() {
            if out.len() == SPELLS {
                break 'rounds;
            }
            if let Some(&i) = v.get(k) {
                out.push(i);
            }
        }
    }
    out
}

/// The program of the picked cards, ids dense in pool (Oracle id) order.
fn assemble(
    pool: &[PoolCard<'_>],
    picked: &[Picked; 4],
    legal: &BTreeMap<String, [u8; 7]>,
) -> Result<RealCmdr, Missing> {
    let mut used: Vec<usize> = picked
        .iter()
        .flat_map(|(c, s, b)| core::iter::once(*c).chain(s.iter().copied()).chain([*b]))
        .collect();
    used.sort_unstable();
    used.dedup();
    let id = |i: usize| -> u16 { used.binary_search(&i).map_or(0, |k| k as u16 + 1) };
    let mut cards: Vec<&lower::Lowered> = used.iter().map(|&i| pool[i].l).collect();
    let dir = ogram::default_dir().ok_or(Missing::Absent)?;
    let dungeons = lower::dungeon::outside(&cards, &dir).map_err(Missing::Broken)?;
    cards.extend(dungeons.cards.iter());
    let book = RealBook::of(&cards).map_err(Missing::Broken)?;
    let facts = deck_facts(&cards, &book.rows, legal);
    let decks: [Vec<u16>; 4] = core::array::from_fn(|k| {
        let (_, s, b) = &picked[k];
        let mut d: Vec<u16> = s.iter().map(|&i| id(i)).collect();
        d.resize(SPELLS + BASICS, id(*b));
        d
    });
    Ok(RealCmdr {
        commanders: core::array::from_fn(|k| id(picked[k].0)),
        decks,
        names: cards.iter().map(|l| l.name.clone()).collect(),
        oracle_ids: cards.iter().map(|l| l.oracle_id.clone()).collect(),
        families: (used.iter().map(|&i| pool[i].family))
            .chain(dungeons.cards.iter().map(|_| "dungeon"))
            .collect(),
        facts,
        book,
    })
}

impl RealCmdr {
    /// Deck `k` against the Commander row's deck check (CR 903.5): its
    /// commander and its 99 as counted lines.
    pub fn check(&self, k: usize) -> Result<(), DeckError> {
        let mut counts: BTreeMap<u16, u16> = BTreeMap::new();
        for &c in self.decks.get(k).map_or(&[][..], Vec::as_slice) {
            *counts.entry(c).or_default() += 1;
        }
        let main: Vec<Entry> = counts
            .into_iter()
            .map(|(card, count)| Entry {
                card: CardId(card),
                count,
            })
            .collect();
        let commanders = [CardId(self.commanders.get(k).copied().unwrap_or(0))];
        let deck = Deck {
            commanders: &commanders,
            chosen: Identity::NONE,
            main: &main,
            sideboard: &[],
        };
        gx_prog::format::check(&FORMATS[FormatId::Commander as usize], &self.facts, &deck)
    }

    /// The card types (02-signature bits) of card id `card`; 0 for a face with
    /// none or an id past the program.
    pub fn card_types(&self, card: u16) -> u16 {
        usize::from(card)
            .checked_sub(1)
            .and_then(|i| self.book.rows.get(i))
            .map_or(0, |r| r.types)
    }

    /// The four decks as [`link::List`]s by Oracle id in library order.
    pub fn lists(&self) -> [link::List; 4] {
        core::array::from_fn(|k| {
            let mut main: Vec<(String, u32)> = Vec::new();
            for &id in &self.decks[k] {
                let oid = &self.oracle_ids[usize::from(id) - 1];
                match main.last_mut() {
                    Some((last, n)) if last == oid => *n += 1,
                    _ => main.push((oid.clone(), 1)),
                }
            }
            let cmdr = self.oracle_ids[usize::from(self.commanders[k]) - 1].clone();
            link::List {
                main,
                commanders: vec![cmdr],
            }
        })
    }

    /// The census family of card id `card`.
    pub fn family(&self, card: u16) -> &'static str {
        usize::from(card)
            .checked_sub(1)
            .and_then(|i| self.families.get(i))
            .copied()
            .unwrap_or("?")
    }
}
