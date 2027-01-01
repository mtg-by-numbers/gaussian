//! `gx-web::decks`: the deck store. Built-in decks (the four Commander
//! decks `gx-bench::real_cmdr` builds and the four bench decks of
//! `gx-bench::real`), and saved decks a visitor imports as a plain list of
//! card names, resolved through the card data set ([`crate::carddb`]).
//!
//! A deck is a [`List`] by Oracle id. It is offered for play only when
//! every card is seatable in the engine ([`Pool::verdict`]) and the deck
//! passes the Commander row's deck check (CR 903.5, `format::deck::check`)
//! over facts of its own cards; otherwise the store keeps why
//! ([`Check`]).
//!
//! Saved decks are kept, one file each, under `<data>/decks/<id>.deck`
//! when a data directory is given (`--data` or `GX_DATA`); without one
//! they live for the process only. A file:
//!
//! ```text
//! #gaussian deck v1
//! name<TAB><the visitor's name for it>
//! commander<TAB><oracle id>
//! card<TAB><oracle id><TAB><count>
//! owner<TAB><the importer's token>
//! ```
//!
//! The `owner` line is the token the import answered with; deleting the
//! deck takes it. A file saved before it existed has none, so nobody can
//! delete that deck until the store evicts it.
//!
//! Design: [docs/hld/21-web-client.md](../../../docs/hld/21-web-client.md), "Decks".

use std::path::PathBuf;

use gx_prog::card::{CardId, Identity};
use gx_prog::format::{Deck as FDeck, DeckError, Entry, FORMATS, FormatId};

use crate::pool::{List, Pool};

/// Saved decks the store holds at most.
pub const SAVED_MAX: usize = 64;
/// Lines an imported list may have.
pub const LINES_MAX: usize = 250;
/// Bytes a card name may have.
pub const NAME_MAX: usize = 160;

/// Where a deck comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    /// Built by the engine's bench from the card release.
    BuiltIn,
    /// Imported by a visitor.
    Saved,
}

/// Why a deck is or is not offered for play.
#[derive(Clone, Debug, Default)]
pub struct Check {
    /// Cards the engine cannot seat: Oracle id, count and reasons.
    pub unsupported: Vec<(String, u16, Vec<String>)>,
    /// The deck check's refusal, readable; `None` when it passes.
    pub illegal: Option<String>,
}

impl Check {
    /// Offered for play.
    pub fn playable(&self) -> bool {
        self.unsupported.is_empty() && self.illegal.is_none()
    }

    /// Unsupported cards, counts summed.
    pub fn unsupported_cards(&self) -> u32 {
        self.unsupported.iter().map(|(_, n, _)| u32::from(*n)).sum()
    }
}

/// One deck.
#[derive(Clone, Debug)]
pub struct Deck {
    /// Its id (`c1`..`c4` built-in Commander, `b1`..`b4` bench, `s...`
    /// saved).
    pub id: String,
    /// Its name.
    pub name: String,
    /// Where it comes from.
    pub source: Source,
    /// The cards.
    pub list: List,
    /// Its check.
    pub check: Check,
    /// The token that may delete it; `None` for a built-in deck and for a
    /// saved file written before owners existed.
    pub owner: Option<String>,
    /// The lobby's request count when a table was last made from it (or
    /// when it was imported): the least recently used saved deck makes
    /// room at the store's limit. Counted, never a clock; not saved.
    pub last_used: u64,
}

impl Deck {
    /// Whether `token` is this deck's owner's (compared in constant time).
    pub fn owned_by(&self, token: Option<&str>) -> bool {
        match (&self.owner, token) {
            (Some(o), Some(t)) => gx_server::host::same(o, t),
            _ => false,
        }
    }
}

/// The store.
pub struct Store {
    decks: Vec<Deck>,
    dir: Option<PathBuf>,
}

/// The Oracle id a lowered card name stands for, through the pool.
fn oracle(pool: &Pool, name: &str) -> String {
    pool.oracle_of(name).unwrap_or_default().to_owned()
}

/// A list from card ids of a built program (`names` by id - 1).
fn list_of(pool: &Pool, names: &[String], commanders: &[u16], cards: &[u16]) -> List {
    let name = |c: u16| -> &str {
        usize::from(c)
            .checked_sub(1)
            .and_then(|i| names.get(i))
            .map_or("", String::as_str)
    };
    let mut main: Vec<(String, u16)> = Vec::new();
    for &c in cards {
        let id = oracle(pool, name(c));
        match main.iter_mut().find(|(o, _)| *o == id) {
            Some((_, n)) => *n = n.saturating_add(1),
            None => main.push((id, 1)),
        }
    }
    List {
        commanders: commanders.iter().map(|&c| oracle(pool, name(c))).collect(),
        main,
    }
}

