//! `gx-front::lower::library::look_read`: one reader of "look at (or reveal) the
//! top N cards of your library, take some, put the rest somewhere" (CR 701.20a,
//! 701.20e, 608.2d, 401.4), part by part, each refused by its name
//! (`shape:look <part>`): `who` (you, from your library), `count` (a constant, X, or a number
//! the game gives: a mana value, a power, a count of objects), `take` (`UpTo k`, `AnyNumber`, or `AsManyAsCan k` / `Exactly k`, a
//! mandatory take), `constraint` (none, or `CanMoveTo` the take's own place),
//! `to` (your hand, the battlefield under your control, tapped or not, the graveyard, exile face
//! up, or for one card back on top) and `rest` (the graveyard, exile face up, your hand,
//! the bottom at random, the top or bottom in the looker's order, or in place for your shuffle). A look at another player's library
//! (`library`) takes to that player's graveyard, to exile or back on top only.
//!
//! The take is one `ChooseObjects` over the looked-at cards (alone, or inside
//! one `Optional`: then at most `k`, one pick list that may end at once), an
//! optional `Reveal` of the selected (the card says so) and the `Move`. A chain
//! starts only when the instruction after the look reads the looked-at cards;
//! a chain of `look::match_look_take` is left to it, op for op. The result is
//! the lane's `GxLookArrange` arguments (`lanes::m1p_look`) or the part refused.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::look::{
    const_i64, effect_op, is_look_take, is_moved_ref, is_you, move_dest, selected_id,
};
use super::{field, plain};
use crate::json::Value;
use crate::lower::lanes::entered_ref::TAKEN;
use crate::lower::lanes::m1_thisway::{EFFECT, Swap, with};
use crate::lower::lanes::m1p_look::top_take_of;
use crate::lower::results;
use crate::lower::{args, empty, kind, shape};
use gx_ir::effect::Destination;
use gx_ir::library::Dest;

/// A chain's instruction count and the lane's arguments, or the part refused.
pub(crate) type Read = (usize, Result<Vec<(&'static str, Value)>, &'static str>);

/// Whether `v` holds `Observed(id)` anywhere.
fn mentions(v: &Value, id: i64) -> bool {
    match v {
        Value::Obj(m) => {
            (kind(v) == Some("Observed") && args(v).int() == Some(id))
                || m.iter().any(|(_, x)| mentions(x, id))
        }
        Value::Arr(xs) => xs.iter().any(|x| mentions(x, id)),
        _ => false,
    }
}

/// The looked-at cards of `r0` less the card moved by result `moved` (or picked by `pick_res`).
fn rest_of(v: &Value, r0: i64, moved: i64, pick_res: Option<i64>) -> bool {
    let lib = field(args(v), "objects");
    kind(v) == Some("InZone")
        && field(args(v), "zone").str() == Some("Library")
        && kind(lib) == Some("Difference")
        && kind(field(args(lib), "objects")) == Some("Observed")
        && args(field(args(lib), "objects")).int() == Some(r0)
        && is_moved_ref(field(args(lib), "excluding"), moved, pick_res)
}

/// Whether `i` is your shuffle of your library (CR 701.24a).
fn shuffles(i: &Value) -> bool {
    matches!(effect_op(i), Some((_, "Shuffle", a))
        if kind(field(a, "players")) == Some("One") && is_you(args(field(a, "players"))))
}

/// Whether `d` is exile, face up, with nothing added (CR 406.3).
fn exiled(d: &Value) -> bool {
    exiled_as(d, "FaceUp")
}

/// Whether `d` is exile, `FaceUp` or `FaceDown` as `side` says, with nothing added (CR 406.3).
pub(in crate::lower) fn exiled_as(d: &Value, side: &str) -> bool {
    d.get("Exile").is_some_and(|e| {
        let arrival = field(e, "arrival");
        plain(e)
            && empty(arrival.get("states"))
            && empty(arrival.get("counters"))
            && field(e, "visibility").str() == Some(side)
    })
}

/// Where the rest goes: the graveyard, exile, the bottom at random, or the top
/// or bottom of `owner`'s library in the looker's order.
fn rest_to(
    i: &Value,
    r0: i64,
    moved: i64,
    pick_res: Option<i64>,
    owner: &Value,
) -> Option<&'static str> {
    match effect_op(i)? {
        (_, "Move", m)
            if empty(m.get("qualifiers"))
                && rest_of(field(m, "objects"), r0, moved, pick_res)
                && exiled(field(m, "destination")) =>
        {
            Some("Exile")
        }
        (_, "Move", m)
            if empty(m.get("qualifiers"))
                && rest_of(field(m, "objects"), r0, moved, pick_res)
                && field(m, "destination").get("OwnersHand").is_some_and(plain) =>
        {
            Some("Hand")
        }
        (_, "Move", m)
            if empty(m.get("qualifiers"))
                && rest_of(field(m, "objects"), r0, moved, pick_res)
                && field(m, "destination")
                    .get("OwnersGraveyard")
                    .is_some_and(plain) =>
        {
            Some("Graveyard")
        }
        (_, "ReorderLibrary", a)
            if is_you(field(a, "chooser"))
                && field(a, "library_owner") == owner
                && rest_of(field(a, "objects"), r0, moved, pick_res) =>
        {
            match (field(a, "order").str()?, field(a, "end").str()?) {
                ("Chosen", "Top") => Some("Top"),
                ("Chosen", "Bottom") => Some("BottomChosen"),
                ("Random", "Bottom") => Some("Bottom"),
                _ => None,
            }
        }
        _ => None,
    }
}

