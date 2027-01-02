//! `gx-front::lower::lanes::pick_set`: objects chosen out of a set, by a player
//! or at random, and what the instructions after it do with them (CR 608.2c,
//! 608.2d, 609.3).
//!
//! | Parser shape | IR | CR |
//! |---|---|---|
//! | `ChooseObjects { player, objects, count, constraints: AtRandom, CanMoveTo or none }`, result `r` | `Effect::Pick`, one pick list or random draws; the picks are kept as the set `KEPT + r` | 608.2c, 608.2d |
//! | the same, or one step of a selection, with `OneForEach`, up to as many as its kinds; or up to one, then up to one more out of a set without the `Selected` before, read later as their `Union` | one `Pick`, `also` the sets after the first: the picks are one set | 608.2d |
//! | a choice of as many as its kinds (`AsManyAsCan`), with `OneForEach` | the same; of permanents `share: Again`: one may be chosen for each kind it is of; `Unselected` after it is out of all the objects offered (`whole`) | 608.2d |
//! | `Together` of two sacrifices of one by the same player, alone or in a loop | one such `Pick`, `share: Most`: each object is given up once, two where that can be; then the sacrifice of the picks | 608.2d, 609.3, 701.21a |
//! | the constraint `DifferentProperty`, `DifferentNames`, `OneForEachCardType` or `TotalProperty` at most, of a choice or a step | the pick's `rule` | 608.2d |
//! | `ForEachPlayer` of every player or opponent around one `ChooseObjects`, read after it | the one `Pick`, `each` the loop: all the picks are one set | 101.4, 608.2d |
//! | the same loop, then a second one that moves `Selected(r)`, `Unselected(r)` or `One(ChosenBy { the player, r })` | the same `Pick`, then one move of the whole set | 101.4 |
//! | `Optional` around one `ChooseObjects` of one object, then `If(Outcome(CostPaid))` | the same `Pick` of up to one, then an `If` on whether one was picked | 608.2d |
//! | the same loop around "may choose any number, then move or reveal them" | the same `Pick`, then one move of the whole set, under its owners' control | 101.4, 110.2a |
//! | `Zone { filter: InSet(Selected(r) or Unselected(r)) and more }`, of the zone offered | the members of that set that pass the rest | 608.2c |
//! | `WithSelections { steps, action }`, a step's chooser `Chance` or one player | one `Effect::Pick` for each step, then the action | 608.2c, 608.2d |
//! | the same whose action unlocks a door | the pick offers only a Room with a locked door | 709.5f |
//! | `SeparatePiles { separator, objects, chooser }` | a `Pick` of any number with `pile`, then `Effect::ChoosePile`; after them `Selected(r)` is the chosen pile and `Unselected(r)` the other; with a face-down pile the picks are the face-up one, revealed before the choice | 700.3, 701.20a |
//! | `Piles { actor, 2, names: face up, face down }`, then `ChoosePile { an opponent, then: OwnersHand }` | the same, with the move of the chosen pile | 700.3 |
//! | `ForEachPlayer { Piles { the player, 2, objects } }`, then `ChoosePile { One(p), from the same players }` | the same two, `each` the loop; `Zone { InPile }` is every chosen pile | 700.3, 101.4 |
//! | `Sacrifice` of a pile by the player, or the players, whose objects were separated | the sacrifice of the set, each object by its controller | 701.21a |
//! | `PutCounters` of one placement with a `selection`, not one permanent its controller picks (`ability::unions`) | the same `Pick`, then the counters on it | 608.2d, 122.1 |
//! | `RemoveCounters` of one removal with a `selection` | the same `Pick`, then the counters off it | 608.2d, 122.1 |
//! | `PutSticker` or `PutStickers` on one object of a zone | the same `Pick` of one, then the sticker on it | 608.2d, 123.3 |
//! | `Selected(r)`, `Prepared(k)`, `One(Result r)` after it | `ObjSet::Moved(id)` | 608.2c |
//! | `CopyOf { Result r }` after a pick of one | `ObjRef::Moved(id)` | 707.2 |
//! | `Unselected(r)`, or the offered set "other than" `Result r` | `ObjSet::Moved(id + 64)`: what was offered and not picked | 608.2c |
//! | `InZone { Exile, one of those }` | `ObjSet::MovedWhere(id, Zone(Exile))` | 400.7, 608.2c |
//! | `Matching { filter, one of those }`; `ObjectMatches { Result r, filter }` | `ObjSet::MovedWhere(id, filter)`; a count of it of 1 or more | 608.2c |
//!
//! The lane is asked after every other one that takes a choice, so a shape with
//! an effect of its own keeps it. It lowers the rest of the list it stands in,
//! with each read of the choice marked by the id. A read it cannot mark refuses
//! `shape:pick read`, and a choice no later instruction reads
//! `Operation::ChooseObjects`; a library, or a hand another player would have to be
//! shown, `shape:pick set`; a set tested by a card name, `shape:pick name`; any other
//! constraint its own kind.
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md).

use super::m1_thisway::with;
use super::{Answer, Hooks};
use crate::json::Value;
use crate::lower::ability::instructions_at;
use crate::lower::arith::named;
use crate::lower::filter::{and, filter, number, player_ref, set as lower_set};
use crate::lower::library::look::restrict_to_permanent;
use crate::lower::players::plain_loop;
use crate::lower::players::vote::OBJECT;
use crate::lower::result_set::kept::KEPT_ONE;
use crate::lower::result_set::{CARDS, kept, player_cards};
use crate::lower::{
    Refusal, any_node, args, constant, field, kind, node, null, obj, replace_members, shape,
};
use gx_ir::effect::{ChoosePile, Effect, KEPT, Pick, PickRule, Share};
use gx_ir::filter::{Designation, Filter, ObjSet, PlayerSet, Prop, Zone};
use gx_ir::flow::Cond;
use gx_ir::players::Seats;
use gx_ir::value::{Cmp, Value as Num};

/// This lane's hooks; [`run`] is asked by `ability::instructions`.
pub const HOOKS: Hooks = Hooks {
    effect: Some(effect),
    set: Some(set),
    ..Hooks::NONE
};

/// The nodes a rewritten read becomes: a kept set, and the members of one that
/// match. No parser kind has these names.
pub(crate) const KEPT_SET: &str = "KeptSet";
pub(crate) const KEPT_WHERE: &str = "KeptWhere";

/// Result ids a pick may have, so that the ids of the rest fit above them.
const IDS: i64 = 64;
/// The first id of a step of a `WithSelections`, which has no result of its own.
const STEPS: i64 = 48;
/// The first step number of a pick that is part of an instruction, which its place in the list
/// is added to; the last number, 15, is a counted sacrifice's (`lower::sacrifice`).
const PLACED: i64 = 8;

/// The members of the kept set `id` that pass `filter`.
pub(crate) fn kept_where(id: Value, filter: &Value) -> Value {
    node(KEPT_WHERE, obj(vec![("id", id), ("filter", filter.clone())]))
}

/// The filter "in exile", for a pick that has to be there still; no other zone is read.
fn still_in(zone: &Value) -> Option<Value> {
    (zone.str() == Some("Exile")).then(|| node("InZone", obj(vec![("Shared", zone.clone())])))
}

/// The condition that `set` has a member (CR 608.2c).
pub(crate) fn any_of(set: Value) -> Value {
    let one = node(
        "Compare",
        obj(vec![
            ("comparison", Value::Str("GreaterOrEqual".into())),
            ("value", node("Constant", Value::Int(1))),
        ]),
    );
    node(
        "Compare",
        obj(vec![("left", node("CountObjects", set)), ("test", one)]),
    )
}

/// The `ObjectProperty` arguments `a` of the one member of the kept set `id`, as the sum over it
/// (CR 608.2h).
pub(crate) fn total(id: Value, a: &Value) -> Option<Value> {
    (field(a, "information").str() == Some("CurrentOrLastKnown")
        && matches!(
            field(a, "property").str(),
            Some("Power" | "Toughness" | "ManaValue" | "ColorCount")
        ))
    .then(|| {
        node(
            "Aggregate",
            obj(vec![
                ("aggregation", Value::Str("Sum".into())),
                ("property", field(a, "property").clone()),
                ("objects", node(KEPT_SET, id)),
            ]),
        )
    })
}

/// `Reveal` of a `ChooseObjects` kept set (not a `WithSelections` `Prepared` step).
fn effect(k: &str, a: &Value) -> Answer<Effect> {
    if k != "Reveal" {
        return None;
    }
    let o = field(a, "objects");
    let base = i64::from(KEPT);
    let id = (kind(o) == Some(KEPT_SET)).then(|| args(o).int()).flatten()?;
    (base..base + STEPS).contains(&id).then(|| lower_set(o).map(Effect::Reveal))
}

/// A read this lane marked: a kept set, or its members that match.
fn set(v: &Value) -> Answer<ObjSet> {
    let id = |v: &Value| v.int().and_then(|n| u8::try_from(n).ok());
    let a = args(v);
    match kind(v)? {
        KEPT_SET => Some(id(a).map(ObjSet::Moved).ok_or_else(|| shape("pick read"))),
        KEPT_WHERE => Some(
            filter(field(a, "filter")).and_then(|f| {
                id(field(a, "id"))
                    .map(|k| ObjSet::MovedWhere(k, Box::new(f)))
                    .ok_or_else(|| shape("pick read"))
            }),
        ),
        _ => None,
    }
}

/// What a later instruction calls the picks.
#[derive(Clone, Copy)]
struct Reads<'a> {
    /// `Selected(r)`, `Unselected(r)` and `Result r`, or `Prepared(r)`.
    r: i64,
    prepared: bool,
    /// The id the picks are kept by; the rest's is `id + 64`.
    id: i64,
    /// The objects offered.
    from: &'a Value,
    /// More than one may be picked: "that card" of them is none this lane can name.
    many: bool,
    /// The results of the picks after this one that are kept with it, each out of its own set.
    also: &'a [i64],
    /// Only one that can be put onto the battlefield may be picked.
    enters: bool,
    /// The hand the instruction right before revealed, which every player sees.
    shown: Option<PlayerSet>,
    /// The loop over players the pick is made in.
    each: Option<(Seats, u8)>,
    /// The picks are one of two piles.
    piles: Option<Piles<'a>>,
    /// Each pick is a vote, as `players::vote` says (CR 701.38a).
    votes: bool,
    /// How the kinds one of each is chosen of share an object.
    share: Share,
}

/// The rest of a text that separates objects into two piles (CR 700.3).
#[derive(Clone, Copy)]
struct Piles<'a> {
    /// Who chooses one of them.
    chooser: &'a Value,
    /// The players who control the objects separated, when the text says so.
    whose: Option<&'a Value>,
    /// The picks are the face-up pile, shown to all, and the other pile stays face down.
    face_down: bool,
}

/// Whether `a` is "Selected" with no picking player (the controller's own pick).
fn selected_unbound(a: &Value, many: bool) -> bool {
    !many && field(a, "what").str() == Some("Selected") && field(a, "by").is_null()
}

impl<'a> Reads<'a> {
    /// One pick of `count` out of `from`, read as `r`, `prepared` or not, and kept by `id`.
    fn plain((r, prepared): (i64, bool), id: i64, from: &'a Value, count: &Value) -> Self {
        let many = many(count);
        Self { r, prepared, id, from, many, also: &[], enters: false, shown: None, each: None, piles: None, votes: false, share: Share::Apart }
    }
}

