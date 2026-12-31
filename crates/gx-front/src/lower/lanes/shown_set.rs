//! `gx-front::lower::lanes::shown_set`: cards revealed as one set, and the later
//! instructions that name them (CR 701.20a, 701.20b, 608.2c).
//!
//! `reveal_top` lowers one card and what is done with it, `library::until` and
//! `m1p_reveal` one found card and one place for the rest. This lane is asked after them and
//! reads the two halves apart: where the cards come from, and any set expression over them.
//!
//! | Source, with result `r` | IR | CR |
//! |---|---|---|
//! | `RevealUntil { count n, at_most null, filter, library }` | `Library::RevealMatching` | 701.20a |
//! | `Reveal { LibraryTops(players) }` | `Library::RevealTops`, 1 card | 701.20a, 101.4 |
//! | `Reveal { Take { n, from Top, a player's library } }` | `Library::RevealTops`, `n` cards | 701.20a |
//! | `LookAt { You, Take { n, from Top, a player's library } }`, read later, by your choices only | `Effect::LookAtTop` | 701.20e |
//! | `RevealFromHand { One(p), at_random, Any, 1 }` | `Library::RevealAtRandom` | 701.20a, 701.9b |
//! | `Reveal { one player's whole hand }`, wherever no discard folds it (`hand_discard`, `picked_discard`) | `Effect::Reveal` | 701.20a, 402.3 |
//!
//! | Set, `i` the source's effect index | IR | CR |
//! |---|---|---|
//! | `Observed(r)`, `Recorded(r)` | `ObjSet::Moved(i)` | 608.2c |
//! | `Matching { F, S }` | the cards of `S` that pass `F` | 608.2c |
//! | `InZone { Library, S }` | the cards of `S` still there | 400.7, 701.20b |
//! | `Difference { S, results of moves }` inside `InZone { Library }` | `S`: a card that moved is a new object, in the set no more | 400.7 |
//! | `Difference { S, Matching { F, Observed(r) } }` | the cards of `S` that do not pass `F` | 608.2c |
//! | `Matching { OwnedBy(p), S }`, `p` the one player who revealed | `S` | 108.3 |
//! | the cards of `S` offered whole to a choice `c`, without what `ReorderLibrary { Selected(c) }` put on an end of the library | `Unselected(c)`, for `pick_set` | 608.2c, 400.7 |
//!
//! A `Move` of the top card again (a `Take`, a `LibraryTops`, or one for each of the same
//! players) is a move of the cards revealed: "that card", "those cards" (CR 608.2c).
//! `Matching { F, Zone }`, the cards of a revealed hand of one kind, is the zone with `F`, where
//! `F` asks what a card is, never what happened to it ([`of_what_it_is`]).
//!
//! A `NoteObjects` of the one card a reveal stopped at is said in full first ([`in_full`]).
//!
//! `ReorderLibrary { S in the library, Bottom, Random, by its owner }` is
//! `Move(S, LibraryBottomRandom)` (CR 401.4), and `{ S, Top or Bottom, Chosen, by you }` the move
//! to that end in the order you choose; `S` may be what `pick_set` keeps of a choice among the
//! cards. `Reveal { Selected(c) }`, result `q`, makes `Observed(q)` the choice's own cards. A set named in any other way, an order that is
//! chosen, and a second source inside one branch are for their readers to refuse.
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use super::m1_thisway::{Swap, body_map_with, modal_map, with};
use super::m1p_reveal::obj;
use super::pick_set::{any_of, selections};
use super::{Answer, Hooks};
use crate::fields::consume;
use crate::json::Value;
use crate::lower::results;
use crate::lower::filter::{filter, number, player_ref, player_set, set as lower_set};
use crate::lower::library::{look, look_read};
use crate::lower::{Refusal, args, kind, null, shape};
use gx_ir::ability::Ability;
use gx_ir::effect::{Destination, Effect};
use gx_ir::filter::{Filter, ObjSet, Zone};
use gx_ir::library::Library;

/// This lane's hooks.
pub const HOOKS: Hooks = Hooks {
    ability: Some(ability),
    effect: Some(effect),
    set: Some(set),
    ..Hooks::NONE
};

/// The member a marked set carries: its source's effect index.
const AT: &str = "shown";
/// The member that holds a marked set's tests, all of which a card must pass.
const TESTS: &str = "tests";
/// The private test "still in the library".
const IN_LIBRARY: &str = "ShownInLibrary";
/// The private test "still in the hand a reveal showed" (CR 400.7, 701.20a).
const IN_HAND: &str = "ShownInHand";
/// The lane-private operations: the sources, and the rest to the bottom.
const MATCHING: &str = "ShownMatching";
const TOPS: &str = "ShownTops";
const AT_RANDOM: &str = "ShownAtRandom";
const BOTTOM: &str = "ShownBottom";
const TOP_CHOSEN: &str = "ShownTopChosen";
const BOTTOM_CHOSEN: &str = "ShownBottomChosen";
/// The lane-private operation of a look, and the name of one left to this lane ([`to_mark`]).
const LOOK: &str = "ShownLook";
const LOOK_AT: &str = "ShownLookAt";
/// The lane-private operation of a reveal of an ordinary set (CR 701.20a).
const DIRECT: &str = "ShownDirect";
/// The lane-private operation of a whole-hand reveal (CR 701.20a).
const HAND: &str = "ShownHand";

/// A member of `v`, or null.
fn field<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

/// A node of kind `k`.
fn node(k: &str, a: Value) -> Value {
    obj(&[("kind", Value::Str(k.into())), ("args", a)])
}

/// An ability with a source this lane takes: lowered from a marked copy.
fn ability(a: &Value) -> Answer<Ability> {
    match copy(a) {
        // A look is refused by the word its own readers have for it.
        Ok(Some(c)) if holds(&c, LOOK) => {
            crate::fields::attempt(|| super::m1_thisway::lowered_copy(a, &c).ok()).map(Ok)
        }
        Ok(Some(c)) => Some(super::m1_thisway::lowered_copy(a, &c)),
        Ok(None) => None,
        Err(e) => Some(Err(e)),
    }
}

/// The look `v`, renamed as one no chain reader takes; any other instruction as it is.
pub(super) fn to_mark(v: &Value) -> Value {
    match operation(v, "LookAt") {
        Some((_, a)) => with(v, "args", with(args(v), "operation", node(LOOK_AT, a.clone()))),
        None => v.clone(),
    }
}

/// Ability `a`, whose copy `part` keeps the looks no chain reader takes, lowered with those marked.
pub(super) fn looked(a: &Value, part: &Value) -> Option<Ability> {
    let marked = copy(part).ok()??;
    super::m1_thisway::lowered_copy(a, &marked).ok()
}

/// The marked copy of ability `a`; `None` when it has no source this lane takes.
fn copy(a: &Value) -> Swap<Value> {
    if kind(a) == Some("Scoped") {
        let x = args(a);
        return Ok(copy(field(x, "ability"))?.map(|v| with(a, "args", with(x, "ability", v))));
    }
    match body_map_with(a, &rewrite)? {
        // CR 700.2: each mode is a body of its own.
        None => modal_map(a, |ins| rewrite(ins, 0)),
        own => Ok(own),
    }
}

/// The instructions `ins` with a note of the card a reveal stopped at ("it") left out and each word
/// for it said as the set it is the one member of; `None` when `ins` holds none (CR 608.2c).
pub(super) fn in_full(ins: &[Value]) -> Option<Vec<Value>> {
    let mut out: Vec<Value> = Vec::with_capacity(ins.len());
    let (mut until, mut notes) = (None, Vec::new());
    for x in ins {
        until = operation(x, "RevealUntil").or(until);
        if let Some(n) = noted(x, until) {
            consume(x, "CR 608.2c: the one card the reveal stopped at, named by its set");
            notes.push(n);
            continue;
        }
        let new = swap(x, &|v| notes.iter().find_map(|(q, set)| it(v, *q, set)));
        out.push(new.unwrap_or_else(|| x.clone()));
    }
    (!notes.is_empty()).then_some(out)
}