/// Whether the take has counters on its card, or exiles every card face down, so that nothing is left.
fn stay(take: &Take<'_>) -> bool {
    let all = take.to.0 == "ExileFaceDown" && take.pick.is_none() && take.take_n == Some(EVERY);
    all || take.counters.is_some()
}

/// Whether the take is of one card of any kind, for the hand, that nobody may decline, and not of
/// the library of an `other` player.
fn one_to_hand(take: &Take<'_>, other: bool) -> bool {
    !other && take.mandatory && take.take_n == Some(1) && take.pick.is_none() && take.to.0 == "Hand"
}

/// The rest [`then_bottom`] reads, as `lanes::m1p_look` lowers it.
pub(in crate::lower) const BOTTOM_THEN_EXILE: &str = "BottomThenExile";

/// "Put one of them on the bottom of your library, and exile one of them" after the first take, whose
/// `Move` has result `moved` (CR 608.2c, 608.2d): the choice, the put and the exile of the others,
/// at the start of `ins`.
fn then_bottom(ins: Option<&[Value]>, r0: i64, moved: i64, owner: &Value) -> bool {
    let Some([pick, put, exile, ..]) = ins else {
        return false;
    };
    let (Some((Some(r), "ChooseObjects", a)), Some((Some(m), "ReorderLibrary", b))) =
        (effect_op(pick), effect_op(put))
    else {
        return false;
    };
    let Some((_, "Move", e)) = effect_op(exile) else {
        return false;
    };
    let others = in_library(field(e, "objects")).filter(|d| kind(d) == Some("Difference"));
    let without = |d: &Value| {
        let gone = |x: &Value| {
            (kind(x) == Some("Transition") && field(args(x), "phase").str() == Some("Before"))
                .then(|| field(args(x), "result").int())?
        };
        let x = field(args(d), "excluding");
        let of = field(args(d), "objects");
        kind(x) == Some("Union")
            && args(x)
                .arr()
                .is_some_and(|xs| xs.iter().map(gone).eq([Some(moved), Some(m)]))
            && kind(of) == Some("Observed")
            && args(of).int() == Some(r0)
    };
    is_you(field(a, "player"))
        && empty(a.get("constraints"))
        && matches!(how_many(field(a, "count")), Some((_, Some(1), true)))
        && rest_of(field(a, "objects"), r0, moved, None)
        && is_you(field(b, "chooser"))
        && field(b, "library_owner") == owner
        && field(b, "end").str() == Some("Bottom")
        && field(b, "order").str() == Some("Chosen")
        && in_library(field(b, "objects")).and_then(selected_id) == Some(r)
        && empty(e.get("qualifiers"))
        && exiled(field(e, "destination"))
        && others.is_some_and(without)
}

/// The take's arguments: how many (`UpTo k` is an `Int`, else "Any" or
/// "Exactly" and `take_n`), the filter, whether it is shown, the place, the
/// `Move`'s result and the instructions the take used.
type Take0 = (&'static str, bool);

struct Take<'a> {
    count: Value,
    take_n: Option<i64>,
    pick: Option<&'a Value>,
    pick_res: Option<i64>,
    show: bool,
    to: (&'static str, bool),
    moved: i64,
    used: usize,
    mandatory: bool,
    /// The counter kind and count the card enters with (CR 122.6).
    counters: Option<(&'a Value, &'a Value)>,
}

impl Take<'_> {
    /// The take when its player may leave it out: a pick of one card for the battlefield is then one of one or
    /// none (CR 608.2d). `None` for any other that takes as many as it can.
    fn chosen_or_not(self) -> Option<Self> {
        if !self.mandatory {
            return Some(self);
        }
        let one = self.take_n == Some(1) && self.to.0 == "Battlefield";
        one.then_some(Self {
            count: Value::Int(1),
            take_n: None,
            mandatory: false,
            ..self
        })
    }
}

/// More cards than any look takes (the compile's most, 255): a mandatory take
/// of this many is of every card that passes, which the compile moves with no
/// choice (CR 608.2d, 701.20a).
const EVERY: i64 = 255;

/// The set an `InZone` of the library holds, or `v` itself; `None` for an
/// `InZone` of another zone: the looked-at cards are in the library.
fn in_library(v: &Value) -> Option<&Value> {
    if kind(v) != Some("InZone") {
        return Some(v);
    }
    (field(args(v), "zone").str() == Some("Library")).then(|| field(args(v), "objects"))
}