impl Reads<'_> {
    /// The results of every pick kept in the one set.
    fn all(&self) -> Vec<i64> {
        std::iter::once(self.r).chain(self.also.iter().copied()).collect()
    }

    fn result(&self, v: &Value) -> bool {
        let a = args(v);
        !self.prepared
            && !self.many
            && kind(v) == Some("Result")
            && field(a, "result").int() == Some(self.r)
            && field(a, "phase").str() == Some("After")
            && matches!(field(a, "index").int(), None | Some(0))
    }

    /// Whether `v` reads this pick's result; what the players of a loop acted on is what they picked.
    fn mine(&self, v: &Value) -> bool {
        args(v).int() == Some(self.r) && (kind(v) != Some("Affected") || self.each.is_some())
    }

    /// The kept set `v` names.
    fn names(&self, v: &Value) -> Option<Value> {
        let at = |id: i64| {
            let set = node(KEPT_SET, Value::Int(id));
            Some(if of_cards(self.from) { with(&set, CARDS, Value::Bool(true)) } else { set })
        };
        let mine = self.mine(v);
        match kind(v)? {
            "Prepared" if self.prepared && mine => at(self.id),
            "Selected" | "Affected" if !self.prepared && mine => at(self.id),
            "Unselected" if !self.prepared && mine => at(self.id + IDS),
            "One" if self.result(args(v)) => at(self.id),
            // What a permission to play the pick calls it (`player_rule::named`; CR 601.3).
            "Transition" if !self.prepared && !self.many && field(args(v), "result").int() == Some(self.r) => at(self.id),
            "Union" if !self.also.is_empty() && selections(v)? == self.all() => at(self.id),
            "Zone" if self.others(v) => at(self.id + IDS),
            "Zone" if self.piles.is_some() && in_pile(v) => at(self.id),
            _ => None,
        }
    }

    /// Whether `v` is the offered set without the one object picked ("all
    /// other creatures").
    fn others(&self, v: &Value) -> bool {
        let (a, b) = (args(v), args(self.from));
        if kind(self.from) != Some("Zone")
            || field(a, "kind") != field(b, "kind")
            || field(a, "scope") != field(b, "scope")
        {
            return false;
        }
        let f = field(a, "filter");
        let Some(parts) = (kind(f) == Some("AllOf")).then(|| args(f).arr()).flatten() else {
            return false;
        };
        let mine = |x: &&Value| {
            let n = args(x);
            kind(x) == Some("Not")
                && (kind(n) == Some("SameObject") && self.result(args(n))
                    || kind(n) == Some("InSet") && kind(args(n)) == Some("Affected") && self.names(args(n)).is_some())
        };
        let left: Vec<&Value> = parts.iter().filter(|x| !mine(x)).collect();
        let g = field(b, "filter");
        let whole = (kind(g) == Some("AllOf")).then(|| args(g).arr()).flatten();
        // Every player was offered what they control: together it is everyone's.
        let everyone = self.each.is_some_and(|(seats, _)| seats == Seats::All);
        let own = |x: &&Value| {
            let who = args(args(x));
            kind(x) == Some("ControlledBy") && kind(who) == Some("Bound")
                && self.each.is_some_and(|(_, k)| args(who).int() == Some(i64::from(k)))
        };
        left.len() + 1 == parts.len()
            && match (whole, left.as_slice()) {
                (Some(w), l) => w.iter().filter(|x| !(everyone && own(x))).collect::<Vec<_>>() == l,
                (None, [x]) => *x == g,
                _ => false,
            }
    }

    /// The members of the kept set the filter of the zone `v` names ("the creatures chosen this way")
    /// that pass the rest of the filter.
    fn in_kept(&self, v: &Value) -> Option<Value> {
        let (a, b) = (args(v), args(self.from));
        let same = |k: &str| field(a, k) == field(b, k);
        if kind(v) != Some("Zone") || kind(self.from) != Some("Zone") || !same("kind") || !same("scope") {
            return None;
        }
        crate::fields::consume(field(field(a, "scope"), "Shared"), "CR 608.2c: the zone the picks were made in, compared above");
        let f = field(a, "filter");
        let parts = (kind(f) == Some("AllOf")).then(|| args(f).arr()).flatten()?;
        let named = |x: &Value| {
            let of = args(x);
            let one = kind(x) == Some("InSet") && matches!(kind(of), Some("Selected" | "Unselected"));
            one.then(|| self.names(of)).flatten()
        };
        let at = parts.iter().position(|x| named(x).is_some())?;
        let mut left = parts.to_vec();
        let set = named(&left.remove(at))?;
        Some(kept_where(args(&set).clone(), &with(f, "args", Value::Arr(left))))
    }

    /// `v` with every read marked; `None` when it holds none.
    fn mark(&self, v: &Value) -> Option<Value> {
        let a = args(v);
        let whose = |x: &Value| args(x).clone();
        let bound = |x: &Value| {
            kind(x) == Some("Bound")
                && args(x).int().is_some_and(|b| {
                    self.each.is_some_and(|(_, k)| i64::from(k) == b)
                })
        };
        let picked_by_player = |x: &Value| {
            !self.prepared
                && self.each.is_some()
                && field(args(x), "what").str() == Some("Selected")
                && bound(field(args(x), "by"))
        };
        let new = match kind(v) {
            // CR 608.2c, 101.4: the one object this player of the loop chose, as it is now.
            Some("Earlier") if picked_by_player(v) => Some(with(
                &with(v, super::m1_thisway::EFFECT, Value::Int(self.id)),
                crate::lower::results::HOW,
                Value::Str("picked".into()),
            )),
            // CR 608.2c: "one of them" the optional choice just picked.
            Some("Earlier") if selected_unbound(a, self.many) => {
                Some(node(KEPT_ONE, Value::Int(self.id)))
            }
            Some("Matching") => self.names(field(a, "objects")).map(|k| {
                kept_where(whose(&k), field(a, "filter"))
            }),
            // CR 400.7, 608.2c: "that card", still in the zone it was picked in.
            Some("InZone") => self
                .names(field(a, "objects"))
                .and_then(|k| Some(kept_where(whose(&k), &still_in(field(a, "zone"))?))),
            // CR 608.2c, 608.2h: "that card's mana value / power / toughness / color count".
            Some("ObjectProperty") => self.prop_of_kept(a),
            // CR 608.2c: difference between two chosen objects' property (`Max(P0 - P1, P1 - P0)`).
            Some("Maximum") => self.pair_diff(a),
            // CR 608.2c: "if it's a creature card".
            Some("ObjectMatches") if self.result(field(a, "object")) => {
                Some(any_of(kept_where(Value::Int(self.id), field(a, "filter"))))
            }
            Some("Sacrifice") => self.given_up(a).map(|x| node("Sacrifice", x)),
            // CR 707.2: "become a copy of that card".
            Some("CopyOf") if !self.many && self.result(field(a, "object")) => {
                Some(with(v, "args", with(a, "object", node(KEPT_ONE, Value::Int(self.id)))))
            }
            Some("CopyOf")
                if !self.many
                    && kind(field(a, "object")) == Some("Earlier")
                    && field(args(field(a, "object")), "what").str() == Some("Selected") =>
            {
                Some(with(v, "args", with(a, "object", node(KEPT_ONE, Value::Int(self.id)))))
            }
            // CR 201.2a, 701.23a: "cards with the same name as the chosen card".
            Some("SharesNameWith") if !self.many && self.result(a) => {
                Some(node("SharesNameWith", node(KEPT_ONE, Value::Int(self.id))))
            }
            // CR 611.2a: a permission that lasts while the pick is in exile.
            None if v.get("WhileExiled").is_some_and(|x| self.result(x)) => {
                Some(obj(vec![("WhileExiled", node(KEPT_SET, Value::Int(self.id)))]))
            }
            _ => self.names(v).or_else(|| self.in_kept(v)),
        };
        if new.is_some() {
            crate::fields::read(v);
            return new;
        }
        self.mark_children(v)
    }

    fn mark_children(&self, v: &Value) -> Option<Value> {
        replace_members(v, &mut |_, x| self.mark(x))
    }

    /// `ObjectProperty(CurrentOrLastKnown, Power|Toughness|ManaValue|ColorCount, Result)`
    /// of the kept pick rewritten to `Aggregate(Sum, prop, KeptSet(id))`.
    fn prop_of_kept(&self, a: &Value) -> Option<Value> {
        if !self.result(field(a, "object")) {
            return None;
        }
        let ra = args(field(a, "object"));
        for k in ["index", "phase", "result"] {
            let _ = ra.get(k);
        }
        total(Value::Int(self.id), a)
    }

    /// The sacrifice `a` of a pile by those who control the objects separated: each sacrifices their own
    /// (CR 701.21a), so it is a sacrifice of the set by every player.
    fn given_up(&self, a: &Value) -> Option<Value> {
        let who = field(a, "players");
        let whose = match (self.piles, self.each) {
            (Some(p), _) => p.whose?,
            // Those who each picked among the permanents they control.
            (None, Some((seats, k))) => {
                let own = controllers(self.from).map(args)?;
                let theirs = kind(own) == Some("Bound") && args(own).int() == Some(i64::from(k));
                (theirs && crate::lower::players::seats(who).ok()? == seats).then_some(who)?
            }
            _ => return None,
        };
        let set = self.names(field(a, "objects"))?;
        if !field(a, "choose").is_null() || who != whose {
            return None;
        }
        // CR 701.21a: the controllers of the objects separated, compared above.
        for k in ["index", "slot"] {
            let _ = args(args(who)).get(k);
        }
        Some(with(&with(a, "objects", set), "players", node("All", Value::Null)))
    }

    /// Whether `v` still names the picks in a way [`Self::mark`] did not take.
    fn left(&self, v: &Value) -> bool {
        let a = args(v);
        let own = match kind(v) {
            Some("InPile") => self.piles.is_some(),
            Some("Prepared") => self.prepared && a.int() == Some(self.r),
            Some("Affected") => !self.prepared && self.mine(v),
            Some("Selected" | "Unselected" | "Observed" | "Recorded") => {
                !self.prepared && a.int().is_some_and(|r| r == self.r || self.also.contains(&r))
            }
            Some("Result" | "Transition") => {
                !self.prepared && field(a, "result").int() == Some(self.r)
            }
            _ => false,
        };
        own || match v {
            Value::Obj(m) => m.iter().any(|(_, x)| self.left(x)),
            Value::Arr(xs) => xs.iter().any(|x| self.left(x)),
            _ => false,
        }
    }
}

/// Whether `v` is every permanent in a chosen pile, all of them on the battlefield (CR 700.3).
fn in_pile(v: &Value) -> bool {
    let a = args(v);
    let f = field(a, "filter");
    let there = || field(field(a, "scope"), "Shared").str() == Some("Battlefield");
    kind(f) == Some("InPile") && args(f).is_null() && field(a, "kind").str() == Some("Permanent") && there()
}

/// Whether every object of the offered set `v` is a card and no permanent: cards of a player's zone,
/// or cards revealed or looked at (CR 108.2b).
fn of_cards(v: &Value) -> bool {
    match kind(v) {
        Some("Observed") => true,
        Some("Matching" | "InZone") => of_cards(field(args(v), "objects")),
        _ => player_cards(v),
    }
}

