//! `gx-front::lower::library`: the library lowering family: searching and shuffling a library, and putting found cards into play (CR 701.23, 701.24, 400.6).
//!
//! | Operation | Lowers to |
//! |---|---|
//! | `Search` of one choice of up to or exactly N constant cards from your library, searched by you | `Library::Search` (`UpTo(n)`: `max n`, not exact; `Exactly(n)`: exact; `AnyNumber`: `max 255`, not exact, CR 701.23a, 701.23b) |
//! | `Search` of one choice of up to a counted number of cards (X, or a count of objects), searched by you | `Library::SearchUpTo` (CR 107.3, 701.23a); an exact counted number keeps `shape:search count` |
//! | `Search` of two to five choices, each up to one card | `Library::SearchPair` ([`pair`], CR 701.23b) |
//! | `Search` of one choice of up to 2 basic land cards that share a land type | `Library::SearchPair` (`Pair::SharedLandType`, CR 205.3i, 305.6, 701.23b) |
//! | `Search` with `also`: your graveyard, your hand or both, with or without `either` ("and/or") | `Library::SearchZones` ([`zones`], CR 701.23a, 701.23b); `Condition::Searched` after it: `Cond::LibrarySearched` (CR 701.24a) |
//! | `Shuffle` of players, excluding none | `Library::Shuffle` |
//! | `Scry` or `Surveil` of a constant 0 to 6 for you | `Library::Scry`, `Library::Surveil` |
//! | `Move` of `Selected(r)`, `r` the search most recently walked, onto the battlefield (tapped or not, under any supported player or owner), or to your hand or graveyard | `Library::Put` |
//! | `Move` of an object set onto the battlefield (tapped or not, plain arrival) | `Library::Put { from: Chosen::Set(..), to: Dest::Battlefield, .. }` |
//! | `Move` of an object set onto the battlefield with one counter entry (tapped or not, under any supported player or owner) | `Effect::PutOntoBattlefieldWithCounters` |
//! | `Move` of `Take { from: Top, objects: Library }` to `Exile` | `Library::ExileTop`, face down `Library::ExileTopFaceDown` |
//! | `LookAt` + optional (`ChooseObjects` + optional `Reveal` + `Move`) + `ReorderLibrary` Random Bottom (`look`) | `Library::LookTake` |
//! | `RevealUntil` + `Move` + `ReorderLibrary` Random Bottom (`look`) | `Library::RevealUntil` |
//! | `Reveal` of `Selected(i)` after a `Search` (`look`) | `Library::RevealFound(i)` |
//!
//! Look-take, reveal-until and post-search reveal chains are matched as whole
//! chains by [`look`]; any other arrangement refuses by its part.
//!
//! A `Scry` or `Surveil` of anything but a constant amount of 0 to 6 (the most
//! the engine's state word holds, `gx-core::exec::library`) for the ability's
//! controller is not taken: it keeps today's refusal.
//! The grammar numbers each instruction's result. The engine keeps one found
//! set, so a `Selected(r)` lowers to `Chosen::Selected(0)` when `r` is the
//! result of the search most recently walked in this body or an enclosing one
//! ([`note_live`]: "sacrifice it. When you do, search ..."); a `Selected` of
//! any other result, or before any search, refuses `shape:selected`. A body
//! with two searches live at once refuses at compile time (`engine:two
//! searches`).
//!
//! Refused by name: a search with more choices than [`pair`] takes, `outside`,
//! a `top`, or an `also` that [`zones`] does not take (`shape:search <field>`); any other quality constraint
//! (`shape:search constraint`); a count that is not a constant "up to" or
//! "exactly" or "any number" (an "any number" elsewhere in the ability, a
//! target's count, keeps `Count::AnyNumber`); a searcher who is neither you nor the
//! library's owner (`shape:search searcher`, `engine:search another library`); a shuffle that
//! excludes cards (`shape:shuffle excluding`); an arrival with states,
//! multiple counter entries, a negative fixed count, an arrival controller
//! override, a `Selected` move with counters, or an unsupported controller
//! (`shape:arrival`).
//! "Reveal it" is its own operation (`Operation::Reveal`) and keeps its refusal.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

pub(crate) mod look;
pub(crate) mod look_read;
pub(crate) mod pair;
pub(crate) mod top_else;
pub(crate) mod until;
pub(crate) mod zones;

