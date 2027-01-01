//! `gx-front::lower::library::until`: the chain "reveal cards from the
//! top of a library until one passes, put that card somewhere, deal with the
//! rest" (CR 701.20a, 608.2c, 401.4), read as separate parts: whose library, the
//! filter, where the found card goes and where the others go.
//!
//! | Part | Read as |
//! |---|---|
//! | `RevealUntil { count 1, at_most null, filter F, library P }` with result `r` | the search |
//! | `Move { Matching(F, Observed(r)) -> hand, battlefield }` with result `m` | the found card: to its owner's hand, onto the battlefield under you or under P (whose card it is, CR 400.3) |
//! | `Move { those of r left in the library -> graveyard, exile }`, `ReorderLibrary { the same, Bottom, Random or Chosen, by P }` | the rest |
//! | the next instruction is `Shuffle { P }` | the rest stay where they are ([`Rest::Stay`]); the shuffle is lowered as itself |
//! | `ReorderLibrary { Observed(r) in the library, Bottom, Random or Chosen, by P }` alone | the found card goes with the rest |
//! | the mana value of `Observed(r)` read by a later instruction | [`FOUND_VALUE`], where F is "not a land" and the rest go to a chosen bottom: every other card of `r` is then a land, of mana value 0 (CR 202.3) |
//!
//! | `ExileLibraryUntil { P, stop }` with result `r` | [`Library::ExileUntil`]; the instructions after it read [`KEPT`] sets: `ExileUntilMatches(r)` (alone, as the one object of a `Query`, or in `Matching`) the card that ended it, `Transition { After, r }` every card exiled, the `Difference` of the two the others, each in exile or not (CR 406.1, 608.2c, 400.7) |
//!
//! | `Repeatable`: you may exile the top card of your library, and if you do, again | the same with the stop [`ExileStop::Asked`]; the instructions after it read `Earlier { what: Exiled }`, every card exiled (CR 608.2c, 608.2d) |
//!
//! Any other read of `r` or of `m` in the same list of instructions leaves the
//! chain unread, and the ability keeps its refusal. The chain of your own
//! library with a random bottom is `library/look`'s.
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use super::field;
use super::look::effect_op;
use crate::json::Value;
use crate::lower::filter::{filter, number as amount, player_ref};
use crate::lower::lanes::m1p_reveal::obj;
use crate::lower::lanes::pick_set::{KEPT_SET, any_of, kept_where, node, total};
use crate::lower::{Refusal, args, empty, kind, null, shape};
use gx_ir::arith::Expr;
use gx_ir::effect::{Destination, Effect, KEPT};
use gx_ir::filter::{Filter, ObjSet, PlayerRef, Prop};
use gx_ir::library::{Dest, ExileStop, Library, Rest};
use gx_ir::value::Value as Num;

/// The lane-private operation kind of a chain read here.
pub(crate) const KIND: &str = "RevealUntilParts";
/// The lane-private number: the found card's mana value (CR 608.2h).
const FOUND_VALUE: &str = "RevealUntilFoundManaValue";

/// One chain: the instructions it takes, and its lane-private operation.
pub(crate) struct Chain {
    /// How many instructions it takes.
    pub(crate) used: usize,
    /// The effect that stands for them.
    pub(crate) effect: Value,
    /// The search's result when later instructions may read the found card's
    /// mana value.
    pub(crate) found: Option<i64>,
}

/// Whether `v` is `Observed(r)`.
fn seen(v: &Value, r: i64) -> bool {
    kind(v) == Some("Observed") && args(v).int() == Some(r)
}

/// `v`'s set when `v` is "those of a set still in the library".
fn in_library(v: &Value) -> Option<&Value> {
    (kind(v) == Some("InZone") && field(args(v), "zone").str() == Some("Library"))
        .then(|| field(args(v), "objects"))
}

/// Whether `v` is the cards of `r` that `m` did not move.
fn unmoved(v: &Value, r: i64, m: i64) -> bool {
    let gone = |x: &Value| {
        kind(x) == Some("Transition")
            && field(args(x), "phase").str() == Some("Before")
            && field(args(x), "result").int() == Some(m)
    };
    kind(v) == Some("Difference") && seen(field(args(v), "objects"), r) && {
        let x = field(args(v), "excluding");
        gone(x) || matches!(args(x).arr(), Some([one]) if kind(x) == Some("Union") && gone(one))
    }
}

