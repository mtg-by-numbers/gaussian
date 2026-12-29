//! A program linked per game from its deck lists (CR 100.2a, 903.5).
//!
//! A program holds at most [`ID_SPACE`] cards (its routine ids: triggers at
//! `0x4800 + card * 8` and, past the eighth, `0x6800 + card * 4`, below the engine's reserved `0x7C00`), so the whole
//! compiled pool is never one program. A game's program is the cards its lists
//! name:
//!
//! 1. [`Pool::load`], once per process: the lowered-cache index, the
//!    front end's verdicts (the refusal kinds of the rest) and the legality
//!    status codes, by Oracle id. It lowers and compiles nothing: a card is
//!    lowered on first use ([`Pool::lowered`]), once.
//! 2. [`link`], once per game: resolve each list line (an Oracle id, or the
//!    name of a lowered card) in the pool, refuse the lists when the
//!    distinct cards pass [`ID_SPACE`] (`link:id space`) or any card is
//!    blocked (its [`Pool::reasons`]), else compile the chosen cards through
//!    [`RealBook::of`], ids dense from 1 in Oracle-id order, with each card's
//!    deck facts and legality word.
//!    A list never names the card a meld pair makes (CR 712.1); when the lists hold both
//!    halves it joins the program after their cards (`Pool::meld_results`).
//! 3. [`Linked::check`] per deck and format row: the format's deck check
//!    (`gx_prog::format::check`) over the linked facts; a card banned or not
//!    legal in the row's field comes back `Banned` or `NotLegal`.
//!
//! Reasons are strings, one table for [`link`] and the deck-list report
//! ([`super::lists::report`]): `pool:absent` (not a card of the release's
//! tracked-format pool, or a name no lowered card has), the front
//! end's refusal kinds, or the compiler's `engine:` and `compile:` kinds.
//!
//! Design: [15-everything-in.md](../../../../docs/hld/15-everything-in.md) ("Legality word"); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use std::collections::BTreeMap;
use std::sync::OnceLock;

use gx_front::lower::index::Index;
use gx_front::{lower, ogram};
use gx_prog::card::{CardId, DeckFacts, Identity};
use gx_prog::format::deck;
use gx_prog::format::{Deck, DeckError, Entry, FORMATS, Format, FormatId, Legality};

use crate::real::{Missing, RealBook, compile_lowered, deck_facts, faces, legality_of};

/// The most distinct cards one program holds (its routine id space).
pub const ID_SPACE: usize = 1_023;

/// The most cards one list holds, commanders included and Attractions not (`deck::count`): the Commander row's
/// `deck_max` in the format table (CR 903.5a). A list past it is refused
/// before any deck is built ([`OVERSIZE`]).
pub const MAX_DECK: u32 = match FORMATS[FormatId::Commander as usize].deck_max {
    Some(m) => m as u32,
    None => 100,
};

/// The reason for a lowered card whose cache entry cannot be read.
pub const UNREADABLE: &str = "pool:unreadable";
/// The reason for a melded card: it exists only as the result of a meld, never in a deck.
pub const MELD_RESULT: &str = "pool:meld_result";
/// The reason for a card the release's pool does not hold.
pub const ABSENT: &str = "pool:absent";
/// The reason for a list holding more than [`MAX_DECK`] cards.
pub const OVERSIZE: &str = "link:deck size";
/// The reason for lists naming more than [`ID_SPACE`] distinct cards.
pub const PAST_ID_SPACE: &str = "link:id space";
/// The parser kind of a card name in a filter (`gx_front::lower::kinds`, CR 201.2).
const NAMED: &str = "ObjectFilter::Name";
/// The kind of a token made by a card's name alone (CR 111.11).
const NAMED_TOKEN: &str = "TokenRecipe::Named";
/// The reason when the chosen cards compile one by one but not as one
/// program (the program's own error follows in [`Refused::cards`]).
pub const PROGRAM: &str = "link:program";

