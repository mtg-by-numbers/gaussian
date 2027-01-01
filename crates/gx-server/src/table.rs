//! `gx-server::table`: tables (18, phase 1): a game being set up over the
//! wire. A client creates a table naming a format and four seats (a person,
//! or a bot policy); each person's seat joins with its token and submits a
//! deck by card names; the deck is checked against the format row
//! (`gx_prog::format::deck::check`) before it is taken. When every seat
//! holds a checked deck the server draws the seed and the table becomes a
//! session. Nothing of the setup comes from a client but card names and
//! the format: the seed, the ids and the tokens are the server's.
//!
//! Design: [18-production-service.md](../../../docs/hld/18-production-service.md),
//! [17-wire-protocol.md](../../../docs/hld/17-wire-protocol.md).

use std::collections::BTreeMap;
use std::path::PathBuf;

use gx_policy::Policy as _;
use gx_prog::card::{CardId, DeckFacts, Identity};
use gx_prog::format::deck::{self, Deck, Entry};

use crate::deal::Deal;
use crate::json::Out;
use crate::record::Pins;
use crate::session::{N, Setup, VERSION};
use crate::wire::{self, Value};

/// Cards in one deck at most, commanders included and Attractions not (`deck::count`): the four-seat store
/// keeps 160 slots per seat (100 for the deck, the rest for tokens and
/// copies; `store::SLOTS_PER_SEAT`).
pub const DECK_MAX: usize = 100;
/// Lines in one deck list at most, its Attractions included.
pub const LINES_MAX: usize = DECK_MAX + 8;

/// What the server needs to make games from tables: the program, its card
/// names and deck facts, default decks for bot seats, where records go,
/// and its sources of seeds and tokens. Configured at run time only.
pub struct Lobby<P> {
    /// A program for a new session (every session reads the same one).
    pub make: Box<dyn Fn() -> P + Send>,
    /// Card names by id - 1.
    pub names: Vec<String>,
    /// Name to card id.
    pub ids: BTreeMap<String, u16>,
    /// Deck facts by card id (index 0 unused).
    pub facts: Vec<DeckFacts>,
    /// A bot seat's deck, by seat.
    pub bot_decks: Vec<Vec<u16>>,
    /// A bot seat's commanders (CR 903.3), by seat; empty outside
    /// Commander (and for a seat past the list).
    pub bot_commanders: Vec<Vec<u16>>,
    /// The record directory; `None` keeps no record (and resumes nothing).
    pub records: Option<PathBuf>,
    /// Whether each record append reaches the disk before it is published.
    pub sync: bool,
    /// This build's pins.
    pub pins: Pins,
    /// A new game's seed (the system's random source; a test may fix it).
    pub seed: Box<dyn FnMut() -> Result<u64, String> + Send>,
    /// A new seat token or game id part: random hex.
    pub token: Box<dyn FnMut() -> Result<String, String> + Send>,
}

impl<P> Lobby<P> {
    /// Indexes `names` by name; the first id of a name wins.
    pub fn index(names: &[String]) -> BTreeMap<String, u16> {
        let mut m = BTreeMap::new();
        for (i, n) in names.iter().enumerate() {
            if let Ok(id) = u16::try_from(i + 1) {
                m.entry(n.clone()).or_insert(id);
            }
        }
        m
    }
}

/// 16 bytes of the system's random source as hex.
pub fn random_hex() -> Result<String, String> {
    use std::io::Read;
    let mut b = [0u8; 16];
    std::fs::File::open("/dev/urandom")
        .and_then(|mut f| f.read_exact(&mut b))
        .map_err(|e| format!("random: {e}"))?;
    Ok(b.iter().map(|x| format!("{x:02x}")).collect())
}

/// A checked deck of one seat.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Checked {
    /// Card ids, one per card.
    pub cards: Vec<u16>,
    /// Commander card ids.
    pub commanders: Vec<u16>,
}