/// Whether `v` reads the kept set `id`.
fn holds(v: &Value, id: i64) -> bool {
    let a = args(v);
    match kind(v) {
        Some(KEPT_SET | KEPT_ONE) => a.int() == Some(id),
        Some(KEPT_WHERE) => field(a, "id").int() == Some(id),
        Some(_)
            if v.get(crate::lower::results::HOW).is_some()
                && v.get(super::m1_thisway::EFFECT).and_then(Value::int) == Some(id) =>
        {
            true
        }
        _ => match v {
            Value::Obj(m) => m.iter().any(|(_, x)| holds(x, id)),
            Value::Arr(xs) => xs.iter().any(|x| holds(x, id)),
            _ => false,
        },
    }
}

/// Lowers a choice at `ins[at]` and every instruction after it.
pub(crate) fn run(
    ins: &[Value],
    at: usize,
    base: usize,
) -> Option<(usize, Result<Vec<Effect>, Refusal>)> {
    if let Some(both) = may_suspect_payment(&ins[at..]).or_else(|| may_pick(&ins[at..])) {
        let copy = [&both, &ins[at + 2..]].concat();
        let since = crate::fields::mark();
        // What this form does not read keeps the reading it had.
        if let Some(out) = crate::fields::attempt(|| choice(&copy, 0, base)?.1.ok()) {
            crate::fields::read_rewritten(since, &Value::Arr(ins[at..at + 2].to_vec()), &Value::Arr(both.to_vec()));
            return Some((ins.len() - at, Ok(out)));
        }
    }
    let first = ins.get(at)?;
    let Some(mut copy) = each_picks_then_acts(first).or_else(|| gives_up_kinds(first)) else {
        if let Some(acts) = may_put_attacking(ins.get(at)?) {
            let before = &ins[at.saturating_sub(1)..at];
            let copy = [before, &acts, &ins[at + 1..]].concat();
            let since = crate::fields::mark();
            // What this form does not read keeps the reading it had.
            if let Some(out) = crate::fields::attempt(|| choice(&copy, before.len(), base)?.1.ok()) {
                crate::fields::read_rewritten(since, &ins[at], &Value::Arr(acts));
                return Some((ins.len() - at, Ok(out)));
            }
        }
        return choice(ins, at, base);
    };
    let acts = copy.len();
    copy.extend_from_slice(&ins[at + 1..]);
    let since = crate::fields::mark();
    let (_, out) = choice(&copy, 0, base)?;
    if out.is_ok() {
        crate::fields::read_rewritten(since, &ins[at], &Value::Arr(copy[..acts].to_vec()));
    }
    Some((ins.len() - at, out))
}

/// The member of a choice of one of each kind that says each object stands for one of them.
const ONCE: &str = "once";
/// The result such a choice is read by; no parser result of a pick is as high.
const GIVEN_UP: i64 = STEPS - 1;

/// "Sacrifices an artifact and a land" (`Together` of two sacrifices of one by the same player), alone or as all
/// that each player of a loop does, as the choice of one of each kind and the sacrifice of what was
/// chosen, all at once (CR 608.2d, 701.21a). `None` for any other instruction, and for more kinds than two.
fn gives_up_kinds(v: &Value) -> Option<Vec<Value>> {
    let one = match kind(v)? {
        "ForEachPlayer" => {
            plain_loop(args(v))?;
            match field(field(args(v), "body"), "instructions").arr()? {
                [one] => one,
                _ => return None,
            }
        }
        _ => v,
    };
    let op = (kind(one) == Some("Effect")).then(|| field(args(one), "operation"))?;
    let [a, b] = (kind(op) == Some("Together")).then(|| args(op).arr()).flatten()? else {
        return None;
    };
    let who = field(args(a), "players");
    let of = |s: &Value| {
        let (a, set) = (args(s), field(args(s), "objects"));
        let single = field(a, "choose").get("Exactly").and_then(constant) == Some(1);
        let there = field(field(args(set), "scope"), "Shared").str() == Some("Battlefield")
            && field(args(set), "kind").str() == Some("Permanent");
        (kind(s) == Some("Sacrifice") && single && field(a, "players") == who && kind(set) == Some("Zone") && there)
            .then(|| field(args(set), "filter").clone())
    };
    let kinds = Value::Arr(vec![of(a)?, of(b)?]);
    let by = (kind(who) == Some("One")).then(|| args(who).clone())?;
    let set = field(args(a), "objects");
    let theirs = node("ControlledBy", who.clone());
    let from = with(set, "args", with(args(set), "filter", theirs));
    let choice = obj(vec![
        ("constraints", Value::Arr(vec![obj(vec![("OneForEach", kinds)])])),
        ("count", obj(vec![("AsManyAsCan", node("Constant", Value::Int(2)))])),
        ("objects", from),
        ("player", by),
        (ONCE, Value::Bool(true)),
    ]);
    let act = |op: Value, r: i64| node("Effect", obj(vec![("operation", op), ("result", Value::Int(r))]));
    let choice = act(node("ChooseObjects", choice), GIVEN_UP);
    let choice = match kind(v)? {
        "ForEachPlayer" => {
            let body = obj(vec![("instructions", Value::Arr(vec![choice]))]);
            node("ForEachPlayer", with(args(v), "body", body))
        }
        _ => choice,
    };
    let given = obj(vec![
        ("objects", node("Selected", Value::Int(GIVEN_UP))),
        ("players", node("All", Value::Null)),
    ]);
    Some(vec![choice, act(node("Sacrifice", given), i64::from(u32::MAX))])
}

/// [`run`] of a choice, or a loop with nothing but one in its body.
fn choice(ins: &[Value], at: usize, base: usize) -> Option<(usize, Result<Vec<Effect>, Refusal>)> {
    let all = ins.len() - at;
    let inst = ins.get(at)?;
    let (inst, each) = match kind(inst)? {
        "ForEachPlayer" => {
            let [one] = field(field(args(inst), "body"), "instructions").arr()? else {
                return None;
            };
            (one, Some(plain_loop(args(inst))?))
        }
        _ => (inst, None),
    };
    let a = (kind(inst) == Some("Effect")).then(|| args(inst))?;
    let op = field(a, "operation");
    let r = field(a, "result").int();
    match kind(op)? {
        "SeparatePiles" if each.is_none() => Some((all, separated(args(op), r, &ins[at + 1..], base))),
        "Piles" => Some((all, by_piles(ins, args(op), each, (at, base))?)),
        // CR 701.38a: a vote for an object is a pick that each player makes, and counts.
        OBJECT => Some((all, chosen(args(op), r, &ins[at + 1..], (base, None, each), true))),
        "ChooseObjects" => {
            let x = args(op);
            let before = at.checked_sub(1).filter(|_| each.is_none());
            let Some((id, hand)) = before.and_then(|i| shown_hand(&ins[i])) else {
                let mut rest = ins[at + 1..].to_vec();
                let after = each.and_then(|e| rest.first().and_then(|v| each_moves(v, e, r)));
                if let (Some(one), Some(first)) = (&after, rest.first_mut()) {
                    *first = one.clone();
                }
                let since = crate::fields::mark();
                let out = chosen(x, r, &rest, (base, None, each), false);
                if let (Ok(_), Some(one), Some(first)) = (&out, &after, rest.first()) {
                    crate::fields::read_rewritten(since, one, first);
                }
                return Some((all, out));
            };
            // CR 701.20a, 608.2c: "from it": the cards shown are the hand itself.
            let from = field(x, "objects");
            let offered = in_hand(from, id, hand);
            let y = with(x, "objects", offered.clone());
            let since = crate::fields::mark();
            let whose = lower_set(hand).ok().and_then(|s| match s {
                ObjSet::Zone { players, .. } => players,
                _ => None,
            });
            let out = chosen(&y, r, &ins[at + 1..], (base, whose, None), false);
            if out.is_ok() {
                crate::fields::read_rewritten(since, from, &offered);
            }
            Some((all, out))
        }
        "WithSelections" if each.is_none() => {
            Some(match prepared_and_read(args(op), a, &ins[at + 1..], base) {
                Some(out) => (all, out),
                None => (1, prepared(args(op), a, base)),
            })
        }
        "PutCounters" | "RemoveCounters" => picked_counters(op, a, &ins[at + 1..], (base + at, each)),
        "PutSticker" | "PutStickers" if each.is_none() => Some((1, picked_for_a_sticker(op, a, base + at)?)),
        _ => None,
    }
}

/// A choice of one object or none (CR 608.2d), and what follows it: an `If` asking whether one
/// was paid for, or an instruction reading "one of them" (`Earlier Selected`, CR 608.2c).
fn may_pick(ins: &[Value]) -> Option<[Value; 2]> {
    let [may, next, ..] = ins else {
        return None;
    };
    let a = (kind(may) == Some("Optional") && kind(field(args(may), "decider")) == Some("AbilityController"))
        .then(|| args(may))?;
    let [pick] = field(field(a, "body"), "instructions").arr()? else {
        return None;
    };
    let choose = field(args(pick), "operation");
    let x = args(choose);
    let r = field(args(pick), "result").int()?;
    if kind(choose) != Some("ChooseObjects")
        || kind(field(x, "player")) != Some("AbilityController")
        || field(x, "constraints").arr().is_none_or(|c| !c.is_empty())
        || many(field(x, "count"))
    {
        return None;
    }
    let x = with(x, "count", one_of(false));
    let pick = with(pick, "args", with(args(pick), "operation", with(choose, "args", x)));
    let asked = field(args(next), "condition");
    if kind(next) == Some("If")
        && kind(asked) == Some("Outcome")
        && args(asked).str() == Some("CostPaid")
    {
        let taken = any_of(node("Selected", Value::Int(r)));
        return Some([pick, with(next, "args", with(args(next), "condition", taken))]);
    }
    fn uses_selected(v: &Value) -> bool {
        kind(v) == Some("Selected")
            || (kind(v) == Some("Earlier") && field(args(v), "what").str() == Some("Selected"))
    }
    fn reads_it(v: &Value) -> bool {
        match v {
            Value::Obj(m) => m.iter().any(|(_, w)| uses_selected(w) || reads_it(w)),
            Value::Arr(xs) => xs.iter().any(|w| uses_selected(w) || reads_it(w)),
            _ => false,
        }
    }
    if !reads_it(next) {
        return None;
    }
    let r = GIVEN_UP;
    let pick = with(&pick, "args", with(args(&pick), "result", Value::Int(r)));
    let test = node(
        "If",
        obj(vec![
            ("condition", any_of(node("Selected", Value::Int(r)))),
            ("then", obj(vec![("instructions", Value::Arr(vec![next.clone()]))])),
            ("otherwise", obj(vec![("instructions", Value::Arr(Vec::new()))])),
        ]),
    );
    Some([pick, test])
}