/// The compiled pool, loaded once per process: the lowered-cache index, the
/// compile verdicts and legality codes. A card is lowered on first use, once.
pub struct Pool {
    /// The byte-range index over the lowered cards, in Oracle-id order.
    index: Index,
    /// One slot per index entry, filled on first access (`None`: unreadable).
    slots: Vec<OnceLock<Option<lower::Lowered>>>,
    /// Cached refusal reasons per index entry (`empty` = compiles & linkable).
    reasons_cache: Vec<OnceLock<Vec<String>>>,
    /// Every pool card's front-end refusal kinds, empty when it lowers.
    verdicts: BTreeMap<String, Vec<String>>,
    /// Legality status codes by Oracle id ([`ogram::Release::legalities`]).
    legal: BTreeMap<String, [u8; 7]>,
    /// The release's directory, to read its dungeon cards on first need.
    dir: std::path::PathBuf,
}

impl Pool {
    /// Opens the release's lowered-cache index and reads the verdicts and
    /// legality codes; lowers nothing. [`Missing::Absent`] with no release.
    pub fn load() -> Result<Pool, Missing> {
        let dir = ogram::default_dir().ok_or(Missing::Absent)?;
        let broken = |e: &dyn core::fmt::Debug| Missing::Broken(format!("{e:?}"));
        let rel = ogram::Release::open(&dir).map_err(|e| broken(&e))?;
        let index = Index::open(&rel).map_err(|e| broken(&e))?;
        let verdicts = lower::verdicts(&rel).map_err(|e| broken(&e))?;
        let mut legal = rel.legalities().map_err(|e| broken(&e))?;
        legal.retain(|id, _| verdicts.contains_key(id));
        let n = index.len();
        let slots = (0..n).map(|_| OnceLock::new()).collect();
        let reasons_cache = (0..n).map(|_| OnceLock::new()).collect();
        Ok(Pool {
            index,
            slots,
            reasons_cache,
            verdicts,
            legal,
            dir,
        })
    }

    /// The lowered card at Oracle-id-order position `i`, lowered on first
    /// access and kept; `None` past the pool or when its cache entry cannot
    /// be read.
    pub fn lowered(&self, i: usize) -> Option<&lower::Lowered> {
        self.slots
            .get(i)?
            .get_or_init(|| self.index.lower_at(i).ok().flatten())
            .as_ref()
    }

    /// Lowers every unset slot in `positions` with one [`Index::lower`] call.
    ///
    /// On error leaves the slots untouched so [`Pool::lowered`] falls back
    /// per card and isolates any unreadable entry to its own slot.
    fn fill(&self, positions: impl IntoIterator<Item = usize>) {
        let pending: Vec<usize> = positions
            .into_iter()
            .filter(|&i| self.slots.get(i).is_some_and(|s| s.get().is_none()))
            .collect();
        if pending.is_empty() {
            return;
        }
        let ids = pending.iter().filter_map(|&i| self.index.id_at(i));
        if let Ok(cards) = self.index.lower(ids) {
            for (i, card) in pending.into_iter().zip(cards) {
                if let Some(slot) = self.slots.get(i) {
                    let _ = slot.set(Some(card));
                }
            }
        }
    }

