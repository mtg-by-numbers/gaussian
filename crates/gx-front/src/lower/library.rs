//! `gx-front::lower::library`: the library lowering family: searching and shuffling a library, and putting found cards into play (CR 701.23, 701.24, 400.6).
//!
//! | Operation | Lowers to |
//! |---|---|
//! | `Search` of one choice of up to or exactly N constant cards from your library, searched by you | `Library::Search` (`UpTo(n)`: `max n`, not exact; `Exactly(n)`: exact) |
//! | `Shuffle` of players, excluding none | `Library::Shuffle` |
//! | `Move` of `Selected(0)` onto the battlefield (tapped or not, under your control), or to your hand or graveyard | `Library::Put` |
//!
//! `Scry` and `Surveil` are not lowered: the engine does not fold the library
//! order they write (`gx-core::exec::library`), so they keep today's refusal.
//! The grammar numbers each instruction's result; the lowering sees one
//! operation, not its result, so a search keeps its cards in result 0 and a
//! `Selected` of any other result refuses `shape:selected`. A body with two
//! searches refuses at compile time (`engine:two searches`).
//!
//! Refused by name: a search with more than one choice, `either`, `outside`,
//! a `top` or `also` (`shape:search <field>`); a quality constraint
//! (`shape:search constraint`); a count that is not a constant "up to" or
//! "exactly"; a searcher who is not you (`shape:search searcher`); another
//! player's library (`engine:search another library`); a shuffle that
//! excludes cards (`shape:shuffle excluding`); an arrival with counters,
//! states or another controller (`shape:arrival`); a move onto the
//! battlefield of anything but `Selected` keeps `MovementDestination::Battlefield`.
//! "Reveal it" is its own operation (`Operation::Reveal`) and keeps its refusal.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::filter::{filter, player_ref, player_set};
use super::{Refusal, args, empty, kind, null, shape};
use crate::json::Value;
use gx_ir::effect::{Destination, Effect};
use gx_ir::filter::PlayerRef;
use gx_ir::library::{Chosen, Dest, Library};

/// The parser kinds this family lowers (joined to `super::lowered`).
pub const KINDS: &[&str] = &[
    "Operation::Search",
    "Operation::Shuffle",
    "MovementDestination::Battlefield",
    "EntryController::Player",
    "EntryController::Owner",
    "ObjectSet::Selected",
    // Inside a search only: a target's "up to" stays refused
    // (`ability::count_one`, `shape:cost count`).
    "Count::UpTo",
];

/// Bumped whenever this family's lowering changes (`super::families::key`).
pub const VERSION: &str = "library/1";

fn field<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

/// Whether `a`'s destination is the battlefield.
fn battlefield(a: &Value) -> bool {
    let d = field(a, "destination");
    d.get("Battlefield").is_some() || d.str() == Some("Battlefield")
}

/// `Some(result)` when `a`'s objects are `Selected(result)`.
fn selected(a: &Value) -> Option<Option<u8>> {
    let o = field(a, "objects");
    (kind(o) == Some("Selected")).then(|| args(o).int().and_then(|n| u8::try_from(n).ok()))
}

/// Whether the family takes an operation of kind `kind` with arguments
/// `a`: a search or shuffle, or a move onto the battlefield or of selected
/// objects. [`effect`] answers `None` for every other op, so those keep
/// today's arm; an op added here lowers through [`effect`] only.
pub fn takes(kind: &str, a: &Value) -> bool {
    match kind {
        "Search" | "Shuffle" => true,
        "Move" => empty(a.get("qualifiers")) && (battlefield(a) || selected(a).is_some()),
        _ => false,
    }
}

/// The effect an operation of kind `kind` with arguments `a` lowers to, or
/// `None` for today's arm and refusal (`super::ability::effect` asks for
/// every op): `None` for an op the family does not [`takes`], and for a
/// move of selected objects it cannot put anywhere it lowers.
pub fn effect(kind: &str, a: &Value) -> Option<Result<Effect, Refusal>> {
    if !takes(kind, a) {
        return None;
    }
    match kind {
        "Search" => Some(search(a)),
        "Shuffle" => Some(shuffle(a)),
        _ => put(a),
    }
    .map(|r| r.map(|l| Effect::Library(Box::new(l))))
}