/// `ReorderLibrary` of a set in `p`'s library to its bottom by `p`: the set and
/// the order.
fn to_bottom<'a>(inst: &'a Value, p: &Value) -> Option<(&'a Value, &'static str)> {
    let (_, "ReorderLibrary", a) = effect_op(inst)? else {
        return None;
    };
    let order = match field(a, "order").str()? {
        "Random" => "Bottom",
        "Chosen" => "BottomChosen",
        _ => return None,
    };
    let at_end = field(a, "end").str() == Some("Bottom");
    let same = field(a, "chooser") == p && field(a, "library_owner") == p;
    (at_end && same).then_some((in_library(field(a, "objects"))?, order))
}

/// Where a `Move` puts the rest: `Graveyard` or `Exile`, with nothing added.
fn others_to(d: &Value) -> Option<&'static str> {
    if let Some(g) = d.get("OwnersGraveyard") {
        return (empty(g.get("counters")) && empty(g.get("states"))).then_some("Graveyard");
    }
    let e = d.get("Exile")?;
    let arrival = field(e, "arrival");
    let plain = null(arrival.get("controller"))
        && empty(arrival.get("counters"))
        && empty(arrival.get("states"));
    (plain && field(e, "visibility").str() == Some("FaceUp")).then_some("Exile")
}

/// Where the cards of `r` that `m` did not move go, from the instruction after
/// the found card's: the place, and whether the instruction is part of the chain.
fn rest(inst: &Value, p: &Value, r: i64, m: i64) -> Option<(&'static str, bool)> {
    if let Some((set, order)) = to_bottom(inst, p) {
        return unmoved(set, r, m).then_some((order, true));
    }
    match effect_op(inst)? {
        (_, "Move", a) => {
            let to = others_to(field(a, "destination"))?;
            let set = in_library(field(a, "objects"))?;
            (empty(a.get("qualifiers")) && unmoved(set, r, m)).then_some((to, true))
        }
        (_, "Shuffle", a) => {
            let who = field(a, "players");
            (kind(who) == Some("One") && args(who) == p && null(a.get("excluding")))
                .then_some(("Stay", false))
        }
        _ => None,
    }
}

/// Where the found card goes: `Hand`, `Battlefield` (under you) or `Theirs`
/// (under `p`); untapped, with nothing added to it.
fn place(d: &Value, p: &Value) -> Option<&'static str> {
    if let Some(h) = d.get("OwnersHand") {
        return (empty(h.get("counters")) && empty(h.get("states"))).then_some("Hand");
    }
    let b = d.get("Battlefield")?;
    let arrival = field(b, "arrival");
    let plain = null(arrival.get("controller"))
        && empty(arrival.get("counters"))
        && empty(arrival.get("states"))
        && matches!(
            arrival.get("tapped"),
            None | Some(Value::Null | Value::Bool(false))
        );
    let who = field(b, "controller").get("Player")?;
    match (plain, kind(who) == Some("AbilityController"), who == p) {
        (true, true, _) => Some("Battlefield"),
        (true, false, true) => Some("Theirs"),
        _ => None,
    }
}

/// Whether `v` reads result `r` or `m`: an `Observed` or `Selected` of one, or a
/// member `result` that names one, other than an instruction's own.
fn reads(v: &Value, ids: &[i64]) -> bool {
    let is = |x: &Value| x.int().is_some_and(|n| ids.contains(&n));
    match v {
        Value::Obj(members) => {
            let set = matches!(kind(v), Some("Observed" | "Selected" | "Recorded"));
            (set && is(args(v)))
                || members.iter().any(|(k, x)| {
                    (k == "result" && v.get("operation").is_none() && is(x)) || reads(x, ids)
                })
        }
        Value::Arr(xs) => xs.iter().any(|x| reads(x, ids)),
        _ => false,
    }
}