/// A note of the one card the reveal `until` stopped at: the note's result and the set.
fn noted<'a>(x: &'a Value, until: Option<(i64, &Value)>) -> Option<(i64, &'a Value)> {
    let (q, a) = operation(x, "NoteObjects")?;
    let (r, u) = until?;
    let (set, n) = (field(a, "objects"), field(u, "count"));
    let same = kind(set) == Some("Matching")
        && field(args(set), "filter") == field(u, "filter")
        && names(field(args(set), "objects"), r);
    (same && kind(n) == Some("Constant") && args(n).int() == Some(1)).then_some((q, set))
}

/// `v`, the card noted as `q` or a test of it, said of the `set` it is the one member of.
fn it(v: &Value, q: i64, set: &Value) -> Option<Value> {
    let a = args(v);
    match kind(v)? {
        "Selected" if a.int() == Some(q) => Some(set.clone()),
        "ObjectMatches" => {
            let (o, m) = (field(a, "object"), args(field(a, "object")));
            let same = kind(o) == Some("Result")
                && field(m, "result").int() == Some(q)
                && field(m, "phase").str() == Some("After")
                && field(m, "index").int() == Some(0);
            let passes = obj(&[("filter", field(a, "filter").clone()), ("objects", set.clone())]);
            // Wrong compile (scenario mutant): "it" passes whatever is asked of it.
            let any = crate::toggle::on("found-card-passes-any-test");
            same.then(|| any_of(if any { set.clone() } else { node("Matching", passes) }))
        }
        _ => None,
    }
}

/// Whether `v` is every card of one player's hand.
pub(super) fn whole_hand(v: &Value) -> bool {
    zone_of(v).is_some_and(|(players, zone)| zone == "Hand" && one(players).is_some())
}

/// `v`'s operation of kind `op`: its result and arguments.
fn operation<'a>(v: &'a Value, op: &str) -> Option<(i64, &'a Value)> {
    if kind(v) != Some("Effect") {
        return None;
    }
    let o = args(v).get("operation").filter(|o| kind(o) == Some(op))?;
    Some((args(v).get("result").and_then(Value::int)?, args(o)))
}

/// Whether `v` names the result `r` of a reveal.
fn names(v: &Value, r: i64) -> bool {
    matches!(kind(v), Some("Observed" | "Recorded")) && args(v).int() == Some(r) && v.get(AT).is_none()
}

/// The property that `v` adds up over the cards result `r` revealed, `Earlier { Revealed, Total(p) }` with
/// nothing that narrows them.
fn total_revealed(v: &Value, r: i64) -> Option<&Value> {
    let a = args(v);
    let all = null(a.get("by")) && null(a.get("filter")) && field(a, "result").int() == Some(r);
    let ours = kind(v) == Some("Earlier") && field(a, "what").str() == Some("Revealed") && all;
    field(a, "measure").get("Total").filter(|_| ours)
}

/// Whether `v` holds an operation of kind `op` anywhere.
fn holds(v: &Value, op: &str) -> bool {
    match v {
        Value::Obj(m) => kind(v) == Some(op) || m.iter().any(|(_, x)| holds(x, op)),
        Value::Arr(xs) => xs.iter().any(|x| holds(x, op)),
        _ => false,
    }
}

/// Whether `v` names the result `r` anywhere.
fn reads(v: &Value, r: i64) -> bool {
    match v {
        Value::Obj(m) => names(v, r) || m.iter().any(|(_, x)| reads(x, r)),
        Value::Arr(xs) => xs.iter().any(|x| reads(x, r)),
        _ => false,
    }
}

/// Whether `v` has a `ChooseObjects` among whose objects is the hand of `who`; `picking`:
/// `v` is inside one.
fn picks_from(v: &Value, who: &Value, picking: bool) -> bool {
    if picking && kind(v) == Some("Zone") {
        let players = field(field(args(v), "scope"), "Players");
        return field(players, "zone").str() == Some("Hand")
            && one(field(players, "players")).as_ref() == Some(who);
    }
    let picking = picking || kind(v) == Some("ChooseObjects");
    match v {
        Value::Obj(m) => m.iter().any(|(_, x)| picks_from(x, who, picking)),
        Value::Arr(xs) => xs.iter().any(|x| picks_from(x, who, picking)),
        _ => false,
    }
}

/// Whether `v` has a union of the hand of `who` with another zone.
fn beside_a_zone(v: &Value, who: &Value) -> bool {
    let union = kind(v) == Some("Union")
        && args(v).arr().is_some_and(|xs| {
            let hand = |x: &Value| picks_from(x, who, true);
            let other = |x: &Value| kind(x) == Some("Zone") && !hand(x);
            xs.iter().any(hand) && xs.iter().any(other)
        });
    union
        || match v {
            Value::Obj(m) => m.iter().any(|(_, x)| beside_a_zone(x, who)),
            Value::Arr(xs) => xs.iter().any(|x| beside_a_zone(x, who)),
            _ => false,
        }
}

/// Whether `v` has a `ChooseOne` one of whose ways picks from the hand of `who`.
fn one_of_picks_from(v: &Value, who: &Value) -> bool {
    match v {
        _ if kind(v) == Some("ChooseOne") => picks_from(v, who, false),
        Value::Obj(m) => m.iter().any(|(_, x)| one_of_picks_from(x, who)),
        Value::Arr(xs) => xs.iter().any(|x| one_of_picks_from(x, who)),
        _ => false,
    }
}

/// One source: its result, its private operation and the one player who reveals, if one does.
struct Source {
    result: i64,
    operation: Value,
    player: Option<Value>,
    /// The players whose top card, and no other, was revealed.
    top_of: Option<Value>,
    /// An unchosen opponent (`OneOf(OpponentsOf(You))`) who looks and then separates the cards:
    /// lifted into a single `ChooseValue(Player)` before the look (CR 608.2c, 701.20e).
    choose_looker: Option<Value>,
    /// The set an ordinary `Reveal` of a known set shows (CR 701.20a).
    direct: Option<Value>,
    /// The player whose whole hand a reveal shows (CR 701.20a).
    hand: Option<Value>,
}

/// The one player of `v`, a player set.
fn one(v: &Value) -> Option<Value> {
    (kind(v) == Some("One")).then(|| args(v).clone())
}

/// The players and zone of `v`, every card of a zone of some players.
fn zone_of(v: &Value) -> Option<(&Value, &str)> {
    let scope = field(field(args(v), "scope"), "Players");
    let any = kind(field(args(v), "filter")) == Some("Any")
        && matches!(field(args(v), "kind").str(), Some("Card" | "Any"));
    (kind(v) == Some("Zone") && any)
        .then(|| Some((field(scope, "players"), field(scope, "zone").str()?)))?
}

/// The source `ins[j]` is (module docs).
fn source(ins: &[Value], j: usize) -> Option<Source> {
    let v = &ins[j];
    if let Some((result, a)) = operation(v, "RevealUntil") {
        // The one card, its move and the rest under the library: `library::look` reads it whole.
        let whole = look::is_reveal_until(ins, j) && !ins[j + 3..].iter().any(|x| reads(x, result));
        if whole || !null(a.get("at_most")) {
            return None;
        }
        let library = field(a, "library").clone();
        let members = obj(&[
            ("library", library.clone()),
            ("filter", field(a, "filter").clone()),
            ("count", field(a, "count").clone()),
        ]);
        return Some(Source {
            result,
            operation: node(MATCHING, members),
            player: Some(library),
            top_of: None,
            choose_looker: None,
            direct: None,
            hand: None,
        });
    }
    if let Some((result, a)) = operation(v, "RevealFromHand") {
        let count = field(a, "count");
        let one_card = kind(count) == Some("Constant") && args(count).int() == Some(1);
        let random = matches!(a.get("at_random"), Some(Value::Bool(true)));
        let player = one(field(a, "actor"))?;
        if (!random && !one_card) || kind(field(a, "cards")) != Some("Any") {
            return None;
        }
        let members = obj(&[
            ("player", player.clone()),
            ("count", count.clone()),
            ("random", Value::Bool(random)),
        ]);
        return Some(Source {
            result,
            operation: node(AT_RANDOM, members),
            player: Some(player),
            top_of: None,
            choose_looker: None,
            direct: None,
            hand: None,
        });
    }
    // A look that a chain reader reads whole keeps its fold.
    let whole = || look::lower_at(ins, j, &[]).is_some() || look_read::read(ins, j).is_some_and(|r| r.1.is_ok());
    let look = || operation(v, "LookAt").filter(|_| !whole());
    if let Some((result, a)) = operation(v, LOOK_AT).or_else(look) {
        return look_source(ins, j, result, a);
    }
    let (result, a) = operation(v, "Reveal")?;
    reveal_source(ins, j, result, field(a, "objects"))
}