/// "Put every card that passes": the `Move` of the looked-at cards (all, or
/// the ones a filter passes) with no choice (CR 701.20a, 608.2c): a mandatory
/// take, never "any number", which would let the player leave some.
fn all_of<'a>(moved: i64, m: &'a Value, r0: i64) -> Result<Take<'a>, &'static str> {
    let objs = field(m, "objects");
    let (pick, whole) = if kind(objs) == Some("Matching") {
        (
            Some(field(args(objs), "filter")),
            field(args(objs), "objects"),
        )
    } else {
        (None, objs)
    };
    let Some(whole) = in_library(whole) else {
        return Err("take");
    };
    if !(kind(whole) == Some("Observed") && args(whole).int() == Some(r0))
        || !empty(m.get("qualifiers"))
    {
        return Err("take");
    }
    let to = match move_dest(field(m, "destination")) {
        Some((Dest::Zone(Destination::Hand), t)) => ("Hand", t),
        Some((Dest::Battlefield, t)) => ("Battlefield", t),
        _ if exiled_as(field(m, "destination"), "FaceDown") => ("ExileFaceDown", false),
        _ => return Err("to"),
    };
    // The wrong engine of `EveryCardTakeIsOptional`: the player may leave some.
    let every = !crate::toggle::on("every-card-take-is-optional");
    Ok(Take {
        count: Value::Str(if every { "Exactly" } else { "Any" }.into()),
        take_n: every.then_some(EVERY),
        pick,
        pick_res: None,
        show: false,
        to,
        moved,
        used: 1,
        mandatory: every,
        counters: None,
    })
}

/// A battlefield arrival under your control with one counter entry: whether it
/// enters tapped, and the counter kind and count (CR 110.2a, 122.6).
fn arrives_with(d: &Value) -> Option<(bool, (&Value, &Value))> {
    let b = d.get("Battlefield")?;
    let arr = field(b, "arrival");
    let tapped = match arr.get("tapped") {
        None | Some(Value::Null | Value::Bool(false)) => false,
        Some(Value::Bool(true)) => true,
        Some(_) => return None,
    };
    let [one] = arr.get("counters")?.arr()? else {
        return None;
    };
    let [k, n] = one.arr()? else { return None };
    let c = field(b, "controller");
    let ok = !matches!(arr.get("controller"), Some(v) if !matches!(v, Value::Null))
        && empty(arr.get("states"))
        && c.get("Player").is_some_and(is_you);
    ok.then_some((tapped, (k, n)))
}

/// The place a take goes and what it enters with: your hand, or the battlefield.
fn take_dest(d: &Value) -> Option<(Take0, Option<(&Value, &Value)>)> {
    match move_dest(d) {
        Some((Dest::Zone(Destination::Hand), t)) => Some((("Hand", t), None)),
        Some((Dest::Battlefield, t)) => Some((("Battlefield", t), None)),
        _ if d.get("OwnersGraveyard").is_some_and(plain) => Some((("Graveyard", false), None)),
        _ if exiled(d) => Some((("Exile", false), None)),
        _ if exiled_as(d, "FaceDown") => Some((("ExileFaceDown", false), None)),
        _ => arrives_with(d).map(|(t, k)| (("Battlefield", t), Some(k))),
    }
}

/// Whether a pick's `constraints` let it go to the take's place `dest`: none,
/// or the one that it can move to that place (CR 608.2d). That constraint names
/// the take's own place, so what the take read of `dest` since `since` is the
/// constraint's, read (#3536).
pub(super) fn allows(constraints: &Value, dest: &Value, since: crate::fields::Mark) -> bool {
    match constraints.arr().unwrap_or(&[]) {
        [] => true,
        [c] => c
            .get("CanMoveTo")
            .and_then(|c| c.get("destination"))
            .is_some_and(|cd| {
                let same = cd == dest;
                if same {
                    crate::fields::read_rewritten(since, cd, dest);
                }
                same
            }),
        _ => false,
    }
}

/// The put-back of the one card selected by `r1` on top of `owner`'s library (CR
/// 401.4): its result.
fn back_on_top(i: &Value, r1: i64, owner: &Value) -> Option<i64> {
    let (moved, "ReorderLibrary", a) = effect_op(i)? else {
        return None;
    };
    let ok = is_you(field(a, "chooser"))
        && field(a, "library_owner") == owner
        && field(a, "end").str() == Some("Top")
        && field(a, "order").str() == Some("Chosen")
        && in_library(field(a, "objects")).and_then(selected_id) == Some(r1);
    if ok { moved } else { None }
}

/// How many cards a take is of: the count, a mandatory take's number, and
/// whether it is mandatory.
fn how_many(c: &Value) -> Option<(Value, Option<i64>, bool)> {
    let k = |n: &Value| const_i64(n).filter(|k| (1..255).contains(k));
    if c.str() == Some("AnyNumber") {
        Some((Value::Str("Any".into()), None, false))
    } else if let Some(n) = c.get("UpTo") {
        k(n).map(|k| (Value::Int(k), None, false))
    } else {
        let n = ["AsManyAsCan", "Exactly"].iter().find_map(|w| c.get(w));
        n.and_then(k)
            .map(|k| (Value::Str("Exactly".into()), Some(k), true))
    }
}