/// An optional payment of one object action of the event's group ("you may suspect one of the other
/// creatures", CR 701.60d): the pick over the group, then the action if one was picked.
fn may_suspect_payment(ins: &[Value]) -> Option<[Value; 2]> {
    let [pay, test, ..] = ins else {
        return None;
    };
    let a = (kind(pay) == Some("Effect")).then(|| args(pay))?;
    let op = field(a, "operation");
    let x = (kind(op) == Some("PayCost")).then(|| args(op))?;
    if field(x, "optional") != &Value::Bool(true)
        || kind(field(x, "player")) != Some("AbilityController")
    {
        return None;
    }
    let [part] = field(field(x, "cost"), "parts").arr()? else {
        return None;
    };
    let oa = part.get("ObjectAction")?;
    if field(oa, "action").str() != Some("Suspect") {
        return None;
    }
    let r = field(a, "result").int()?;
    let ta = (kind(test) == Some("If")).then(|| args(test))?;
    let cond = field(ta, "condition");
    if kind(cond) != Some("PaymentChosen") || args(cond).int() != Some(r) {
        return None;
    }
    let then = field(ta, "then");
    let mut actions = vec![node(
        "Effect",
        obj(vec![
            (
                "operation",
                node(
                    "KeywordEach",
                    obj(vec![
                        ("action", Value::Str("Suspect".into())),
                        ("actor", node("One", node("AbilityController", Value::Null))),
                        ("objects", node("Selected", Value::Int(r))),
                    ]),
                ),
            ),
            ("result", Value::Int(GIVEN_UP)),
        ]),
    )];
    actions.extend(field(then, "instructions").arr()?.iter().cloned());
    let test = node(
        "If",
        obj(vec![
            ("condition", any_of(node("Selected", Value::Int(r)))),
            ("then", obj(vec![("instructions", Value::Arr(actions))])),
            ("otherwise", field(ta, "otherwise").clone()),
        ]),
    );
    let filter = suspect_filter(field(oa, "objects"))?;
    let objects = node(
        "Matching",
        obj(vec![
            ("filter", filter),
            ("objects", node("EventGroup", Value::Null)),
        ]),
    );
    let choose = node(
        "ChooseObjects",
        obj(vec![
            ("constraints", Value::Arr(Vec::new())),
            ("count", obj(vec![("UpTo", node("Constant", Value::Int(1)))])),
            ("objects", objects),
            ("player", node("AbilityController", Value::Null)),
        ]),
    );
    let pick = node(
        "Effect",
        obj(vec![("operation", choose), ("result", Value::Int(r))]),
    );
    Some([pick, test])
}

/// The offered objects of "one of the other creatures" (CR 701.60d): a battlefield zone
/// filtered to objects other than the source that are in the event group, narrowed so that
/// an already suspected permanent is not offered.
fn suspect_filter(objects: &Value) -> Option<Value> {
    let z = args(objects);
    let ok_zone = kind(objects) == Some("Zone")
        && field(z, "kind").str() == Some("Permanent")
        && field(field(z, "scope"), "Shared").str() == Some("Battlefield");
    if !ok_zone {
        return None;
    }
    let f = field(z, "filter");
    let xs = (kind(f) == Some("AllOf")).then(|| args(f).arr())??;
    let mut other = None;
    let mut group = false;
    for x in xs {
        match kind(x)? {
            "Not" => {
                let inner = args(x);
                if kind(inner) == Some("SameObject") && kind(args(inner)) == Some("Source") {
                    other = Some(x.clone());
                } else {
                    return None;
                }
            }
            "InSet" if kind(args(x)) == Some("EventGroup") => group = true,
            _ => return None,
        }
    }
    if !group {
        return None;
    }
    let mut filter = vec![other?];
    filter.push(node("Not", node("State", Value::Str("Suspected".into()))));
    Some(node("AllOf", Value::Arr(filter)))
}

/// An optional put of a card from a hand as an attacking creature (CR 508.4) with more that the text says
/// of the attack or the card: a choice of one card or none, not a yes or no (CR 608.2d), then
/// what is done with it. What follows the put is done only when a card was chosen. `None` for
/// any other optional instruction, and for one that says only that the card attacks, which is lowered as it stands.
fn may_put_attacking(v: &Value) -> Option<Vec<Value>> {
    let a = (kind(v) == Some("Optional") && kind(field(args(v), "decider")) == Some("AbilityController"))
        .then(|| args(v))?;
    let [pick, acts @ ..] = field(field(a, "body"), "instructions").arr()? else {
        return None;
    };
    let choose = field(args(pick), "operation");
    let x = args(choose);
    let r = field(args(pick), "result").int()?;
    if kind(choose) != Some("ChooseObjects")
        || kind(field(x, "player")) != Some("AbilityController")
        || many(field(x, "count"))
    {
        return None;
    }
    let mv = field(args(acts.first()?), "operation");
    let to = field(args(mv), "destination");
    let states = field(field(to.get("Battlefield")?, "arrival"), "states").arr()?;
    let attacks = |s: &Value| {
        let when = field(field(s, "When"), "entry").get("states").and_then(Value::arr);
        s.get("Attacking").is_some() || when.is_some_and(|w| w.iter().any(|s| s.get("Attacking").is_some()))
    };
    let what = field(args(mv), "objects");
    if kind(mv) != Some("Move")
        || kind(what) != Some("Selected")
        || args(what).int() != Some(r)
        || !states.iter().any(attacks)
        || (acts.len() == 1 && states.len() == 1 && states[0].get("Attacking").is_some())
    {
        return None;
    }
    let one = node("Constant", Value::Int(1));
    let obj = |fields: Vec<(&str, Value)>| Value::Obj(fields.into_iter().map(|(k, v)| (k.to_owned(), v)).collect());
    let x = with(x, "count", obj(vec![("UpTo", one.clone())]));
    let pick = with(pick, "args", with(args(pick), "operation", with(choose, "args", x)));
    let mut acts = acts.to_vec();
    if let Some(either) = crate::lower::enter::when::by_card(&pick, &acts[0]) {
        acts[0] = either;
    }
    if acts.len() == 1 {
        return Some(vec![pick, acts.remove(0)]);
    }
    let test = node("Compare", obj(vec![("comparison", Value::Str("GreaterOrEqual".into())), ("value", one)]));
    let taken = node("Compare", obj(vec![("left", node("CountObjects", what.clone())), ("test", test)]));
    let body = |ins: Vec<Value>| obj(vec![("instructions", Value::Arr(ins))]);
    let then = node("If", obj(vec![("condition", taken), ("then", body(acts)), ("otherwise", body(Vec::new()))]));
    Some(vec![pick, then])
}

/// The instruction `ins[at]`, piles `x` made by one player or, in a loop, by `each`, and the choice of one
/// of them right after it; then the rest.
fn by_piles(
    ins: &[Value],
    x: &Value,
    each: Option<(Seats, u8)>,
    (at, base): (usize, usize),
) -> Option<Result<Vec<Effect>, Refusal>> {
    let after = ins.get(at + 1)?;
    let next = (kind(after) == Some("Effect")).then(|| field(args(after), "operation"))?;
    let next = (kind(next) == Some("ChoosePile")).then(|| args(next))?;
    let rest = &ins[at + 2..];
    Some(match each {
        None => one_separates((x, next), rest, (at, base)),
        Some(each) => {
            let by_all = field(args(&ins[at]), "players");
            each_separates((x, next), (by_all, each), rest, (at, base))
        }
    })
}

/// The whole hand of one player the instruction `x` reveals or has you look at, and its result (CR 701.20a, 701.20e).
fn shown_hand(x: &Value) -> Option<(i64, &Value)> {
    let a = (kind(x) == Some("Effect")).then(|| args(x))?;
    let op = field(a, "operation");
    let yours = kind(op) == Some("LookAt") && kind(field(args(op), "player")) == Some("AbilityController");
    let hand = (yours || kind(op) == Some("Reveal")).then(|| field(args(op), "objects"))?;
    let of = field(field(args(hand), "scope"), "Players");
    (kind(hand) == Some("Zone")
        && field(of, "zone").str() == Some("Hand")
        && kind(field(of, "players")) == Some("One")
        && kind(field(args(hand), "filter")) == Some("Any"))
    .then_some((field(a, "result").int()?, hand))
}

/// `v` with "the cards reveal `r` showed that are in the hand" named as that `hand`.
fn in_hand(v: &Value, r: i64, hand: &Value) -> Value {
    let a = args(v);
    let of = field(a, "objects");
    match kind(v) {
        Some("InZone")
            if field(a, "zone").str() == Some("Hand")
                && kind(of) == Some("Observed")
                && args(of).int() == Some(r) =>
        {
            hand.clone()
        }
        Some("Matching") => with(v, "args", with(a, "objects", in_hand(of, r, hand))),
        _ => v.clone(),
    }
}

/// Whether `there` is a place a pick may be asked to be able to go to: the one an instruction of
/// `rest` moves something to, or one a move knows (CR 608.2d, 400.6).
fn known_place(rest: &[Value], there: &Value) -> bool {
    rest.iter().any(|y| goes_to(y, there))
        || super::m1_t15::plain_arrival(there).is_some()
        || crate::lower::ability::destination(there).is_ok()
}

/// Whether an instruction in `v` moves something to the very place `there`.
fn goes_to(v: &Value, there: &Value) -> bool {
    any_node(v, &|v| kind(v) == Some("Move") && field(args(v), "destination") == there)
}

/// The move in the second loop `v` over the players `each` who picked `r`, when each moves what they
/// picked or left: "each chooses two cards and exiles the rest". All of it moves at one time (CR 101.4),
/// so it is one move of the whole set. "The one that player chose" is what each of them picked too.
fn each_moves(v: &Value, each: (Seats, u8), r: Option<i64>) -> Option<Value> {
    let a = (kind(v) == Some("ForEachPlayer")).then(|| args(v))?;
    let [one] = field(field(a, "body"), "instructions").arr()? else {
        return None;
    };
    let op = (kind(one) == Some("Effect")).then(|| field(args(one), "operation"))?;
    let what = (kind(op) == Some("Move")).then(|| field(args(op), "objects"))?;
    if plain_loop(a)? != each {
        return None;
    }
    let set = matches!(kind(what), Some("Selected" | "Unselected")) && args(what).int() == r;
    if set {
        return (!binds(op)).then(|| one.clone());
    }
    let (by, theirs) = (args(what), args(args(what)));
    let who = field(theirs, "chooser");
    let own = kind(what) == Some("One")
        && kind(by) == Some("ChosenBy")
        && field(theirs, "result").int() == r
        && kind(who) == Some("Bound")
        && args(who).int() == Some(i64::from(each.1));
    let op = with(op, "args", with(args(op), "objects", node("Selected", Value::Int(r?))));
    (own && !binds(&op)).then(|| with(one, "args", with(args(one), "operation", op)))
}

/// A loop over players in which each picks and then does something with what they picked, such as cards of
/// their hand that they put onto the battlefield, as the loop in which each picks
/// and then what is done, once, with all the picks (CR 101.4, 608.2d). Who may do it picks none in place of
/// not doing it. `None` when what is done names the player in a way the picks do not tell.
pub(in crate::lower) fn each_picks_then_acts(v: &Value) -> Option<Vec<Value>> {
    let a = (kind(v) == Some("ForEachPlayer")).then(|| args(v))?;
    plain_loop(a)?;
    let b = field(a, "binding").int()?;
    let me = |p: &Value| kind(p) == Some("Bound") && args(p).int() == Some(b);
    let body = |x: &Value| field(field(x, "body"), "instructions").arr().map(<[Value]>::to_vec);
    let whole = body(a)?;
    let may = match whole.as_slice() {
        [one] if kind(one) == Some("Optional") && me(field(args(one), "decider")) => Some(args(one)),
        _ => None,
    };
    let steps = may.map_or_else(|| Some(whole.clone()), body)?;
    let [pick, acts @ ..] = steps.as_slice() else {
        return None;
    };
    let choose = field(args(pick), "operation");
    let x = args(choose);
    // CR 611.2a: one player picks a card of each and may play it from then on, so one permission is over all the picks.
    let permits = !acts.is_empty() && acts.iter().all(|act| permission(field(args(act), "operation")));
    if acts.is_empty() || kind(choose) != Some("ChooseObjects") || !permits && !each_for_all(x, me) {
        return None;
    }
    // "They may": of a number that is not up to them, all or none is another choice than fewer.
    if may.is_some() && *field(x, "count") != Value::Str("AnyNumber".into()) && field(x, "count").get("UpTo").is_none() {
        return None;
    }
    let of_theirs = theirs(field(x, "objects"), me);
    let acts: Option<Vec<Value>> = acts.iter().map(|act| done_at_once(act, of_theirs, me)).collect();
    let alone = with(a, "body", obj(vec![("instructions", Value::Arr(vec![pick.clone()]))]));
    let mut out = vec![node("ForEachPlayer", alone)];
    out.extend(acts?);
    Some(out)
}