/// The source of a `Reveal`: a whole hand, the tops of libraries, or a known set (CR 701.20a).
fn reveal_source(ins: &[Value], j: usize, result: i64, set: &Value) -> Option<Source> {
    // CR 701.20a: a reveal of one player's whole hand shows that hand; its cards are the
    // set later instructions choose from.
    // Only a later pick needs the shown cards as a set; every other reader takes the hand
    // itself.
    if whole_hand(set) {
        let players = field(field(args(set), "scope"), "Players");
        let who = one(field(players, "players"))?;
        if !ins[j + 1..].iter().any(|v| picks_from(v, &who, false)) {
            return None;
        }
        // CR 608.2d: a pick from the hand as one of two instructions ("from it or a card from
        // their graveyard") would offer a way that has nothing to take; it keeps its refusal.
        if ins[j + 1..].iter().any(|v| one_of_picks_from(v, &who)) {
            return None;
        }
        // CR 608.2c: a pick from the hand or another zone ("from that player's graveyard or
        // hand") reads both zones themselves.
        if ins[j + 1..].iter().any(|v| beside_a_zone(v, &who)) {
            return None;
        }
        return Some(Source {
            result,
            operation: node(HAND, obj(&[("objects", set.clone())])),
            player: Some(who.clone()),
            top_of: None,
            choose_looker: None,
            direct: None,
            hand: Some(who),
        });
    }
    let tops = |players: &Value, n: Value| Source {
        result,
        top_of: (kind(&n) == Some("Constant") && args(&n).int() == Some(1)).then(|| players.clone()),
        operation: node(TOPS, obj(&[("players", players.clone()), ("count", n)])),
        player: one(players),
        choose_looker: None,
        direct: None,
        hand: None,
    };
    match kind(set)? {
        "LibraryTops" => Some(tops(args(set), node("Constant", Value::Int(1)))),
        "Take" => {
            let t = args(set);
            let (players, zone) = zone_of(field(t, "objects"))?;
            // A chain `library::look` folds keeps its fold.
            let folded = look::lower_at(ins, j, &[]).is_some_and(|(_, e)| e.is_ok());
            (field(t, "from").str() == Some("Top") && zone == "Library" && !folded)
                .then(|| tops(players, field(t, "count").clone()))
        }
        // CR 701.20a: a reveal of a known set (a target, a face-down permanent) shows those
        // objects themselves; "it" is the one revealed.
        _ if kind(set) != Some("Zone") && reads(&Value::Arr(ins[j + 1..].to_vec()), result) => Some(Source {
            result,
            operation: node(DIRECT, obj(&[("objects", set.clone())])),
            player: None,
            top_of: None,
            choose_looker: None,
            direct: Some(set.clone()),
            hand: None,
        }),
        _ => None,
    }
}

/// The source `ins[j]`, a look `a` at the top cards of a library, result `result`, when they are
/// read later and nobody other than the looker is asked to choose among them (CR 701.20e).
fn look_source(ins: &[Value], j: usize, result: i64, a: &Value) -> Option<Source> {
    let t = field(a, "objects");
    let (players, zone) = zone_of(field(args(t), "objects"))?;
    let whose = one(players)?;
    let top = kind(t) == Some("Take") && field(args(t), "from").str() == Some("Top");
    let looker = field(a, "player");
    let one_opp = kind(looker) == Some("OneOf")
        && kind(args(looker)) == Some("OpponentsOf")
        && kind(args(args(looker))) == Some("AbilityController");
    let ok_looker = matches!(kind(looker), Some("AbilityController" | "Target")) || one_opp;
    let later = &ins[j + 1..];
    let taken = top
        && zone == "Library"
        && ok_looker
        && later.iter().any(|x| reads(x, result))
        && !later.iter().any(|x| others_choose(x, result, looker));
    let count = field(args(t), "count").clone();
    let by = if one_opp {
        node("Chosen", obj(&[]))
    } else {
        looker.clone()
    };
    taken.then(|| Source {
        result,
        operation: node(
            LOOK,
            obj(&[("by", by), ("whose", whose.clone()), ("count", count)]),
        ),
        player: Some(whose),
        top_of: None,
        choose_looker: one_opp.then(|| looker.clone()),
        direct: None,
        hand: None,
    })
}

/// Whether `v` holds a choice by a player other than `looker` among the cards of result `r`, or
/// their cut of the cards into piles.
fn others_choose(v: &Value, r: i64, looker: &Value) -> bool {
    let same = |k: &str| field(args(v), k) == looker;
    let by_looker = match kind(v) {
        Some("ChooseObjects") => same("player"),
        Some("SeparatePiles") => same("separator"),
        Some("Piles") => one(field(args(v), "actor")).as_ref() == Some(looker),
        _ => true,
    };
    let theirs = !by_looker && reads(v, r);
    theirs
        || match v {
            Value::Obj(m) => m.iter().any(|(_, x)| others_choose(x, r, looker)),
            Value::Arr(xs) => xs.iter().any(|x| others_choose(x, r, looker)),
            _ => false,
        }
}

/// Unpacks `Effect(InOrder([op0, op1, ...]))` when `op0` is `RevealFromHand` into separate
/// `Effect` instructions so `rewrite` can mark the reveal and its follow-up (CR 701.20a).
fn unpack_in_order(ins: &[Value]) -> Option<Vec<Value>> {
    let mut out = Vec::with_capacity(ins.len() + 1);
    let mut unpacked = false;
    for inst in ins {
        if let Some((r, ops)) = operation(inst, "InOrder")
            && let Some(arr) = ops.arr()
            && arr.first().is_some_and(|op| kind(op) == Some("RevealFromHand"))
        {
            consume(inst, "CR 701.20a: reveal from hand followed by action on revealed cards");
            for (idx, op) in arr.iter().enumerate() {
                let res = if idx == 0 { r } else { 4_294_967_295 };
                out.push(node(
                    "Effect",
                    obj(&[("operation", op.clone()), ("result", Value::Int(res))]),
                ));
            }
            unpacked = true;
        } else {
            out.push(inst.clone());
        }
    }
    unpacked.then_some(out)
}

/// The body's instructions with each source renamed and its readers marked; `lead` effects
/// come before the body's own.
pub(super) fn rewrite(ins: &[Value], lead: usize) -> Swap<Vec<Value>> {
    let lead = lead + crate::lower::players::word::lead(ins);
    let mut out = unpack_in_order(ins).unwrap_or_else(|| ins.to_vec());
    let mut changed = false;
    // Two moves that are one leave the list shorter; a lifted opponent choice adds one.
    let mut j = 0;
    while j < out.len() {
        let inner = source(&out, j).is_none();
        if inner && !has_branch_source(&out[j]) {
            j += 1;
            continue;
        }
        // The effects before it, in the copy: an earlier source is one of them. A payment and
        // the branch on it are one effect, the payment's.
        let Some(before) = results::start(&out[..j]).ok().or_else(|| {
            let j = j.checked_sub(1).filter(|_| inner)?;
            results::start(&out[..j]).ok()
        }) else {
            return Ok(None);
        };
        let at = i64::try_from(before + lead).map_err(|_| shape("shown source"))?;
        let extra = if inner {
            // CR 608.2c: what a branch does has the index of the branch.
            let Some(new) = branch(&out[j], at) else {
                return Ok(None);
            };
            out[j] = new;
            0
        } else {
            let Some(n) = take(&mut out, j, at) else {
                return Ok(None);
            };
            n
        };
        changed = true;
        j += 1 + extra;
    }
    Ok(changed.then_some(out))
}