    /// Lowers every unset card in `lines` in one sequential pass over the cache.
    pub fn prefill<'a>(&self, lines: impl IntoIterator<Item = &'a str>) {
        let mut pos: Vec<usize> = lines
            .into_iter()
            .filter_map(|l| self.resolve(l).and_then(|id| self.position(id)))
            .collect();
        pos.sort_unstable();
        pos.dedup();
        self.fill(pos);
    }

    /// The melded card of each complete meld pair in `cards`, once each, in Oracle-id order
    /// (CR 701.42a, 713.1): a game that holds both halves needs the card they make. One the
    /// front end or the compiler refuses is left out, and its halves then have no pair.
    fn meld_results(&self, cards: &[&lower::Lowered]) -> Vec<&lower::Lowered> {
        let mut at: Vec<usize> = cards
            .iter()
            .filter_map(|l| l.meld.as_ref())
            .filter(|(partner, _)| cards.iter().any(|c| c.name == *partner))
            .filter_map(|(_, result)| self.position(self.index.id_by_name(result)?))
            .collect();
        at.sort_unstable();
        at.dedup();
        at.into_iter()
            .filter_map(|i| self.lowered(i))
            .filter(|l| self.census_refusal(l).is_none())
            .collect()
    }

    /// The cards the tokens of `cards` are (CR 111.11), and theirs in turn,
    /// once each. One the front end or the compiler refuses is left out, and its
    /// maker then refuses with the program.
    fn named_tokens<'a>(&'a self, cards: &[&'a lower::Lowered]) -> Vec<&'a lower::Lowered> {
        let mut all = cards.to_vec();
        loop {
            let more: Vec<&lower::Lowered> = faces::named_elsewhere(&all)
                .into_iter()
                .filter_map(|n| self.position(self.index.id_by_name(n)?))
                .filter_map(|i| self.lowered(i))
                .filter(|l| self.census_refusal(l).is_none())
                .collect();
            if more.is_empty() {
                return all.split_off(cards.len());
            }
            all.extend(more);
        }
    }

    /// Every lowered card, in Oracle-id order (lowers them all: for the
    /// stand-in stock only).
    pub fn all(&self) -> impl Iterator<Item = &lower::Lowered> {
        self.fill(0..self.slots.len());
        (0..self.slots.len()).filter_map(|i| self.lowered(i))
    }

    /// The position of a lowered card's Oracle id.
    pub(crate) fn position(&self, oracle_id: &str) -> Option<usize> {
        self.index.position(oracle_id)
    }

    /// How many cards have been lowered so far.
    pub fn lowered_count(&self) -> usize {
        filled(&self.slots)
    }

    /// The Oracle id a list line names: itself when it is a pool card's
    /// Oracle id, else the lowered card of that name; `None` otherwise.
    pub fn resolve<'a>(&'a self, line: &'a str) -> Option<&'a str> {
        if let Some((k, _)) = self.verdicts.get_key_value(line) {
            return Some(k.as_str());
        }
        self.index.id_by_name(line)
    }

    /// The census's refusal of a lowered card, `None` when it compiles: every
    /// face with its Class level bars or Case marks ([`compile_lowered`]), and
    /// a name it reads found among the pool's names (CR 201.4), as the census
    /// gives every card's. The names are given only to a refused card that reads a
    /// name, so other cards never build the table.
    fn census_refusal(&self, l: &lower::Lowered) -> Option<String> {
        let st = gx_compile::filter::Subtypes::default();
        match compile_lowered(l, &st) {
            Err(_) if l.kinds.contains(NAMED) || l.kinds.contains(NAMED_TOKEN) => {
                let st = gx_compile::filter::Subtypes::default();
                st.set_card_names(
                    (0..self.index.len())
                        .filter_map(|i| Some((self.index.name_at(i)?, i as u16 + 1))),
                );
                compile_lowered(l, &st).err()
            }
            r => r.err(),
        }
    }

    /// Why the card `oracle_id` cannot be linked, empty when it can: the
    /// census's refusal for a lowered card (`census_refusal`, on demand),
    /// the front end's kinds for a pool card that does not lower, else
    /// [`ABSENT`].
    pub fn reasons(&self, oracle_id: &str) -> Vec<String> {
        if let Some(i) = self.position(oracle_id) {
            return self.reasons_cache[i]
                .get_or_init(|| {
                    let Some(l) = self.lowered(i) else {
                        return vec![UNREADABLE.to_owned()];
                    };
                    // CR 712.1, 701.42a: a melded card is no card of a deck.
                    if l.is_meld_result() {
                        return vec![MELD_RESULT.to_owned()];
                    }
                    self.census_refusal(l).into_iter().collect()
                })
                .clone();
        }
        match self.verdicts.get(oracle_id) {
            Some(ks) if !ks.is_empty() => ks.clone(),
            _ => vec![ABSENT.to_owned()],
        }
    }

    /// The card's legality word from the release ([`Legality::NONE`] for a
    /// card outside the pool).
    pub fn legality(&self, oracle_id: &str) -> Legality {
        legality_of(self.legal.get(oracle_id))
    }

    /// Whether the card lowered (it may still fail to compile).
    pub fn is_lowered(&self, oracle_id: &str) -> bool {
        self.position(oracle_id).is_some()
    }

    /// Every pool card's Oracle id, in order.
    pub fn ids(&self) -> impl Iterator<Item = &str> {
        self.verdicts.keys().map(String::as_str)
    }

    /// The lowered cards' Oracle ids, in order.
    pub fn lowered_ids(&self) -> impl Iterator<Item = &str> {
        self.index.ids()
    }
}

