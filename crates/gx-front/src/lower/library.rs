//! `gx-front::lower::library`: the library lowering family: searching and shuffling a library, and putting found cards into play (CR 701.23, 701.24, 400.6).
//!
//! | Operation | Lowers to |
//! |---|---|
//! | `Search` of one choice of up to or exactly N constant cards from your library, searched by you | `Library::Search` (`UpTo(n)`: `max n`, not exact; `Exactly(n)`: exact; `AnyNumber`: `max 255`, not exact, CR 701.23a, 701.23b) |
//! | `Shuffle` of players, excluding none | `Library::Shuffle` |
//! | `Scry` or `Surveil` of a constant 0 to 6 for you | `Library::Scry`, `Library::Surveil` |
//! | `Move` of `Selected(0)` onto the battlefield (tapped or not, under your control), or to your hand or graveyard | `Library::Put` |
//! | `Move` of an object set onto the battlefield (tapped or not, plain arrival) | `Library::Put { from: Chosen::Set(..), to: Dest::Battlefield, .. }` |
//! | `LookAt` + optional (`ChooseObjects` + optional `Reveal` + `Move`) + `ReorderLibrary` Random Bottom (`look`) | `Library::LookTake` |
//! | `RevealUntil` + `Move` + `ReorderLibrary` Random Bottom (`look`) | `Library::RevealUntil` |
//! | `Reveal` of `Selected(i)` after a `Search` (`look`) | `Library::RevealFound(i)` |
//!
//! Look-take, reveal-until and post-search reveal chains are matched as whole
//! chains by [`look`]; their 16 kinds stay out of [`KINDS`] so any other
//! arrangement keeps its refusal kinds.
//!
//! A `Scry` or `Surveil` of anything but a constant amount of 0 to 6 (the most
//! the engine's state word holds, `gx-core::exec::library`) for the ability's
//! controller is not taken: it keeps today's refusal.
//! The grammar numbers each instruction's result; the lowering sees one
//! operation, not its result, so a search keeps its cards in result 0 and a
//! `Selected` of any other result refuses `shape:selected`. A body with two
//! searches refuses at compile time (`engine:two searches`).
//!
//! Refused by name: a search with more than one choice, `either`, `outside`,
//! a `top` or `also` (`shape:search <field>`); a quality constraint
//! (`shape:search constraint`); a count that is not a constant "up to" or
//! "exactly" or "any number" (an "any number" elsewhere in the ability, a
//! target's count, keeps `Count::AnyNumber`); a searcher who is not you (`shape:search searcher`); another
//! player's library (`engine:search another library`); a shuffle that
//! excludes cards (`shape:shuffle excluding`); an arrival with counters (but the
//! source returning with one +1/+1 or -1/-1 counter, `with_counter`),
//! states or an unsupported controller (`shape:arrival`).
//! "Reveal it" is its own operation (`Operation::Reveal`) and keeps its refusal.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

pub(crate) mod look;

use super::filter::{filter, player_ref, player_set, set as object_set};
use super::{Refusal, args, empty, kind, null, shape};
use crate::json::Value;
use gx_ir::effect::{Destination, Effect};
use gx_ir::filter::{ObjSet, PlayerRef, PlayerSet, Zone};
use gx_ir::library::{Chosen, Dest, Library};
use gx_ir::value::Value as Amount;

/// The parser kinds this family lowers (joined to `super::lowered`).
pub const KINDS: &[&str] = &[
    "Operation::Search",
    "Operation::Shuffle",
    "Operation::Scry",
    "Operation::Surveil",
    "MovementDestination::Battlefield",
    "EntryController::Player",
    "EntryController::Owner",
    "ObjectSet::Selected",
    // Inside a search only: a target's "up to" stays refused
    // (`ability::count_one`, `shape:cost count`).
    "Count::UpTo",
];

/// Bumped whenever this family's lowering changes (`super::families::key`).
pub const VERSION: &str = "library/4";