/// The marked copy of the instructions `ins` a body starts with, when they hold a source and
/// every reader of it is one this lane takes.
pub(in crate::lower) fn marked_copy(ins: &[Value]) -> Option<Vec<Value>> {
    rewrite(ins, 0).ok().flatten()
}

/// Whether the marked `set` is the one card that a "reveal until" among `ins` stopped at: the reveal
/// asks for one, and the set for the cards that pass its test (CR 701.20a).
pub(in crate::lower) fn one_found(ins: &[Value], set: &Value) -> bool {
    let of = args(set).int().filter(|_| kind(set) == Some("Observed"));
    let mut found = ins.iter().filter_map(|x| operation(x, MATCHING));
    found.find(|(r, _)| Some(*r) == of).is_some_and(|(_, a)| {
        let n = field(a, "count");
        kind(n) == Some("Constant")
            && args(n).int() == Some(1)
            && set.get(TESTS).and_then(Value::arr) == Some(std::slice::from_ref(field(a, "filter")))
    })
}

/// Whether `v` is a marked set: cards revealed or looked at, or some of them.
pub(in crate::lower) fn shown(v: &Value) -> bool {
    v.get(AT).is_some()
}

/// Whether `v` is a marked set cut down by a test: the cards revealed that pass it.
pub(super) fn tested(v: &Value) -> bool {
    let tests = v.get(TESTS).and_then(Value::arr);
    shown(v) && tests.is_some_and(|t| !t.is_empty())
}

/// Renames the source `list[j]`, effect `at`, and marks its readers after it; `None` when one
/// is named in a way this lane does not read. Returns the number of instructions inserted before `j`.
fn take(list: &mut Vec<Value>, j: usize, at: i64) -> Option<usize> {
    let src = source(list, j)?;
    let extra = usize::from(src.choose_looker.is_some());
    let at = at + i64::try_from(extra).ok()?;
    in_one_move(list, j + 1);
    chosen(list, j, src.result)?;
    let ctx = Ctx { at, src: &src };
    for x in &mut list[j + 1..] {
        if let Some(new) = mark(x, &ctx).ok()? {
            *x = new;
        }
    }
    let a = args(&list[j]).clone();
    list[j] = with(&list[j], "args", with(&a, "operation", src.operation));
    if let Some(who) = src.choose_looker {
        let chosen_node = node("Chosen", obj(&[]));
        for x in &mut list[j + 1..] {
            *x = swap_val(x, &who, &chosen_node);
        }
        let pick = choose_opponent(args(&who).clone());
        list.insert(j, pick);
    }
    Some(extra)
}

/// `v` with every subtree equal to `from` replaced by `to`.
fn swap_val(v: &Value, from: &Value, to: &Value) -> Value {
    if v == from {
        return to.clone();
    }
    match v {
        Value::Obj(m) => Value::Obj(m.iter().map(|(k, x)| (k.clone(), swap_val(x, from, to))).collect()),
        Value::Arr(xs) => Value::Arr(xs.iter().map(|x| swap_val(x, from, to)).collect()),
        _ => v.clone(),
    }
}

/// A `ChooseValue(Player)` instruction for the controller to pick one player from `players`.
fn choose_opponent(players: Value) -> Value {
    let one = obj(&[("Exactly", node("Constant", Value::Int(1)))]);
    let terms = obj(&[
        ("count", one),
        ("options", Value::Arr(vec![node("Players", players)])),
    ]);
    let op = node(
        "ChooseValue",
        obj(&[
            ("kind", Value::Str("Player".into())),
            ("choosers", node("One", node("AbilityController", obj(&[])))),
            ("terms", terms),
        ]),
    );
    node(
        "Effect",
        obj(&[("operation", op), ("result", Value::Int(i64::from(u32::MAX)))]),
    )
}

/// The operations of `list`, at any depth of its branches, with their results.
fn operations<'a>(list: &'a [Value], out: &mut Vec<(i64, &'a Value)>) {
    for v in list {
        let a = args(v);
        if let (Some("Effect"), Some(r), Some(op)) = (
            kind(v),
            a.get("result").and_then(Value::int),
            a.get("operation"),
        ) {
            out.push((r, op));
        }
        for l in branches(v) {
            operations(l, out);
        }
    }
}

/// Rewrites the instructions after the source `list[j]`, result `r`, that name the cards by a
/// choice among them (module docs): `Observed` of a reveal of the picks is the picks, and what an
/// arrangement of the picks in the library leaves is what the choice left. `None` when an
/// arrangement leaves a set this does not name.
fn chosen(list: &mut [Value], j: usize, r: i64) -> Option<()> {
    let before: Vec<Value> = list[j + 1..].to_vec();
    if in_two_moves(&before) {
        return None;
    }
    let mut ops = Vec::new();
    operations(&before, &mut ops);
    let picks = |v: &Value| (kind(v) == Some("Selected")).then(|| args(v).int()).flatten();
    let shown: Vec<(i64, &Value)> = (ops.iter())
        .filter(|(_, op)| kind(op) == Some("Reveal"))
        .map(|(q, op)| (*q, field(args(op), "objects")))
        .filter(|(_, set)| picks(set).is_some())
        .collect();
    for x in &mut list[j + 1..] {
        if let Some(new) = swap(x, &|v| {
            (shown.iter()).find_map(|(q, set)| names(v, *q).then(|| (*set).clone()))
        }) {
            *x = new;
        }
    }
    // CR 400.7: a card that left the library is another object, so the picks of it are those still
    // there, and what is left of the cards without picks a move took is the cards still there.
    let mut taken = Vec::new();
    for x in &mut list[j + 1..] {
        if let Some(new) = swap(x, &|v| still(v, &taken)) {
            *x = new;
        }
        let set = operation(x, "Move").map(|(_, a)| field(a, "objects"));
        taken.extend(set.and_then(selections).into_iter().flatten());
    }
    // Each arrangement of a choice's picks: its result and the choice.
    let arranged: Vec<(i64, i64)> = (ops.iter())
        .filter(|(_, op)| kind(op) == Some("ReorderLibrary"))
        .filter_map(|(t, op)| Some((*t, picks(field(args(op), "objects"))?)))
        .collect();
    let offered = |c: i64| {
        let mut all = ops.iter().filter(|(q, op)| *q == c && kind(op) == Some("ChooseObjects"));
        all.next().map(|(_, op)| field(args(op), "objects"))
    };
    for x in &mut list[j + 1..] {
        if let Some(new) = swap(x, &|v| {
            let (left, t) = without(v, r, &arranged)?;
            let c = arranged.iter().find(|a| a.0 == t)?.1;
            (offered(c)? == &left).then(|| node("Unselected", Value::Int(c)))
        }) {
            *x = new;
        }
    }
    let lost = |v: &Value| arranged.iter().any(|(t, _)| excludes(v, *t));
    (!list[j + 1..].iter().any(lost)).then_some(())
}

/// `v`, picks "in the library", as the picks, tested or not; or the cards in the library without picks: as
/// the cards in the library when all are in `taken`, and else as those cards but for the picks.
fn still(v: &Value, taken: &[i64]) -> Option<Value> {
    let a = args(v);
    if kind(v) != Some("InZone") || field(a, "zone").str() != Some("Library") {
        return None;
    }
    let set = field(a, "objects");
    let pick = |x: &Value| (kind(x) == Some("Selected")).then(|| args(x).int()).flatten();
    let tested = kind(set) == Some("Matching") && pick(field(args(set), "objects")).is_some();
    if tested || pick(set).is_some() {
        return Some(set.clone());
    }
    let gone = selections(field(args(set), "excluding"))?;
    let whole = with(v, "args", with(a, "objects", field(args(set), "objects").clone()));
    (kind(set) == Some("Difference")).then(|| {
        if gone.iter().all(|x| taken.contains(x)) {
            consume(set, "CR 400.7: a card that moved is not in the library set any more");
            whole
        } else {
            // Picks that have not moved yet: the cards in the library, without them.
            with(set, "args", with(args(set), "objects", whole))
        }
    })
}