/// A table before its game starts.
#[derive(Clone, Debug)]
pub struct Table {
    /// The format row.
    pub format: u8,
    /// The automatic-payment option.
    pub autopay: bool,
    /// Each seat's deck once checked.
    pub decks: [Option<Checked>; N],
    /// The toss winner chooses the starting seat (CR 103.1).
    pub start_choice: bool,
    /// The fixed deal, by card id.
    pub deal: Option<Deal>,
}

/// A `create` message's `deal`, by card name (17 "Fixed deal").
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DealReq {
    /// The seed of the generator behind every later result.
    pub seed: u64,
    /// The seat that wins the toss.
    pub toss: u8,
    /// Each seat's library by card name, top first.
    pub libraries: Vec<Vec<String>>,
}

/// A `create` message, read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Create {
    /// The format row.
    pub format: u8,
    /// Seat kinds.
    pub seats: [String; N],
    /// The automatic-payment option.
    pub autopay: bool,
    /// The toss winner chooses the starting seat (CR 103.1); default true.
    pub start_choice: bool,
    /// A fixed deal, if the table has one.
    pub deal: Option<DealReq>,
}

/// Seat kinds a table accepts.
pub fn kind_ok(k: &str) -> bool {
    matches!(k, "human" | "fixed" | "random")
        || k.strip_prefix("native-")
            .is_some_and(|n| gx_policy::registry::names().contains(&n))
}

/// Why a seat kind is refused outright, when it is: a clairvoyant seat (a
/// bot that reads every hidden zone, `gx-policy`'s `ClairvoyantPolicy`) is
/// never seated at a live table, whatever its name after the prefix (a
/// `native-` seat holds a masked `gx_policy::Policy` only, so one that names
/// a clairvoyant policy is refused the same way).
pub fn refusal(k: &str) -> Option<&'static str> {
    let k = k.strip_prefix("native-").unwrap_or(k);
    k.starts_with("clairvoyant")
        .then_some("a clairvoyant seat is refused at a live table")
}

/// Whether a seat kind's policy does not pay for its own spells: a
/// `native-<name>` seat whose baseline says `Info::needs_autopay`. `fixed`,
/// `random` and `human` pay their own way.
pub fn autopay_needed(kind: &str) -> bool {
    match crate::bot::Policy::named(kind, 0, 0) {
        Some(crate::bot::Policy::Native(b)) => b.info().needs_autopay,
        _ => false,
    }
}

/// Why a table cannot run without automatic payment, when it cannot: the
/// first seat whose policy pays for no spell itself is named. The one rule
/// every door asks: a lobby's table build (`Host::start`) and the command
/// line (`gx-server --seats ...`) alike.
pub fn check_autopay(kinds: &[String], autopay: bool) -> Result<(), String> {
    for (s, kind) in kinds.iter().enumerate() {
        if !autopay && autopay_needed(kind) {
            return Err(format!("seat {s}: {kind} needs automatic payment"));
        }
    }
    Ok(())
}

/// Reads a `create` message: a format row with a four-seat game and four
/// known seat kinds.
pub fn read_create(v: &Value) -> Result<Create, String> {
    let format = wire::int(v, "format")
        .and_then(|f| u8::try_from(f).ok())
        .ok_or("create: no format")?;
    let row = gx_prog::format::format(format).ok_or("create: no such format")?;
    if !row.seats_ok(N as u8) {
        return Err(format!("create: {} is not played at {N} seats", row.name));
    }
    let list = v
        .get("seats")
        .and_then(Value::arr)
        .ok_or("create: no seats")?;
    if list.len() != N {
        return Err(format!("create: {N} seats"));
    }
    let mut seats: [String; N] = Default::default();
    for (s, k) in seats.iter_mut().zip(list) {
        let k = k.str().ok_or("create: a seat kind")?;
        if let Some(why) = refusal(k) {
            return Err(format!("create: {why}"));
        }
        if !kind_ok(k) {
            return Err("create: a seat kind".into());
        }
        *s = k.to_string();
    }
    Ok(Create {
        format,
        seats,
        autopay: matches!(v.get("autopay"), Some(Value::Bool(true))),
        start_choice: !matches!(v.get("start_choice"), Some(Value::Bool(false))),
        deal: v.get("deal").map(read_deal).transpose()?,
    })
}