/// Whether each player `me` makes the choice `x`, one that can be made for all of them at once. One object at
/// most is a choice and a move of its own (`Effect::ChooseMove`), but for one at random: nobody is asked for
/// that, so whoever picks it, one is picked for each player (CR 608.2d).
fn each_for_all(x: &Value, me: impl Fn(&Value) -> bool) -> bool {
    let random = || field(x, "constraints").arr().is_some_and(|c| c.iter().any(|c| c.str() == Some("AtRandom")));
    (many(field(x, "count")) && me(field(x, "player"))) || random()
}

/// Whether every object of `v` is a card in a zone of the player `me`, who owns it (CR 400.1, 108.3).
fn theirs(v: &Value, me: impl Fn(&Value) -> bool) -> bool {
    let of = field(field(args(v), "scope"), "Players");
    let who = field(of, "players");
    kind(v) == Some("Zone") && kind(who) == Some("One") && me(args(who))
}

/// The move, or the reveal, `v` of what the player `me` picked, as one of what every player did.
fn done_at_once(v: &Value, of_theirs: bool, me: impl Fn(&Value) -> bool) -> Option<Value> {
    let op = (kind(v) == Some("Effect")).then(|| field(args(v), "operation"))?;
    if !matches!(kind(op), Some("Move" | "Reveal")) && !permission(op) {
        return None;
    }
    let (a, there) = (args(op), field(args(op), "destination"));
    let on = field(there, "Battlefield");
    let one = if of_theirs && me(field(field(on, "controller"), "Player")) {
        // Wrong lowering (scenario mutant `EachPickEntersUnderYou`, CR 110.2a).
        let whose = if crate::toggle::on("each-pick-enters-under-you") {
            obj(vec![("Player", Value::Obj(vec![("kind".into(), Value::Str("AbilityController".into()))]))])
        } else {
            Value::Str("Owner".into())
        };
        let on = with(on, "controller", whose);
        let a = with(a, "destination", with(there, "Battlefield", on));
        with(v, "args", with(args(v), "operation", with(op, "args", a)))
    } else {
        v.clone()
    };
    (!binds(&one)).then_some(one)
}

/// Whether the operation `op` lets a player play cards, and does nothing else.
fn permission(op: &Value) -> bool {
    let rule = |c: &Value| kind(c) == Some("PlayerRule") && args(c).get("PlayPermission").is_some();
    let all = field(args(op), "changes").arr();
    kind(op) == Some("CreateContinuousEffect") && all.is_some_and(|c| !c.is_empty() && c.iter().all(rule))
}

/// Whether `v` names the player a loop is at.
fn binds(v: &Value) -> bool {
    any_node(v, &|v| kind(v) == Some("Bound"))
}

/// A pick whose result the parser left unset is read only as "what this player chose"
/// (`Earlier Selected` by the loop's `Bound`), never by a result number.
fn pick_result(r: Option<i64>, each: bool) -> Result<i64, Refusal> {
    match r {
        Some(r) if (0..STEPS).contains(&r) => Ok(r),
        None | Some(4_294_967_295) if each => Ok(GIVEN_UP),
        _ => Err(shape("pick read")),
    }
}

/// A `ChooseObjects` with result `r`, then `rest`; `shown`: whose hand was revealed right before;
/// `each`: the loop it stands in alone; `votes`: each pick is a vote.
fn chosen(
    x: &Value,
    r: Option<i64>,
    rest: &[Value],
    (base, shown, each): (usize, Option<PlayerSet>, Option<(Seats, u8)>),
    votes: bool,
) -> Result<Vec<Effect>, Refusal> {
    let r = pick_result(r, each.is_some())?;
    let (mut at_random, mut enters, mut kinds, mut rule) = (false, false, None, None);
    for c in field(x, "constraints").arr().unwrap_or(&[]) {
        match (c.str(), c.get("CanMoveTo")) {
            (Some("AtRandom"), _) => at_random = !crate::toggle::on("pick-at-random-dropped"),
            // A hand with counters is no place a card is asked to be able to go to.
            (_, Some(to)) if (field(field(to, "destination"), "OwnersHand").get("counters"))
                .and_then(Value::arr).is_some_and(|n| !n.is_empty()) => return Err(constraint(c)),
            (_, Some(to)) => {
                let there = field(to, "destination");
                if !known_place(rest, there) {
                    return Err(constraint(c));
                }
                enters |= there.get("Battlefield").is_some();
                crate::fields::consume(to, "CR 608.2d, 400.6: a pick has to be able to go there");
            }
            _ if c.get("OneForEach").is_some() => kinds = field(c, "OneForEach").arr(),
            _ if rule.is_none() => rule = Some(together(c)?),
            _ => return Err(constraint(c)),
        }
    }
    let from = field(x, "objects");
    let must = field(x, "count").get("AsManyAsCan").is_some();
    let share = shared(x, kinds.is_some() && must);
    let reads = Reads { r, prepared: false, id: i64::from(KEPT) + r, from, many: many(field(x, "count")), also: &[], enters, shown, each, piles: None, votes, share };
    if let Some(kinds) = kinds {
        let sets = of_each(x, kinds, must).filter(|_| !at_random && rule.is_none()).ok_or_else(|| shape("pick for each"))?;
        return picked(field(x, "player"), (&one_of(must), false, None), (reads, sets), rest, base);
    }
    let (then, sets) = then_picks(x, r, rest);
    if then.is_empty() || at_random || rule.is_some() {
        let count = (field(x, "count"), at_random, rule);
        return picked(field(x, "player"), count, (reads, Vec::new()), rest, base);
    }
    let reads = Reads { also: &then, many: true, ..reads };
    let count = (field(x, "count"), false, None);
    let out = picked(field(x, "player"), count, (reads, sets), &rest[then.len()..], base);
    if out.is_ok() {
        for y in &rest[..then.len()] {
            crate::fields::consume(y, "CR 608.2d: one pick of several kinds, kept as one set");
        }
    }
    out
}

/// How the kinds that the choice `x` is of share an object; `each`: it is of one for each kind there is.
/// A permanent may be chosen for each of the kinds it is of, but given up only once; a card is chosen for one
/// kind, as the rulings of the cards that reveal some and choose one of each say (CR 608.2d).
fn shared(x: &Value, each: bool) -> Share {
    if matches!(field(x, ONCE), Value::Bool(true)) {
        return Share::Most;
    }
    // Wrong lowerings (scenario mutants): cards are chosen as permanents are; what was chosen for one kind is
    // not offered for the next.
    let there = permanents(field(x, "objects")) || crate::toggle::on("kinds-of-cards-shared");
    if each && there && !crate::toggle::on("kinds-chosen-apart") { Share::Again } else { Share::Apart }
}

/// Whether the objects of `set` are permanents: a set of them, or some of such a set.
fn permanents(set: &Value) -> bool {
    match kind(set) {
        Some("Zone") => field(args(set), "kind").str() == Some("Permanent"),
        Some("Matching") => permanents(field(args(set), "objects")),
        _ => false,
    }
}

/// "Separate these into two piles", then `rest`: the picks are one pile.
fn separated(
    x: &Value,
    r: Option<i64>,
    rest: &[Value],
    base: usize,
) -> Result<Vec<Effect>, Refusal> {
    let r = r.filter(|r| (0..STEPS).contains(r)).ok_or_else(|| shape("pick read"))?;
    let from = field(x, "objects");
    let face_down = one_face_down(field(x, "visibility"))?;
    let piles = Piles { chooser: field(x, "chooser"), whose: controllers(from), face_down };
    let apart = rest.first().and_then(both_moves);
    if let Some(moves) = apart {
        let whole: Vec<_> = moves.iter().chain(&rest[1..]).cloned().collect();
        let since = crate::fields::mark();
        let out = separated(x, Some(r), &whole, base);
        if out.is_ok() {
            let of = args(field(args(&rest[0]), "operation")).arr().unwrap_or(&[]);
            for (old, new) in of.iter().zip(&moves) {
                crate::fields::read_rewritten(since, old, field(args(new), "operation"));
            }
        }
        return out;
    }
    let reads = Reads { r, prepared: false, id: i64::from(KEPT) + r, from, many: true, also: &[], enters: false, shown: None, each: None, piles: Some(piles), votes: false, share: Share::Apart };
    picked(field(x, "separator"), (&any_number(), false, None), (reads, Vec::new()), rest, base)
}

/// Whether the piles are a face-down one and a face-up one, as the member `v` says.
fn one_face_down(v: &Value) -> Result<bool, Refusal> {
    if v.is_null() {
        return Ok(false);
    }
    match (field(v, "first").str(), field(v, "second").str()) {
        (Some("FaceDown"), Some("FaceUp")) | (Some("FaceUp"), Some("FaceDown")) => Ok(true),
        _ => Err(shape("pile face down")),
    }
}

/// The two moves of the instruction `x`, "put that pile there and the other there", one after the other.
fn both_moves(x: &Value) -> Option<Vec<Value>> {
    let op = (kind(x) == Some("Effect")).then(|| field(args(x), "operation"))?;
    let two = (kind(op) == Some("Together")).then(|| args(op).arr()).flatten()?;
    let of = |m: &Value, k: &str| kind(m) == Some("Move") && kind(field(args(m), "objects")) == Some(k);
    let [a, b] = two else {
        return None;
    };
    (of(a, "Selected") && of(b, "Unselected"))
        .then(|| two.iter().map(|m| with(x, "args", with(args(x), "operation", m.clone()))).collect())
}

/// One player separates objects into a face-up and a face-down pile, `x`, and a player chooses one, which
/// goes to its owners' hands, `next`; then `rest`.
fn one_separates(
    (x, next): (&Value, &Value),
    rest: &[Value],
    (at, base): (usize, usize),
) -> Result<Vec<Effect>, Refusal> {
    let who = field(x, "actor");
    let names: Vec<_> = field(x, "names").arr().unwrap_or(&[]).iter().filter_map(Value::str).collect();
    let two = constant(field(x, "count")) == Some(2) && names == ["face up", "face down"];
    if !two || kind(who) != Some("One") || !field(x, "chooser").is_null() {
        return Err(shape("piles"));
    }
    let plain = matches!(field(next, "random"), Value::Null | Value::Bool(false))
        && ["from", "object"].iter().all(|k| field(next, k).is_null())
        && field(next, "names").arr().is_none_or(<[Value]>::is_empty);
    if !plain || field(next, "then").str() != Some("OwnersHand") {
        return Err(shape("pile choice"));
    }
    let n = i64::try_from(at).ok().filter(|n| *n < IDS - STEPS - PLACED - 1).ok_or_else(|| shape("pick read"))?;
    let id = i64::from(KEPT) + STEPS + PLACED + n;
    // "An opponent chooses": the separator names which (CR 608.2d).
    let by = field(next, "actor");
    let chooser = match kind(by) {
        Some("OpponentsOf") => node("OneOf", by.clone()),
        Some("One") => args(by).clone(),
        _ => return Err(shape("pile choice")),
    };
    let there = obj(vec![("counters", Value::Arr(Vec::new())), ("states", Value::Arr(Vec::new()))]);
    let set = with(&node(KEPT_SET, Value::Int(id)), CARDS, Value::Bool(true));
    let taken = node("Move", obj(vec![("destination", obj(vec![("OwnersHand", there)])), ("objects", set)]));
    let mut then = vec![node("Effect", obj(vec![("operation", taken)]))];
    then.extend(rest.iter().cloned());
    let from = field(x, "objects");
    let piles = Piles { chooser: &chooser, whose: None, face_down: true };
    let reads = Reads { r: -1, prepared: false, id, from, many: true, also: &[], enters: false, shown: None, each: None, piles: Some(piles), votes: false, share: Share::Apart };
    picked(args(who), (&any_number(), false, None), (reads, Vec::new()), &then, base)
}