/// One deck: card names or Oracle ids, with counts; commanders apart.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct List {
    /// The deck's lines in library order, commanders not repeated.
    pub main: Vec<(String, u32)>,
    /// The commanders (none for a format without them).
    pub commanders: Vec<String>,
}

impl List {
    /// The cards the list holds, commanders included; `u32::MAX` when the
    /// counts overflow a `u32` (checked: no count is trusted).
    pub fn size(&self) -> u32 {
        let main = self
            .main
            .iter()
            .try_fold(0u32, |a, (_, n)| a.checked_add(*n));
        let all = main.and_then(|m| m.checked_add(u32::try_from(self.commanders.len()).ok()?));
        all.unwrap_or(u32::MAX)
    }
}

/// One game's program and its decks as card ids.
pub struct Linked {
    /// The program: the lists' cards, ids dense from 1 in Oracle-id order.
    pub book: RealBook,
    /// Names per card id (index = id - 1), for a gitignored list only.
    pub names: Vec<String>,
    /// Oracle ids per card id (index = id - 1), 1:1 with `book` (including
    /// any appended outside-the-game dungeon cards and melded cards).
    pub oracle_ids: Vec<String>,
    /// The deck check's facts by card id (index 0 unused), each with its
    /// legality word from the release.
    pub facts: Vec<DeckFacts>,
    /// Each list's main deck, one id per copy, in list order.
    pub decks: Vec<Vec<u16>>,
    /// Each list's commanders.
    pub commanders: Vec<Vec<u16>>,
}

/// Why lists were not linked: no program is built.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Refused {
    /// Cards per reason (each distinct card once per reason), or
    /// [`PAST_ID_SPACE`] with the distinct card count.
    pub by_reason: BTreeMap<String, usize>,
    /// Each blocked card as its list line names it (Oracle id or name),
    /// with its reasons; empty for [`PAST_ID_SPACE`].
    pub cards: Vec<(String, Vec<String>)>,
}

impl Refused {
    fn one(reason: &str, n: usize, cards: Vec<(String, Vec<String>)>) -> Self {
        Refused {
            by_reason: BTreeMap::from([(reason.to_owned(), n)]),
            cards,
        }
    }
}