/// `v` with each `ObjectProperty { ManaValue of Query(Observed(r)) }` replaced by
/// the lane-private [`FOUND_VALUE`]; `None` when there is none.
pub(crate) fn mana_reads(v: &Value, r: i64) -> Option<Value> {
    match v {
        Value::Obj(members) => {
            if kind(v) == Some("ObjectProperty") {
                let a = args(v);
                let query = field(a, "object");
                let set = field(args(query), "objects");
                if field(a, "property").str() == Some("ManaValue")
                    && field(a, "information").str() == Some("CurrentOrLastKnown")
                    && kind(query) == Some("Query")
                    && field(args(query), "index").int() == Some(0)
                    && seen(set, r)
                {
                    return Some(obj(&[
                        ("kind", Value::Str(FOUND_VALUE.into())),
                        ("args", Value::Null),
                    ]));
                }
            }
            let new: Vec<_> = members.iter().map(|(_, x)| mana_reads(x, r)).collect();
            new.iter().any(Option::is_some).then(|| {
                let all = members.iter().zip(new).map(|((k, x), n)| {
                    // The member leads to a node read in full above: it is read
                    // too (#3536), as the copy no longer holds what it held.
                    if n.is_some() {
                        crate::fields::read(x);
                    }
                    (k.clone(), n.unwrap_or_else(|| x.clone()))
                });
                Value::Obj(all.collect())
            })
        }
        Value::Arr(xs) => {
            let new: Vec<_> = xs.iter().map(|x| mana_reads(x, r)).collect();
            new.iter().any(Option::is_some).then(|| {
                let all = xs.iter().zip(new);
                Value::Arr(all.map(|(x, n)| n.unwrap_or_else(|| x.clone())).collect())
            })
        }
        _ => None,
    }
}

/// Whether `f` is "not a land".
fn nonland(f: &Value) -> bool {
    kind(f) == Some("Not")
        && kind(args(f)) == Some("CardType")
        && args(args(f)).str() == Some("Land")
}

/// The chain at `ins[at]` (module docs).
pub(crate) fn chain(ins: &[Value], at: usize) -> Option<Chain> {
    let (r, "RevealUntil", a) = effect_op(ins.get(at)?)? else {
        return None;
    };
    let r = r?;
    let one = field(a, "count");
    if kind(one) != Some("Constant") || args(one).int() != Some(1) || !null(a.get("at_most")) {
        return None;
    }
    let (flt, p) = (field(a, "filter"), field(a, "library"));
    let next = ins.get(at + 1)?;
    let whole = to_bottom(next, p).filter(|(set, _)| seen(set, r));
    let (to, others, used, moved) = match whole {
        Some((_, order)) => ("LibraryBottom", order, 2, None),
        None => {
            let (m, "Move", mv) = effect_op(next)? else {
                return None;
            };
            let m = m?;
            let set = field(mv, "objects");
            let found = kind(set) == Some("Matching")
                && field(args(set), "filter") == flt
                && seen(field(args(set), "objects"), r);
            if !found || !empty(mv.get("qualifiers")) {
                return None;
            }
            let to = place(field(mv, "destination"), p)?;
            let (others, mine) = rest(ins.get(at + 2)?, p, r, m)?;
            (to, others, 2 + usize::from(mine), Some(m))
        }
    };
    let you = kind(p) == Some("AbilityController");
    if you && others == "Bottom" {
        return None;
    }
    let after = &ins[at + used..];
    let found = (others == "BottomChosen" && nonland(flt)).then_some(r);
    let ids: Vec<i64> = std::iter::once(r).chain(moved).collect();
    let left = |x: &Value| {
        let read = found.and_then(|r| mana_reads(x, r));
        reads(read.as_ref().unwrap_or(x), &ids)
    };
    if after.iter().any(left) {
        return None;
    }
    let op = obj(&[
        ("kind", Value::Str(KIND.into())),
        (
            "args",
            obj(&[
                ("library", p.clone()),
                ("filter", flt.clone()),
                ("to", Value::Str(to.into())),
                ("rest", Value::Str(others.into())),
            ]),
        ),
    ]);
    Some(Chain {
        used,
        effect: obj(&[
            ("kind", Value::Str("Effect".into())),
            ("args", obj(&[("result", Value::Int(r)), ("operation", op)])),
        ]),
        found,
    })
}

/// `ExileLibraryUntil { actor: P, library: P, stop }` with result `r` at `ins[at]`, and every
/// instruction after it, each read of what was exiled marked (module docs).
pub(crate) fn exile(
    ins: &[Value],
    at: usize,
    base: usize,
) -> Option<(usize, Result<Vec<Effect>, Refusal>)> {
    let (one, after) = (ins.get(at)?, &ins[at + 1..]);
    if let Some(you) = while_you_may(one) {
        let read = Reads {
            asked: asked(ins),
            ..Reads::default()
        };
        return Some((
            ins.len() - at,
            kept((you, ExileStop::Asked), Some(0), after, base, read),
        ));
    }
    let (r, "ExileLibraryUntil", a) = effect_op(one)? else {
        return None;
    };
    Some((ins.len() - at, exiled(a, r, after, base)))
}