/// Each player of `by_all` separates objects of theirs into two piles, `x`, and one player chooses one
/// pile of each, `next`; then `rest`.
fn each_separates(
    (x, next): (&Value, &Value),
    (by_all, each): (&Value, (Seats, u8)),
    rest: &[Value],
    (at, base): (usize, usize),
) -> Result<Vec<Effect>, Refusal> {
    let (who, chooser) = (field(x, "actor"), field(next, "actor"));
    let nameless = |v: &Value| field(v, "names").arr().is_none_or(<[Value]>::is_empty);
    let two = constant(field(x, "count")) == Some(2) && nameless(x) && field(x, "chooser").is_null();
    if !two || kind(who) != Some("One") {
        return Err(shape("piles"));
    }
    let plain = matches!(field(next, "random"), Value::Null | Value::Bool(false))
        && ["then", "object"].iter().all(|k| field(next, k).is_null())
        && nameless(next);
    if !plain || kind(chooser) != Some("One") || field(next, "from") != by_all {
        return Err(shape("pile choice"));
    }
    let n = i64::try_from(at).ok().filter(|n| *n < IDS - STEPS - PLACED - 1).ok_or_else(|| shape("pick read"))?;
    let from = field(x, "objects");
    let whose = controllers(from).filter(|w| *w == who).map(|_| by_all);
    let piles = Piles { chooser: args(chooser), whose, face_down: false };
    let reads = Reads { r: -1, prepared: false, id: i64::from(KEPT) + STEPS + PLACED + n, from, many: true, also: &[], enters: false, shown: None, each: Some(each), piles: Some(piles), votes: false, share: Share::Apart };
    picked(args(who), (&any_number(), false, None), (reads, Vec::new()), rest, base)
}

/// The players the filter of the battlefield set `v` says control its objects.
fn controllers(v: &Value) -> Option<&Value> {
    let f = field(args(v), "filter");
    let by = |x: &&Value| kind(x) == Some("ControlledBy");
    match kind(f) {
        Some("AllOf") => args(f).arr()?.iter().find(by).map(args),
        _ => Some(f).filter(by).map(args),
    }
}

/// "Any number".
fn any_number() -> Value {
    Value::Str("AnyNumber".into())
}

/// "Up to one".
fn one_of(must: bool) -> Value {
    obj(vec![(if must { "AsManyAsCan" } else { "UpTo" }, node("Constant", Value::Int(1)))])
}

/// The selections `v` is: one's, or a union's.
pub(super) fn selections(v: &Value) -> Option<Vec<i64>> {
    match kind(v)? {
        "Selected" => Some(vec![args(v).int()?]),
        "Union" => args(v).arr()?.iter().map(|x| selections(x).filter(|l| l.len() == 1)).try_fold(
            Vec::new(),
            |mut all, l| {
                all.extend(l?);
                Some(all)
            },
        ),
        _ => None,
    }
}

/// "A creature card and/or a land card" of the choice `x`: the offered objects of each of `kinds`,
/// when up to one of each is chosen, or one of each there is (`must`, CR 609.3).
fn of_each(x: &Value, kinds: &[Value], must: bool) -> Option<Vec<ObjSet>> {
    let n = field(x, "count").get(if must { "AsManyAsCan" } else { "UpTo" }).and_then(constant)?;
    if i64::try_from(kinds.len()) != Ok(n) || kinds.iter().any(by_name) {
        return None;
    }
    let from = lower_set(field(x, "objects")).ok()?;
    kinds.iter().map(|k| narrowed(from.clone(), |f| both(f, filter(k).ok()?))).collect()
}

/// The choices right after `x`, result `r`, of one more object each, "from among them" but for the
/// objects chosen before: their results and what each is out of.
fn then_picks(x: &Value, r: i64, rest: &[Value]) -> (Vec<i64>, Vec<ObjSet>) {
    let (mut results, mut sets) = (vec![r], Vec::new());
    if field(x, "count").get("UpTo").and_then(constant) != Some(1) {
        return (Vec::new(), sets);
    }
    let next = |inst: &Value, before: &[i64]| {
        let a = (kind(inst) == Some("Effect")).then(|| args(inst))?;
        let y = field(a, "operation");
        let y = (kind(y) == Some("ChooseObjects")).then(|| args(y))?;
        let q = field(a, "result").int().filter(|q| (0..STEPS).contains(q))?;
        let set = field(y, "objects");
        let left = field(args(set), "objects");
        let goes = |c: &Value| {
            let there = c.get("CanMoveTo").map(|to| field(to, "destination"));
            there.is_some_and(|d| {
                // A card that can't enter is offered like the others, and when it is picked it goes with the rest
                // (CR 400.6): so each pick is made under the terms of the first.
                let all = d.get("Battlefield").is_none() || field(y, "constraints") == field(x, "constraints");
                all && known_place(rest, d)
            })
        };
        let same = field(y, "player") == field(x, "player")
            && field(y, "count") == field(x, "count")
            && field(y, "constraints").arr().unwrap_or(&[]).iter().all(goes)
            && kind(set) == Some("Matching")
            && kind(left) == Some("Difference")
            && selections(field(args(left), "excluding"))? == before
            && !by_name(set);
        let f = filter(field(args(set), "filter")).ok().filter(|_| same)?;
        let from = lower_set(field(args(left), "objects")).ok()?;
        Some((q, narrowed(from, |g| both(g, f))?))
    };
    for inst in rest {
        let Some((q, set)) = next(inst, &results) else {
            break;
        };
        results.push(q);
        sets.push(set);
    }
    results.remove(0);
    (results, sets)
}

/// What the constraint `c` says of all the picks together (CR 608.2d).
fn together(c: &Value) -> Result<PickRule, Refusal> {
    let prop = |v: &Value| v.str().and_then(named).filter(|p| matches!(p, Prop::Power | Prop::ManaValue));
    match c.str().or_else(|| c.get("OneForEachCardType")?.str()) {
        Some("DifferentNames") => return Ok(PickRule::DifferentNames),
        Some("All") => return Ok(PickRule::OneOfEachCardType),
        Some("Permanent") => return Ok(PickRule::OneOfEachPermanentType),
        _ => {}
    }
    if c.str() == Some("Unpicked") {
        if crate::toggle::on("unpicked-ignored") {
            return Ok(PickRule::Different(Prop::Power));
        }
        return Ok(PickRule::Unpicked);
    }
    if let Some(p) = c.get("DifferentProperty").and_then(prop) {
        return Ok(PickRule::Different(p));
    }
    let t = c.get("TotalProperty").filter(|t| field(t, "comparison").str() == Some("LessOrEqual"));
    match t.and_then(|t| Some((prop(field(t, "property"))?, field(t, "amount")))) {
        Some((p, n)) => Ok(PickRule::TotalAtMost(p, number(n)?)),
        None => Err(constraint(c)),
    }
}

fn constraint(c: &Value) -> Refusal {
    let k = c.str().or_else(|| c.obj().and_then(|m| m.first()).map(|(k, _)| k.as_str()));
    format!("SelectionConstraint::{}", k.unwrap_or("?"))
}

/// Counters taken off picked objects, or a counter put on one of several objects, or by an opponent on a creature of theirs (CR 608.2d):
/// the objects the counters may go on are the one step of a selection, and the counters go on what it
/// picked. `None` for counters nobody picks an object for, and for the one permanent the ability's
/// controller picks (`ability::unions`). That every player picks a permanent for a counter stays
/// refused: the picks of all players are kept as one set, and a permanent that two of them chose
/// would get one counter in place of two (CR 101.4).
/// Whether `v` contains a 2-object `pair_diff_prop` read of result `r`.
fn has_pair_diff(v: &Value, r: i64) -> bool {
    any_node(v, &|v| {
        kind(v) == Some("Maximum") && pair_diff_prop(args(v), r).is_some()
    })
}

/// `Max(P(res[0]) - P(res[1]), P(res[1]) - P(res[0]))` over a 2-object pick: rewritten to
/// `Aggregate(Maximum, P, KeptSet(id)) - Aggregate(Minimum, P, KeptSet(id))`.
fn pair_diff_prop(a: &Value, r: i64) -> Option<Value> {
    let [lhs, rhs] = a.arr()? else {
        return None;
    };
    let sub_pair = |v: &Value| -> Option<(Value, i64, i64)> {
        if kind(v) != Some("Subtract") {
            return None;
        }
        let [x, y] = args(v).arr()? else {
            return None;
        };
        let prop_of = |e: &Value| -> Option<(Value, i64)> {
            if kind(e) != Some("ObjectProperty") {
                return None;
            }
            let ea = args(e);
            if field(ea, "information").str() != Some("CurrentOrLastKnown") {
                return None;
            }
            let o = field(ea, "object");
            if kind(o) != Some("Result") || field(args(o), "result").int() != Some(r) {
                return None;
            }
            Some((field(ea, "property").clone(), field(args(o), "index").int()?))
        };
        let ((p1, i1), (p2, i2)) = (prop_of(x)?, prop_of(y)?);
        (p1 == p2 && matches!(p1.str(), Some("Power" | "Toughness" | "ManaValue")))
            .then_some((p1, i1, i2))
    };
    let ((p1, a0, a1), (p2, b0, b1)) = (sub_pair(lhs)?, sub_pair(rhs)?);
    (p1 == p2 && ((a0 == 0 && a1 == 1 && b0 == 1 && b1 == 0) || (a0 == 1 && a1 == 0 && b0 == 0 && b1 == 1)))
        .then_some(p1)
}

impl Reads<'_> {
    fn pair_diff(&self, a: &Value) -> Option<Value> {
        let prop = pair_diff_prop(a, self.r)?;
        let agg = |which: &str| {
            node(
                "Aggregate",
                obj(vec![
                    ("aggregation", Value::Str(which.into())),
                    ("property", prop.clone()),
                    ("objects", node(KEPT_SET, Value::Int(self.id))),
                ]),
            )
        };
        Some(node("Subtract", Value::Arr(vec![agg("Maximum"), agg("Minimum")])))
    }
}

/// Whether `v` reads `Selected(r)` anywhere, or what the players of a loop (`each`) acted on, `Affected(r)`.
fn reads_selected(v: &Value, r: i64, each: bool) -> bool {
    any_node(v, &|v| {
        (kind(v) == Some("Selected") || each && kind(v) == Some("Affected")) && args(v).int() == Some(r)
    })
}