/// A count of cards: `UpTo` or `Exactly` of a constant that fits a byte.
fn count(c: &Value) -> Result<(u8, bool), Refusal> {
    let (n, exact) = match (c.get("UpTo"), c.get("Exactly")) {
        (Some(n), None) => (n, false),
        (None, Some(n)) => (n, true),
        _ => return Err(shape("search count")),
    };
    let n = (kind(n) == Some("Constant"))
        .then(|| args(n).int())
        .flatten()
        .and_then(|n| u8::try_from(n).ok())
        .filter(|&n| n > 0)
        .ok_or_else(|| shape("search count"))?;
    Ok((n, exact))
}

fn you(v: &Value, why: &str) -> Result<PlayerRef, Refusal> {
    match player_ref(v)? {
        PlayerRef::You => Ok(PlayerRef::You),
        _ => Err(why.into()),
    }
}

/// A `Search` (CR 701.23a): one choice from your own library.
fn search(a: &Value) -> Result<Library, Refusal> {
    for f in ["either", "outside"] {
        if !matches!(a.get(f), None | Some(Value::Bool(false))) {
            return Err(shape(&format!("search {f}")));
        }
    }
    if !null(a.get("top")) {
        return Err(shape("search top"));
    }
    if !empty(a.get("also")) {
        return Err(shape("search also"));
    }
    let [choice] = field(a, "choices").arr().unwrap_or(&[]) else {
        return Err(shape("search choices"));
    };
    if !empty(choice.get("constraints")) {
        return Err(shape("search constraint"));
    }
    let (max, exact) = count(field(choice, "count"))?;
    let searcher = you(field(a, "searcher"), &shape("search searcher"))?;
    let owner = you(field(a, "library_owner"), "engine:search another library")?;
    Ok(Library::Search {
        searcher,
        owner,
        filter: filter(field(choice, "filter"))?,
        max,
        exact,
        into: 0,
    })
}

/// A `Shuffle` (CR 701.24a): the players' libraries, no card excluded.
fn shuffle(a: &Value) -> Result<Library, Refusal> {
    if !null(a.get("excluding")) {
        return Err(shape("shuffle excluding"));
    }
    Ok(Library::Shuffle(player_set(field(a, "players"))?))
}

/// Whether an arrival (or a plain destination's) counters and states are empty.
fn plain(a: &Value) -> bool {
    let arr = a.get("arrival").unwrap_or(a);
    empty(arr.get("counters")) && empty(arr.get("states"))
}

/// A `Move` of selected objects (CR 400.6): `None` to keep today's arm.
fn put(a: &Value) -> Option<Result<Library, Refusal>> {
    // Onto the battlefield, but not of a search's finds: today's arm and
    // its refusal.
    let sel = selected(a)?;
    let d = field(a, "destination");
    let r = (|| {
        let Some(n) = sel.filter(|&n| n == 0) else {
            return Err(shape("selected"));
        };
        let (to, tapped, controller) = if let Some(b) = d.get("Battlefield") {
            let arr = field(b, "arrival");
            if !null(arr.get("controller")) || !plain(b) {
                return Err(shape("arrival"));
            }
            let tapped = match arr.get("tapped") {
                None | Some(Value::Null | Value::Bool(false)) => false,
                Some(Value::Bool(true)) => true,
                Some(_) => return Err(shape("arrival")),
            };
            // CR 110.2a: under whose control it enters. Your own library's
            // cards are your own: you, or their owner, are the same seat.
            let c = field(b, "controller");
            let controller = match (c.get("Player"), c.str()) {
                (Some(p), _) => you(p, &shape("arrival"))?,
                (None, Some("Owner")) => PlayerRef::You,
                _ => return Err(shape("arrival")),
            };
            (Dest::Battlefield, tapped, controller)
        } else if let Some(h) = d.get("OwnersHand") {
            plain_zone(h, Destination::Hand)?
        } else if let Some(g) = d.get("OwnersGraveyard") {
            plain_zone(g, Destination::Graveyard)?
        } else {
            // A destination the family does not put into: today's refusal.
            return Err(String::new());
        };
        Ok(Library::Put {
            from: Chosen::Selected(n),
            to,
            tapped,
            controller,
        })
    })();
    match r {
        Err(e) if e.is_empty() => None,
        r => Some(r),
    }
}

fn plain_zone(a: &Value, z: Destination) -> Result<(Dest, bool, PlayerRef), Refusal> {
    if !plain(a) {
        return Err(shape("arrival"));
    }
    Ok((Dest::Zone(z), false, PlayerRef::You))
}