/// Links one game's program from its lists: every card resolved, linkable
/// and inside [`ID_SPACE`], every list inside [`MAX_DECK`], else [`Refused`]
/// with every blocked card. The deck check is the caller's ([`Linked::check`]).
pub fn link(pool: &Pool, lists: &[List]) -> Result<Linked, Refused> {
    let lines = lists
        .iter()
        .flat_map(|l| l.main.iter().map(|(c, _)| c).chain(l.commanders.iter()));
    // Line text to its Oracle id, when it resolves.
    let mut seen: BTreeMap<&str, Option<&str>> = BTreeMap::new();
    for line in lines {
        seen.entry(line.as_str())
            .or_insert_with(|| pool.resolve(line));
    }
    let mut chosen: Vec<usize> = Vec::new();
    let mut blocked: Vec<(String, Vec<String>)> = Vec::new();
    for (&line, &id) in &seen {
        match id.and_then(|id| pool.position(id)) {
            Some(i) => chosen.push(i),
            None => blocked.push((line.to_owned(), pool.reasons(id.unwrap_or(line)))),
        }
    }
    chosen.sort_unstable();
    chosen.dedup();
    if chosen.len() + blocked.len() > ID_SPACE {
        return Err(Refused::one(
            PAST_ID_SPACE,
            chosen.len() + blocked.len(),
            Vec::new(),
        ));
    }
    pool.fill(chosen.iter().copied());
    for (&line, &id) in &seen {
        if let Some(id) = id.filter(|id| pool.position(id).is_some()) {
            let r = pool.reasons(id);
            if !r.is_empty() {
                blocked.push((line.to_owned(), r));
            }
        }
    }
    if !blocked.is_empty() {
        blocked.sort();
        let mut by_reason = BTreeMap::new();
        for k in blocked.iter().flat_map(|(_, r)| r) {
            *by_reason.entry(k.clone()).or_default() += 1;
        }
        return Err(Refused {
            by_reason,
            cards: blocked,
        });
    }
    assemble(pool, &seen, &chosen, lists)
}

/// The program of the chosen lowered indexes and the lists as ids.
fn assemble(
    pool: &Pool,
    seen: &BTreeMap<&str, Option<&str>>,
    chosen: &[usize],
    lists: &[List],
) -> Result<Linked, Refused> {
    pool.fill(chosen.iter().copied());
    let mut cards: Vec<&lower::Lowered> = chosen.iter().filter_map(|&i| pool.lowered(i)).collect();
    let broken = |e: String| Refused::one(PROGRAM, 1, vec![(PROGRAM.to_owned(), vec![e])]);
    let dungeons = lower::dungeon::outside(&cards, &pool.dir).map_err(broken)?;
    cards.extend(dungeons.cards.iter());
    // The card a meld pair of the lists makes, after every other card, so no id moves.
    let melded = pool.meld_results(&cards);
    if !melded.is_empty() && cards.len() + melded.len() > ID_SPACE {
        let n = cards.len() + melded.len();
        return Err(Refused::one(PAST_ID_SPACE, n, Vec::new()));
    }
    cards.extend(melded);
    // The cards tokens are made of by name, last too.
    let named = pool.named_tokens(&cards);
    if !named.is_empty() && cards.len() + named.len() > ID_SPACE {
        let n = cards.len() + named.len();
        return Err(Refused::one(PAST_ID_SPACE, n, Vec::new()));
    }
    cards.extend(named);
    let book = RealBook::of(&cards).map_err(broken)?;
    let facts = deck_facts(&cards, &book.rows, &pool.legal);
    // A line's card id: its lowered index's place in `chosen`, plus one.
    let id = |line: &str| -> u16 {
        seen.get(line)
            .copied()
            .flatten()
            .and_then(|o| pool.position(o))
            .and_then(|i| chosen.binary_search(&i).ok())
            .map_or(0, |k| (k + 1) as u16)
    };
    // Counted before a deck is built, so that no count of a list is trusted.
    for l in lists {
        let lines = l.main.iter().map(|(c, n)| (CardId(id(c)), *n));
        let n =
            deck::count(&facts, l.commanders.len(), lines).map_err(|e| broken(format!("{e:?}")))?;
        if !n.fits(MAX_DECK) {
            return Err(Refused::one(OVERSIZE, l.size() as usize, Vec::new()));
        }
    }
    let decks = lists
        .iter()
        .map(|l| {
            l.main
                .iter()
                .flat_map(|(c, n)| core::iter::repeat_n(id(c), *n as usize))
                .collect()
        })
        .collect();
    let commanders = lists
        .iter()
        .map(|l| l.commanders.iter().map(|c| id(c)).collect())
        .collect();
    Ok(Linked {
        names: cards.iter().map(|l| l.name.clone()).collect(),
        oracle_ids: cards.iter().map(|l| l.oracle_id.clone()).collect(),
        facts,
        book,
        decks,
        commanders,
    })
}