/// A take read from `body`; `None` when it does not read the looked-at cards.
fn take_of<'a>(
    body: &'a [Value],
    r0: i64,
    owner: &Value,
) -> Option<Result<Take<'a>, &'static str>> {
    if let (Some(moved), "Move", m) = effect_op(body.first()?)?
        && mentions(field(m, "objects"), r0)
    {
        return Some(all_of(moved, m, r0));
    }
    let (r1, "ChooseObjects", a) = effect_op(body.first()?)? else {
        return None;
    };
    let objs = field(a, "objects");
    if !mentions(objs, r0) {
        return None;
    }
    let count = how_many(field(a, "count"));
    let Some((count, take_n, mandatory)) = count else {
        return Some(Err("take"));
    };
    let (pick, whole) = if kind(objs) == Some("Matching") {
        (
            Some(field(args(objs), "filter")),
            field(args(objs), "objects"),
        )
    } else {
        (None, objs)
    };
    let Some(whole) = in_library(whole) else {
        return Some(Err("take"));
    };
    let (Some(r1), true) = (r1, is_you(field(a, "player"))) else {
        return Some(Err("who"));
    };
    let show = matches!(body.get(1).and_then(effect_op),
        Some((_, "Reveal", ra)) if selected_id(field(ra, "objects")) == Some(r1));
    let i = 1 + usize::from(show);
    let looked = kind(whole) == Some("Observed") && args(whole).int() == Some(r0);
    if let Some(moved) = body.get(i).and_then(|b| back_on_top(b, r1, owner)) {
        // CR 401.4: one card has no order; several put back are not read here.
        let one = matches!(count, Value::Int(1)) || take_n == Some(1);
        if !(one && looked && empty(a.get("constraints"))) {
            return Some(Err("take"));
        }
        return Some(Ok(Take {
            count,
            take_n,
            pick,
            pick_res: Some(r1),
            show,
            to: ("LibraryTop", false),
            moved,
            used: i + 1,
            mandatory,
            counters: None,
        }));
    }
    let Some((Some(moved), "Move", m)) = body.get(i).and_then(effect_op) else {
        return Some(Err("take"));
    };
    if !looked || !empty(m.get("qualifiers")) || selected_id(field(m, "objects")) != Some(r1) {
        return Some(Err("take"));
    }
    let dest = field(m, "destination");
    let since = crate::fields::mark();
    let Some((to, counters)) = take_dest(dest) else {
        return Some(Err("to"));
    };
    if !allows(field(a, "constraints"), dest, since) {
        return Some(Err("constraint"));
    }
    Some(Ok(Take {
        count,
        take_n,
        pick,
        pick_res: Some(r1),
        show,
        to,
        moved,
        used: i + 1,
        mandatory,
        counters,
    }))
}

/// `v` with every "the X the source was cast with" read as X: the chain is the
/// source's own enters trigger, whose X the compiler keeps in `ctx.x` and lets
/// no other body read (CR 107.3m).
pub(crate) fn cast_x(v: &Value) -> Value {
    match v {
        Value::Obj(_) if kind(v) == Some("CastX") && kind(args(v)) == Some("Source") => {
            Value::Obj(vec![("kind".to_owned(), Value::Str("AnnouncedX".into()))])
        }
        Value::Obj(m) => Value::Obj(m.iter().map(|(k, x)| (k.clone(), cast_x(x))).collect()),
        Value::Arr(xs) => Value::Arr(xs.iter().map(cast_x).collect()),
        _ => v.clone(),
    }
}

/// "Put them back in any order": no take, the looked-at cards all go to the
/// top or the bottom in the looker's order (CR 401.4). The library is yours, or
/// for a look with no reveal another player's (CR 701.20e).
fn put_back(head: &str, h: &Value, n: &Value, owner: &Value, a: &Value, r0: i64) -> Read {
    let whole = field(a, "objects");
    // The looked-at cards still in the library: the only ones the put-back
    // orders (CR 401.4). A set of them in another zone is no put-back.
    let (whole, in_library) = if kind(whole) == Some("InZone") {
        let zone = field(args(whole), "zone").str() == Some("Library");
        (field(args(whole), "objects"), zone)
    } else {
        (whole, true)
    };
    let end = field(a, "end").str();
    let ok = in_library
        && is_you(field(a, "chooser"))
        && field(a, "library_owner") == owner
        && field(a, "order").str() == Some("Chosen")
        && kind(whole) == Some("Observed")
        && args(whole).int() == Some(r0);
    let rest = match end {
        // The wrong engine of `LookedAtCardsStay`: they are left in the order they were in.
        Some("Top") if crate::toggle::on("looked-at-cards-stay") => "Stay",
        Some("Top") => "Top",
        Some("Bottom") => "BottomChosen",
        _ => "",
    };
    let (look, other) = (head == "LookAt", !is_you(owner));
    let who = if look {
        is_you(field(h, "player"))
    } else {
        !other
    };
    let part = if !who {
        Some("who")
    } else if !ok || rest.is_empty() {
        Some("rest")
    } else {
        None
    };
    if let Some(p) = part {
        return (2, Err(p));
    }
    let s = |v: &str| Value::Str(v.into());
    let mut out = vec![
        ("n", cast_x(n)),
        ("pick", Value::Null),
        ("take", Value::Int(0)),
        ("reveal", Value::Bool(!look)),
        ("to", s("Hand")),
        ("tapped", Value::Bool(false)),
        ("rest", s(rest)),
        ("permanent", Value::Bool(false)),
    ];
    if !look {
        out.push(("reveal_all", Value::Bool(true)));
    }
    if other {
        out.push(("library", owner.clone()));
    }
    (2, Ok(out))
}