/// Reads a `create` message's `deal`: a seed, the toss winner's seat and
/// four libraries of card names.
fn read_deal(d: &Value) -> Result<DealReq, String> {
    let seed = match d.get("seed") {
        None => return Err("create: deal: no seed".into()),
        Some(s) => s
            .uint()
            .ok_or("create: deal: seed is an integer from 0 to 2^64 - 1")?,
    };
    let toss = wire::int(d, "toss")
        .and_then(|t| u8::try_from(t).ok())
        .filter(|&t| usize::from(t) < N)
        .ok_or("create: deal: toss is a seat")?;
    let libs = d
        .get("libraries")
        .and_then(Value::arr)
        .filter(|l| l.len() == N)
        .ok_or("create: deal: four libraries")?;
    let libraries = libs
        .iter()
        .map(|l| {
            l.arr()
                .filter(|l| l.len() <= DECK_MAX)
                .ok_or("create: deal: a library is a list of at most 100 names")?
                .iter()
                .map(|n| n.str().map(String::from).ok_or("create: deal: a card name"))
                .collect::<Result<Vec<String>, _>>()
                .map_err(String::from)
        })
        .collect::<Result<_, String>>()?;
    Ok(DealReq {
        seed,
        toss,
        libraries,
    })
}

/// A deal's names as card ids; an unknown name is refused with its seat.
pub fn resolve_deal<P>(lobby: &Lobby<P>, r: &DealReq) -> Result<Deal, String> {
    let libraries = r
        .libraries
        .iter()
        .enumerate()
        .map(|(s, l)| {
            l.iter()
                .map(|n| {
                    lobby
                        .ids
                        .get(n)
                        .copied()
                        .ok_or_else(|| format!("deal: seat {s}: unknown card {n:?}"))
                })
                .collect::<Result<Vec<u16>, String>>()
        })
        .collect::<Result<_, String>>()?;
    Ok(Deal {
        seed: r.seed,
        toss: r.toss,
        libraries,
    })
}

/// The `created` reply: the game id and each person's seat token (null for
/// a bot seat). Sent to the creating connection only.
pub fn created_line(game: &str, tokens: &[Option<String>]) -> String {
    let mut o = Out::new();
    o.obj()
        .str("t", "created")
        .int("v", VERSION)
        .str("game", game);
    o.arr_at("tokens");
    for t in tokens {
        match t {
            Some(t) => o.item_str(t),
            None => o.item_str(""),
        };
    }
    o.end_arr().end_obj();
    o.finish()
}

/// The `table` line: the format and which seats hold a checked deck.
pub fn table_line(game: &str, t: &Table, kinds: &[String; N]) -> String {
    let mut o = Out::new();
    o.obj()
        .str("t", "table")
        .int("v", VERSION)
        .str("game", game);
    o.int("format", i64::from(t.format));
    o.arr_at("seats");
    for (k, d) in kinds.iter().zip(&t.decks) {
        o.obj().str("kind", k).bool("deck", d.is_some()).end_obj();
    }
    o.end_arr().end_obj();
    o.finish()
}

fn names_of<'a>(v: Option<&'a Value>, what: &str) -> Result<Vec<(&'a str, u16)>, String> {
    let Some(a) = v.and_then(Value::arr) else {
        return Ok(Vec::new());
    };
    if a.len() > LINES_MAX {
        return Err(format!("deck: more than {LINES_MAX} {what} lines"));
    }
    a.iter()
        .map(|x| match x {
            Value::Str(_) => Ok((x.str().unwrap_or(""), 1)),
            _ => {
                let pair = x.arr().filter(|p| p.len() == 2);
                let name = pair.and_then(|p| p.first()).and_then(Value::str);
                let count = pair
                    .and_then(|p| p.get(1))
                    .and_then(Value::int)
                    .and_then(|c| u16::try_from(c).ok());
                name.zip(count)
                    .ok_or_else(|| format!("deck: a {what} line is a name or [name, count]"))
            }
        })
        .collect()
}

