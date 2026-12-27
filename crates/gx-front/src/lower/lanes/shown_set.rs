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
//!
//! A `Move` of the top card again (a `Take`, a `LibraryTops`, or one for each of the same
//! players) is a move of the cards revealed: "that card", "those cards" (CR 608.2c).
//! `Matching { F, Zone }`, the cards of a revealed hand of one kind, is the zone with `F`, where
//! `F` asks what a card is, never what happened to it ([`of_what_it_is`]).
//!
//! `ReorderLibrary { S in the library, Bottom, Random, by its owner }` is
//! `Move(S, LibraryBottomRandom)` (CR 401.4). A set named in any other way, an order that is
//! chosen, and a second source inside one branch keep the refusals of their kinds ([`exempt`]).
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use super::m1_thisway::{Swap, body_map_with, with};
use super::m1p_reveal::obj;
use super::{Answer, Hooks};
use crate::fields::consume;
use crate::json::Value;
use crate::lower::results;
use crate::lower::filter::{filter, number, player_ref, player_set, set as lower_set};
use crate::lower::library::look;
use crate::lower::{Refusal, args, kind, null, shape};
use gx_ir::ability::Ability;
use gx_ir::effect::{Destination, Effect};
use gx_ir::filter::{Filter, ObjSet, Zone};
use gx_ir::library::Library;

/// The parser kinds this lane lowers: none globally ([`exempt`] decides per ability).
pub const KINDS: &[&str] = &[];

/// This lane's hooks.
pub const HOOKS: Hooks = Hooks {
    ability: Some(ability),
    effect: Some(effect),
    set: Some(set),
    exempt: Some(exempt),
    ..Hooks::NONE
};

/// The member a marked set carries: its source's effect index.
const AT: &str = "shown";
/// The member that holds a marked set's tests, all of which a card must pass.
const TESTS: &str = "tests";
/// The private test "still in the library".
const IN_LIBRARY: &str = "ShownInLibrary";
/// The lane-private operations: the sources, and the rest to the bottom.
const MATCHING: &str = "ShownMatching";
const TOPS: &str = "ShownTops";
const AT_RANDOM: &str = "ShownAtRandom";
const BOTTOM: &str = "ShownBottom";
const TOP_CHOSEN: &str = "ShownTopChosen";

/// The parser kinds an ability this lane lowers whole may hold.
const OURS: &[(&str, &str)] = &[
    ("Operation::RevealUntil", "RevealUntil"),
    ("Operation::Reveal", "Reveal"),
    ("Operation::RevealFromHand", "RevealFromHand"),
    ("Operation::ReorderLibrary", "ReorderLibrary"),
    ("ObjectSet::LibraryTops", "LibraryTops"),
    ("ObjectSet::Observed", "Observed"),
    ("ObjectSet::Difference", "Difference"),
    ("ObjectSet::InZone", "InZone"),
    ("ObjectSet::Take", "Take"),
    ("CardOrder::Random", "ReorderLibrary"),
    ("CardOrder::Chosen", "ReorderLibrary"),
    ("SequenceEnd::Bottom", "ReorderLibrary"),
    ("SequenceEnd::Top", "ReorderLibrary"),
];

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
        Ok(Some(c)) => Some(super::m1_thisway::lowered_copy(a, &c)),
        Ok(None) => None,
        Err(e) => Some(Err(e)),
    }
}

/// The marked copy of ability `a`; `None` when it has no source this lane takes.
fn copy(a: &Value) -> Swap<Value> {
    if kind(a) == Some("Scoped") {
        let x = args(a);
        return Ok(copy(field(x, "ability"))?.map(|v| with(a, "args", with(x, "ability", v))));
    }
    body_map_with(a, &rewrite)
}

/// Whether ability `a` is one this lane lowers whole: nothing of kind `k` is left in the copy.
fn exempt(a: &Value, k: &str) -> bool {
    let Some((_, name)) = OURS.iter().find(|(gate, _)| *gate == k) else {
        return false;
    };
    match copy(a) {
        Ok(Some(c)) => !holds(&c, name),
        // A whole hand is revealed wherever the instruction stands.
        Ok(None) => *name == "Reveal" && !holds(a, name),
        Err(_) => false,
    }
}

/// Whether `v` is every card of one player's hand.
pub(super) fn whole_hand(v: &Value) -> bool {
    zone_of(v).is_some_and(|(players, zone)| zone == "Hand" && one(players).is_some())
}