/// Whether "the cards exiled this way" in `ins` are those of the one exile that its player goes on with as
/// long as they like: nothing else there exiles (CR 608.2c). [`exile`] marks those reads.
pub(in crate::lower) fn asked(ins: &[Value]) -> bool {
    ins.iter().filter(|x| while_you_may(x).is_some()).count() == 1
        && !ins.iter().any(crate::lower::results::exiles)
}

/// Whose library, when `v` is a process that player may do again and again: to exile its top card, face up.
fn while_you_may(v: &Value) -> Option<PlayerRef> {
    let [pay, again] = field(args(v), "instructions")
        .arr()
        .filter(|_| kind(v) == Some("Repeatable"))?
    else {
        return None;
    };
    let (Some(paid), "PayCost", a) = effect_op(pay)? else {
        return None;
    };
    let [part] = field(field(a, "cost"), "parts").arr()? else {
        return None;
    };
    let part = part.get("Move")?;
    let [one] = field(part, "selections").arr()? else {
        return None;
    };
    let is = |v: &Value, n: i64| kind(v) == Some("Constant") && args(v).int() == Some(n);
    let (top, by) = (field(one, "objects"), field(a, "player"));
    let of_node = field(args(top), "objects");
    let of = args(of_node);
    let place = field(field(of, "scope"), "Players");
    let whose = field(place, "players");
    let top_card = kind(top) == Some("Take")
        && is(field(args(top), "count"), 1)
        && field(args(top), "from").str() == Some("Top")
        && kind(of_node) == Some("Zone")
        && matches!(field(of, "kind").str(), Some("Card" | "Any"))
        && kind(field(of, "filter")) == Some("Any")
        && field(place, "zone").str() == Some("Library")
        && kind(whose) == Some("One")
        && args(whose) == by;
    let exile = others_to(field(part, "destination")) == Some("Exile")
        && field(field(part, "destination"), "Exile").obj().is_some();
    let one_card = field(one, "choose")
        .get("Exactly")
        .is_some_and(|n| is(n, 1));
    let asked = matches!(field(a, "optional"), Value::Bool(true));
    // "If you do, repeat this process", and nothing if not.
    let x = args(again);
    let done = field(x, "condition");
    let steps = |k| field(field(x, k), "instructions").arr();
    let repeats = kind(again) == Some("If")
        && kind(done) == Some("PaymentChosen")
        && args(done).int() == Some(paid)
        && empty(steps("otherwise").map(|_| field(field(x, "otherwise"), "instructions")))
        && matches!(steps("then")?, [r] if effect_op(r).is_some_and(|(_, k, _)| k == "RepeatProcess"));
    (top_card && exile && one_card && asked && repeats)
        .then(|| player_ref(by).ok())
        .flatten()
        .filter(|p| *p == PlayerRef::You)
}

fn exiled(a: &Value, r: Option<i64>, after: &[Value], base: usize) -> Result<Vec<Effect>, Refusal> {
    let p = field(a, "library");
    if field(a, "actor") != p {
        return Err(shape("exile until actor"));
    }
    let stop = field(a, "stop");
    let stop = match (stop.get("Matching"), stop.get("CumulativeAtLeast")) {
        (Some(m), _) => {
            let (n, f) = (field(m, "count"), filter(field(m, "filter"))?);
            match args(n).int().filter(|_| kind(n) == Some("Constant")) {
                Some(1) => ExileStop::Found(f),
                Some(_) => return Err(shape("exile until count")),
                None => ExileStop::FoundMany(f, amount(n)?),
            }
        }
        (_, Some(m)) if field(m, "property").str() == Some("ManaValue") => {
            let n = field(m, "threshold");
            let n = args(n).int().filter(|_| kind(n) == Some("Constant"));
            let n = n.and_then(|n| u16::try_from(n).ok());
            ExileStop::ManaValue(n.ok_or_else(|| shape("exile until total"))?)
        }
        _ => return Err(shape("exile until stop")),
    };
    let whose = crate::fields::mark();
    let player = player_ref(p)?;
    // The actor is the same player, so what was read of the one is read of the other (#3536).
    crate::fields::read_rewritten(whose, field(a, "actor"), p);
    let many = matches!(stop, ExileStop::FoundMany(..));
    let read = Reads {
        many,
        ..Reads::default()
    };
    kept((player, stop), r, after, base, read)
}