/// The deck check's refusal in words, card names from `name`.
fn says(e: DeckError, name: &dyn Fn(CardId) -> String) -> String {
    match e {
        DeckError::UnknownCard(c) => format!("{} is not a known card", name(c)),
        DeckError::CommanderCount(n) => format!("a Commander deck has one commander, not {n}"),
        DeckError::NotCommander(c) => format!("{} cannot be a commander", name(c)),
        DeckError::Pairing(c) => format!("{}'s partner ability does not pair", name(c)),
        DeckError::Chosen(_) => "too many colours were chosen".into(),
        DeckError::Size(n) => format!("the deck has {n} cards; Commander needs exactly 100"),
        DeckError::Sideboard(n) => format!("{n} sideboard cards"),
        DeckError::Copies(c) => format!("more than one copy of {}", name(c)),
        DeckError::NotLegal(c) => format!("{} is not legal in Commander", name(c)),
        DeckError::Banned(c) => format!("{} is banned in Commander", name(c)),
        DeckError::Identity(c) => format!("{} is outside the commander's colours", name(c)),
        DeckError::Attractions(n) => format!("an Attraction deck has at least 10 cards, not {n}"),
        DeckError::StickerSheets(n) => {
            format!("a deck with stickers has at least 10 sheets, not {n}")
        }
        DeckError::LandIdentity(c) => {
            format!("{} makes mana outside the commander's colours", name(c))
        }
    }
}

/// A card's Commander status in the card data.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Standing {
    Legal,
    Banned,
    NotLegal,
    /// The card data says nothing: the release's legality check decides.
    Unknown,
}

impl Standing {
    /// The status word `CardDb::commander` returns; any other word is `Unknown`.
    pub fn of(word: &str) -> Self {
        match word {
            "legal" => Self::Legal,
            "banned" => Self::Banned,
            "not legal" => Self::NotLegal,
            _ => Self::Unknown,
        }
    }
}

/// Checks `list` against the pool and the Commander row.
pub fn check(pool: &Pool, list: &List, standing: &dyn Fn(&str) -> Standing) -> Check {
    let mut c = Check::default();
    for id in list
        .commanders
        .iter()
        .chain(list.main.iter().map(|(i, _)| i))
    {
        let v = pool.verdict(id);
        if !v.refused.is_empty() {
            let n = list
                .main
                .iter()
                .find(|(i, _)| i == id)
                .map_or(1, |(_, n)| *n);
            c.unsupported.push((id.clone(), n, v.refused));
        }
    }
    let ids: Vec<&str> = list.ids().collect();
    let mut used: Vec<usize> = ids.iter().filter_map(|id| pool.index(id)).collect();
    used.sort_unstable();
    used.dedup();
    let card = |oid: &str| -> CardId {
        let k = pool
            .index(oid)
            .and_then(|i| used.binary_search(&i).ok())
            .map_or(0, |k| k + 1);
        CardId(u16::try_from(k).unwrap_or(0))
    };
    let facts = pool.facts(&used);
    let commanders: Vec<CardId> = list.commanders.iter().map(|o| card(o)).collect();
    let main: Vec<Entry> = list
        .main
        .iter()
        .filter(|(o, _)| pool.index(o).is_some())
        .map(|(o, n)| Entry {
            card: card(o),
            count: *n,
        })
        .collect();
    let d = FDeck {
        commanders: &commanders,
        chosen: Identity::NONE,
        main: &main,
        sideboard: &[],
    };
    let name = |c: CardId| -> String {
        usize::from(c.0)
            .checked_sub(1)
            .and_then(|k| used.get(k))
            .and_then(|&i| pool.cards.get(i))
            .map_or_else(|| "a card".to_owned(), |l| l.name.clone())
    };
    let row = FORMATS.get(FormatId::Commander as usize);
    if list.commanders.len() != 1 {
        c.illegal = Some(match list.commanders.len() {
            0 => "no commander: this deck is not a Commander deck".into(),
            n => format!("a Commander deck has one commander, not {n}"),
        });
    } else if list.len() != 100 {
        c.illegal = Some(format!(
            "the deck has {} cards; Commander needs exactly 100",
            list.len()
        ));
    } else if c.unsupported.is_empty()
        && let Some(row) = row
        && let Err(e) = gx_prog::format::check(row, &facts, &d)
    {
        c.illegal = Some(says(e, &name));
    } else if let Some((b, s)) = ids
        .iter()
        .map(|id| (id, standing(id)))
        .find(|(_, s)| matches!(s, Standing::Banned | Standing::NotLegal))
    {
        let n = pool.card(b).map_or("a card", |l| l.name.as_str());
        c.illegal = Some(match s {
            Standing::Banned => format!("{n} is banned in Commander"),
            _ => format!("{n} is not legal in Commander"),
        });
    }
    c
}