/// Whether `list` puts the picks of two choices onto the battlefield the same way, one after the
/// other: the text moves them in one instruction, all at once (CR 608.2c, 603.6a), which a list of
/// moves does not say.
fn in_two_moves(list: &[Value]) -> bool {
    let entry = |v: &Value| {
        let (_, a) = operation(v, "Move")?;
        let to = field(a, "destination").get("Battlefield")?.clone();
        (kind(field(a, "objects")) == Some("Selected")).then_some(to)
    };
    list.windows(3).any(|w| {
        let first = entry(&w[0]);
        first.is_some() && operation(&w[1], "ChooseObjects").is_some() && first == entry(&w[2])
    }) || list.iter().any(|v| branches(v).any(in_two_moves))
}

/// One instruction that puts up to one card of each of two types onto the battlefield, which `list` says from
/// `from` on as a choice, its move, another choice among the others and its move, as the two choices and
/// one move of both cards (CR 608.2c, 603.6a). The list is left as it is when it holds no such four.
fn in_one_move(list: &mut Vec<Value>, from: usize) {
    let pick = |v: &Value| operation(v, "ChooseObjects").map(|(r, _)| r);
    let put = |v: &Value| {
        let (t, a) = operation(v, "Move")?;
        let of = field(a, "objects");
        let r = args(of).int().filter(|_| kind(of) == Some("Selected"))?;
        Some((t, r, a.clone()))
    };
    let four = |w: &[Value]| {
        let (a, (t, r, first), b, (u, q, second)) = (pick(&w[0])?, put(&w[1])?, pick(&w[2])?, put(&w[3])?);
        let same = with(&first, "objects", Value::Null) == with(&second, "objects", Value::Null);
        (a == r && b == q && same).then_some([a, t, b, u])
    };
    let Some((i, [a, t, b, u])) =
        (from..list.len().saturating_sub(3)).find_map(|i| Some((i, four(&list[i..i + 4])?)))
    else {
        return;
    };
    // The cards the two moves took are the cards chosen.
    let card = |v: &Value| {
        let of = field(args(v), "result").int().filter(|_| kind(v) == Some("Transition") && moved(v))?;
        [(t, a), (u, b)].iter().find(|m| m.0 == of).map(|m| node("Selected", Value::Int(m.1)))
    };
    let picked = |v: &Value| {
        // CR 400.7: the others are those without the cards the two moves took.
        let but = (kind(v) == Some("Difference")).then(|| field(args(v), "excluding"));
        match but {
            Some(x) => swap(x, &card).map(|x| with(v, "args", with(args(v), "excluding", x))),
            None => card(v),
        }
    };
    let both = node("Union", Value::Arr(vec![node("Selected", Value::Int(a)), node("Selected", Value::Int(b))]));
    let last = args(&list[i + 3]);
    let op = field(last, "operation");
    let op = with(op, "args", with(args(op), "objects", both));
    list[i + 3] = with(&list[i + 3], "args", with(last, "operation", op));
    list.remove(i + 1);
    for x in &mut list[i + 1..] {
        if let Some(new) = swap(x, &picked) {
            *x = new;
        }
    }
}

/// `v`, the cards of result `r` still in the library but for what moves took, one of them an
/// arrangement in `arranged`: the same set with that one not taken out, and its result.
fn without(v: &Value, r: i64, arranged: &[(i64, i64)]) -> Option<(Value, i64)> {
    let a = args(v);
    let d = field(a, "objects");
    if kind(v) != Some("InZone") || kind(d) != Some("Difference") {
        return None;
    }
    let all = field(args(d), "excluding");
    let (Some("Union"), Some(list), true) =
        (kind(all), args(all).arr(), names(field(args(d), "objects"), r))
    else {
        return None;
    };
    let of = |x: &Value| arranged.iter().map(|a| a.0).find(|t| excludes(x, *t));
    let hit: Vec<i64> = list.iter().filter_map(of).collect();
    let [t] = hit[..] else {
        return None;
    };
    let rest: Vec<Value> = list.iter().filter(|x| of(x).is_none()).cloned().collect();
    let objects = if rest.is_empty() {
        field(args(d), "objects").clone()
    } else {
        with(d, "args", with(args(d), "excluding", with(all, "args", Value::Arr(rest))))
    };
    Some((with(v, "args", with(a, "objects", objects)), t))
}

/// Whether `v` holds what the operation of result `t` moved, as it was before.
fn excludes(v: &Value, t: i64) -> bool {
    let before = kind(v) == Some("Transition") && crate::lower::before(args(v)) == Some(true);
    (before && field(args(v), "result").int() == Some(t))
        || match v {
            Value::Obj(m) => m.iter().any(|(_, x)| excludes(x, t)),
            Value::Arr(xs) => xs.iter().any(|x| excludes(x, t)),
            _ => false,
        }
}

/// The copy of `v` with each outermost node that `new` answers for changed; `None` for no change.
fn swap(v: &Value, new: &dyn Fn(&Value) -> Option<Value>) -> Option<Value> {
    let n = new(v);
    if n.is_some() {
        crate::fields::read(v);
        return n;
    }
    swap_in(v, new)
}

/// [`swap`] in what `v` holds. A member that is replaced was read, on a copy by its name.
fn swap_in(v: &Value, new: &dyn Fn(&Value) -> Option<Value>) -> Option<Value> {
    let member = |k: &str, x: &Value| {
        let n = new(x);
        if n.is_some() {
            crate::fields::on_get(k, x);
            return n;
        }
        swap_in(x, new)
    };
    match v {
        Value::Obj(m) => {
            let mut out: Option<Vec<(String, Value)>> = None;
            for (i, (k, x)) in m.iter().enumerate() {
                if let Some(n) = member(k, x) {
                    out.get_or_insert_with(|| m.clone())[i].1 = n;
                }
            }
            out.map(Value::Obj)
        }
        Value::Arr(xs) => {
            let mut out: Option<Vec<Value>> = None;
            for (i, x) in xs.iter().enumerate() {
                if let Some(n) = swap(x, new) {
                    out.get_or_insert_with(|| xs.clone())[i] = n;
                }
            }
            out.map(Value::Arr)
        }
        _ => None,
    }
}

/// The members of a branching instruction that hold instructions.
const LISTS: [&str; 3] = ["then", "otherwise", "body"];

/// The instruction lists right under `v`, an `If` or an `Optional`.
fn branches(v: &Value) -> impl Iterator<Item = &[Value]> {
    let on = matches!(kind(v), Some("If" | "Optional"));
    LISTS
        .iter()
        .filter(move |_| on)
        .filter_map(|k| field(field(args(v), k), "instructions").arr())
}

/// Whether `v` (an `If`, `Optional`, or `ChooseOne`) holds a source in one of its lists.
fn has_branch_source(v: &Value) -> bool {
    if kind(v) == Some("ChooseOne") {
        return field(args(v), "options")
            .arr()
            .is_some_and(|opts| {
                opts.iter().any(|opt| {
                    field(opt, "instructions")
                        .arr()
                        .is_some_and(|l| (0..l.len()).any(|i| source(l, i).is_some()))
                })
            });
    }
    branches(v).any(|l| (0..l.len()).any(|i| source(l, i).is_some()))
}

/// The branching instruction `v`, effect `at`, with the one source in its lists taken; `None`
/// when it holds two, or when a count of the set comes after an instruction that can move
/// cards: only a body's own list keeps a count from before the move (CR 608.2i).
fn branch(v: &Value, at: i64) -> Option<Value> {
    if kind(v) == Some("ChooseOne") {
        let opts = field(args(v), "options").arr()?;
        let mut new_opts = Vec::with_capacity(opts.len());
        let mut any = false;
        for opt in opts {
            let list = field(opt, "instructions").arr()?;
            if let Some(j) = (0..list.len()).find(|&j| source(list, j).is_some()) {
                let r = source(list, j)?.result;
                if late(&list[j + 1..], r) || (j + 1..list.len()).any(|i| source(list, i).is_some())
                {
                    return None;
                }
                let mut new = list.to_vec();
                take(&mut new, j, at)?;
                new_opts.push(with(opt, "instructions", Value::Arr(new)));
                any = true;
            } else {
                new_opts.push(opt.clone());
            }
        }
        return any.then(|| with(v, "args", with(args(v), "options", Value::Arr(new_opts))));
    }
    let mut out = v.clone();
    let mut taken = false;
    for k in LISTS {
        let part = field(args(v), k);
        let Some(list) = part.get("instructions").and_then(Value::arr) else {
            continue;
        };
        let Some(j) = (0..list.len()).find(|&j| source(list, j).is_some()) else {
            continue;
        };
        let r = source(list, j)?.result;
        let late = late(&list[j + 1..], r);
        if taken || late || (j + 1..list.len()).any(|i| source(list, i).is_some()) {
            return None;
        }
        let mut new = list.to_vec();
        take(&mut new, j, at)?;
        let part = with(part, "instructions", Value::Arr(new));
        out = with(&out, "args", with(args(&out), k, part));
        taken = true;
    }
    taken.then_some(out)
}