/// The pick of what the counters of `op` go on or come off, one player's or that of each player of the loop
/// `each`, then the counters and what reads the picks later. A permanent that can have no counter is the one
/// picked all the same (CR 101.4, 608.2c, 614.17).
fn picked_counters(
    op: &Value,
    inst: &Value,
    rest: &[Value],
    (at, each): (usize, Option<(Seats, u8)>),
) -> Option<(usize, Result<Vec<Effect>, Refusal>)> {
    use crate::lower::ability::one_of_yours;
    let x = args(op);
    let off = kind(op) == Some("RemoveCounters");
    let list = if off { "removals" } else { "placements" };
    let Some([p]) = field(x, list).arr() else {
        return None;
    };
    let (sel, on) = (field(p, "selection"), field(p, "recipients"));
    if null(Some(sel)) || kind(on) != Some("Objects") {
        return None;
    }
    let r = field(inst, "result").int();
    let read_later = r.is_some_and(|r| !rest.is_empty() && rest.iter().any(|v| reads_selected(v, r, each.is_some())));
    // A loop in which nothing reads the picks later is the loop's own (`players`).
    if each.is_some() && !read_later {
        return None;
    }
    match one_of_yours(p) {
        Ok(Some(_)) if !off && !read_later => return None,
        Ok(_) => {}
        Err(e) => return Some((1, Err(e))),
    }
    if read_later {
        let r = r?;
        let to = with(on, "args", node("Selected", Value::Int(r)));
        let put = with(&with(p, "recipients", to), "selection", Value::Null);
        let put = with(op, "args", with(x, list, Value::Arr(vec![put])));
        let act = node("Effect", with(inst, "operation", put));
        let mut after = Vec::with_capacity(1 + rest.len());
        after.push(act);
        after.extend_from_slice(rest);
        let n = i64::try_from(at).ok()?;
        if n >= IDS - STEPS - PLACED - 1 {
            return Some((1 + rest.len(), Err(shape("pick read"))));
        }
        let id = i64::from(KEPT) + STEPS + PLACED + n;
        let reads = Reads { each, ..Reads::plain((r, false), id, args(on), field(sel, "count")) };
        let since = crate::fields::mark();
        let out = picked(
            field(sel, "player"),
            (field(sel, "count"), false, None),
            (reads, Vec::new()),
            &after,
            at,
        );
        if out.is_ok() {
            crate::fields::read_rewritten(since, op, field(args(&after[0]), "operation"));
        }
        return Some((1 + rest.len(), out));
    }
    let to = with(on, "args", node("Prepared", Value::Int(0)));
    let put = with(&with(p, "recipients", to), "selection", Value::Null);
    let put = with(op, "args", with(x, list, Value::Arr(vec![put])));
    acted_on(
        op,
        (field(sel, "player"), field(sel, "count"), args(on)),
        node("Effect", with(inst, "operation", put)),
        at,
    )
    .map(|out| (1, out))
}

/// The sticker `op` puts on one object of a zone, not named: whoever puts it picks the object first (CR 608.2d). `None`
/// for an object the text names.
fn picked_for_a_sticker(op: &Value, inst: &Value, at: usize) -> Option<Result<Vec<Effect>, Refusal>> {
    let x = args(op);
    let on = field(x, "objects");
    if kind(on) != Some("Zone") {
        return None;
    }
    let put = with(op, "args", with(x, "objects", node("Prepared", Value::Int(0))));
    let one = one_of(true);
    acted_on(op, (crate::lower::sticker::by(field(x, "actor")), &one, on), node("Effect", with(inst, "operation", put)), at)
}

/// The pick by the player `by` of `count` objects out of `from`, then `act`, the instruction `op` was, on them.
fn acted_on(
    op: &Value,
    (by, count, from): (&Value, &Value, &Value),
    act: Value,
    at: usize,
) -> Option<Result<Vec<Effect>, Refusal>> {
    let after = [act];
    let n = i64::try_from(at).ok()?;
    if n >= IDS - STEPS - PLACED - 1 {
        return Some(Err(shape("pick read")));
    }
    let id = i64::from(KEPT) + STEPS + PLACED + n;
    let reads = Reads::plain((0, true), id, from, count);
    let since = crate::fields::mark();
    let out = picked(by, (count, false, None), (reads, Vec::new()), &after, at);
    if out.is_ok() {
        crate::fields::read_rewritten(since, op, field(args(&after[0]), "operation"));
    }
    Some(out)
}

/// A `WithSelections`: each step's pick in order, then the action.
fn prepared(
    x: &Value,
    inst: &Value,
    base: usize,
) -> Result<Vec<Effect>, Refusal> {
    let steps = field(x, "steps").arr().unwrap_or(&[]);
    let action = node("Effect", with(inst, "operation", field(x, "action").clone()));
    let since = crate::fields::mark();
    let mut out = steps_from(steps, 0, std::slice::from_ref(&action), base);
    if out.is_ok() {
        crate::fields::read_rewritten(since, field(x, "action"), field(args(&action), "operation"));
    }
    // CR 709.5f: a locked door is unlocked, so a Room with none is not offered.
    if let Ok([Effect::Pick(p), Effect::UnlockDoor(_)]) = out.as_deref_mut()
        && let ObjSet::Zone { filter, .. } = &mut p.from
        // Scoped wrong lowering (CR 709.5f): every Room is offered.
        && !crate::toggle::on("door-picked-of-any-room")
    {
        let open = [Designation::LeftUnlocked, Designation::RightUnlocked].map(Filter::Designated);
        *filter = and(filter.clone(), Filter::Not(Box::new(Filter::AllOf(open.into()))));
    }
    out
}

/// A `WithSelections` that moves cards of a player's zone, or cards revealed, and every instruction of `rest` after it,
/// when one of them names what it moved: the move keeps its cards (CR 608.2c).
fn prepared_and_read(
    x: &Value,
    inst: &Value,
    rest: &[Value],
    base: usize,
) -> Answer<Vec<Effect>> {
    let steps = field(x, "steps").arr()?;
    let cards = |s| player_cards(field(s, "objects")) || super::shown_set::shown(field(s, "objects"));
    steps.iter().all(cards).then_some(())?;
    let r = field(inst, "result").int()?;
    let act = node("Effect", with(inst, "operation", field(x, "action").clone()));
    let list = kept::later(rest, u64::try_from(r).ok()?, &act)?;
    // Test-only wrong lowering (CR 608.2c): nothing after the move knows its cards.
    if crate::toggle::on("earlier-chosen-move-forgotten") {
        for x in rest {
            crate::fields::consume(x, "CR 608.2c: the wrong lowering forgets the cards");
        }
        return Some(prepared(x, args(&act), base));
    }
    let act = kept::keep(&act, r);
    let since = crate::fields::mark();
    let out = prepared(x, args(&act), base).and_then(|mut out| {
        out.extend(instructions_at(&list, base + out.len())?);
        Ok(out)
    });
    if out.is_ok() {
        for (old, new) in rest.iter().zip(&list) {
            crate::fields::read_rewritten(since, old, new);
        }
    }
    Some(out)
}

fn steps_from(
    steps: &[Value],
    i: i64,
    rest: &[Value],
    base: usize,
) -> Result<Vec<Effect>, Refusal> {
    let Some((step, later)) = steps.split_first() else {
        return instructions_at(rest, base);
    };
    let mut kinds = None;
    let must = field(step, "count").get("AsManyAsCan").is_some();
    let rule = match field(step, "constraints").arr().unwrap_or(&[]) {
        [] => None,
        [c] if c.get("OneForEach").is_some() => {
            kinds = field(c, "OneForEach").arr();
            // "Choose a creature card with mana value 1, then do the same for 2 and 3": one that is
            // there has to be chosen (CR 608.2d), so data that says up to three is refused.
            if !must && kinds.is_some_and(|k| k.iter().any(by_number)) {
                return Err(shape("pick for each number"));
            }
            None
        }
        [c] => Some(together(c)?),
        [c, ..] => return Err(constraint(c)),
    };
    let chooser = field(step, "chooser");
    let you = node("AbilityController", Value::Null);
    let (by, at_random) = match (chooser.str(), chooser.get("Players")) {
        (Some("Chance"), _) => (&you, true),
        (_, Some(p)) if kind(p) == Some("One") => (args(p), false),
        (_, Some(_)) => return Err(shape("pick by several players")),
        _ => return Err(format!("SelectionChooser::{}", chooser.str().unwrap_or("?"))),
    };
    // Each step's own picks are marked in the steps after it and the action.
    let r = field(step, "binding").int().ok_or_else(|| shape("pick read"))?;
    let id = i64::from(KEPT) + STEPS + i;
    let mut reads = Reads::plain((r, true), id, field(step, "objects"), field(step, "count"));
    if !later.is_empty() {
        return Err(shape("pick in several steps"));
    }
    if let Some(pp) = field(step, "count").get("PerPlayer") {
        if at_random || rule.is_some() || kinds.is_some() {
            return Err(shape("pick count"));
        }
        let seats = per_player_seats(field(pp, "players"))?;
        let each_count = field(pp, "each");
        let from_bf = per_player_from(reads.from, 0).ok_or_else(|| shape("pick count"))?;
        reads.each = Some((seats, 0));
        reads.many = true;
        reads.from = &from_bf;
        let since = crate::fields::mark();
        let out = picked(by, (each_count, false, None), (reads, Vec::new()), rest, base);
        if out.is_ok() {
            crate::fields::read_rewritten(since, field(step, "objects"), &from_bf);
        }
        return out;
    }
    if let Some(kinds) = kinds {
        let sets = of_each(step, kinds, must).filter(|_| !at_random).ok_or_else(|| shape("pick for each"))?;
        return picked(by, (&one_of(must), false, None), (reads, sets), rest, base);
    }
    picked(by, (field(step, "count"), at_random, rule), (reads, Vec::new()), rest, base)
}

/// The seats of a `Count::PerPlayer` step (`All`, `OpponentsOf(AbilityController)`, or
/// `OthersThan(AbilityController)`).
fn per_player_seats(p: &Value) -> Result<Seats, Refusal> {
    match kind(p) {
        Some("All") if null(Some(args(p))) => Ok(Seats::All),
        Some("OpponentsOf" | "OthersThan") if kind(args(p)) == Some("AbilityController") => {
            Ok(Seats::Opponents)
        }
        _ => Err(shape("pick count")),
    }
}

/// Restricts battlefield `Zone` object set `from` to permanents controlled by `Bound(b)`.
fn per_player_from(from: &Value, b: i64) -> Option<Value> {
    if kind(from) != Some("Zone") {
        return None;
    }
    let a = args(from);
    if field(a, "scope").get("Shared").and_then(Value::str) != Some("Battlefield") {
        return None;
    }
    let ctl = node(
        "ControlledBy",
        node("One", node("Bound", Value::Int(b))),
    );
    let old = field(a, "filter");
    let filt = if kind(old) == Some("Any") {
        ctl
    } else {
        node("AllOf", Value::Arr(vec![old.clone(), ctl]))
    };
    Some(node("Zone", with(a, "filter", filt)))
}

/// The `sets` one is taken from at random to be destroyed: "destroy one of them at random" takes one that is not
/// indestructible (CR 702.12b, rulings of 2018-04-27 and 2022-10-07). "Choose one at random. Destroy it" takes any
/// (ruling of 2018-01-19), and one of several targets, `from`, is taken from all that are still legal (rulings of
/// 2008-05-01 and 2009-10-01).
fn destructible(sets: Vec<ObjSet>, from: &Value, rest: &[Value]) -> Result<Vec<ObjSet>, Refusal> {
    let op = rest.first().map(|x| field(args(x), "operation"));
    let any = op.and_then(kind) != Some("Destroy") || super::m1_t5::names_target_or_share(from);
    // Wrong lowering (scenario mutant `ChanceDestroysIndestructible`, CR 702.12b).
    if any || crate::toggle::on("chance-destroys-indestructible") {
        return Ok(sets);
    }
    let not = Filter::Not(Box::new(Filter::Keyword(gx_ir::keyword::Keyword::Indestructible)));
    let can_be = |s| narrowed(s, |f| Some(Filter::AllOf(vec![f, not.clone()])));
    sets.into_iter().map(can_be).collect::<Option<_>>().ok_or_else(|| shape("pick set"))
}