impl Linked {
    /// Deck `k` (its commanders and its main deck as counted lines) against
    /// `format`'s deck check (CR 100.2a, 903.5): `Ok` when legal, else the
    /// first failure (`Size`, `Banned`, `NotLegal`, `Copies`, `Identity`,
    /// ...). A `k` past the lists checks an empty deck.
    pub fn check(&self, k: usize, format: &Format) -> Result<(), DeckError> {
        let mut counts: BTreeMap<u16, u16> = BTreeMap::new();
        for &c in self.decks.get(k).map_or(&[][..], Vec::as_slice) {
            let n = counts.entry(c).or_default();
            *n = n.saturating_add(1);
        }
        let main: Vec<Entry> = counts
            .into_iter()
            .map(|(card, count)| Entry {
                card: CardId(card),
                count,
            })
            .collect();
        let commanders: Vec<CardId> = self
            .commanders
            .get(k)
            .map_or(&[][..], Vec::as_slice)
            .iter()
            .map(|&c| CardId(c))
            .collect();
        let deck = Deck {
            commanders: &commanders,
            chosen: Identity::NONE,
            main: &main,
            sideboard: &[],
        };
        gx_prog::format::check(format, &self.facts, &deck)
    }
}

/// Counts slots holding a lowered value (`Some(Some(_))`), skipping unset
/// slots and unreadable entries (`Some(None)`).
fn filled<T>(slots: &[OnceLock<Option<T>>]) -> usize {
    slots
        .iter()
        .filter(|s| matches!(s.get(), Some(Some(_))))
        .count()
}

/// A table's games: the four lists link once, and each seed's world is built
/// from that one link ([`play`]). The program ([`RealBook`]) is read-only
/// during a game, so a finished world hands it back to seat the next seed;
/// nothing about a seed's game depends on the games before it.
pub(super) mod table {
    use gx_core::control::{Outcome, game::Options};
    use gx_prog::card::DeckFacts;

    use super::{Linked, List, Pool};
    use crate::real::{Real, RealBook};
    use crate::real_cmdr::playable::{SeedRun, seed_run};
    use crate::transition::n4::{Policy, RealWorld, Seating};