impl Store {
    /// The built-in decks over `pool`, and the saved decks under `dir`.
    pub fn open(pool: &Pool, dir: Option<PathBuf>, standing: &dyn Fn(&str) -> Standing) -> Self {
        let mut decks = Vec::new();
        if let Ok(Some(r)) = gx_server::real::commander() {
            for (k, (d, &c)) in r.decks.iter().zip(&r.commanders).enumerate() {
                let list = list_of(pool, &r.names, &[c], d);
                let cname = usize::from(c)
                    .checked_sub(1)
                    .and_then(|i| r.names.get(i))
                    .cloned()
                    .unwrap_or_default();
                decks.push(Deck {
                    id: format!("c{}", k + 1),
                    name: cname,
                    source: Source::BuiltIn,
                    check: check(pool, &list, standing),
                    list,
                    owner: None,
                    last_used: 0,
                });
            }
        }
        if let Ok(Some(r)) = gx_server::real::program() {
            for (k, d) in r.decks.iter().enumerate() {
                let list = list_of(pool, &r.names, &[], d);
                decks.push(Deck {
                    id: format!("b{}", k + 1),
                    name: format!("Bench deck {}", k + 1),
                    source: Source::BuiltIn,
                    check: check(pool, &list, standing),
                    list,
                    owner: None,
                    last_used: 0,
                });
            }
        }
        let mut s = Self { decks, dir };
        s.load_saved(pool, standing);
        s
    }

    fn load_saved(&mut self, pool: &Pool, standing: &dyn Fn(&str) -> Standing) {
        let Some(dir) = &self.dir else {
            return;
        };
        let mut files: Vec<PathBuf> = std::fs::read_dir(dir.join("decks"))
            .map(|rd| {
                rd.filter_map(|e| e.ok().map(|e| e.path()))
                    .filter(|p| p.extension().is_some_and(|x| x == "deck"))
                    .collect()
            })
            .unwrap_or_default();
        files.sort();
        for f in files.into_iter().take(SAVED_MAX) {
            let (Some(id), Ok(text)) = (
                f.file_stem().map(|s| s.to_string_lossy().into_owned()),
                std::fs::read_to_string(&f),
            ) else {
                continue;
            };
            if let Some((name, list, owner)) = parse_file(&text) {
                let check = check(pool, &list, standing);
                self.decks.push(Deck {
                    id,
                    name,
                    source: Source::Saved,
                    list,
                    check,
                    owner,
                    last_used: 0,
                });
            }
        }
    }

    /// Whether saved decks outlive the process.
    pub fn persisted(&self) -> bool {
        self.dir.is_some()
    }

    /// Every deck, built-in first.
    pub fn all(&self) -> &[Deck] {
        &self.decks
    }

    /// Deck `id`.
    pub fn get(&self, id: &str) -> Option<&Deck> {
        self.decks.iter().find(|d| d.id == id)
    }

    /// The first `n` playable built-in Commander decks other than `not`.
    pub fn opponents(&self, not: &str, n: usize) -> Vec<&Deck> {
        self.decks
            .iter()
            .filter(|d| d.source == Source::BuiltIn && d.id != not && d.id.starts_with('c'))
            .filter(|d| d.check.playable())
            .take(n)
            .collect()
    }

    /// Deletes saved deck `id` (and its file). `Ok(false)` when no deck
    /// has that id; `Err` for a built-in deck or a failed file removal.
    pub fn delete(&mut self, id: &str) -> Result<bool, String> {
        let Some(i) = self.decks.iter().position(|d| d.id == id) else {
            return Ok(false);
        };
        if self.decks.get(i).is_some_and(|d| d.source != Source::Saved) {
            return Err("a built-in deck cannot be deleted".into());
        }
        if let Some(dir) = &self.dir {
            let f = dir.join("decks").join(format!("{id}.deck"));
            match std::fs::remove_file(&f) {
                Ok(()) => {}
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => return Err(format!("data directory: {e}")),
            }
        }
        self.decks.remove(i);
        Ok(true)
    }