/// Whether you look, and the library is one the engine reads: yours, or for a
/// look with no reveal another player's, whose cards go to that player's own
/// zones or to exile (CR 400.3, 701.20e).
fn who_reads(head: &str, h: &Value, other: bool, take: &Take<'_>) -> bool {
    let look = head == "LookAt";
    let theirs = matches!(
        take.to.0,
        "Graveyard" | "Exile" | "ExileFaceDown" | "LibraryTop"
    );
    (!other || (look && theirs && !take.show)) && (!look || is_you(field(h, "player")))
}

/// The instructions of the take starting after a look or reveal at `at`, and whether they sit in an
/// `Optional` decided by the controller.
fn take_body(ins: &[Value], at: usize) -> Option<(bool, &[Value])> {
    let next = ins.get(at + 1)?;
    if kind(next) != Some("Optional") {
        return Some((false, &ins[at + 1..]));
    }
    let a = args(next);
    is_you(field(a, "decider"))
        .then(|| field(field(a, "body"), "instructions").arr())?
        .map(|body| (true, body))
}

/// The chain starting at `at`, when there is one: the look or reveal of the top
/// cards of a library and the take that reads them.
pub(crate) fn read(ins: &[Value], at: usize) -> Option<Read> {
    if is_look_take(ins, at) {
        return None;
    }
    let (Some(r0), head @ ("LookAt" | "Reveal"), h) = effect_op(ins.get(at)?)? else {
        return None;
    };
    let (n, owner) = top_take_of(field(h, "objects"))?;
    let next = ins.get(at + 1)?;
    if let Some((_, "ReorderLibrary", a)) = effect_op(next)
        && mentions(field(a, "objects"), r0)
    {
        return Some(put_back(head, h, n, owner, a, r0));
    }
    let (may, body) = take_body(ins, at)?;
    let found = take_of(body, r0, owner)?;
    let after = at
        + if may {
            2
        } else {
            1 + found.as_ref().map_or(1, |t| t.used)
        };
    let rest_at = ins.get(after);
    // A refusal takes the rest too, when it reads the looked-at cards.
    let used = after + usize::from(rest_at.is_some_and(|i| mentions(i, r0))) - at;
    let take = match found {
        Ok(t) if !may => t,
        Ok(t) => match t.chosen_or_not() {
            Some(t) => t,
            None => return Some((used, Err("take"))),
        },
        // A reveal whose chooser is not plain `AbilityController` (e.g. a
        // singleton `OneOf` or another player) belongs to `shown_set` + `pick_set`.
        Err("who") if head == "Reveal" => return None,
        Err(why) => return Some((used, Err(why))),
    };
    let other = !is_you(owner);
    if !who_reads(head, h, other, &take) {
        return Some((used, Err("who")));
    }
    // A take that enters with counters, and one your shuffle follows, leaves the
    // others where they are (CR 401.4, 701.24a).
    // One card for the hand, one for the bottom, and the others exiled (CR 608.2c).
    if head == "LookAt"
        && one_to_hand(&take, other)
        && then_bottom(ins.get(after..), r0, take.moved, owner)
    {
        let out = build_look_out(head, n, owner, other, take, BOTTOM_THEN_EXILE);
        return Some((after + 3 - at, Ok(out)));
    }
    let stays = !rest_at.is_some_and(|i| mentions(i, r0))
        && (stay(&take) || !other && rest_at.is_some_and(shuffles));
    let rest = if stays {
        Some("Stay")
    } else {
        rest_at.and_then(|i| rest_to(i, r0, take.moved, take.pick_res, owner))
    };
    let Some(rest) = rest else {
        return Some((used, Err("rest")));
    };
    let put = put_there(&take, body, field(h, "objects"));
    let mut out = build_look_out(head, n, owner, other, take, rest);
    out.extend(put.into_iter().flatten());
    Some((used, Ok(out)))
}