/// Whether an instruction of `list`, or of a branch in it, other than the first counts the
/// result `r`.
fn late(list: &[Value], r: i64) -> bool {
    let Some((first, more)) = list.split_first() else {
        return false;
    };
    more.iter().any(|x| counts(x, r)) || branches(first).any(|l| late(l, r))
}

/// Whether `v` holds a number that reads the result `r`.
fn counts(v: &Value, r: i64) -> bool {
    match v {
        Value::Obj(m) => {
            let number = matches!(kind(v), Some("CountObjects" | "ObjectProperty" | "Aggregate"));
            (number && reads(v, r)) || m.iter().any(|(_, x)| counts(x, r))
        }
        Value::Arr(xs) => xs.iter().any(|x| counts(x, r)),
        _ => false,
    }
}

/// The source whose readers are being marked, effect `at`.
struct Ctx<'a> {
    at: i64,
    src: &'a Source,
}

/// The tests of `v`, a set expression over the source's cards (module docs); `None` for any
/// other. `held` when the cards must still be in the library to be in the set.
fn tests(v: &Value, c: &Ctx<'_>, held: bool) -> Option<Vec<Value>> {
    if names(v, c.src.result) || is_earlier_revealed_set(v) {
        if is_earlier_revealed_set(v) {
            consume(v, "CR 608.2c: the cards revealed this way");
        }
        return Some(Vec::new());
    }
    let a = args(v);
    let inner = field(a, "objects");
    match kind(v)? {
        "Matching" => {
            let f = field(a, "filter");
            let mut all = tests(inner, c, held)?;
            // CR 108.3: the cards of the one player who revealed are theirs.
            let theirs = kind(f) == Some("OwnedBy")
                && c.src.player.as_ref().is_some_and(|p| one(args(f)).as_ref() == Some(p));
            if theirs {
                consume(f, "CR 108.3: the cards revealed are the revealing player's own");
            } else {
                all.push(f.clone());
            }
            Some(all)
        }
        "InZone" if field(a, "zone").str() == Some("Library") => {
            let mut all = tests(inner, c, true)?;
            all.push(node(IN_LIBRARY, Value::Null));
            Some(all)
        }
        "Difference" => {
            let x = field(a, "excluding");
            let mut all = tests(inner, c, held)?;
            if held && moved(x) {
                consume(x, "CR 400.7: a card that moved is not in the library set any more");
            } else {
                // Only what passes one test, of all the cards revealed.
                let (Some("Matching"), true) = (kind(x), names(field(args(x), "objects"), c.src.result)) else {
                    return None;
                };
                all.push(node("Not", field(args(x), "filter").clone()));
            }
            Some(all)
        }
        _ => None,
    }
}

/// Whether `v` is a set without what a choice took of it, the cards still there: `pick_set` reads
/// the choice, this lane the set inside.
fn but_picks(v: &Value) -> bool {
    let a = args(v);
    let picks = |x: &Value| kind(x) == Some("Selected");
    match kind(v) {
        Some("Matching") => but_picks(field(a, "objects")),
        Some("Difference") => {
            let x = field(a, "excluding");
            picks(x) || kind(x) == Some("Union") && args(x).arr().is_some_and(|l| l.iter().all(picks))
        }
        _ => false,
    }
}

/// Whether `v` is what earlier moves took, each as it was before the move.
fn moved(v: &Value) -> bool {
    match kind(v) {
        Some("Transition") => field(args(v), "phase").str() == Some("Before"),
        Some("Union") => args(v).arr().is_some_and(|xs| !xs.is_empty() && xs.iter().all(moved)),
        _ => false,
    }
}

/// The marked set of `v`'s `tests`.
fn marked(c: &Ctx<'_>, tests: Vec<Value>) -> Value {
    obj(&[
        ("kind", Value::Str("Observed".into())),
        ("args", Value::Int(c.src.result)),
        (AT, Value::Int(c.at)),
        (TESTS, Value::Arr(tests)),
    ])
}

/// `ReorderLibrary` of the source's cards, or of a choice's, to an end of their library: to the
/// bottom in a random order, or to either in the order its controller chooses (CR 401.4).
fn arranged(v: &Value, c: &Ctx<'_>) -> Option<Value> {
    if kind(v) != Some("ReorderLibrary") {
        return None;
    }
    let a = args(v);
    if c.src.player.as_ref() != Some(field(a, "library_owner")) {
        return None;
    }
    let you = kind(field(a, "chooser")) == Some("AbilityController");
    let op = match (field(a, "end").str(), field(a, "order").str()) {
        // Nobody orders them: whoever puts them there does the same.
        (Some("Bottom"), Some("Random")) if you || field(a, "chooser") == field(a, "library_owner") => BOTTOM,
        (Some("Top"), Some("Chosen")) if you => TOP_CHOSEN,
        (Some("Bottom"), Some("Chosen")) if you => BOTTOM_CHOSEN,
        _ => return None,
    };
    let set = field(a, "objects");
    if matches!(kind(set), Some("Selected" | "Unselected")) {
        return Some(node(op, obj(&[("objects", set.clone())])));
    }
    // CR 608.2c: "the rest", put away before the cards chosen among them are.
    let of = field(args(set), "objects");
    if kind(set) == Some("Difference") && but_picks(set) && kind(of) == Some("InZone") {
        let left = with(args(set), "objects", marked(c, tests(of, c, false)?));
        return Some(node(op, obj(&[("objects", with(set, "args", left))])));
    }
    // Only cards that are still in the library are put anywhere.
    let inside = match kind(set) {
        Some("Matching") => field(args(set), "objects"),
        _ => set,
    };
    if kind(inside) != Some("InZone") {
        return None;
    }
    let tests = tests(set, c, false)?;
    Some(node(op, obj(&[("objects", marked(c, tests))])))
}

/// Whether `v` is the top card of each library of `players`: of one, or of all of them.
fn top_card(v: &Value, players: &Value) -> bool {
    if kind(v) == Some("LibraryTops") {
        return args(v) == players;
    }
    let t = args(v);
    let n = field(t, "count");
    kind(v) == Some("Take")
        && kind(n) == Some("Constant")
        && args(n).int() == Some(1)
        && field(t, "from").str() == Some("Top")
        && zone_of(field(t, "objects")) == Some((players, "Library"))
}

/// Whether `v` is the top card of the library of the loop's player `binding`.
fn one_of(v: &Value, binding: &Value) -> bool {
    let players = zone_of(field(args(v), "objects")).map(|z| z.0).and_then(one);
    players.is_some_and(|p| {
        kind(&p) == Some("Bound")
            && args(&p) == binding
            && top_card(v, zone_of(field(args(v), "objects")).map_or(&Value::Null, |z| z.0))
    })
}

/// "Put that card (those cards) ...": a move of the top cards again, which are the cards
/// revealed (CR 608.2c), alone or once for each of the players.
fn again(v: &Value, c: &Ctx<'_>) -> Option<Value> {
    let players = c.src.top_of.as_ref()?;
    if kind(v) == Some("Move") && top_card(field(args(v), "objects"), players) {
        consume(field(args(v), "objects"), "CR 608.2c: the card meant is the one revealed");
        return Some(with(v, "args", with(args(v), "objects", marked(c, Vec::new()))));
    }
    let a = args(v);
    let [inst] = field(field(a, "body"), "instructions").arr()? else {
        return None;
    };
    let (_, mv) = operation(inst, "Move")?;
    let each = kind(v) == Some("ForEachPlayer")
        && field(a, "players") == players
        && field(a, "starting_with").is_null()
        && !matches!(a.get("in_chosen_direction"), Some(Value::Bool(true)))
        && field(mv, "destination").get("Battlefield").is_none_or(|b| {
            let who = field(b, "controller");
            who.str() == Some("Owner") || kind(who) == Some("Owner")
        })
        && one_of(field(mv, "objects"), field(a, "binding"));
    each.then(|| {
        consume(v, "CR 608.2c, 608.2f: the cards revealed, one of each player, move at once");
        let moved = node("Move", with(mv, "objects", marked(c, Vec::new())));
        with(inst, "args", with(args(inst), "operation", moved))
    })
}