    /// Notes that a table was made from deck `id` at request count `now`.
    pub fn touch(&mut self, id: &str, now: u64) {
        if let Some(d) = self.decks.iter_mut().find(|d| d.id == id) {
            d.last_used = now;
        }
    }

    /// Saves a deck under a fresh id (written to the data directory when
    /// there is one), used as of request count `now`. At [`SAVED_MAX`]
    /// saved decks the least recently used one is deleted first (the
    /// oldest on a tie); `Err` when that or the write fails.
    pub fn save(&mut self, mut d: Deck, now: u64) -> Result<&Deck, String> {
        let saved = self.decks.iter().filter(|x| x.source == Source::Saved);
        if saved.clone().count() >= SAVED_MAX
            && let Some(old) = saved.min_by_key(|x| x.last_used).map(|x| x.id.clone())
        {
            self.delete(&old)?;
        }
        d.last_used = now;
        if let Some(dir) = &self.dir {
            let dd = dir.join("decks");
            std::fs::create_dir_all(&dd).map_err(|e| format!("data directory: {e}"))?;
            let tmp = dd.join(format!("{}.part", d.id));
            std::fs::write(&tmp, file_text(&d)).map_err(|e| format!("data directory: {e}"))?;
            std::fs::rename(&tmp, dd.join(format!("{}.deck", d.id)))
                .map_err(|e| format!("data directory: {e}"))?;
        }
        d.source = Source::Saved;
        self.decks.push(d);
        self.decks
            .last()
            .ok_or_else(|| "the deck was not kept".to_owned())
    }
}

/// A deck's file text.
pub fn file_text(d: &Deck) -> String {
    let mut s = String::from("#gaussian deck v1\n");
    s.push_str(&format!(
        "name\t{}\n",
        d.name.replace(['\t', '\n', '\r'], " ")
    ));
    for c in &d.list.commanders {
        s.push_str(&format!("commander\t{c}\n"));
    }
    for (c, n) in &d.list.main {
        s.push_str(&format!("card\t{c}\t{n}\n"));
    }
    if let Some(o) = &d.owner {
        s.push_str(&format!("owner\t{o}\n"));
    }
    s
}

/// A deck file's name, list and owner token (none in a file saved before
/// owners); `None` when it is not a deck file.
pub fn parse_file(text: &str) -> Option<(String, List, Option<String>)> {
    let mut lines = text.lines();
    if lines.next()? != "#gaussian deck v1" {
        return None;
    }
    let mut name = String::new();
    let mut list = List::default();
    let mut owner = None;
    for l in lines {
        let f: Vec<&str> = l.split('\t').collect();
        match f.as_slice() {
            ["name", n] => (*n).clone_into(&mut name),
            ["commander", c] => list.commanders.push((*c).to_owned()),
            ["card", c, n] => list.main.push(((*c).to_owned(), n.parse().ok()?)),
            ["owner", o] if !o.is_empty() => owner = Some((*o).to_owned()),
            _ => {}
        }
    }
    Some((name, list, owner))
}

/// One line of an imported list: `[count[x]] name`, else `None` for a
/// blank line, a comment (`#`, `//`) or a section heading.
pub fn import_line(line: &str) -> Option<Result<(u16, String), String>> {
    let l = line.trim();
    let heading = l.ends_with(':')
        || ["deck", "commander", "main", "mainboard", "sideboard"]
            .contains(&l.to_lowercase().as_str());
    if l.is_empty() || l.starts_with('#') || l.starts_with("//") || heading {
        return None;
    }
    let (count, rest) = match l.split_once(' ') {
        Some((a, b)) if a.trim_end_matches(['x', 'X']).parse::<u16>().is_ok() => (
            a.trim_end_matches(['x', 'X']).parse().unwrap_or(1),
            b.trim(),
        ),
        _ => (1, l),
    };
    // A trailing set code and number (`(SET) 123`) is not part of the name.
    let name = rest.split(" (").next().unwrap_or(rest).trim();
    if name.len() > NAME_MAX {
        return Some(Err("a card name is too long".into()));
    }
    if count == 0 || count > 99 {
        return Some(Err(format!(
            "{:?}: count {count} is out of range",
            crate::http::cut(name)
        )));
    }
    Some(Ok((count, name.to_owned())))
}