fn field<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

/// How many `"AnyNumber"` values the ability value `v` holds, and how many
/// of them are a `Search` choice's count.
fn any_number(v: &Value) -> (usize, usize) {
    let (mut all, mut found) = (0, 0);
    match v {
        Value::Str(s) => all += usize::from(s == "AnyNumber"),
        Value::Arr(items) => {
            for x in items {
                let (a, f) = any_number(x);
                (all, found) = (all + a, found + f);
            }
        }
        Value::Obj(entries) => {
            for (_, x) in entries {
                let (a, f) = any_number(x);
                (all, found) = (all + a, found + f);
            }
            if kind(v) == Some("Search") {
                let n = field(args(v), "choices").arr().unwrap_or(&[]);
                found += n
                    .iter()
                    .filter(|c| field(c, "count").str() == Some("AnyNumber"))
                    .count();
            }
        }
        _ => {}
    }
    (all, found)
}

/// Whether the ability `a` holds a search for "any number of" cards and every
/// `Count::AnyNumber` in it is such a search's count, the one position that
/// count lowers here (CR 701.23a, 701.23b). A target's "any number of"
/// (the target half) keeps the count's refusal.
pub fn search_any_number(a: &Value) -> bool {
    let (all, found) = any_number(a);
    found > 0 && all == found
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
        "Scry" | "Surveil" => look(a).is_some(),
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
    if kind == "Move"
        && let Some(e) = with_counter(a)
    {
        return Some(Ok(e));
    }
    match kind {
        "Search" => Some(search(a)),
        "Shuffle" => Some(shuffle(a)),
        "Scry" | "Surveil" => look(a).map(|n| {
            Ok(if kind == "Scry" {
                Library::Scry(PlayerRef::You, Amount::Fixed(n))
            } else {
                Library::Surveil(PlayerRef::You, Amount::Fixed(n))
            })
        }),
        _ => put(a),
    }
    .map(|r| r.map(|l| Effect::Library(Box::new(l))))
}

/// The most cards one scry or surveil looks at (`gx-core::exec::library`).
const LOOK_MAX: i32 = 6;

/// A scry's or surveil's constant amount, when the player is the ability's
/// controller and the amount is 0 to [`LOOK_MAX`] (CR 701.22, 701.25).
fn look(a: &Value) -> Option<i32> {
    let who = field(a, "players");
    let you = kind(who) == Some("One") && kind(args(who)) == Some("AbilityController");
    let amount = field(a, "amount");
    let n = (kind(amount) == Some("Constant"))
        .then(|| args(amount).int())
        .flatten()
        .and_then(|n| i32::try_from(n).ok())?;
    (you && (0..=LOOK_MAX).contains(&n)).then_some(n)
}