/// `Effect(CreateContinuousEffect([CopyOf { object: Query(0, Matching(F, Observed(r))) }]))`
/// after a `RevealUntil` of 1 matching card: guarded by `CountObjects(Matching(F, marked)) >= 1`
/// so an empty search does not copy anything (CR 707.2, 701.20a).
fn copy_found(v: &Value, c: &Ctx<'_>) -> Option<Value> {
    if kind(&c.src.operation) != Some(MATCHING) {
        return None;
    }
    let sa = args(&c.src.operation);
    let cnt = field(sa, "count");
    if kind(cnt) != Some("Constant") || args(cnt).int() != Some(1) {
        return None;
    }
    let (_, ce) = operation(v, "CreateContinuousEffect")?;
    let [chg] = field(ce, "changes").arr()? else {
        return None;
    };
    if kind(chg) != Some("CopyOf") {
        return None;
    }
    let q = field(args(chg), "object");
    if kind(q) != Some("Query") || field(args(q), "index").int() != Some(0) {
        return None;
    }
    let mat = field(args(q), "objects");
    if kind(mat) != Some("Matching")
        || !names(field(args(mat), "objects"), c.src.result)
        || field(args(mat), "filter") != field(sa, "filter")
    {
        return None;
    }
    consume(q, "CR 707.2, 701.20a: copies the card that ended the reveal");
    // Wrong lowering (scenario mutant, CR 707.2, 701.20a): copies the source instead of the revealed card.
    let one = if crate::toggle::on("revealed-copy-keeps-self") {
        node("Source", Value::Null)
    } else {
        node(crate::lower::result_set::kept::KEPT_ONE, Value::Int(c.at))
    };
    let chg = with(chg, "args", with(args(chg), "object", one));
    let ce = with(ce, "changes", Value::Arr(vec![chg]));
    let eff = with(
        v,
        "args",
        with(args(v), "operation", node("CreateContinuousEffect", ce)),
    );
    let cond = any_of(marked(c, vec![field(sa, "filter").clone()]));
    Some(node(
        "If",
        obj(&[
            ("condition", cond),
            ("then", obj(&[("instructions", Value::Arr(vec![eff]))])),
            ("otherwise", obj(&[("instructions", Value::Arr(vec![]))])),
        ]),
    ))
}

/// `v` is `Earlier { what: "Revealed", by: null }` (an object set, not a numeric measure).
fn is_earlier_revealed_set(v: &Value) -> bool {
    let a = args(v);
    kind(v) == Some("Earlier")
        && field(a, "what").str() == Some("Revealed")
        && null(a.get("by"))
        && null(a.get("measure"))
}

/// Whether `v` holds `Earlier { what: "Revealed", by: null }` anywhere.
fn has_earlier_revealed(v: &Value) -> bool {
    match v {
        Value::Obj(m) => is_earlier_revealed_set(v) || m.iter().any(|(_, x)| has_earlier_revealed(x)),
        Value::Arr(xs) => xs.iter().any(has_earlier_revealed),
        _ => false,
    }
}

/// `v` is `One(Query(0, Observed(r)))` after a single-card reveal.
fn one_observed(v: &Value, r: i64) -> bool {
    if kind(v) != Some("One") {
        return false;
    }
    let q = args(v);
    kind(q) == Some("Query")
        && field(args(q), "index").int() == Some(0)
        && names(field(args(q), "objects"), r)
}

/// `ObjectProperty(CurrentOrLastKnown, p, Query(0, Observed(r)))`: property `p` of the revealed card.
fn prop_observed(v: &Value, r: i64) -> Option<&Value> {
    if kind(v) != Some("ObjectProperty") {
        return None;
    }
    let a = args(v);
    if field(a, "information").str() != Some("CurrentOrLastKnown") {
        return None;
    }
    let q = field(a, "object");
    (kind(q) == Some("Query")
        && field(args(q), "index").int() == Some(0)
        && names(field(args(q), "objects"), r))
    .then(|| field(a, "property"))
}

/// `Compare(CountObjects(Matching(filter, Observed(r))), GreaterOrEqual, 1)` of a direct reveal
/// of one object, as `ObjectMatches` of that object (CR 608.2c, 701.20a).
fn direct_compare(v: &Value, r: i64, set: &Value) -> Option<Value> {
    if kind(v) != Some("Compare") {
        return None;
    }
    let a = args(v);
    let left = field(a, "left");
    let test = field(a, "test");
    if kind(left) != Some("CountObjects") {
        return None;
    }
    let m = args(left);
    if kind(m) != Some("Matching") || !names(field(args(m), "objects"), r) {
        return None;
    }
    if kind(test) != Some("Compare") {
        return None;
    }
    let cmp = field(args(test), "comparison").str()?;
    let n = field(args(test), "value");
    let one = kind(n) == Some("Constant") && args(n).int() == Some(1);
    if !matches!(cmp, "GreaterOrEqual" | "Equal") || !one {
        return None;
    }
    if kind(set) != Some("One") {
        return None;
    }
    Some(node(
        "ObjectMatches",
        obj(&[
            ("object", args(set).clone()),
            ("filter", field(args(m), "filter").clone()),
        ]),
    ))
}

/// The tests of `v`, `Zone { Hand, players: One(who), filter: F }`, as the cards the reveal
/// showed that are still in that hand and pass F (CR 701.20a, 608.2c).
fn hand_use(v: &Value, who: &Value) -> Option<Vec<Value>> {
    if kind(v) != Some("Zone") {
        return None;
    }
    let a = args(v);
    let scope = field(a, "scope");
    let players = field(scope, "Players");
    let hand = field(a, "kind").str() == Some("Card")
        && field(players, "zone").str() == Some("Hand")
        && kind(field(players, "players")) == Some("One")
        && one(field(players, "players")).as_ref() == Some(who);
    if !hand {
        return None;
    }
    let f = field(a, "filter");
    let mut tests = Vec::new();
    // Wrong lowering (scenario mutant, CR 608.2c): every card of the zone passes.
    if kind(f) != Some("Any") && !crate::toggle::on("shown-hand-filter-ignored") {
        tests.push(f.clone());
    }
    tests.push(node(IN_HAND, Value::Null));
    Some(tests)
}

/// A single node `v` rewritten directly by this lane's leaf forms.
fn mark_leaf(v: &Value, c: &Ctx<'_>) -> Option<Value> {
    if let Some(new) = copy_found(v, c)
        .or_else(|| arranged(v, c))
        .or_else(|| again(v, c))
    {
        return Some(new);
    }
    if is_earlier_revealed_set(v) {
        consume(v, "CR 608.2c: the cards revealed this way");
        return Some(marked(c, Vec::new()));
    }
    if one_observed(v, c.src.result) {
        consume(v, "CR 608.2c: the single card revealed this way");
        return Some(marked(c, Vec::new()));
    }
    if let Some(p) = prop_observed(v, c.src.result) {
        consume(v, "CR 608.2h: property of the revealed card");
        return Some(node(
            "Aggregate",
            obj(&[
                ("aggregation", Value::Str("Sum".into())),
                ("property", p.clone()),
                ("objects", marked(c, Vec::new())),
            ]),
        ));
    }
    if let Some(p) = total_revealed(v, c.src.result) {
        consume(
            field(args(v), "what"),
            "CR 608.2c: the cards of the one reveal before it",
        );
        return Some(node(
            "Aggregate",
            obj(&[
                ("aggregation", Value::Str("Sum".into())),
                ("property", p.clone()),
                ("objects", marked(c, Vec::new())),
            ]),
        ));
    }
    None
}