use super::filter::{filter, number, player_ref, player_set, refuse, set as object_set};
use super::{Refusal, args, empty, field, kind, null, shape};
use crate::json::Value;
use gx_ir::effect::{AttachHost, Counter, Destination, Effect};
use gx_ir::filter::{ObjRef, ObjSet, PlayerRef, PlayerSet, Zone};
use gx_ir::library::{Chosen, Dest, FaceDown, Library, Turned};
use gx_ir::value::Value as Amount;

/// Whether `a`'s destination is the battlefield.
fn battlefield(a: &Value) -> bool {
    let d = field(a, "destination");
    d.get("Battlefield").is_some() || d.str() == Some("Battlefield")
}

/// `Some(result)` when `a`'s objects are `Selected(result)`, or those of them still in the library
/// a search found them in: a found card stays there until this move (CR 701.23a).
fn selected(a: &Value) -> Option<Option<u8>> {
    let o = match field(a, "objects") {
        z if kind(z) == Some("InZone") && field(args(z), "zone").str() == Some("Library") => {
            field(args(z), "objects")
        }
        o => o,
    };
    (kind(o) == Some("Selected")).then(|| args(o).int().and_then(|n| u8::try_from(n).ok()))
}

/// Whether `a` is a `Move` of `Take { from: Top, objects: Library }` to
/// face-up plain `Exile` (CR 401.1, 406.1, 406.2).
pub(crate) fn is_exile_top(a: &Value) -> bool {
    exiles_top(a) == Some(false)
}

/// Whether a plain `Move` of the top cards of a library to `Exile` puts them there face down
/// (CR 406.3); `None` for every other move.
fn exiles_top(a: &Value) -> Option<bool> {
    let ex = field(a, "destination")
        .get("Exile")
        .filter(|ex| plain(ex))?;
    let objects = field(a, "objects");
    let top =
        empty(a.get("qualifiers")) && (top_of(objects).is_some() || but_bottom(objects).is_some());
    match top.then(|| ex.get("visibility").and_then(Value::str))?? {
        "FaceUp" => Some(false),
        "FaceDown" => Some(true),
        _ => None,
    }
}

/// The library's owner (a `PlayerSet`) and the count of `Take { from: Top, objects: Zone }`,
/// the zone being every card of a library (CR 401.1); `None` for every other set.
pub(super) fn top_of(v: &Value) -> Option<(&Value, &Value)> {
    let t = args(v);
    let z = field(t, "objects");
    let za = args(z);
    let every = kind(z) == Some("Zone")
        && matches!(field(za, "kind").str(), Some("Card" | "Any"))
        && kind(field(za, "filter")) == Some("Any");
    let p = field(za, "scope").get("Players")?;
    let library = field(p, "zone").str() == Some("Library");
    (kind(v) == Some("Take") && field(t, "from").str() == Some("Top") && every && library)
        .then(|| (field(p, "players"), field(t, "count")))
}

/// Every card of a library, and the cards at its bottom, where `v` is the ones but for the others (CR 401.1).
fn but_bottom(v: &Value) -> Option<(&Value, &Value)> {
    let (every, those) = (field(args(v), "objects"), field(args(v), "excluding"));
    let t = args(those);
    let library = field(field(args(every), "scope"), "Players").get("zone");
    (kind(v) == Some("Difference")
        && kind(those) == Some("Take")
        && field(t, "from").str() == Some("Bottom")
        && field(t, "objects") == every
        && kind(field(args(every), "filter")) == Some("Any")
        && library.and_then(Value::str) == Some("Library"))
    .then_some((every, those))
}

/// The top or bottom cards of one player's library or graveyard, optionally filtered
/// (CR 401.1, 404.2).
pub(crate) fn top(v: &Value) -> Result<gx_ir::filter::Top, Refusal> {
    // All but so many at the bottom are the others, from the top.
    if let Some((every, those)) = but_bottom(v) {
        let t = top(those)?;
        let all = Amount::Count(Box::new(object_set(every)?));
        let n = Amount::Expr(Box::new(gx_ir::arith::Expr::Sub(all, t.n)));
        return Ok(gx_ir::filter::Top {
            n,
            bottom: false,
            ..t
        });
    }
    let t = args(v);
    let bottom = match field(t, "from").str() {
        Some("Top") => false,
        Some("Bottom") => true,
        _ => return refuse("ObjectSet", v),
    };
    let z = field(t, "objects");
    let za = args(z);
    if kind(v) != Some("Take")
        || kind(z) != Some("Zone")
        || !matches!(field(za, "kind").str(), Some("Card" | "Any"))
    {
        return refuse("ObjectSet", v);
    }
    let Some(p) = field(za, "scope").get("Players") else {
        return refuse("ObjectSet", v);
    };
    let zone = match field(p, "zone").str() {
        Some("Library") => Zone::Library,
        Some("Graveyard") => Zone::Graveyard,
        _ => return refuse("ObjectSet", v),
    };
    let n = number(field(t, "count"))?;
    if matches!(n, Amount::Fixed(k) if k < 0) {
        return Err(shape("exile top count"));
    }
    let player = match player_set(field(p, "players"))? {
        PlayerSet::One(player) => player,
        _ => return Err(shape("exile top player")),
    };
    let filter = filter(field(za, "filter"))?;
    Ok(gx_ir::filter::Top {
        player,
        n,
        zone,
        bottom,
        filter,
    })
}