/// Reads and checks a `deck` message against format row `format` (CR
/// 100.2a, 100.4a, 903.5): card names known to the program, then
/// `deck::check`. The reason names the first failure.
pub fn read_deck<P>(lobby: &Lobby<P>, format: u8, v: &Value) -> Result<Checked, String> {
    let row = gx_prog::format::format(format).ok_or("deck: no such format")?;
    let id = |n: &str| {
        lobby
            .ids
            .get(n)
            .copied()
            .ok_or_else(|| format!("deck: unknown card {n:?}"))
    };
    let mut main: Vec<Entry> = Vec::new();
    for (n, count) in names_of(v.get("main"), "main")? {
        main.push(Entry {
            card: CardId(id(n)?),
            count,
        });
    }
    let commanders: Vec<CardId> = names_of(v.get("commanders"), "commander")?
        .into_iter()
        .map(|(n, _)| id(n).map(CardId))
        .collect::<Result<_, _>>()?;
    let lines = main.iter().map(|e| (e.card, u32::from(e.count)));
    let n =
        deck::count(&lobby.facts, commanders.len(), lines).map_err(|e| format!("deck: {e:?}"))?;
    if !n.fits(DECK_MAX as u32) {
        let (size, own, most) = (
            n.size,
            n.attractions.saturating_add(n.sheets),
            deck::ATTRACTIONS_MAX,
        );
        return Err(format!(
            "deck: {size} cards, {own} Attractions and sticker sheets; this server holds at most {DECK_MAX} and {most}"
        ));
    }
    let d = Deck {
        commanders: &commanders,
        chosen: Identity::NONE,
        main: &main,
        sideboard: &[],
    };
    deck::check(row, &lobby.facts, &d).map_err(|e| format!("deck: {e:?}"))?;
    Ok(Checked {
        cards: main
            .iter()
            .flat_map(|e| core::iter::repeat_n(e.card.0, usize::from(e.count)))
            .collect(),
        commanders: commanders.iter().map(|c| c.0).collect(),
    })
}

/// The setup of a table whose every seat holds a deck, with `seed` and `mask`.
pub fn setup(t: &Table, seed: u64, mask: u64) -> Option<Setup> {
    let decks: Vec<&Checked> = t.decks.iter().flatten().collect();
    if decks.len() != N {
        return None;
    }
    let row = gx_prog::format::format(t.format)?;
    Some(Setup {
        decks: decks.iter().map(|d| d.cards.clone()).collect(),
        commanders: decks.iter().map(|d| d.commanders.clone()).collect(),
        life: u32::from(row.life(N as u8)),
        format: t.format,
        seed,
        mask,
        autopay: t.autopay,
        start_choice: t.start_choice,
        deal: t.deal.clone(),
    })
}

/// The seat-token file beside a record (`<game>.seats`): one token per
/// line, empty for a bot seat. Tokens are secrets: they never enter the
/// record or the export. Created owner-only.
pub fn write_tokens(dir: &std::path::Path, game: &str, tokens: &[String; N]) -> Result<(), String> {
    use std::io::Write;
    let p = dir.join(format!("{game}.seats"));
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
    let mut f = o.open(&p).map_err(|e| format!("{}: {e}", p.display()))?;
    let text: String = tokens.iter().map(|t| format!("{t}\n")).collect();
    f.write_all(text.as_bytes()).map_err(|e| e.to_string())
}

/// Reads a game's seat tokens back.
pub fn read_tokens(dir: &std::path::Path, game: &str) -> Result<[String; N], String> {
    let p = dir.join(format!("{game}.seats"));
    let text = std::fs::read_to_string(&p).map_err(|e| format!("{}: {e}", p.display()))?;
    let v: Vec<String> = text.lines().map(String::from).collect();
    v.try_into()
        .map_err(|_| format!("{}: {N} lines", p.display()))
}