fn build_look_out(
    head: &str,
    n: &Value,
    owner: &Value,
    other: bool,
    take: Take<'_>,
    rest: &str,
) -> Vec<(&'static str, Value)> {
    let s = |v: &str| Value::Str(v.into());
    let (to, tapped) = take.to;
    let mut out = vec![
        ("n", cast_x(n)),
        // Read as X where `GxLookArrange` lowers it, so the census credits the pick.
        ("pick", take.pick.cloned().unwrap_or(Value::Null)),
        ("cast_x", Value::Bool(true)),
        ("take", take.count),
        ("reveal", Value::Bool(take.show || head == "Reveal")),
        ("to", s(to)),
        ("tapped", Value::Bool(tapped)),
        ("rest", s(rest)),
        ("permanent", Value::Bool(to == "Battlefield")),
    ];
    if other {
        out.push(("library", owner.clone()));
    }
    if let Some(k) = take.take_n {
        out.push(("take_n", Value::Int(k)));
    }
    if let Some((k, n)) = take.counters {
        out.push(("counter", k.clone()));
        out.push(("count", n.clone()));
        out.push(("moved", Value::Int(take.moved)));
    }
    if head == "Reveal" {
        out.push(("reveal_all", Value::Bool(true)));
    }
    out
}

/// The member of a look that holds the move of its take onto the battlefield, of so many cards of the
/// library: what a later instruction reads of it is read as of any move (`result_set::kept`).
pub(in crate::lower) const MOVE: &str = "move";

/// The members that name the move of a take onto the battlefield or into exile, the last instruction of `body` that
/// the take used, its objects the top cards of the library that `looked` names, as many as it takes at most.
fn put_there(
    take: &Take<'_>,
    body: &[Value],
    looked: &Value,
) -> Option<[(&'static str, Value); 2]> {
    if !matches!(take.to.0, "Battlefield" | "Exile") || take.counters.is_some() {
        return None;
    }
    let (_, "Move", m) = effect_op(body.get(take.used.checked_sub(1)?)?)? else {
        return None;
    };
    let most = take.count.int().or(take.take_n.filter(|n| *n < EVERY));
    let top = most.map_or_else(
        || looked.clone(),
        |k| {
            let n = with(field(args(looked), "count"), "args", Value::Int(k));
            let n = with(&n, "kind", Value::Str("Constant".into()));
            with(looked, "args", with(args(looked), "count", n))
        },
    );
    let op = Value::Obj(vec![
        ("kind".into(), Value::Str("Move".into())),
        ("args".into(), with(m, "objects", top)),
    ]);
    Some([("moved", Value::Int(take.moved)), (MOVE, op)])
}

/// Whether nothing in `v` looks at, orders or changes a library: it transforms or attaches permanents.
fn off_library(v: &Value) -> bool {
    match v {
        Value::Obj(m) => {
            let does = kind(v) != Some("Effect") || {
                let op = field(args(v), "operation");
                match kind(op) {
                    Some("Attach" | "ChooseObjects") => true,
                    Some("Keyword") => field(args(op), "action").get("Transform").is_some(),
                    _ => false,
                }
            };
            does && field(v, "zone").str() != Some("Library")
                && m.iter().all(|(_, x)| off_library(x))
        }
        Value::Arr(xs) => xs.iter().all(off_library),
        _ => true,
    }
}

/// The arms of the `If` `v` that both end with the instruction `rest` passes, without it, and that
/// instruction.
fn both_arms<'a>(v: &'a Value, rest: &dyn Fn(&Value) -> bool) -> Option<(Value, &'a Value)> {
    let a = args(v);
    let list = |arm: &str| field(field(a, arm), "instructions").arr();
    if kind(v) != Some("If") {
        return None;
    }
    let ((yes, then), (no, other)) = (
        list("then")?.split_last()?,
        list("otherwise")?.split_last()?,
    );
    if !rest(yes) || !rest(no) {
        return None;
    }
    let arm = |k: &str, l: &[Value]| with(field(a, k), "instructions", Value::Arr(l.to_vec()));
    let a = with(a, "then", arm("then", then));
    let a = with(&a, "otherwise", arm("otherwise", other));
    Some((with(v, "args", a), yes))
}

/// `ins` with the cards a look at `at` did not take put on the bottom at random right after its take
/// onto the battlefield, when the text first does something to the permanent that no library has a
/// part in: nothing can tell the two orders apart (CR 608.2c, 401.4). `None` for any other list.
pub(in crate::lower) fn rest_first(ins: &[Value], at: usize) -> Option<Vec<Value>> {
    let (Some(r0), "LookAt", h) = effect_op(ins.get(at)?)? else {
        return None;
    };
    let (_, owner) = top_take_of(field(h, "objects"))?;
    let take = take_of(&ins[at + 1..], r0, owner)?.ok()?;
    let after = at + 1 + take.used;
    let rest = |i: &Value| {
        take.to.0 == "Battlefield"
            && rest_to(i, r0, take.moved, take.pick_res, owner) == Some("Bottom")
    };
    let between = ins.get(after).filter(|i| !rest(i))?;
    let (new, last, used) = match both_arms(between, &rest) {
        Some((new, last)) => (new, last, 1),
        None => (between.clone(), ins.get(after + 1).filter(|i| rest(i))?, 2),
    };
    if !off_library(&new) {
        return None;
    }
    let mut out = ins[..after].to_vec();
    out.extend([last.clone(), new]);
    out.extend_from_slice(&ins[after + used..]);
    Some(out)
}