    /// The census family per card id of a linked program (index = id - 1):
    /// its cards are the lists' distinct pool cards in Oracle-id order.
    fn families_of(pool: &Pool, lists: &[List], book: &RealBook) -> Vec<&'static str> {
        let mut chosen: Vec<usize> = lists
            .iter()
            .flat_map(|x| x.main.iter().map(|(c, _)| c).chain(x.commanders.iter()))
            .filter_map(|line| pool.resolve(line).and_then(|id| pool.position(id)))
            .collect();
        chosen.sort_unstable();
        chosen.dedup();
        chosen
            .iter()
            .zip(&book.rows)
            .map(|(&i, row)| {
                pool.lowered(i)
                    .map_or("?", |c| gx_compile::family::family(&c.card, &c.kinds, row))
            })
            .collect()
    }

    /// What a linked four-seat table keeps the same for every seed, apart from
    /// the program: decks, commanders (CR 903.6: each seat's, one or two, in the
    /// command zone), colours and facts.
    struct Table {
        libraries: [Vec<u16>; 4],
        commanders: [Option<u16>; 4],
        partners: [Option<u16>; 4],
        colours: [u8; 4],
        names: Vec<String>,
        facts: Vec<DeckFacts>,
        lowerable: usize,
    }

    impl Table {
        fn of(l: &Linked) -> Self {
            let cmdr = |k: usize| l.commanders.get(k).and_then(|c| c.first()).copied();
            let partner = |k: usize| l.commanders.get(k).and_then(|c| c.get(1)).copied();
            Self {
                libraries: core::array::from_fn(|k| l.decks.get(k).cloned().unwrap_or_default()),
                commanders: core::array::from_fn(cmdr),
                partners: core::array::from_fn(partner),
                colours: core::array::from_fn(|k| {
                    cmdr(k)
                        .and_then(|c| l.facts.get(usize::from(c)))
                        .map_or(0, |f| f.identity.bits().trailing_zeros() as u8)
                }),
                names: l.names.clone(),
                facts: l.facts.clone(),
                lowerable: l.book.len(),
            }
        }

        /// The world's program and seating for `seed`.
        fn seating(&self, book: RealBook, seed: u64) -> (Real, Seating) {
            let seating = Seating {
                libraries: self.libraries.clone(),
                commanders: self.commanders,
                partners: self.partners,
                seed,
                commander: true,
                options: Options::DEFAULT,
                policy: Policy::Commander,
                record: true,
            };
            let real = Real {
                lowerable: self.lowerable,
                decks: self.libraries.clone(),
                names: self.names.clone(),
                colours: self.colours,
                spells: [crate::real_cmdr::SPELLS; 4],
                facts: self.facts.clone(),
                book,
            };
            (real, seating)
        }
    }

    /// Game number `seed`, seated by `seating`, played to its end or `turns`;
    /// the program comes back.
    fn game(
        real: Real,
        (seating, seed): (Seating, u64),
        families: &[&'static str],
        turns: u32,
    ) -> Result<(SeedRun, RealBook), String> {
        let (mut w, mut d) = RealWorld::seat(real, seating).map_err(|e| format!("{e:?}"))?;
        let a = gx_alloc::check::arm();
        let mut r = Ok(());
        while w.stats.turns <= turns {
            match w.play_j::<gx_state::journal::Full>(&d) {
                Ok(Outcome::Decision(next)) => d = next,
                Ok(_) => break,
                Err(e) => {
                    r = Err(e);
                    break;
                }
            }
        }
        let allocs = a.disarm();
        r.map_err(|e| format!("seed {seed}: {e:?}"))?;
        let run = seed_run(&w, seed, allocs, families);
        Ok((run, w.real.book))
    }

    /// The games numbered `seeds` of the linked four lists, one link for all.
    /// Game `n` is seeded `game_seed(NUMBERED, n)` (`docs/seeding.md`), never `n`.
    pub(in crate::real_cmdr) fn play(
        pool: &Pool,
        four: &[List],
        linked: Linked,
        seeds: &[u64],
        turns: u32,
    ) -> Result<Vec<SeedRun>, String> {
        let families = families_of(pool, four, &linked.book);
        let table = Table::of(&linked);
        let mut book = linked.book;
        let mut runs = Vec::with_capacity(seeds.len());
        for &n in seeds {
            let seed = gx_policy::seed::game_seed(gx_policy::seed::NUMBERED, n);
            let (real, seating) = table.seating(book, seed);
            let (run, back) = game(real, (seating, n), &families, turns)?;
            runs.push(run);
            book = back;
        }
        Ok(runs)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lowered_count_skips_unreadable_slots() {
        let slots: [OnceLock<Option<u8>>; 3] = [OnceLock::new(), OnceLock::new(), OnceLock::new()];
        let _ = slots[0].set(Some(1));
        let _ = slots[1].set(None);
        assert_eq!(filled(&slots), 1);
    }

    #[test]
    fn fill_matches_lazy_lowering() {
        let batched = match Pool::load() {
            Ok(p) => p,
            Err(Missing::Absent) => {
                println!("link: SKIP: {}", ogram::ABSENT);
                return;
            }
            Err(Missing::Broken(e)) => panic!("{e}"),
        };
        let lazy = Pool::load().unwrap_or_else(|e| panic!("{e:?}"));
        batched.fill(0..3);
        assert_eq!(batched.lowered_count(), 3);
        for i in 0..3 {
            let a = batched.lowered(i).expect("batched slot");
            let b = lazy.lowered(i).expect("lazy slot");
            assert_eq!(a.oracle_id, b.oracle_id, "oracle_id at {i}");
            assert_eq!(a.name, b.name, "name at {i}");
            assert_eq!(a.card, b.card, "card at {i}");
        }
        assert_eq!(lazy.lowered_count(), 3);
    }
}