/// Whether the family takes an operation of kind `kind` with arguments
/// `a`: a search or shuffle, or a move onto the battlefield, of selected
/// objects, or exiling the top cards of a library. [`effect`] answers
/// `None` for every other op, so those keep today's arm; an op added here
/// lowers through [`effect`] only.
pub fn takes(kind: &str, a: &Value) -> bool {
    match kind {
        "Search" | "Shuffle" => true,
        "Scry" | "Surveil" => look(a).is_some(),
        "Move" => {
            empty(a.get("qualifiers"))
                && (battlefield(a) || selected(a).is_some() || exiles_top(a).is_some())
        }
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
        "Search" => Some(search(a).map(|l| Effect::Library(Box::new(l)))),
        "Shuffle" => Some(shuffle(a).map(|l| Effect::Library(Box::new(l)))),
        "Scry" | "Surveil" => look(a).map(|l| {
            let (who, n) = l?;
            Ok(Effect::Library(Box::new(if kind == "Scry" {
                Library::Scry(who, n)
            } else {
                Library::Surveil(who, n)
            })))
        }),
        _ => put(a),
    }
}

/// Whose library a scry or surveil looks at, and how many cards (CR 701.22, 701.25): one
/// player's own; how many the engine looks at is the compiler's to ask.
fn look(a: &Value) -> Option<Result<(PlayerRef, Amount), Refusal>> {
    let who = field(a, "players");
    (kind(who) == Some("One")).then(|| Ok((player_ref(args(who))?, number(field(a, "amount"))?)))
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

/// A `Search` (CR 701.23a): one choice from your own library.
fn search(a: &Value) -> Result<Library, Refusal> {
    let several = !empty(a.get("also"));
    for f in ["either", "outside"] {
        let known = several && f == "either" && matches!(a.get(f), Some(Value::Bool(true)));
        if !known && !matches!(a.get(f), None | Some(Value::Bool(false))) {
            return Err(shape(&format!("search {f}")));
        }
    }
    if !null(a.get("top")) {
        return Err(shape("search top"));
    }
    // CR 701.23a: the graveyard or the hand too.
    if several {
        return zones::search(a);
    }
    let choices = field(a, "choices").arr().unwrap_or(&[]);
    let [choice] = choices else {
        return search_pair(a, choices);
    };
    let ks = choice.get("constraints").and_then(Value::arr);
    let distinct = matches!(ks, Some([k]) if k.str() == Some("DifferentNames"));
    if !distinct && !empty(choice.get("constraints")) {
        return shared_land_type(a, choice);
    }
    let c = field(choice, "count");
    let up_to = c.get("UpTo");
    if let Some(n) = up_to.filter(|n| distinct || kind(n) != Some("Constant")) {
        return search_up_to(a, choice, n, distinct);
    }
    if distinct {
        return Err(shape("search count"));
    }
    let (max, exact) = count(c)?;
    let (searcher, owner) = seats(a)?;
    Ok(Library::Search {
        searcher,
        owner,
        filter: filter(field(choice, "filter"))?,
        max,
        exact,
        into: 0,
    })
}

/// A search for up to a counted number of cards (CR 107.3, 701.23a): "up to"
/// only; an exact counted number keeps `shape:search count`. The number is the
/// shared number lowering's, so one it does not know keeps its own refusal. With `distinct` the
/// found cards have different names (CR 201.2c, 701.23b).
fn search_up_to(a: &Value, choice: &Value, n: &Value, distinct: bool) -> Result<Library, Refusal> {
    let (searcher, owner) = seats(a)?;
    Ok(Library::SearchUpTo {
        searcher,
        owner,
        filter: filter(field(choice, "filter"))?,
        max: number(n)?,
        distinct,
        into: 0,
    })
}

/// A search for cards that fit together (CR 701.23b): [`pair`].
fn search_pair(a: &Value, choices: &[Value]) -> Result<Library, Refusal> {
    let pair = pair::pair(choices)?;
    let (searcher, owner) = seats(a)?;
    Ok(Library::SearchPair {
        searcher,
        owner,
        pair,
        into: 0,
    })
}

/// A search for up to two basic land cards that share a land type
/// (CR 701.23b): [`pair::shared_land_type`].
fn shared_land_type(a: &Value, choice: &Value) -> Result<Library, Refusal> {
    let pair = pair::shared_land_type(choice)?;
    let (searcher, owner) = seats(a)?;
    Ok(Library::SearchPair {
        searcher,
        owner,
        pair,
        into: 0,
    })
}

/// A search's searcher and the library's owner: a player searching their own
/// library, or you searching another player's (CR 701.23a).
fn seats(a: &Value) -> Result<(PlayerRef, PlayerRef), Refusal> {
    let searcher = player_ref(field(a, "searcher"))?;
    let owner = player_ref(field(a, "library_owner"))?;
    if searcher != owner && searcher != PlayerRef::You {
        return Err(if owner == PlayerRef::You {
            shape("search searcher")
        } else {
            "engine:search another library".into()
        });
    }
    Ok((searcher, owner))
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

/// Parses an arrival's optional single counter entry (CR 122.1, 122.6).
pub(super) fn arrival_counter(arr: &Value) -> Result<Option<(Counter, Amount)>, Refusal> {
    match arr.get("counters") {
        None | Some(Value::Null) => Ok(None),
        Some(v) => match v.arr() {
            Some([]) => Ok(None),
            Some([one]) => {
                let Some([k, n]) = one.arr() else {
                    return Err(shape("arrival"));
                };
                let counter = super::counter::object_kind(k)?;
                let count = number(n)?;
                if matches!(count, Amount::Fixed(n) if n < 0) {
                    return Err(shape("arrival"));
                }
                Ok(Some((counter, count)))
            }
            _ => Err(shape("arrival")),
        },
    }
}

/// Parses a `Battlefield` arrival's tapped flag and optional single counter
/// placement (CR 122.1, 122.6, 614.1c, 614.1d). Refuses arrival controller
/// overrides, multi-counter arrivals, and negative fixed counts with
/// `shape:arrival`, and delegates counter kind and count lowering to
/// [`super::counter::object_kind`] and [`number`].
fn bf_arrival(b: &Value) -> Result<(bool, Option<(Counter, Amount)>), Refusal> {
    let arr = field(b, "arrival");
    if !null(arr.get("controller")) {
        return Err(shape("arrival"));
    }
    let tapped = match arr.get("tapped") {
        None | Some(Value::Null | Value::Bool(false)) => false,
        Some(Value::Bool(true)) => true,
        Some(_) => return Err(shape("arrival")),
    };
    Ok((tapped, arrival_counter(arr)?))
}

/// Lowers a face-up `Exile` move that puts counters on the exiled card(s)
/// (CR 400.7, 122.1, 702.62a) to `Move(_, Exile)` followed by `AddCounters` on
/// `ObjSet::Moved(idx)`. Returns `None` for any plain exile or other move.
pub(crate) fn exile_with_counters(op: &Value, idx: usize) -> Option<Result<Vec<Effect>, Refusal>> {
    if kind(op) != Some("Move") {
        return None;
    }
    let a = args(op);
    if !empty(a.get("qualifiers")) {
        return None;
    }
    let ex = field(a, "destination").get("Exile")?;
    if field(ex, "visibility").str() != Some("FaceUp") {
        return None;
    }
    let arr = field(ex, "arrival");
    if empty(arr.get("counters")) {
        return None;
    }
    Some((|| {
        if !empty(arr.get("states")) {
            return Err(shape("arrival"));
        }
        let Some((counter, count)) = arrival_counter(arr)? else {
            return Err(shape("arrival"));
        };
        let k = u8::try_from(idx).map_err(|_| shape("arrival"))?;
        let set = object_set(field(a, "objects"))?;
        Ok(vec![
            Effect::Move(set, Destination::Exile),
            Effect::AddCounters {
                on: ObjSet::Moved(k),
                counter,
                count,
            },
        ])
    })())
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

std::thread_local! {
    /// The result ids of the searches walked so far by the bodies being
    /// lowered, outermost first.
    static LIVE: std::cell::RefCell<Vec<u8>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// Restores [`LIVE`] to its length at entry when a body's walk ends, so a
/// nested body's searches are not seen by the enclosing body's later
/// instructions.
pub(crate) struct SearchScope(usize);

impl SearchScope {
    /// Opens a body's scope.
    pub(crate) fn enter() -> Self {
        Self(LIVE.with(|l| l.borrow().len()))
    }
}

impl Drop for SearchScope {
    fn drop(&mut self) {
        // Wrong lowering (scenario mutant, CR 701.23, 608.2c): every body's
        // searches stay known, so a later search is not the first one.
        if !crate::toggle::on("search-result-takes-first-search") {
            LIVE.with(|l| l.borrow_mut().truncate(self.0));
        }
    }
}

/// Records instruction `inst`'s result id when it is a `Search` (CR 701.23).
pub(crate) fn note_live(inst: &Value) {
    let mut ids = Vec::new();
    look::note_search(inst, &mut ids);
    LIVE.with(|l| l.borrow_mut().extend(ids));
}

/// Whether `r` is the result of the search most recently walked (CR 701.23,
/// 608.2c): the one whose found cards the engine holds.
fn live_search(r: u8) -> bool {
    LIVE.with(|l| l.borrow().last() == Some(&r))
}

/// A `Move` of selected objects onto the battlefield, hand, graveyard or face up to exile
/// (CR 400.6, 110.2a); `None` for any destination this family does not take.
fn put_selected(sel: Option<u8>, d: &Value) -> Option<Result<Effect, Refusal>> {
    let r = (|| {
        if !sel.is_some_and(live_search) {
            return Err(shape("selected"));
        }
        // Wrong lowering (scenario mutant, CR 701.23, 608.2c): a put reads the
        // first search's result, so a later search's cards are taken for
        // that search's and go to the hand, not where the text puts them.
        if crate::toggle::on("search-result-takes-first-search")
            && LIVE.with(|l| l.borrow().first() != sel.as_ref())
        {
            return Ok(Effect::Library(Box::new(Library::Put {
                from: Chosen::Selected(0),
                to: Dest::Zone(Destination::Hand),
                tapped: false,
                controller: PlayerRef::You,
            })));
        }
        // The engine's one found set.
        let n = 0;
        let (to, tapped, controller) = if let Some(b) = d.get("Battlefield") {
            let state = bf_state(b)?;
            let (tapped, counters) = bf_arrival(b)?;
            // CR 110.2a: under whose control it enters. Your own library's
            // cards are your own: their owner is you.
            let c = field(b, "controller");
            let controller = match (c.get("Player"), c.str()) {
                (Some(p), _) => player_ref(p)?,
                (None, Some("Owner")) => PlayerRef::You,
                _ => return Err(shape("arrival")),
            };
            match (state, counters) {
                (BfState::Plain, None) => (Dest::Battlefield, tapped, controller),
                (BfState::Plain, Some((counter, count))) => {
                    return Ok(Effect::PutOntoBattlefieldWithCounters {
                        set: ObjSet::Found(0),
                        controller,
                        tapped,
                        counter,
                        count,
                    });
                }
                (BfState::AttachedTo(host), None) if !tapped => {
                    return Ok(Effect::PutAttached {
                        set: ObjSet::Found(0),
                        controller,
                        host,
                    });
                }
                _ => return Err(shape("arrival")),
            }
        } else if let Some(h) = d.get("OwnersHand") {
            plain_zone(h, Destination::Hand)?
        } else if let Some(g) = d.get("OwnersGraveyard") {
            plain_zone(g, Destination::Graveyard)?
        } else if let Some(x) = d.get("Exile") {
            match x.get("visibility").and_then(Value::str) {
                Some("FaceUp") => plain_zone(x, Destination::Exile)?,
                Some("FaceDown") => plain_zone(x, Destination::ExileFaceDown)?,
                _ => return Err(String::new()),
            }
        } else {
            // A destination the family does not put into: today's refusal.
            return Err(String::new());
        };
        Ok(Effect::Library(Box::new(Library::Put {
            from: Chosen::Selected(n),
            to,
            tapped,
            controller,
        })))
    })();
    match r {
        Err(e) if e.is_empty() => None,
        r => Some(r),
    }
}

/// Resolves a `Battlefield` destination's `controller` for a non-selected set
/// `from` (CR 110.2a, 400.3): the destination to put with and the controller.
fn bf_controller(c: &Value, from: &ObjSet) -> Result<(Dest, PlayerRef), Refusal> {
    match (c.get("Player"), c.str()) {
        (Some(p), _) => Ok((Dest::Battlefield, player_ref(p)?)),
        (None, Some("Owner")) => match from {
            ObjSet::One(o) => Ok((Dest::Battlefield, PlayerRef::OwnerOf(*o))),
            // CR 400.3: every card in a player's hand, graveyard, or library
            // is owned by that player.
            ObjSet::Zone {
                zone: Zone::Hand | Zone::Graveyard | Zone::Library,
                players: Some(PlayerSet::One(p)),
                ..
            } => Ok((Dest::Battlefield, *p)),
            // CR 110.2a, 400.7, 608.2c: each moved or zone card enters under
            // its own owner's control (including multi-object, graveyard/exile
            // zone sets, target unions, and linked exiles, CR 607.2a).
            // Wrong lowering (scenario mutant): returns under controller instead of owner.
            ObjSet::Moved(_)
            | ObjSet::MovedWhere(..)
            | ObjSet::Held
            | ObjSet::Union(_)
            | ObjSet::Zone {
                zone: Zone::Exile | Zone::Graveyard | Zone::Hand | Zone::Library,
                ..
            } => {
                if crate::toggle::on("exile-return-under-controller") {
                    Ok((Dest::Battlefield, PlayerRef::You))
                } else {
                    Ok((Dest::BattlefieldUnderOwner, PlayerRef::You))
                }
            }
            _ => Err(shape("arrival")),
        },
        _ => Err(shape("arrival")),
    }
}

/// The controller written for "under its owner's control" over a moved set:
/// each member enters under its own owner (CR 110.2a, 108.3). `gx-compile`
/// reads the same value (`routine::put_counter::OWNER_EACH`).
const OWNER_EACH: PlayerRef = PlayerRef::OwnerOf(ObjRef::SourceCard);

/// Arrival state on a `Battlefield` move (`arrival.states`).
enum BfState {
    /// No special arrival state.
    Plain,
    /// Enters tapped and attacking (CR 508.4).
    Attacking(Option<PlayerRef>, bool),
    /// Enters transformed (CR 712.11a) or flipped (CR 710.2).
    Turned(Turned),
    /// Enters attached to an object or a player (CR 303.4h, 301.5e).
    AttachedTo(AttachHost),
}

fn attached_state(s: &Value) -> Option<Result<AttachHost, Refusal>> {
    if let Some(h) = s.get("AttachedTo") {
        // CR 303.4h: any one object the text names; the program refuses what it cannot resolve.
        return Some(super::filter::obj_ref(h).map(AttachHost::Object));
    }
    if let Some(p) = s.get("AttachedToPlayer") {
        return Some(player_ref(p).map(AttachHost::Player));
    }
    if let Some(f) = s.get("AttachedToChosen") {
        // CR 608.2d: one of them, chosen as the effect puts it there; no target.
        return Some(chosen_host(f));
    }
    None
}

/// A `Move` of a non-selected object set onto the battlefield that enters both transformed and
/// attached (CR 712.11a, 303.4h): lowered as the transformed put followed by `PutAttached` over
/// `ObjSet::Entering(0)`, compiled by `gx-compile::routine::attach::put_attached_transformed` into
/// one `PUT_ATTACHED` op with the transformed flag on its seat operand.
pub(super) fn put_transformed_attached(op: &Value) -> Option<Result<Vec<Effect>, Refusal>> {
    if kind(op) != Some("Move") {
        return None;
    }
    let a = args(op);
    let b = field(a, "destination").get("Battlefield")?;
    let [x, y] = field(b, "arrival").get("states").and_then(Value::arr)? else {
        return None;
    };
    let host = if x.str() == Some("Transformed") {
        attached_state(y)?
    } else if y.str() == Some("Transformed") {
        attached_state(x)?
    } else {
        return None;
    };
    Some((|| {
        let host = host?;
        let (tapped, counters) = bf_arrival(b)?;
        if tapped || counters.is_some() {
            return Err(shape("arrival"));
        }
        let from = object_set(field(a, "objects"))?;
        let (to, controller) = bf_controller(field(b, "controller"), &from)?;
        if to != Dest::Battlefield {
            return Err(shape("arrival"));
        }
        Ok(vec![
            Effect::Library(Box::new(Library::Put {
                from: Chosen::Set(from),
                to: Dest::BattlefieldTurned(Turned::Transformed),
                tapped: false,
                controller,
            })),
            Effect::PutAttached {
                set: ObjSet::Entering(0),
                controller,
                host,
            },
        ])
    })())
}

/// A `Move` of a non-selected object set onto the battlefield (CR 400.6,
/// 110.2a, 122.1, 122.6, 614.1d, 712.11a).
fn bf_state(b: &Value) -> Result<BfState, Refusal> {
    let states = field(b, "arrival").get("states");
    if empty(states) {
        return Ok(BfState::Plain);
    }
    let Some([s]) = states.and_then(Value::arr) else {
        return Err(shape("arrival"));
    };
    match s.str() {
        Some("Transformed") => return Ok(BfState::Turned(Turned::Transformed)),
        Some("Flipped") => return Ok(BfState::Turned(Turned::Flipped)),
        _ => {}
    }
    if let Some(d) = face_down(s) {
        return Ok(BfState::Turned(Turned::FaceDown(d)));
    }
    if let Some(h) = attached_state(s) {
        return h.map(BfState::AttachedTo);
    }
    let Some(atk) = s.get("Attacking").filter(|v| v.obj().is_some()) else {
        return Err(shape("arrival"));
    };
    super::token_entry::defender_or_walker(atk)
        .map(|(at, walker)| BfState::Attacking(at, walker))
        .map_err(|_| shape("arrival"))
}

/// "Attached to a creature you control", "attached to that token": the permanents that pass the filter `f`,
/// or the objects just created or a reflexive trigger's own, of which it is one.
fn chosen_host(f: &Value) -> Result<AttachHost, Refusal> {
    let made = (kind(f) == Some("InSet")).then(|| object_set(args(f)));
    Ok(AttachHost::Among(match made {
        Some(Ok(set @ (ObjSet::Created(_) | ObjSet::EventGroup))) => set,
        _ => ObjSet::Zone {
            zone: Zone::Battlefield,
            players: None,
            filter: filter(f)?,
        },
    }))
}

/// The face-down state `s` of an arrival, with what the text says the card is (CR 708.2). `None`: another state,
/// or a list no profile has.
fn face_down(s: &Value) -> Option<FaceDown> {
    if s.str() == Some("FaceDown") {
        return Some(FaceDown::Plain);
    }
    if s.get("FaceDownLand").and_then(Value::str) == Some("Forest") {
        return Some(FaceDown::Forest);
    }
    let d = s.get("FaceDownAs")?;
    let known = |k: &str| matches!(k, "artifact" | "creature_type" | "power" | "toughness");
    if d.obj()?
        .iter()
        .any(|(k, v)| !known(k) && crate::fields::is_present(v))
        || !matches!(d.get("artifact"), Some(Value::Bool(true)))
    {
        return None;
    }
    let size = ["power", "toughness"].map(|k| super::constant(field(d, k)));
    match (d.get("creature_type").and_then(Value::str), size) {
        (Some("Cyberman"), [Some(2), Some(2)]) => Some(FaceDown::Cyberman),
        (None, [Some(5), Some(5)]) if empty(d.get("creature_type")) => Some(FaceDown::Artifact5),
        _ => None,
    }
}

fn put_battlefield_state(
    state: BfState,
    from: ObjSet,
    (to, tapped, controller): (Dest, bool, PlayerRef),
    counters: Option<(Counter, Amount)>,
) -> Result<Effect, Refusal> {
    match state {
        BfState::Attacking(at, walker) if to == Dest::Battlefield => {
            Ok(Effect::Library(Box::new(Library::PutAttacking {
                from: Chosen::Set(from),
                controller,
                tapped,
                counters,
                at,
                walker,
            })))
        }
        BfState::Turned(turned) if counters.is_none() => {
            // CR 712.11a, 710.2, 110.2a: enter transformed or flipped under the named controller,
            // or under each moved card's own owner (`OWNER_EACH`).
            let controller = match to {
                Dest::Battlefield => controller,
                Dest::BattlefieldUnderOwner => OWNER_EACH,
                _ => return Err(shape("arrival")),
            };
            Ok(Effect::Library(Box::new(Library::Put {
                from: Chosen::Set(from),
                to: Dest::BattlefieldTurned(turned),
                tapped,
                controller,
            })))
        }
        BfState::AttachedTo(host) if to == Dest::Battlefield && !tapped && counters.is_none() => {
            Ok(Effect::PutAttached {
                set: from,
                controller,
                host,
            })
        }
        _ => Err(shape("arrival")),
    }
}

fn put_battlefield(a: &Value, b: &Value) -> Result<Effect, Refusal> {
    let state = bf_state(b)?;
    let (tapped, counters) = bf_arrival(b)?;
    let from = object_set(field(a, "objects"))?;
    let (to, controller) = bf_controller(field(b, "controller"), &from)?;
    if !matches!(state, BfState::Plain) {
        return put_battlefield_state(state, from, (to, tapped, controller), counters);
    }
    // CR 122.6: held exile returns with a single +1/+1 or -1/-1 counter under owner.
    if let Some((counter, count)) = &counters
        && to == Dest::BattlefieldUnderOwner
        && from == ObjSet::Held
        && !tapped
        && *count == Amount::Fixed(1)
        && matches!(counter, Counter::PlusOne | Counter::MinusOne)
        && !crate::toggle::on("bf-arrival-drops-counters")
    {
        return Ok(Effect::PutWithCounter {
            set: from,
            counter: *counter,
        });
    }
    // CR 110.2a, 122.6: any other set returning under its owners' control
    // keeps the counters; each object's owner is its own seat.
    if let Some((counter, count)) = counters.clone()
        && to == Dest::BattlefieldUnderOwner
        && !crate::toggle::on("bf-arrival-drops-counters")
    {
        let controller = match &from {
            ObjSet::One(o) => PlayerRef::OwnerOf(*o),
            ObjSet::Moved(_) | ObjSet::MovedWhere(..) | ObjSet::Held => OWNER_EACH,
            _ => return Err(shape("arrival")),
        };
        return Ok(Effect::PutOntoBattlefieldWithCounters {
            set: from,
            controller,
            tapped,
            counter,
            count,
        });
    }
    // A moved set's owner marker only comes from the arm above.
    if counters.is_some() && controller == OWNER_EACH && !matches!(from, ObjSet::One(_)) {
        return Err(shape("arrival"));
    }
    // Wrong lowering (scenario mutant, CR 122.6): drop entering counters.
    if let Some((counter, count)) = counters
        && to == Dest::Battlefield
        && !crate::toggle::on("bf-arrival-drops-counters")
    {
        if !tapped
            && from == ObjSet::One(ObjRef::Source)
            && controller == PlayerRef::You
            && count == Amount::Fixed(1)
            && matches!(counter, Counter::PlusOne | Counter::MinusOne)
        {
            return Ok(Effect::PutWithCounter { set: from, counter });
        }
        // Wrong lowering (scenario mutant, CR 614.1d, 400.6): enter untapped.
        let tapped = tapped && !crate::toggle::on("bf-arrival-ignores-tapped");
        return Ok(Effect::PutOntoBattlefieldWithCounters {
            set: from,
            controller,
            tapped,
            counter,
            count,
        });
    }
    Ok(Effect::Library(Box::new(Library::Put {
        from: Chosen::Set(from),
        to,
        tapped,
        controller,
    })))
}

/// A `Move` of `Take { from: Top, objects: Library }` to `Exile`, face down when `down`
/// (CR 401.1, 406.1, 406.2, 406.3, 608.2c).
fn exile_top(a: &Value, down: bool) -> Result<Effect, Refusal> {
    let gx_ir::filter::Top { player, n, .. } = top(field(a, "objects"))?;
    // Wrong lowering (scenario mutant, CR 401.1, 406.1): exile from your
    // own library instead of the named player's.
    let player = if crate::toggle::on("exile-top-always-you") {
        PlayerRef::You
    } else {
        player
    };
    // Wrong lowering (scenario mutant, CR 406.1, 608.2c): clamp count to 1.
    let n = if crate::toggle::on("exile-top-count-one") {
        Amount::Fixed(1)
    } else {
        n
    };
    Ok(Effect::Library(Box::new(if down {
        Library::ExileTopFaceDown { player, n }
    } else {
        Library::ExileTop { player, n }
    })))
}

/// A `Move` of selected objects, onto the battlefield, or exiling the top
/// cards of a library (CR 400.6, 401.1, 406.1, 406.2, 110.2a, 122.1,
/// 122.6): `None` to keep today's arm.
fn put(a: &Value) -> Option<Result<Effect, Refusal>> {
    let d = field(a, "destination");
    if let Some(sel) = selected(a) {
        return put_selected(sel, d);
    }
    if let Some(b) = d.get("Battlefield") {
        return Some(put_battlefield(a, b));
    }
    exiles_top(a).map(|face_down| exile_top(a, face_down))
}

fn plain_zone(a: &Value, z: Destination) -> Result<(Dest, bool, PlayerRef), Refusal> {
    if !plain(a) {
        return Err(shape("arrival"));
    }
    Ok((Dest::Zone(z), false, PlayerRef::You))
}