/// The uses of a hand or a known set a reveal showed (CR 701.20a, 608.2c): a zone of the
/// hand it showed is those shown cards still in that hand; a compare of one revealed object
/// is a test of that object; naming the revealed object alone refuses.
fn mark_special(v: &Value, c: &Ctx<'_>) -> Result<Option<Value>, ()> {
    if let Some(who) = &c.src.hand
        && let Some(tests) = hand_use(v, who)
    {
        consume(v, "CR 608.2c: the hand a reveal showed, chosen from");
        return Ok(Some(marked(c, tests)));
    }
    if let Some(direct) = &c.src.direct {
        if let Some(new) = direct_compare(v, c.src.result, direct) {
            consume(v, "CR 608.2c: the revealed object's filter");
            return Ok(Some(new));
        }
        if matches!(kind(v), Some("Observed" | "Recorded"))
            && args(v).int() == Some(c.src.result)
        {
            return Err(());
        }
    }
    Ok(None)
}

/// `v` with every set expression over the source's cards marked; `Err` when one is named in a
/// way this lane does not read.
fn mark(v: &Value, c: &Ctx<'_>) -> Result<Option<Value>, ()> {
    match v {
        Value::Obj(m) => {
            if let Some(new) = mark_special(v, c)? {
                return Ok(Some(new));
            }
            if let Some(new) = mark_leaf(v, c) {
                return Ok(Some(new));
            }
            if !but_picks(v)
                && matches!(
                    kind(v),
                    Some("Observed" | "Recorded" | "Matching" | "InZone" | "Difference")
                )
                && (reads(v, c.src.result) || has_earlier_revealed(v))
            {
                return tests(v, c, false).map(|t| Some(marked(c, t))).ok_or(());
            }
            let mut out: Option<Vec<(String, Value)>> = None;
            for (i, (_, x)) in m.iter().enumerate() {
                if let Some(new) = mark(x, c)? {
                    out.get_or_insert_with(|| m.clone())[i].1 = new;
                }
            }
            Ok(out.map(Value::Obj))
        }
        Value::Arr(xs) => {
            let mut out: Option<Vec<Value>> = None;
            for (i, x) in xs.iter().enumerate() {
                if let Some(new) = mark(x, c)? {
                    out.get_or_insert_with(|| xs.clone())[i] = new;
                }
            }
            Ok(out.map(Value::Arr))
        }
        _ => Ok(None),
    }
}

/// The lane-private operations.
fn effect(k: &str, a: &Value) -> Answer<Effect> {
    Some(match k {
        MATCHING => matching(a),
        TOPS => tops(a),
        AT_RANDOM => player_ref(field(a, "player")).and_then(|player| {
            let random = !matches!(a.get("random"), Some(Value::Bool(false)));
            number(field(a, "count")).map(|n| {
                library(Library::RevealAtRandom { player, n, random })
            })
        }),
        "DiscardObjects" if a.get("objects").is_some_and(shown) => {
            lower_set(field(a, "objects"))
                .map(|s| Effect::Discard(Box::new(gx_ir::discard::Discard::Objects(s))))
        }
        "Reveal" if whole_hand(field(a, "objects")) => {
            lower_set(field(a, "objects")).map(Effect::Reveal)
        }
        DIRECT => lower_set(field(a, "objects")).map(Effect::Reveal),
        HAND => lower_set(field(a, "objects")).map(Effect::Reveal),
        BOTTOM => in_library(a).map(|s| {
            // Wrong lowering (scenario mutant, CR 401.4): the rest stay on top.
            let on_top = crate::toggle::on("shown-rest-stays-on-top");
            Effect::Move(s, if on_top { Destination::LibraryTop } else { Destination::LibraryBottomRandom })
        }),
        TOP_CHOSEN => in_library(a).map(|s| Effect::Move(s, Destination::LibraryTop)),
        BOTTOM_CHOSEN => in_library(a).map(|s| Effect::Move(s, Destination::LibraryBottom)),
        LOOK => player_ref(field(a, "by")).and_then(|by| {
            player_ref(field(a, "whose")).and_then(|whose| {
                number(field(a, "count")).map(|n| Effect::LookAtTop { by, whose, n })
            })
        }),
        _ => return None,
    })
}

/// The cards the arrangement `a` names, each only while it is in the library (CR 400.7).
fn in_library(a: &Value) -> Result<ObjSet, Refusal> {
    Ok(match lower_set(field(a, "objects"))? {
        ObjSet::Moved(k) => ObjSet::MovedWhere(k, Box::new(Filter::Zone(Zone::Library))),
        s => s,
    })
}

/// An `Effect::Library`.
fn library(x: Library) -> Effect {
    Effect::Library(Box::new(x))
}

/// `Library::RevealMatching`.
fn matching(a: &Value) -> Result<Effect, Refusal> {
    Ok(library(Library::RevealMatching {
        player: player_ref(field(a, "library"))?,
        filter: filter(field(a, "filter"))?,
        count: number(field(a, "count"))?,
    }))
}

/// `Library::RevealTops`.
fn tops(a: &Value) -> Result<Effect, Refusal> {
    Ok(library(Library::RevealTops {
        players: player_set(field(a, "players"))?,
        n: number(field(a, "count"))?,
    }))
}

/// A marked set, or the cards of a zone that pass a filter.
fn set(v: &Value) -> Answer<ObjSet> {
    let inner = field(args(v), "objects");
    if kind(v) == Some("Matching") && kind(inner) == Some("Zone") {
        if !of_what_it_is(field(args(v), "filter")) {
            return None;
        }
        return Some(lower_set(inner).and_then(|s| within(s, field(args(v), "filter"))));
    }
    let at = v.get(AT).and_then(Value::int)?;
    Some(marked_set(at, field(v, TESTS)))
}

/// Whether the filter `f` asks only what an object is now. One about what happened ("creatures
/// that attacked this turn") also means objects that have left the zone since (CR 608.2i), so
/// the zone alone cannot answer it, and it keeps its refusal.
fn of_what_it_is(f: &Value) -> bool {
    match kind(f) {
        Some("AllOf" | "AnyOf") => args(f).arr().is_some_and(|xs| xs.iter().all(of_what_it_is)),
        Some("Not") => of_what_it_is(args(f)),
        Some(k) => matches!(k, "CardType" | "Supertype" | "Subtype" | "Color" | "Colorless" | "Name" | "Chosen"),
        None => false,
    }
}

/// The cards of `s`, a zone, that also pass `f` (CR 608.2c).
fn within(s: ObjSet, f: &Value) -> Result<ObjSet, Refusal> {
    let ObjSet::Zone { zone, players, filter: held } = s else {
        return Err(shape("matching zone"));
    };
    // Wrong compile (scenario mutant, CR 608.2c): every card of the zone passes.
    let f = match crate::toggle::on("shown-hand-filter-ignored") {
        true => Filter::Any,
        false => filter(f)?,
    };
    let filter = match held {
        Filter::Any => f,
        // CR 109.2: "card" says nothing more of an object outside the battlefield.
        Filter::Card if zone != Zone::Battlefield => f,
        held => Filter::AllOf(vec![held, f]),
    };
    Ok(ObjSet::Zone { zone, players, filter })
}

/// The source's cards at effect `at` that pass every one of `tests`.
fn marked_set(at: i64, tests: &Value) -> Result<ObjSet, Refusal> {
    let i = u8::try_from(at).map_err(|_| shape("shown source"))?;
    let mut all = Vec::new();
    for f in tests.arr().unwrap_or(&[]) {
        all.push(if kind(f) == Some(IN_LIBRARY) {
            Filter::Zone(Zone::Library)
        } else if kind(f) == Some(IN_HAND) {
            Filter::Zone(Zone::Hand)
        } else if crate::toggle::on("shown-test-ignored") {
            // Wrong lowering (scenario mutant, CR 608.2c): every card revealed is meant.
            Filter::Any
        } else {
            filter(f)?
        });
    }
    Ok(match all.len() {
        0 => ObjSet::Moved(i),
        1 => ObjSet::MovedWhere(i, Box::new(all.remove(0))),
        _ => ObjSet::MovedWhere(i, Box::new(Filter::AllOf(all))),
    })
}