/// The exile of `player`'s cards until `stop`, and `after`, each read of what was exiled marked.
fn kept(
    (player, stop): (PlayerRef, ExileStop),
    r: Option<i64>,
    after: &[Value],
    base: usize,
    mut seen: Reads,
) -> Result<Vec<Effect>, Refusal> {
    let on = crate::toggle::on;
    // A result nothing reads has an id past the kept sets'.
    let r = r.filter(|r| (0..IDS).contains(r));
    let mut list = Vec::with_capacity(after.len());
    for o in after {
        list.push(r.and_then(|r| seen.mark(o, r)).unwrap_or_else(|| o.clone()));
    }
    if r.is_some_and(|r| list.iter().any(|x| names(x, r))) || (seen.others && seen.all) {
        return Err(shape("exile until read"));
    }
    let id = |n: i64| u8::try_from(i64::from(KEPT) + n).map_err(|_| shape("exile until read"));
    let r = r.unwrap_or(0);
    let mut out = vec![Effect::Library(Box::new(Library::ExileUntil {
        player,
        stop,
        found: seen.found.then(|| id(r)).transpose()?,
        rest: (seen.others || seen.all)
            // The wrong engine of `ExiledUntilUncastStays`: "the exiled cards" without the one
            // that ended it.
            .then(|| id(r + REST).map(|k| (k, seen.all && !on("exiled-until-uncast-stays"))))
            .transpose()?,
    }))];
    let since = crate::fields::mark();
    out.extend(crate::lower::ability::instructions_at(&list, base + 1)?);
    for (o, n) in after.iter().zip(&list) {
        crate::fields::read_rewritten(since, o, n);
    }
    Ok(out)
}

/// The results an exile read later may have, and how far above the found card's id the others' is
/// (`lanes::pick_set`'s own numbers: the two never take one result).
const IDS: i64 = 48;
const REST: i64 = 64;

/// Which sets of an exile later instructions read.
#[derive(Default)]
struct Reads {
    found: bool,
    others: bool,
    all: bool,
    /// "The cards exiled this way" are those of this exile (CR 608.2c).
    asked: bool,
    /// Several cards end it, so nothing after it reads "that card" (CR 608.2c).
    many: bool,
}

impl Reads {
    /// The kept set `v` names.
    fn set(&mut self, v: &Value, r: i64) -> Option<Value> {
        let a = args(v);
        let at = |id: i64| Some(node(KEPT_SET, Value::Int(i64::from(KEPT) + id)));
        match kind(v)? {
            "ExileUntilMatches" if a.int() == Some(r) => {
                self.found = true;
                at(r)
            }
            "Earlier"
                if self.asked
                    && field(a, "what").str() == Some("Exiled")
                    && null(a.get("measure"))
                    && null(a.get("by")) =>
            {
                self.all = true;
                at(r + REST)
            }
            "Transition" if after(v, r) => {
                self.all = true;
                at(r + REST)
            }
            "Difference" if still(field(a, "objects"), r) && is_found(field(a, "excluding"), r) => {
                self.others = true;
                at(r + REST)
            }
            // CR 400.7: a card that left exile is another object, and the kept set holds it no
            // more; nothing but its owner's plays leave exile while the effect resolves.
            "InZone" if field(a, "zone").str() == Some("Exile") => self.set(field(a, "objects"), r),
            "One" if !self.many && is_one(a, r) => {
                self.found = true;
                at(r)
            }
            _ => None,
        }
    }

    /// `v` with every read marked; `None` when it holds none.
    fn mark(&mut self, v: &Value, r: i64) -> Option<Value> {
        let a = args(v);
        let new = match kind(v) {
            Some("Matching") => self
                .set(field(a, "objects"), r)
                .map(|s| kept_where(args(&s).clone(), field(a, "filter"))),
            // CR 608.2c, 608.2h: "if it's a creature card", "that card's mana value".
            Some("ObjectMatches") if !self.many && is_one(field(a, "object"), r) => {
                self.found = true;
                Some(any_of(kept_where(
                    Value::Int(i64::from(KEPT) + r),
                    field(a, "filter"),
                )))
            }
            Some("ObjectProperty") if !self.many && is_one(field(a, "object"), r) => {
                self.found = true;
                total(Value::Int(i64::from(KEPT) + r), a)
            }
            _ => self.set(v, r),
        };
        if new.is_some() {
            crate::fields::read(v);
            return new;
        }
        match v {
            Value::Obj(m) => {
                let new: Vec<_> = m.iter().map(|(_, x)| self.mark(x, r)).collect();
                new.iter().any(Option::is_some).then(|| {
                    let all = m.iter().zip(new);
                    Value::Obj(
                        all.map(|((k, x), n)| (k.clone(), n.unwrap_or_else(|| x.clone())))
                            .collect(),
                    )
                })
            }
            Value::Arr(xs) => {
                let new: Vec<_> = xs.iter().map(|x| self.mark(x, r)).collect();
                new.iter().any(Option::is_some).then(|| {
                    let all = xs.iter().zip(new);
                    Value::Arr(all.map(|(x, n)| n.unwrap_or_else(|| x.clone())).collect())
                })
            }
            _ => None,
        }
    }
}