/// Whether `v` holds an unmarked node of kind `k`, other than a reveal of a whole hand.
fn holds(v: &Value, k: &str) -> bool {
    match v {
        Value::Obj(m) => {
            let hand = k == "Reveal" && whole_hand(field(args(v), "objects"));
            (kind(v) == Some(k) && v.get(AT).is_none() && !hand) || m.iter().any(|(_, x)| holds(x, k))
        }
        Value::Arr(xs) => xs.iter().any(|x| holds(x, k)),
        _ => false,
    }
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

/// Whether `v` names the result `r` anywhere.
fn reads(v: &Value, r: i64) -> bool {
    match v {
        Value::Obj(m) => names(v, r) || m.iter().any(|(_, x)| reads(x, r)),
        Value::Arr(xs) => xs.iter().any(|x| reads(x, r)),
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
}

/// The one player of `v`, a player set.
fn one(v: &Value) -> Option<Value> {
    (kind(v) == Some("One")).then(|| args(v).clone())
}

/// The players and zone of `v`, every card of a zone of some players.
fn zone_of(v: &Value) -> Option<(&Value, &str)> {
    let scope = field(field(args(v), "scope"), "Players");
    let any = kind(field(args(v), "filter")) == Some("Any");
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
        return Some(Source { result, operation: node(MATCHING, members), player: Some(library), top_of: None });
    }
    if let Some((result, a)) = operation(v, "RevealFromHand") {
        let count = field(a, "count");
        let one_card = kind(count) == Some("Constant") && args(count).int() == Some(1);
        let random = matches!(a.get("at_random"), Some(Value::Bool(true)));
        let player = one(field(a, "actor"))?;
        if !one_card || !random || kind(field(a, "cards")) != Some("Any") {
            return None;
        }
        let members = obj(&[("player", player.clone())]);
        return Some(Source { result, operation: node(AT_RANDOM, members), player: Some(player), top_of: None });
    }
    let (result, a) = operation(v, "Reveal")?;
    let set = field(a, "objects");
    let tops = |players: &Value, n: Value| Source {
        result,
        top_of: (kind(&n) == Some("Constant") && args(&n).int() == Some(1)).then(|| players.clone()),
        operation: node(TOPS, obj(&[("players", players.clone()), ("count", n)])),
        player: one(players),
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
        _ => None,
    }
}

/// The body's instructions with each source renamed and its readers marked; `lead` effects
/// come before the body's own.
fn rewrite(ins: &[Value], lead: usize) -> Swap<Vec<Value>> {
    let mut out = ins.to_vec();
    let mut changed = false;
    for j in 0..ins.len() {
        let inner = source(&out, j).is_none();
        if inner && !branches(&out[j]).any(|l| (0..l.len()).any(|i| source(l, i).is_some())) {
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
        let done = if inner {
            // CR 608.2c: what a branch does has the index of the branch.
            let Some(new) = branch(&out[j], at) else {
                return Ok(None);
            };
            out[j] = new;
            true
        } else {
            take(&mut out, j, at).is_some()
        };
        if !done {
            return Ok(None);
        }
        changed = true;
    }
    Ok(changed.then_some(out))
}

/// The marked copy of the instructions `ins` a body starts with, when they hold a source and
/// every reader of it is one this lane takes.
pub(in crate::lower) fn marked_copy(ins: &[Value]) -> Option<Vec<Value>> {
    rewrite(ins, 0).ok().flatten()
}

/// Renames the source `list[j]`, effect `at`, and marks its readers after it; `None` when one
/// is named in a way this lane does not read.
fn take(list: &mut [Value], j: usize, at: i64) -> Option<()> {
    let src = source(list, j)?;
    let ctx = Ctx { at, src: &src };
    for x in &mut list[j + 1..] {
        if let Some(new) = mark(x, &ctx).ok()? {
            *x = new;
        }
    }
    let a = args(&list[j]).clone();
    list[j] = with(&list[j], "args", with(&a, "operation", src.operation));
    Some(())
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

/// The branching instruction `v`, effect `at`, with the one source in its lists taken; `None`
/// when it holds two, or when a count of the set comes after an instruction that can move
/// cards: only a body's own list keeps a count from before the move (CR 608.2i).
fn branch(v: &Value, at: i64) -> Option<Value> {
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
    if names(v, c.src.result) {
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

/// `ReorderLibrary` of the source's cards to the bottom of the library in a random order, by
/// the library's owner, or to the top in the controller's chosen order (CR 401.4).
fn to_bottom(v: &Value, c: &Ctx<'_>) -> Option<Value> {
    if kind(v) != Some("ReorderLibrary") {
        return None;
    }
    let a = args(v);
    let end = field(a, "end").str();
    let order = field(a, "order").str();
    let owner_ok = c.src.player.as_ref() == Some(field(a, "library_owner"));
    let op = match (end, order) {
        (Some("Bottom"), Some("Random"))
            if owner_ok && field(a, "chooser") == field(a, "library_owner") =>
        {
            BOTTOM
        }
        (Some("Top"), Some("Chosen"))
            if owner_ok && kind(field(a, "chooser")) == Some("AbilityController") =>
        {
            TOP_CHOSEN
        }
        _ => return None,
    };
    let set = field(a, "objects");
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

/// `v` with every set expression over the source's cards marked; `Err` when one is named in a
/// way this lane does not read.
fn mark(v: &Value, c: &Ctx<'_>) -> Result<Option<Value>, ()> {
    match v {
        Value::Obj(m) => {
            if let Some(new) = to_bottom(v, c).or_else(|| again(v, c)) {
                return Ok(Some(new));
            }
            if matches!(kind(v), Some("Observed" | "Recorded" | "Matching" | "InZone" | "Difference"))
                && reads(v, c.src.result)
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
        AT_RANDOM => player_ref(field(a, "player")).map(|player| library(Library::RevealAtRandom { player })),
        "Reveal" if whole_hand(field(a, "objects")) => {
            lower_set(field(a, "objects")).map(Effect::Reveal)
        }
        BOTTOM => lower_set(field(a, "objects")).map(|s| {
            // Wrong lowering (scenario mutant, CR 401.4): the rest stay on top.
            let on_top = crate::toggle::on("shown-rest-stays-on-top");
            Effect::Move(s, if on_top { Destination::LibraryTop } else { Destination::LibraryBottomRandom })
        }),
        TOP_CHOSEN => {
            lower_set(field(a, "objects")).map(|s| Effect::Move(s, Destination::LibraryTop))
        }
        _ => return None,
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