/// `ins` with a look at `at` in the form [`read`] reads: a "when you put it there" that ends an optional
/// take comes after the rest is put away, since it waits for the end of the resolution (CR 603.12), and
/// "the rest on the bottom at random" names its cards (CR 401.4). `None` when both are so already.
pub(in crate::lower) fn plain_form(ins: &[Value], at: usize) -> Option<Vec<Value>> {
    let (Some(r0), "LookAt", _) = effect_op(ins.get(at)?)? else {
        return None;
    };
    let (may, end) = (ins.get(at + 1)?, ins.get(at + 2)?);
    let a = args(may);
    let steps = field(field(a, "body"), "instructions").arr();
    let steps = steps.filter(|_| kind(may) == Some("Optional"))?;
    let (last, take) = steps.split_last()?;
    let waits = matches!(effect_op(last), Some((_, "ReflexiveTrigger", _)));
    let take = if waits { take } else { steps };
    let (Some(moved), "Move", _) = effect_op(take.last()?)? else {
        return None;
    };
    let rest = the_rest(end, r0, moved);
    if !waits && rest.is_none() {
        return None;
    }
    let mut out = ins.to_vec();
    if let Some(rest) = rest {
        out[at + 2] = rest;
    }
    if waits {
        let body = with(field(a, "body"), "instructions", Value::Arr(take.to_vec()));
        out[at + 1] = with(may, "args", with(a, "body", body));
        out.insert(at + 3, last.clone());
    }
    Some(out)
}

/// The keyword instruction `i`, "put the rest on the bottom at random", as the put of the cards of look
/// `r0` that move `moved` did not take.
fn the_rest(i: &Value, r0: i64, moved: i64) -> Option<Value> {
    let (_, "Keyword", a) = effect_op(i)? else {
        return None;
    };
    let who = field(a, "actor");
    if field(a, "action").str() != Some("RemainingToBottomAtRandom")
        || kind(who) != Some("One")
        || !is_you(args(who))
    {
        return None;
    }
    let obj =
        |m: Vec<(&str, Value)>| Value::Obj(m.into_iter().map(|(k, v)| (k.into(), v)).collect());
    let s = |v: &str| Value::Str(v.into());
    let node = |k: &str, a: Value| obj(vec![("kind", s(k)), ("args", a)]);
    let gone = obj(vec![("phase", s("Before")), ("result", Value::Int(moved))]);
    let left = obj(vec![
        ("objects", node("Observed", Value::Int(r0))),
        ("excluding", node("Transition", gone)),
    ]);
    let left = obj(vec![
        ("objects", node("Difference", left)),
        ("zone", s("Library")),
    ]);
    let put = obj(vec![
        ("chooser", args(who).clone()),
        ("library_owner", args(who).clone()),
        ("objects", node("InZone", left)),
        ("order", s("Random")),
        ("end", s("Bottom")),
    ]);
    Some(with(
        i,
        "args",
        with(args(i), "operation", node("ReorderLibrary", put)),
    ))
}

/// Whether `n` is `TransitionWhere { Before, from: Library, to: Graveyard }`
/// not yet marked with an effect index: the count of a look's rest.
pub(in crate::lower) fn is_rest(n: &Value) -> bool {
    let a = args(n);
    let at = |k: &str| a.get(k).and_then(Value::str);
    kind(n) == Some("TransitionWhere")
        && n.get(EFFECT).is_none()
        && (at("phase"), at("from"), at("to"))
            == (Some("Before"), Some("Library"), Some("Graveyard"))
}

/// `n` (see [`is_rest`]) marked with the effect index of the look whose rest
/// is the earlier `Move` of result `r` in `ins[..j]`: a look is one effect, and
/// for it `ObjSet::Moved` is the rest, never the cards taken (CR 608.2c, 401.4,
/// 400.7j, 701.20a). `Ok(None)` for any other read of a look, which keeps its
/// refusal.
pub(in crate::lower) fn rest_mark(ins: &[Value], j: usize, n: &Value) -> Swap<Value> {
    let Some(r) = args(n).get("result").and_then(Value::int) else {
        return Ok(None);
    };
    let Some(i) = ins[..j].iter().position(|x| {
        kind(x) == Some("Effect") && args(x).get("result").and_then(Value::int) == Some(r)
    }) else {
        return Ok(None);
    };
    // The chain that ends with that instruction, and nothing shorter.
    let Some(start) = (0..i).find(|&k| {
        matches!(read(ins, k), Some((used, Ok(p))) if k + used == i + 1
            && p.iter().any(|(n, v)| *n == "rest" && v.str() == Some("Graveyard"))
            // The compiler finds the cards taken under this mark when they are hidden.
            && !p.iter().any(|(n, v)| *n == "to" && v.str() == Some("ExileFaceDown")))
    }) else {
        return Ok(None);
    };
    let k = i64::try_from(results::start(&ins[..start])?).map_err(|_| shape("this way source"))?;
    Ok(Some(with(n, EFFECT, Value::Int(k))))
}