/// The pick and the instructions of `rest`, each read of it marked. `sets`: what each pick kept as
/// one set is out of, the first in place of `reads.from` unless `reads.also` counts the others.
fn picked(
    by: &Value,
    (count, at_random, rule): (&Value, bool, Option<PickRule>),
    (reads, mut sets): (Reads<'_>, Vec<ObjSet>),
    rest: &[Value],
    base: usize,
) -> Result<Vec<Effect>, Refusal> {
    let whole = Value::Arr(rest.to_vec());
    let pair = has_pair_diff(&whole, reads.r);
    let marked = reads.mark(&whole).unwrap_or(whole);
    if reads.left(&marked) {
        return Err(shape("pick read"));
    }
    // A pick nothing reads means a word of the text was lost.
    if !holds(&marked, reads.id) && !holds(&marked, reads.id + IDS) {
        return Err("Operation::ChooseObjects".into());
    }
    let by = player_ref(by)?;
    if sets.len() == reads.also.len() {
        sets.insert(0, lower_set(reads.from)?);
    }
    if reads.enters {
        let enter = |s| narrowed(s, |f| Some(restrict_to_permanent(f)));
        sets = sets.into_iter().map(enter).collect::<Option<_>>().ok_or_else(|| shape("pick set"))?;
    }
    if at_random && reads.prepared {
        sets = destructible(sets, reads.from, rest)?;
    }
    let whole = rest_of(&reads, &marked, sets.len())?;
    // CR 201.4: inside a token's ability a card's name is read as the token's own, so a pick by
    // name would offer nothing.
    if by_name(reads.from) {
        return Err(shape("pick name"));
    }
    if at_random && rule.is_some() {
        return Err(shape("pick at random with a rule"));
    }
    if !sets.iter().all(|s| open(s, by, at_random, reads.shown)) {
        return Err(shape("pick set"));
    }
    let id = |n: i64| u8::try_from(n).map_err(|_| shape("pick read"));
    let (n, up_to) = counted(count)?;
    let several = matches!(sets[..], [ObjSet::Union(_), ..]);
    let mut sets = sets.into_iter();
    let from = sets.next().ok_or_else(|| shape("pick set"))?;
    let pair_from = pair.then(|| from.clone());
    let (keep, left) = (id(reads.id)?, id(reads.id + IDS)?);
    let up = reads.piles.is_some_and(|p| p.face_down).then(|| {
        // Wrong lowering (scenario mutant): the pile that is face down is shown.
        let down = crate::toggle::on("piles-show-the-face-down-one");
        Effect::Reveal(ObjSet::Moved(if down { left } else { keep }))
    });
    let (first, chosen) = match reads.piles {
        Some(p) => pile_choice(p, &reads, &from, base + 1 + usize::from(up.is_some()))?,
        None => (None, None),
    };
    let pick = Effect::Pick(Box::new(Pick {
        by,
        from,
        also: sets.collect(),
        share: reads.share,
        whole,
        n,
        up_to,
        at_random,
        rule,
        keep,
        rest: (chosen.is_some() || holds(&marked, reads.id + IDS)).then_some(left),
        each: reads.each,
        pile: chosen.is_some(),
        votes: reads.votes,
    }));
    // Wrong lowering (scenario mutant `PilesNameChooserFirst`, CR 608.2c): who will choose is named first.
    let mut out: Vec<Effect> = if crate::toggle::on("piles-name-chooser-first") {
        first.into_iter().chain([pick]).chain(up).chain(chosen).collect()
    } else {
        [pick].into_iter().chain(up).chain(first).chain(chosen).collect()
    };
    let since = crate::fields::mark();
    let list = marked.arr().unwrap_or(&[]);
    out.extend(instructions_at(list, base + out.len())?);
    // CR 608.2c (ruling 2025-11-17): a 2-object difference pick does nothing if fewer than 2 can be chosen.
    if let Some(pair_from) = pair_from {
        let cond = Cond::Compare(Num::Count(Box::new(pair_from)), Cmp::Ge, Num::Fixed(2));
        out = vec![Effect::If { cond, then: out, otherwise: Vec::new() }];
    }
    // A card of several zones enters attached to the source alone, read before this lane.
    if several && out.iter().any(|e| matches!(e, Effect::PutAttached { .. })) {
        return Err(shape("pick attached"));
    }
    for (o, n) in rest.iter().zip(list) {
        crate::fields::read_rewritten(since, o, n);
    }
    Ok(out)
}

/// The filter a later instruction tests the rest with, when it names only some of the rest
/// ("destroy all creatures except ..." names the group that is hit, not the group offered; CR 608.2c).
/// `None` when no read narrows the rest to a group of its own.
fn rest_filter(v: &Value, id: i64) -> Option<Value> {
    let a = args(v);
    if kind(v) == Some(KEPT_WHERE) && field(a, "id").int() == Some(id) {
        let f = field(a, "filter");
        // A still-in-a-zone test ("in exile") is the zone read, not a filter of a group of objects.
        return (kind(f) != Some("InZone")).then(|| f.clone());
    }
    match v {
        Value::Obj(m) => m.iter().find_map(|(_, x)| rest_filter(x, id)),
        Value::Arr(xs) => xs.iter().find_map(|x| rest_filter(x, id)),
        _ => None,
    }
}

/// Whether the marked rest reads rest `id` with more than one filter, which one set cannot hold.
fn several_rest_filters(v: &Value, id: i64, first: &Value) -> bool {
    let a = args(v);
    if kind(v) == Some(KEPT_WHERE) && field(a, "id").int() == Some(id) {
        let f = field(a, "filter");
        return kind(f) != Some("InZone") && f != first;
    }
    match v {
        Value::Obj(m) => m.iter().any(|(_, x)| several_rest_filters(x, id, first)),
        Value::Arr(xs) => xs.iter().any(|x| several_rest_filters(x, id, first)),
        _ => false,
    }
}

/// The group the rest is drawn from: the offered set itself, or, when a later instruction tests the
/// rest with another filter ("all creatures except ..."), the offered zone with that filter in place
/// of the offered one. `None` when the two filters are the same. Refuses when the text tests the
/// rest with several different filters (CR 608.2c).
fn rest_group(reads: &Reads<'_>, marked: &Value) -> Result<Option<ObjSet>, Refusal> {
    let id = reads.id + IDS;
    let Some(hit) = rest_filter(marked, id) else {
        return Ok(None);
    };
    if several_rest_filters(marked, id, &hit) {
        return Err(shape("pick rest filters"));
    }
    let from = args(reads.from);
    if kind(reads.from) != Some("Zone") {
        return Err(shape("pick rest filters"));
    }
    if field(from, "filter") == &hit {
        return Ok(None);
    }
    let whole = with(reads.from, "args", with(from, "filter", hit));
    lower_set(&whole).map(Some)
}

/// What "the rest" of a pick is out of: all that was offered, of whatever kind (CR 608.2c), or the
/// group a later instruction names as hit. `None` when nothing reads the rest, or it is out of the
/// one set and no later instruction names a different group.
fn rest_of(reads: &Reads<'_>, marked: &Value, sets: usize) -> Result<Option<ObjSet>, Refusal> {
    let group = rest_group(reads, marked)?;
    if sets < 2 || !holds(marked, reads.id + IDS) {
        return Ok(group);
    }
    match reads.share {
        Share::Again => match group {
            Some(whole) => Ok(Some(whole)),
            None => lower_set(reads.from).map(Some),
        },
        _ if group.is_some() => Ok(group),
        _ => Err(shape("pick read")),
    }
}

/// The choice of one of the piles `reads` keeps, out of the objects `from`: the effect `at` of the body,
/// after the naming of the player who chooses when the controller picks one (CR 608.2c, 700.3).
fn pile_choice(
    p: Piles<'_>,
    reads: &Reads<'_>,
    from: &ObjSet,
    at: usize,
) -> Result<(Option<Effect>, Option<Effect>), Refusal> {
    let (first, by) = crate::lower::players::chosen::one_of(p.chooser, at)?;
    let id = |n: i64| u8::try_from(n).map_err(|_| shape("pick read"));
    let choice = ChoosePile {
        by,
        chosen: id(reads.id)?,
        other: id(reads.id + IDS)?,
        each: reads.each.map(|(seats, k)| (seats, k, from.clone())),
    };
    Ok((first, Some(Effect::ChoosePile(Box::new(choice)))))
}

/// How many are picked, and whether fewer may be (CR 609.3).
fn counted(c: &Value) -> Result<(Option<gx_ir::value::Value>, bool), Refusal> {
    if c.str() == Some("AnyNumber") {
        return Ok((None, true));
    }
    for (k, up_to) in [("UpTo", true), ("Exactly", false), ("AsManyAsCan", false)] {
        if let Some(n) = c.get(k).filter(|n| !null(Some(n))) {
            return Ok((Some(number(n)?), up_to));
        }
    }
    Err(shape("pick count"))
}

/// Whether the count `c` lets more than one be picked.
fn many(c: &Value) -> bool {
    !["UpTo", "Exactly", "AsManyAsCan"].iter().any(|k| {
        c.get(k).is_some_and(|n| kind(n) == Some("Constant") && args(n).int() == Some(1))
    })
}

/// Both tests.
fn both(f: Filter, g: Filter) -> Option<Filter> {
    Some(match f {
        Filter::Any => g,
        f => Filter::AllOf(vec![f, g]),
    })
}

/// The objects of `s` with its test changed by `f`: of those that can be put onto the battlefield,
/// the permanent cards (CR 400.6), or those of one kind.
fn narrowed(s: ObjSet, f: impl FnOnce(Filter) -> Option<Filter>) -> Option<ObjSet> {
    Some(match s {
        ObjSet::Moved(k) => ObjSet::MovedWhere(k, Box::new(f(Filter::Any)?)),
        ObjSet::MovedWhere(k, g) => ObjSet::MovedWhere(k, Box::new(f(*g)?)),
        ObjSet::Zone { zone, players, filter } => ObjSet::Zone { zone, players, filter: f(filter)? },
        _ => return None,
    })
}

/// Whether the test `v` compares a number of the object.
fn by_number(v: &Value) -> bool {
    kind(v) == Some("Property")
        || kind(v) == Some("AllOf") && args(v).arr().is_some_and(|l| l.iter().any(by_number))
}

/// Whether the set `v` tests a card name.
fn by_name(v: &Value) -> bool {
    any_node(v, &|v| kind(v) == Some("Name"))
}

/// Whether `by` can see every object of `s` to pick among them: no library, and
/// no hand but their own and the one `shown` right before, unless nobody chooses.
fn open(
    s: &ObjSet,
    by: gx_ir::filter::PlayerRef,
    at_random: bool,
    shown: Option<PlayerSet>,
) -> bool {
    match s {
        ObjSet::Zone { zone: Zone::Library, .. } => false,
        ObjSet::Zone { zone: Zone::Hand, players, .. } => {
            at_random
                || *players == Some(PlayerSet::One(by))
                || shown.is_some() && *players == shown
        }
        ObjSet::Union(v) => v.iter().all(|s| open(s, by, at_random, shown)),
        ObjSet::ChosenUpTo(_) | ObjSet::Found(_) | ObjSet::RunWord => false,
        _ => true,
    }
}