/// A count of cards: `UpTo`, `Exactly` or `AsManyAsCan` of a constant that
/// fits a byte. "Search your library for a card" (`AsManyAsCan 1`) names a
/// quantity, so with no stated quality the searcher finds that many if the
/// library has them (CR 701.23c, 701.23d): it is exact, as `Exactly` is.
fn count(c: &Value) -> Result<(u8, bool), Refusal> {
    // CR 701.23a, 701.23b: "any number of" may find none, up to every match
    // (`SEARCH`'s count word 255).
    if c.str() == Some("AnyNumber") {
        return Ok((u8::MAX, false));
    }
    let most = c.get("AsManyAsCan");
    let (n, exact) = match (c.get("UpTo"), c.get("Exactly"), most) {
        (Some(n), None, None) => (n, false),
        (None, Some(n), None) => (n, true),
        (None, None, Some(n)) => (n, !crate::toggle::on("search-a-card-may-fail")),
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

/// "Return this card from your graveyard to the battlefield with a +1/+1
/// counter on it" (CR 400.6, 110.2a, 122.6): a `Move` of the ability's own
/// source onto the battlefield under its controller's control, untapped, with
/// no states and one counter of +1/+1 or -1/-1. Any other arrival with
/// counters is not this shape (`None`) and keeps `shape:arrival`.
fn with_counter(a: &Value) -> Option<Effect> {
    let b = field(field(a, "destination"), "Battlefield");
    let arr = field(b, "arrival");
    let objects = field(a, "objects");
    let src = kind(objects) == Some("One") && kind(args(objects)) == Some("Source");
    let you = kind(field(field(b, "controller"), "Player")) == Some("AbilityController");
    let [one] = arr.get("counters")?.arr()? else {
        return None;
    };
    let [k, n] = one.arr()? else {
        return None;
    };
    let counter = match k.get("PowerToughness")?.arr()? {
        [p, t] if p.int() == Some(1) && t.int() == Some(1) => gx_ir::effect::Counter::PlusOne,
        [p, t] if p.int() == Some(-1) && t.int() == Some(-1) => gx_ir::effect::Counter::MinusOne,
        _ => return None,
    };
    let once = kind(n) == Some("Constant") && args(n).int() == Some(1);
    let flat = null(arr.get("controller")) && empty(arr.get("states"));
    let untapped = matches!(
        arr.get("tapped"),
        None | Some(Value::Null | Value::Bool(false))
    );
    (src && you && once && flat && untapped).then_some(Effect::PutWithCounter {
        set: ObjSet::One(gx_ir::filter::ObjRef::Source),
        counter,
    })
}

/// Parses a plain `Battlefield` arrival's tapped flag (no counters, states, or
/// arrival controller override).
fn bf_tapped(b: &Value) -> Result<bool, Refusal> {
    let arr = field(b, "arrival");
    if !null(arr.get("controller")) || !plain(b) {
        return Err(shape("arrival"));
    }
    match arr.get("tapped") {
        None | Some(Value::Null | Value::Bool(false)) => Ok(false),
        Some(Value::Bool(true)) => Ok(true),
        Some(_) => Err(shape("arrival")),
    }
}

/// A `Move` of selected objects or onto the battlefield (CR 400.6): `None` to
/// keep today's arm.
fn put(a: &Value) -> Option<Result<Library, Refusal>> {
    let d = field(a, "destination");
    if let Some(sel) = selected(a) {
        let r = (|| {
            let Some(n) = sel.filter(|&n| n == 0) else {
                return Err(shape("selected"));
            };
            let (to, tapped, controller) = if let Some(b) = d.get("Battlefield") {
                let tapped = bf_tapped(b)?;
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
        return match r {
            Err(e) if e.is_empty() => None,
            r => Some(r),
        };
    }
    let b = d.get("Battlefield")?;
    Some((|| {
        let tapped = bf_tapped(b)?;
        let from = object_set(field(a, "objects"))?;
        let c = field(b, "controller");
        let controller = match (c.get("Player"), c.str()) {
            (Some(p), _) => player_ref(p)?,
            (None, Some("Owner")) => match &from {
                ObjSet::One(o) => PlayerRef::OwnerOf(*o),
                // CR 400.3: every card in a player's hand, graveyard, or library
                // is owned by that player.
                ObjSet::Zone {
                    zone: Zone::Hand | Zone::Graveyard | Zone::Library,
                    players: Some(PlayerSet::One(p)),
                    ..
                } => *p,
                _ => return Err(shape("arrival")),
            },
            _ => return Err(shape("arrival")),
        };
        Ok(Library::Put {
            from: Chosen::Set(from),
            to: Dest::Battlefield,
            tapped,
            controller,
        })
    })())
}

fn plain_zone(a: &Value, z: Destination) -> Result<(Dest, bool, PlayerRef), Refusal> {
    if !plain(a) {
        return Err(shape("arrival"));
    }
    Ok((Dest::Zone(z), false, PlayerRef::You))
}