/// Whether `n` is `Matching { filter, objects }` where `objects` is one
/// unmarked `Transition { Before }` (alone, or the one member of a `Union`):
/// the test of the kind of card a look put into the hand; or that
/// `Transition` or `Union` bare: the count of the cards it took (a test
/// that nothing went to the hand).
pub(in crate::lower) fn is_taken(n: &Value) -> bool {
    let objects = if kind(n) == Some("Matching") {
        args(n).get("objects").unwrap_or(&Value::Null)
    } else {
        n
    };
    taken_of(objects).is_some() || hidden_of(n).is_some()
}

/// The unmarked `Transition { After }` of `n`, the cards of it that are in exile.
fn hidden_of(n: &Value) -> Option<&Value> {
    let t = field(args(n), "objects");
    let after = field(args(t), "phase").str() == Some("After");
    (kind(n) == Some("InZone")
        && field(args(n), "zone").str() == Some("Exile")
        && kind(t) == Some("Transition")
        && after
        && t.get(EFFECT).is_none())
    .then_some(t)
}

/// `n` (see [`hidden_of`]) marked as [`taken_mark`] does, when the look whose take it reads exiled
/// the cards face down.
fn hidden_mark(ins: &[Value], j: usize, n: &Value, t: &Value) -> Swap<Value> {
    let r = field(args(t), "result").int();
    let start = (0..j).find(|&k| {
        matches!(read(ins, k), Some((used, Ok(p)))
            if p.iter().any(|(n, v)| *n == "to" && v.str() == Some("ExileFaceDown"))
                && ins[k..j.min(k + used)]
                    .iter()
                    .any(|x| matches!(effect_op(x), Some((m, "Move", _)) if m == r && r.is_some())))
    });
    let Some(start) = start else {
        return Ok(None);
    };
    let k = i64::try_from(results::start(&ins[..start])?).map_err(|_| shape("this way source"))?;
    let t = with(&with(t, EFFECT, Value::Int(k)), TAKEN, Value::Bool(true));
    Ok(Some(with(n, "args", with(args(n), "objects", t))))
}

/// The unmarked `Transition { Before }` `objects` names, alone or as the one
/// member of a `Union`.
fn taken_of(objects: &Value) -> Option<&Value> {
    let t = match (kind(objects), args(objects).arr()) {
        (Some("Union"), Some([one])) => one,
        _ => objects,
    };
    let before = args(t).get("phase").and_then(Value::str) == Some("Before");
    (kind(t) == Some("Transition") && before && t.get(EFFECT).is_none()).then_some(t)
}

/// `n` (see [`is_taken`]) with its `Transition` marked by the effect index of
/// the look whose take is the earlier `Move` of result `r` in `ins[..j]` to
/// the hand: `ObjSet::MovedWhere(i, filter)` of a look is the cards it took
/// that pass the filter, as they are in the hand (CR 608.2c, 400.7j, 701.20a).
/// `Ok(None)` for any other read, which keeps its refusal.
pub(in crate::lower) fn taken_mark(ins: &[Value], j: usize, n: &Value) -> Swap<Value> {
    if let Some(t) = hidden_of(n) {
        return hidden_mark(ins, j, n, t);
    }
    let bare = kind(n) != Some("Matching");
    let objects = if bare {
        n
    } else {
        args(n).get("objects").unwrap_or(&Value::Null)
    };
    let Some(t) = taken_of(objects) else {
        return Ok(None);
    };
    let Some(r) = args(t).get("result").and_then(Value::int) else {
        return Ok(None);
    };
    let Some(i) = ins[..j].iter().position(|x| {
        kind(x) == Some("Effect") && args(x).get("result").and_then(Value::int) == Some(r)
    }) else {
        return Ok(None);
    };
    let Some((_, "Move", m)) = effect_op(&ins[i]) else {
        return Ok(None);
    };
    if kind(field(m, "objects")) != Some("Selected") {
        return Ok(None);
    }
    let Some(start) = (0..i).find(|&k| {
        matches!(read(ins, k), Some((used, Ok(p))) if k + used > i
            && p.iter().any(|(n, v)| *n == "to" && v.str() == Some("Hand")))
    }) else {
        return Ok(None);
    };
    let k = i64::try_from(results::start(&ins[..start])?).map_err(|_| shape("this way source"))?;
    if bare {
        let t = with(&with(t, EFFECT, Value::Int(k)), TAKEN, Value::Bool(true));
        return Ok(Some(if kind(n) == Some("Union") {
            with(n, "args", Value::Arr(vec![t]))
        } else {
            t
        }));
    }
    Ok(Some(with(
        n,
        "args",
        with(args(n), "objects", with(t, EFFECT, Value::Int(k))),
    )))
}