/// Whether `v` is every card exiled for result `r`.
fn after(v: &Value, r: i64) -> bool {
    kind(v) == Some("Transition")
        && field(args(v), "phase").str() == Some("After")
        && field(args(v), "result").int() == Some(r)
}

/// [`after`], or those of them still in exile: the kept set holds no other (CR 400.7).
fn still(v: &Value, r: i64) -> bool {
    let exile = kind(v) == Some("InZone") && field(args(v), "zone").str() == Some("Exile");
    after(if exile { field(args(v), "objects") } else { v }, r)
}

fn is_found(v: &Value, r: i64) -> bool {
    kind(v) == Some("ExileUntilMatches") && args(v).int() == Some(r)
}

/// Whether `v` is the one card that ended the exile `r`.
fn is_one(v: &Value, r: i64) -> bool {
    let a = args(v);
    kind(v) == Some("Query")
        && matches!(field(a, "index").int(), None | Some(0))
        && is_found(field(a, "objects"), r)
}

/// Whether `v` still names result `r` in a way [`Reads`] did not take.
fn names(v: &Value, r: i64) -> bool {
    let a = args(v);
    let own = match kind(v) {
        Some("ExileUntilMatches" | "Observed" | "Selected" | "Recorded") => a.int() == Some(r),
        Some("Transition" | "TransitionWhere" | "Result") => field(a, "result").int() == Some(r),
        _ => false,
    };
    own || match v {
        Value::Obj(m) => m.iter().any(|(_, x)| names(x, r)),
        Value::Arr(xs) => xs.iter().any(|x| names(x, r)),
        _ => false,
    }
}

/// Lowers the lane-private operation.
pub(crate) fn lower(a: &Value) -> Result<Effect, Refusal> {
    let on = crate::toggle::on;
    // Wrong lowerings (scenario mutants `reveal_until`): the found card under
    // the other player, the rest left on top, no order asked, no filter, your
    // own library.
    let swapped = on("reveal-until-under-the-other-player");
    let to = match field(a, "to").str() {
        Some("Hand") => Dest::Zone(Destination::Hand),
        Some("Battlefield") if !swapped => Dest::Battlefield,
        Some("Theirs") if swapped => Dest::Battlefield,
        Some("Battlefield" | "Theirs") => Dest::BattlefieldUnderOwner,
        Some("LibraryBottom") => Dest::Zone(Destination::LibraryBottom),
        _ => return Err(shape("reveal until place")),
    };
    let rest = match field(a, "rest").str() {
        Some(_) if on("reveal-until-rest-stays-on-top") => Rest::Stay,
        Some("BottomChosen") if on("reveal-until-rest-in-a-random-order") => Rest::Bottom,
        Some("Graveyard") => Rest::Graveyard,
        Some("Bottom") => Rest::Bottom,
        Some("BottomChosen") => Rest::BottomChosen,
        Some("Stay") => Rest::Stay,
        Some("Exile") => Rest::Exile,
        _ => return Err(shape("reveal until rest")),
    };
    Ok(Effect::Library(Box::new(Library::RevealUntilRest {
        player: match player_ref(field(a, "library"))? {
            _ if on("reveal-until-reads-your-library") => PlayerRef::You,
            p => p,
        },
        filter: match filter(field(a, "filter"))? {
            _ if on("reveal-until-takes-the-top-card") => Filter::Any,
            f => f,
        },
        to,
        rest,
        cast_free: None,
        into: 0,
    })))
}

/// Lowers the lane-private number (CR 202.3, 608.2h).
pub(crate) fn number(v: &Value) -> Option<Result<Num, Refusal>> {
    (kind(v) == Some(FOUND_VALUE)).then(|| {
        // Wrong lowering (scenario mutant): the card is no longer known.
        if crate::toggle::on("reveal-until-found-value-lost") {
            return Ok(Num::Fixed(0));
        }
        let sum = Expr::Sum(Prop::ManaValue, ObjSet::Found(0));
        Ok(Num::Expr(Box::new(sum)))
    })
}
