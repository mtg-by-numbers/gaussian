//! `gx-front::lower::xrun`: an "X target" object word past eight
//! places (CR 601.2c, 107.3a; design 05 "X-bounded target word past eight places").
//!
//! The last target spec of a spell or an activated ability with no modes (CR 602.2b: an
//! ability's targets are chosen as a spell's) is an object word with
//! `count: Exactly(AnnouncedX)`, no chooser, constraints or division, and every effect is one
//! `routine::word` gathers on it: lowered to one `UpTo(base, 0)` place, a `TargetCount` and
//! `ObjSet::RunWord` for each `Targets(p)`, `p` the word's slot. Each spec before it is one
//! fixed target ("target player", "target creature you control") and keeps its own place, so
//! the word's place is the last and its picks follow it (CR 115.1, 601.2c). A word printed
//! before those specs is lowered as if it stood last ([`moved`]), so its picks are chosen
//! after them. Any other shape keeps the eight-place spread.
//!
//! The effects on the word: destroy, tap, untap, skip the next untap, counters, doubling the
//! counters of each, damage to each from another place or the source, a move to another zone
//! (a shuffle into the library only of cards one player owns: the controller, or the player a
//! place before the word names), a put onto the battlefield (also attached), a phase-out or an airbend, a token
//! copy of each pick, a continuous effect, a branch of them, a choice between lists of them, and any of
//! these whose moved cards a later instruction names (`Effect::Kept`; #4344, `on_word`). Beside them
//! a body may hold any effect that names neither the word nor its place: a draw, a life change
//! (of a player another place names too), tokens, a scry, a delayed trigger, or a count of the
//! cards the word's act moved (`beside`). Counters on those of a tapped word that a filter takes are one loop over the word (`of_tapped`).
//!
//! The same lowering takes a spell's lone "up to X target" or "any number of target"
//! object word (#4344), and an activated or a triggered ability's too (a trigger's picks:
//! `gx-core::control::trigger::run`). The count's flags say how many picks the run holds:
//!
//! "Any target" (CR 115.4) is such a word too, when all that is done to its picks is damage (`gathers`).
//!
//! | Word | `min_x` | `max_x` | Picks (CR) |
//! |---|---|---|---|
//! | "X target" | yes | yes | exactly X (601.2c, 107.3a) |
//! | "up to X target" | no | yes | 0 to X, `DONE` ends them (601.2c) |
//! | "any number of target" | no | no | 0 or more, `DONE` ends them (115.1d, 601.2c) |
//! | "up to N target", N read from the game ([`read`]) | no | no | 0 to N, `DONE` ends them (601.2c, 603.3d) |
//! | "N target" of a triggered ability, N read | yes | no | exactly N, or the ability is removed (603.3d) |
//!
//! A word whose number is read from the game (`lanes::m1_t4_read`) keeps that number as
//! the body's `read`, over the one place: the engine reads it once, as the spell is cast or
//! the ability is activated or put on the stack, and sizes the run by it.

use crate::json::Value;
use crate::lower::lanes::Answer;
use crate::lower::lanes::m1_t4_read::{self, in_event, names};
use crate::lower::node;
use crate::lower::total_word::{self, MARK, body_mut, field_mut, inner, mark};
use crate::lower::total_word::{Shared, Var, total_of, variable, variable_with};
use gx_ir::ability::Ability;
use gx_ir::effect::{
    Body, Destination, Effect, KeywordAct, Recipient, Target, TargetBase, TargetCount, TargetForm,
    TargetKind, TargetTotal, TotalCap, TotalProp,
};
use gx_ir::filter::{Filter, ObjRef, ObjSet, Relation};
use gx_ir::library::{Chosen, Dest, Library};
use gx_ir::value::Value as Num;

/// What the picks of a word are summed or compared by, and how (CR 601.2c).
pub(in crate::lower) type Total = (TotalProp, TotalCap);

/// The key that marks the union standing for the run word's picks.
pub(in crate::lower) const RUN: &str = "x_run_word";

/// The count of `t`, the spec at slot `p`, when it is an object word this lane keeps as one
/// place: whether no fewer than X are chosen, and whether no more than X are (module table).
pub(in crate::lower) fn word(t: &Value, p: i64) -> Option<(bool, bool)> {
    let (min_x, max_x) = match variable(t)? {
        Var::ExactX => (true, true),
        Var::UpToX => (false, true),
        Var::Any => (false, false),
    };
    (names_objects(t) && t.get("slot").and_then(Value::int) == Some(p)).then_some((min_x, max_x))
}

/// Whether the spec `t` names objects, or objects and players ("any target", CR 115.4).
fn names_objects(t: &Value) -> bool {
    let kind = t.get("kind");
    if let Some(specs) = kind.and_then(|k| k.get("Union")).and_then(Value::arr) {
        return !specs.is_empty() && specs.iter().all(names_objects);
    }
    kind.is_some_and(|k| k.get("Object").is_some() || k.str() == Some("DamageRecipient"))
}

/// Replaces each reference to the word (slot `p`) in `v` with the run word's mark.
pub(in crate::lower) fn rewrite(v: &mut Value, p: i64) {
    if v.get("kind").and_then(Value::str) == Some("Targets")
        && v.get("args").and_then(Value::int) == Some(p)
    {
        let mut u = node("Union", Value::Arr(vec![node("Targets", Value::Int(0))]));
        if let Value::Obj(o) = &mut u {
            o.push((MARK.into(), Value::Bool(true)));
            o.push((RUN.into(), Value::Bool(true)));
        }
        *v = u;
        return;
    }
    match v {
        Value::Arr(a) => a.iter_mut().for_each(|x| rewrite(x, p)),
        Value::Obj(o) => o.iter_mut().for_each(|(k, x)| {
            // The recipients of damage dealt to "any target" are the bare word (CR 115.4), not a set of objects.
            let bare = k == "recipients" && x.get("kind").and_then(Value::str) == Some("Targets");
            rewrite(x, p);
            if bare && x.get(RUN).is_some() {
                *x = node("Objects", core::mem::replace(x, Value::Null));
            }
        }),
        _ => {}
    }
}

/// The object with the members `xs`.
fn object(xs: Vec<(&str, Value)>) -> Value {
    Value::Obj(xs.into_iter().map(|(k, v)| (k.into(), v)).collect())
}

/// The body of the instructions `xs`.
fn steps(xs: Vec<Value>) -> Value {
    object(vec![("instructions", Value::Arr(xs))])
}

/// The instruction `act` once for each pick of the word (slot `p`), which it names by the loop's binding.
fn for_each(p: i64, act: Value) -> Value {
    let of = vec![
        ("binding", Value::Int(0)),
        ("objects", node("Targets", Value::Int(p))),
        ("body", steps(vec![act])),
    ];
    node("ForEachObject", object(of))
}

/// Where the instructions of a rewritten body stand: each one's place, and the way to its arguments.
type Rewrote = Vec<(usize, &'static [&'static str])>;

/// "Prevent all combat damage X target creatures would deal this turn" in the instructions of ability
/// arguments `x`: the prevention, which names the word (slot `p`) as the set of its sources, as one loop
/// over the word that names each pick (CR 608.2f, 615.1). One that is also about damage dealt to them stays
/// as it is: it takes two rows of the shield table for each.
fn of_prevented(x: &mut Value, p: i64, rewrote: &mut Rewrote) -> Option<()> {
    fn name(v: &mut Value, p: i64) -> bool {
        let is = |v: &Value, k: &str| v.get("kind").and_then(Value::str) == Some(k);
        let of = v
            .get("args")
            .filter(|of| is(v, "InSet") && is(of, "Targets"));
        if of.and_then(|of| of.get("args")).and_then(Value::int) == Some(p) {
            *v = node("SameObject", node("Bound", Value::Int(0)));
            return true;
        }
        match v {
            Value::Arr(xs) => xs.iter_mut().fold(false, |any, x| name(x, p) | any),
            Value::Obj(m) => m.iter_mut().fold(false, |any, (_, x)| name(x, p) | any),
            _ => false,
        }
    }
    let Value::Arr(list) = field_mut(field_mut(x, "body")?, "instructions")? else {
        return None;
    };
    for (k, i) in list.iter_mut().enumerate() {
        let mut act = i.clone();
        let op = field_mut(&mut act, "args").and_then(|a| field_mut(a, "operation"));
        let Some(op) =
            op.filter(|o| o.get("kind").and_then(Value::str) == Some("CreateReplacement"))
        else {
            continue;
        };
        let event = field_mut(field_mut(op, "args")?, "event")?;
        if event.get("Damage").is_some() && name(event, p) {
            *i = for_each(p, act);
            rewrote.push((k, &["args", "body", "instructions", "0", "args"]));
        }
    }
    Some(())
}

/// "Put a stun counter on each of those creatures you don't control" after "tap X target creatures" in
/// the instructions of ability arguments `x`: the counters on what a zone's filter takes of the group the
/// tapping of the word (slot `p`) names, as one loop over the word that tests each pick (CR 608.2c, 608.2f).
/// The place of each instruction it rewrote goes to `rewrote`, for [`credit_looped`].
fn of_tapped(x: &mut Value, p: i64, rewrote: &mut Rewrote) -> Option<()> {
    let Value::Arr(list) = field_mut(field_mut(x, "body")?, "instructions")? else {
        return None;
    };
    let named = |v: &Value, k: &str, n: &Value| {
        v.get("kind").and_then(Value::str) == Some(k) && v.get("args") == Some(n)
    };
    let word = Value::Int(p);
    let op = |i: &Value, k: &str| {
        let op = i.get("args")?.get("operation")?;
        (op.get("kind")?.str() == Some(k)).then(|| op.get("args").cloned())?
    };
    let taps = |i: &Value| {
        let all = named(op(i, "SetTapped")?.get("objects")?, "Targets", &word);
        i.get("args")?.get("result").filter(|_| all).cloned()
    };
    let (at, group) = list
        .iter()
        .enumerate()
        .find_map(|(k, i)| Some((k, taps(i)?)))?;
    let those = |f: &Value| {
        let of = f
            .get("args")
            .filter(|_| f.get("kind").and_then(Value::str) == Some("InSet"));
        of.is_some_and(|of| named(of, "Recorded", &group) || named(of, "Targets", &word))
    };
    for (k, i) in list.iter_mut().enumerate().skip(at + 1) {
        let deals = op(i, "DealDamage");
        let Some(mut put) = op(i, "PutCounters").or_else(|| deals.clone()) else {
            continue;
        };
        let one = if deals.is_some() {
            &mut put
        } else {
            let Value::Arr(places) = field_mut(&mut put, "placements")? else {
                return None;
            };
            let [one] = places.as_mut_slice() else {
                continue;
            };
            one
        };
        let Some((to, mut all, mut tests)) = battlefield_all_of(one) else {
            continue;
        };
        let n = tests.len();
        tests.retain(|f| !those(f));
        if tests.len() + 1 != n {
            continue;
        }
        *field_mut(&mut all, "args")? = Value::Arr(tests);
        let each = node("Bound", Value::Int(0));
        *to = node("One", each.clone());
        let mut act = i.clone();
        *field_mut(
            field_mut(field_mut(&mut act, "args")?, "operation")?,
            "args",
        )? = put;
        // Wrong lowering (CR 608.2c): each of those tapped, whatever else the text asks of it.
        let filter = if crate::toggle::on("each-tapped-of-any-kind") {
            object(vec![("kind", Value::Str("Any".into()))])
        } else {
            all
        };
        let test = object(vec![("object", each), ("filter", filter)]);
        let branch = object(vec![
            ("condition", node("ObjectMatches", test)),
            ("then", steps(vec![act])),
            ("otherwise", steps(Vec::new())),
        ]);
        *i = for_each(p, node("If", branch));
        rewrote.push((k, &TAPPED));
    }
    Some(())
}

/// Extracts the mutable `recipients.args` `Zone`, its `AllOf` filter, and that filter's test list
/// when `one` targets permanents on the battlefield.
fn battlefield_all_of(one: &mut Value) -> Option<(&mut Value, Value, Vec<Value>)> {
    if one.get("recipients")?.get("kind")?.str() != Some("Objects") {
        return None;
    }
    let to = field_mut(field_mut(one, "recipients")?, "args")?;
    let z = to.get("args")?;
    if to.get("kind")?.str() != Some("Zone")
        || z.get("kind")?.str() != Some("Permanent")
        || z.get("scope")?.get("Shared")?.str() != Some("Battlefield")
    {
        return None;
    }
    let all = z.get("filter")?.clone();
    if all.get("kind")?.str() != Some("AllOf") {
        return None;
    }
    let Value::Arr(tests) = all.get("args")?.clone() else {
        return None;
    };
    Some((to, all, tests))
}

/// The member of `v` at `path` ("0" is the first item of a list), which credits no read (`crate::fields`).
fn member<'a>(v: &'a Value, path: &[&str]) -> Option<&'a Value> {
    path.iter().try_fold(v, |v, k| match v {
        Value::Obj(m) => m.iter().find(|(n, _)| n == k).map(|(_, v)| v),
        Value::Arr(xs) => xs.get(k.parse::<usize>().ok()?),
        _ => None,
    })
}

/// The way from the loop [`of_tapped`] writes to the arguments of the act inside its test.
const TAPPED: [&str; 9] = [
    "args",
    "body",
    "instructions",
    "0",
    "args",
    "then",
    "instructions",
    "0",
    "args",
];

/// Credits what the lowering since `since` read of the acts [`of_tapped`] and [`of_prevented`] put inside a
/// loop, at the instructions `rewrote` of `out`, to the same instructions of `a` (#3536). Call it once
/// `out` has lowered.
fn credit_looped(since: crate::fields::Mark, a: &Value, out: &Value, rewrote: &Rewrote) {
    fn step<'a>(mut v: &'a Value, k: usize, then: &[&str]) -> Option<&'a Value> {
        while member(v, &["kind"]).and_then(Value::str) == Some("WithPresentation") {
            v = member(v, &["args", "ability"])?;
        }
        let i = member(v, &["args", "body", "instructions", &k.to_string()])?;
        member(i, then)
    }
    for &(k, way) in rewrote {
        if let (Some(o), Some(c)) = (step(a, k, &["args"]), step(out, k, way)) {
            crate::fields::read_rewritten(since, o, c);
        }
    }
}

/// Whether `e` acts on the run word with a set op `routine::word` gathers: one batch
/// over the picks (CR 608.2f). A move (CR 400.6), a put onto the battlefield (CR 110.2a),
/// a phase-out (CR 702.26a) or an airbend, a token copy of each pick (CR 707.2)
/// and a continuous effect (CR 611.2c: it affects the objects it names as it resolves)
/// are each one act per pick, as is a branch whose arms hold nothing else (CR 608.2c). A
/// shuffle into libraries takes the run word only when every pick is the controller's
/// own card or every pick one target player's (`own`): the compile step shuffles that
/// one library once (CR 701.24a). Damage from another place or the source to each pick
/// (CR 120.3) and doubling the counters of each (CR 701.10e) are one act per pick too. The
/// word's place is `p`: no other member may name it.
fn on_word(e: &Effect, own: bool, p: u8) -> bool {
    let w = |s: &ObjSet| *s == ObjSet::RunWord;
    match e {
        Effect::Destroy(s)
        | Effect::DestroyNoRegen(s)
        | Effect::Tap(s)
        | Effect::Untap(s)
        | Effect::SkipNextUntap(s)
        | Effect::CountersWhole(s, ..)
        | Effect::AddCounters { on: s, .. } => w(s),
        Effect::DamageFrom {
            source,
            to: Recipient::Objects(ObjSet::RunWord),
            amount,
        } => !names_word(&format!("{source:?} {amount:?}"), p),
        // CR 601.2d: to each pick its share of the amount divided over them.
        Effect::Damage {
            to: Recipient::Objects(ObjSet::RunWord),
            amount: Num::Share(i),
        } => *i == p,
        Effect::Damage {
            to: Recipient::Objects(ObjSet::RunWord),
            amount,
        } => !names_word(&format!("{amount:?}"), p),
        Effect::Move(s, d) => w(s) && (own || *d != Destination::LibraryShuffled),
        Effect::Continuous(c) => c.on == Recipient::Objects(ObjSet::RunWord),
        Effect::CreateTokenCopiesEach(k) => w(&k.of),
        // CR 608.2c, 608.2f: "for each of them, ...", the body once per pick.
        Effect::ForEachObject(x) => {
            // The word's picks, or those and other targets of the body.
            let with_others = matches!(&x.set, ObjSet::Union(v) if v.first() == Some(&ObjSet::RunWord)
                && v[1..].iter().all(|s| matches!(s, ObjSet::One(ObjRef::Target(i)) if *i < p)));
            (w(&x.set) || with_others) && !names_word(&format!("{:?}", x.body), p)
        }
        Effect::KeywordAct(a) => {
            matches!(&**a, KeywordAct::PhaseOut(s) | KeywordAct::AirbendEach(s) | KeywordAct::BecomeBlocked(s) if w(s))
        }
        Effect::Library(l) => matches!(&**l, Library::Put {
            from: Chosen::Set(s),
            to: Dest::Battlefield | Dest::BattlefieldUnderOwner | Dest::BattlefieldTurned(_),
            ..
        } if w(s)),
        Effect::If {
            cond,
            then,
            otherwise,
        } => {
            // CR 611.2e: "those permanents are 4/4 creatures" is on what the put before it makes.
            let arrives = |v: &[Effect], i: usize| {
                i > 0
                    && matches!(&v[i], Effect::Continuous(c) if matches!(c.on, Recipient::Objects(ObjSet::Entering(_))))
            };
            let arm = |v: &[Effect]| (0..v.len()).all(|i| on_word(&v[i], own, p) || arrives(v, i));
            !names_word(&format!("{cond:?}"), p) && !then.is_empty() && arm(then) && arm(otherwise)
        }
        // CR 608.2d, 105.1: "become the colour of your choice": one choice for the picks, and
        // each list of instructions acts on them.
        Effect::ChooseAmong(lists) => lists
            .iter()
            .all(|l| !l.is_empty() && l.iter().all(|e| on_word(e, own, p))),
        // CR 303.4i, 608.2f: cards put onto the battlefield attached to an object of its own place.
        Effect::PutAttached { set, host, .. } => w(set) && !names_word(&format!("{host:?}"), p),
        // CR 608.2c: what the act moved is kept for a later instruction.
        Effect::Kept(_, e) => on_word(e, own, p),
        // CR 608.2d: "you may attach them": one yes for the picks.
        Effect::May(v) => !v.is_empty() && v.iter().all(|e| on_word(e, own, p)),
        _ => false,
    }
}

/// Whether the debug text `t` of an IR member names the run word, a share of a divided
/// amount, or a target at place `p` or past it (the word's place; the run's picks have no
/// place of their own). The places before `p` are the body's other targets.
fn names_word(t: &str, p: u8) -> bool {
    let past = t.split("Target(").skip(1).any(|r| {
        let n = r.split(')').next().and_then(|n| n.parse::<u8>().ok());
        n.is_none_or(|n| n >= p)
    });
    past || t.contains("RunWord") || t.contains("Share(")
}

/// Whether `e` may stand beside the word's effects: it names neither the run word nor
/// the word's place `p` (a later instruction may read the cards the word's act moved, CR
/// 608.2c; it may name the body's other targets, CR 115.1), so it is the same act on one
/// place as on eight. A choice of objects is not taken: the compile step refuses it
/// beside a gathered word, so it keeps the spread.
fn beside(e: &Effect, p: u8) -> bool {
    let t = format!("{e:?}");
    !t.starts_with("Choose") && !names_word(&t, p)
}

/// Whether every card the word may pick has one owner the shuffle can name (CR 108.3): the
/// controller (`Owner(You)`), or the player another target at a place before `p` names
/// (`Owner(TargetPlayer(k))`), as `routine::word` reads them.
fn owned(f: &Filter, p: u8) -> bool {
    match f {
        Filter::Owner(Relation::You) => true,
        Filter::Owner(Relation::TargetPlayer(k)) => *k < p,
        Filter::AllOf(parts) => parts.iter().any(|f| owned(f, p)),
        _ => false,
    }
}

/// Whether `b`, whose word is at place `p`, acts on the run word and holds only effects
/// `routine::word` gathers on it (a top-level effect on the set, or a branch of them) or
/// effects beside them; any other body keeps the old spread.
fn supported(b: &Body, p: u8) -> bool {
    gathers(&b.effects, b.targets.get(usize::from(p)), p)
}

/// [`supported`] for `effects` alone, the word's spec `t` at place `p`: a body's, or one
/// mode's of a modal spell whose last word it is (CR 700.2c; `modeword::run_mode`).
pub(in crate::lower) fn gathers(effects: &[Effect], t: Option<&Target>, p: u8) -> bool {
    let own = t.is_some_and(|t| owned(&t.filter, p));
    // CR 115.4, 120.1: of what a word that names players too can be told, only damage is.
    let any = t.is_some_and(|t| matches!(t.kind, TargetKind::UpTo(TargetBase::Any, _)));
    let deals = |e: &Effect| matches!(e, Effect::Damage { .. } | Effect::DamageFrom { .. });
    let on_word = |e: &Effect, own: bool, p: u8| on_word(e, own, p) && (!any || deals(e));
    effects.iter().any(|e| on_word(e, own, p))
        && effects.iter().all(|e| on_word(e, own, p) || beside(e, p))
}

/// The ability `a` lowered with its variable word as one place and a run word,
/// or `None` when `a` is not that shape (it keeps the spread).
pub(in crate::lower) fn ability(a: &Value) -> Option<Ability> {
    lone(a, None)
        .or_else(|| moved(a))
        .or_else(|| one_or_more(a))
}

/// A word printed before other targets (CR 115.1, 601.2c): lowered as if it stood last, where its picks are
/// kept and chosen after the other places. `None` for any other shape.
fn moved(a: &Value) -> Option<Ability> {
    let since = crate::fields::mark();
    let (out, q) = word_last(a)?;
    let lowered = lone(&out, None)?;
    crate::fields::read_rewritten(since, a, &out);
    // The specs changed places, so each is credited against where it went.
    let (old, new) = (specs_of(a)?, specs_of(&out)?);
    for (i, t) in old.iter().enumerate() {
        let j = match i.cmp(&q) {
            core::cmp::Ordering::Less => i,
            core::cmp::Ordering::Equal => new.len() - 1,
            core::cmp::Ordering::Greater => i - 1,
        };
        crate::fields::read_rewritten(since, t, new.get(j)?);
        // CR 115.3: "other" than the word is written on the word, which is chosen after it.
        if i != q
            && let Some(f) = t.get("filter")
        {
            consume_word_apart(f, i64::try_from(q).ok()?);
        }
    }
    Some(lowered)
}

/// The target specs of `a`, an ability with no modes.
fn specs_of(a: &Value) -> Option<&[Value]> {
    let mut x = a;
    while x.get("kind").and_then(Value::str) == Some("WithPresentation") {
        x = x.get("args")?.get("ability")?;
    }
    x.get("args")?.get("announcement")?.get("targets")?.arr()
}

/// Whether `f` is "not one of the targets of word `q`".
fn apart_from(f: &Value, q: i64) -> bool {
    total_word::not_in_set_targets(f) == Some(q)
}

/// Marks the "not one of the word" atom of the filter `f` of another spec as read.
fn consume_word_apart(f: &Value, q: i64) {
    let atoms = match f.get("kind").and_then(Value::str) {
        Some("AllOf") => f.get("args").and_then(Value::arr).unwrap_or(&[]),
        _ => core::slice::from_ref(f),
    };
    for x in atoms.iter().filter(|x| apart_from(x, q)) {
        crate::fields::consume(x, "CR 115.3: kept on the word's own filter");
    }
}

/// `a` with its one variable word moved behind the other specs, and the slot it had; each later reference to
/// a target moves with it, and "other than the word" of another spec becomes "not that target" of the word.
fn word_last(a: &Value) -> Option<(Value, usize)> {
    let mut out = a.clone();
    let args = field_mut(inner(&mut out)?, "args")?;
    let specs = args.get("announcement")?.get("targets")?.arr()?;
    let n = specs.len();
    let mut words = (0..n).filter(|&i| variable(&specs[i]).is_some());
    let (q, more) = (words.next()?, words.next());
    // Each spec stands at its own slot, as every lane asks.
    let placed =
        |(i, t): (usize, &Value)| t.get("slot").and_then(Value::int) == i64::try_from(i).ok();
    if !specs.iter().enumerate().all(placed) {
        return None;
    }
    // A word with a total keeps the places of the spread, which hold it (CR 601.2c).
    if more.is_some() || q + 1 == n || summed(&specs[q], false).is_some() {
        return None;
    }
    let map = total_word::Map::moved(i64::try_from(q).ok()?, i64::try_from(n).ok()?);
    let Value::Obj(fields) = args else {
        return None;
    };
    for (key, v) in fields.iter_mut() {
        if key == "announcement" {
            let Value::Arr(list) = field_mut(v, "targets")? else {
                return None;
            };
            let word = list.remove(q);
            list.push(word);
            for (j, t) in list.iter_mut().enumerate() {
                *field_mut(t, "slot")? = Value::Int(i64::try_from(j).ok()?);
                total_word::rewrite(field_mut(t, "filter")?, &map);
            }
            keep_apart(list)?;
        } else {
            total_word::rewrite(v, &map);
        }
    }
    Some((out, q))
}

/// Moves "other than the word" from each spec before the word, `list`'s last, to the word's filter as "not that
/// target": the word is chosen after them (CR 115.3).
fn keep_apart(list: &mut [Value]) -> Option<()> {
    let (word, others) = list.split_last_mut()?;
    let last = i64::try_from(others.len()).ok()?;
    for (j, o) in others.iter_mut().enumerate() {
        // Wrong lowering (CR 115.3): the word may take the "other" target again.
        if !take_apart(field_mut(o, "filter")?, last)
            || crate::toggle::on("moved-word-repeats-the-other")
        {
            continue;
        }
        let other = object(vec![
            ("slot", Value::Int(i64::try_from(j).ok()?)),
            ("index", Value::Int(0)),
        ]);
        let not = node("Not", node("SameObject", node("Target", other)));
        let f = field_mut(word, "filter")?;
        let was = core::mem::replace(f, Value::Null);
        *f = node("AllOf", Value::Arr(vec![was, not]));
    }
    Some(())
}

/// Takes "not one of the targets of the word (slot `q`)" out of the filter `f`; whether it was there.
fn take_apart(f: &mut Value, q: i64) -> bool {
    if apart_from(f, q) {
        *f = object(vec![("kind", Value::Str("Any".into()))]);
        return true;
    }
    if f.get("kind").and_then(Value::str) != Some("AllOf") {
        return false;
    }
    let Some(Value::Arr(atoms)) = field_mut(f, "args") else {
        return false;
    };
    let n = atoms.len();
    atoms.retain(|x| !apart_from(x, q));
    atoms.len() < n
}

/// Permanents of the word (slot `p`) given to a player, and cards drawn for those that changed hands: the player of an earlier place gains each pick in turn
/// (CR 613.1b, 611.2a), and the draw is one card for each pick that player then controls (CR 608.2c, 121.2).
/// The instructions it rewrote go to `rewrote`.
fn of_given(x: &mut Value, p: i64, rewrote: &mut Vec<usize>) -> Option<()> {
    let Value::Arr(list) = field_mut(field_mut(x, "body")?, "instructions")? else {
        return None;
    };
    let kind = |v: &Value| v.get("kind").and_then(Value::str).map(str::to_owned);
    let only = |v: &Value, keys: &[&str]| crate::lower::statics::check_keys(v, keys).is_ok();
    let (mut to, mut result) = (None, None);
    for (k, i) in list.iter_mut().enumerate() {
        let Some(op) = i.get("args").and_then(|a| a.get("operation")) else {
            continue;
        };
        let (what, a) = (kind(op), op.get("args"));
        let Some(a) = a else {
            continue;
        };
        if let (None, Some("CreateContinuousEffect")) = (&to, what.as_deref()) {
            let set = a.get("affected").and_then(|x| x.get("Objects"));
            let word = set.is_some_and(|s| {
                kind(s).as_deref() == Some("Targets")
                    && s.get("args").and_then(Value::int) == Some(p)
            });
            let [change] = a.get("changes").and_then(Value::arr)? else {
                continue;
            };
            let given = change
                .get("args")
                .filter(|_| kind(change).as_deref() == Some("SetController"));
            let Some(given) = given.filter(|g| kind(g).as_deref() == Some("Target")) else {
                continue;
            };
            let keys = ["affected", "changes", "duration", "evaluation", "source"];
            if !word || !only(a, &keys) {
                continue;
            }
            to = Some(given.clone());
            result = i.get("args")?.get("result").and_then(Value::int);
            let one = node("One", node("Bound", Value::Int(0)));
            let mut act = i.clone();
            let op = field_mut(field_mut(&mut act, "args")?, "operation")?;
            *field_mut(field_mut(op, "args")?, "affected")? = object(vec![("Objects", one)]);
            *i = for_each(p, act);
            rewrote.push(k);
        } else if let (Some(to), Some("Draw")) = (&to, what.as_deref()) {
            let n = a.get("amount")?;
            let of = n
                .get("args")
                .filter(|_| kind(n).as_deref() == Some("CountObjects"));
            let these = of.is_some_and(|s| {
                kind(s).as_deref() == Some("Affected")
                    && s.get("args").and_then(Value::int) == result
            });
            if !these || !only(a, &["amount", "players"]) {
                continue;
            }
            let mut act = i.clone();
            let op = field_mut(field_mut(&mut act, "args")?, "operation")?;
            *field_mut(field_mut(op, "args")?, "amount")? = object(vec![
                ("kind", Value::Str("Constant".into())),
                ("args", Value::Int(1)),
            ]);
            let theirs = node("ControlledBy", node("One", to.clone()));
            // Wrong lowering (CR 608.2c): a card for each pick, gained or not.
            let filter = if crate::toggle::on("draws-for-what-was-not-gained") {
                object(vec![("kind", Value::Str("Any".into()))])
            } else {
                theirs
            };
            let test = object(vec![
                ("object", node("Bound", Value::Int(0))),
                ("filter", filter),
            ]);
            let branch = object(vec![
                ("condition", node("ObjectMatches", test)),
                ("then", steps(vec![act])),
                ("otherwise", steps(Vec::new())),
            ]);
            *i = for_each(p, node("If", branch));
            rewrote.push(k);
        }
    }
    Some(())
}

/// "Those creatures and that creature each deal damage" over the word (slot `p`): the battlefield's permanents
/// that are the word's or another target (CR 608.2b), as the set of those, one damage each (CR 120.3).
/// The place of each instruction it rewrote goes to `rewrote`.
fn of_sources(x: &mut Value, p: i64, rewrote: &mut Vec<usize>) -> Option<()> {
    let Value::Arr(list) = field_mut(field_mut(x, "body")?, "instructions")? else {
        return None;
    };
    for (k, i) in list.iter_mut().enumerate() {
        let op = field_mut(i, "args").and_then(|a| field_mut(a, "operation"));
        let Some(op) =
            op.filter(|o| o.get("kind").and_then(Value::str) == Some("DealDamageFromEach"))
        else {
            continue;
        };
        let sources = field_mut(field_mut(op, "args")?, "sources")?;
        if let Some(set) = word_and_targets(sources, p) {
            *sources = set;
            rewrote.push(k);
        }
    }
    Some(())
}

/// The union that the battlefield zone `v` of "is one of the word's (slot `p`) or is that target" means.
fn word_and_targets(v: &Value, p: i64) -> Option<Value> {
    let zone = v
        .get("args")
        .filter(|_| v.get("kind").and_then(Value::str) == Some("Zone"))?;
    let filter = zone.get("filter")?;
    if zone.get("kind")?.str() != Some("Permanent")
        || zone.get("scope")?.get("Shared")?.str() != Some("Battlefield")
        || filter.get("kind")?.str() != Some("AnyOf")
    {
        return None;
    }
    let mut word = None;
    let mut others = Vec::new();
    for arm in filter.get("args")?.arr()? {
        let args = arm.get("args")?;
        match arm.get("kind")?.str()? {
            "InSet"
                if args.get("kind")?.str() == Some("Targets")
                    && args.get("args").and_then(Value::int) == Some(p) =>
            {
                word = Some(args.clone());
            }
            "SameObject" if args.get("kind")?.str() == Some("Target") => {
                others.push(node("One", args.clone()));
            }
            _ => return None,
        }
    }
    let mut arms = vec![word?];
    arms.extend(others);
    Some(node("Union", Value::Arr(arms)))
}

/// "One or more target creatures become red until end of turn" (CR 601.2c, 115.3): one target, and
/// any number of others beside it, each effect on the word said of both. Only of continuous effects
/// that name their objects as they begin (CR 611.2c): two of them that begin together are one.
fn one_or_more(a: &Value) -> Option<Ability> {
    let since = crate::fields::mark();
    let mut out = a.clone();
    let args = field_mut(inner(&mut out)?, "args")?;
    let specs = field_mut(field_mut(args, "announcement")?, "targets")?;
    let Value::Arr(list) = specs else {
        return None;
    };
    let [first] = list.as_mut_slice() else {
        return None;
    };
    let least = first.get("count")?.get("AtLeast")?.clone();
    if crate::lower::constant(&least) != Some(1)
        || !plain(first, &["constraints", "distribute", "chooser"])
    {
        return None;
    }
    // Wrong lowering (CR 601.2c): "one or more" is any number, none too.
    if crate::toggle::on("one-or-more-may-be-none") {
        *field_mut(first, "count")? = Value::Str("AnyNumber".into());
        let lowered = lone(&out, None);
        crate::fields::read_rewritten(since, a, &out);
        return lowered;
    }
    let mut rest = first.clone();
    *field_mut(first, "count")? = Value::Obj(vec![("Exactly".into(), least)]);
    *field_mut(&mut rest, "slot")? = Value::Int(1);
    *field_mut(&mut rest, "count")? = Value::Str("AnyNumber".into());
    // Wrong lowering (CR 115.3): the first target may be chosen again.
    if !crate::toggle::on("targets-apart-dropped") {
        crate::lower::total_word::share(&mut rest, 0, Shared::Another);
    }
    list.push(rest);
    let steps = field_mut(field_mut(args, "body")?, "instructions")?;
    let mut both = Vec::new();
    for x in steps.arr()? {
        let op = x.get("args")?.get("operation")?;
        let snapshot = op.get("args")?.get("evaluation")?.str() == Some("Snapshot");
        if op.get("kind")?.str() != Some("CreateContinuousEffect") || !snapshot {
            return None;
        }
        both.push(x.clone());
        let mut others = x.clone();
        renumber(&mut others);
        both.push(others);
    }
    *steps = Value::Arr(both);
    let lowered = lone(&out, None)?;
    crate::fields::read_rewritten(since, a, &out);
    Some(lowered)
}

/// Names the second target word where `v` names the first.
fn renumber(v: &mut Value) {
    if v.get("kind").and_then(Value::str) == Some("Targets") {
        if let Some(slot) = field_mut(v, "args") {
            *slot = Value::Int(1);
        }
        return;
    }
    match v {
        Value::Arr(xs) => xs.iter_mut().for_each(renumber),
        Value::Obj(m) => m.iter_mut().for_each(|(_, x)| renumber(x)),
        _ => {}
    }
}

/// The ability `a` lowered with its "up to N target" word, N read from the game and
/// lowered to `max`, as one place and a run word; `None` keeps the spread.
pub(in crate::lower) fn read(a: &Value, max: gx_ir::value::Value) -> Option<Ability> {
    lone(a, Some(max))
}

/// The ability `a` whose last word divides an amount among "any number of target" objects (CR
/// 601.2d, 602.2b, 603.3d), as one place and a run word: each pick takes at least 1, so the amount, a constant,
/// the announced X or a number read from the game, is the most picks too. A constant alone in its body
/// keeps its places (`lanes::m1_t5`). `None` for any other shape.
pub(in crate::lower) fn divided(a: &Value) -> Option<Ability> {
    divided_in(a, false)
}

/// [`divided`] for a `CostBranch` spell whose divided total may be a small constant (< 8),
/// returning its body and total so the branch can gate the amount by `TargetRead` (CR 601.2d).
pub(in crate::lower) fn divided_run(a: &Value) -> Option<(Body, Num)> {
    let Ability::Spell(b) = divided_in(a, true)? else {
        return None;
    };
    let total = match &b.divided {
        Some(TargetForm::Divided { total, .. }) => total.clone(),
        _ => return None,
    };
    Some((b, total))
}

enum DivideCount {
    ExactX,
    Cap(i64),
    Uncapped,
}

fn divided_shape(
    a: &Value,
    c: &Value,
    amount: &Value,
    triggered: bool,
    at_most: bool,
) -> Option<(DivideCount, Num)> {
    // CR 601.2d: "any number of targets", or "up to" the divided amount itself, divides that
    // whole amount (including a fixed one, which sets the most picks too). A fixed cap on a
    // total read as the spell is cast is the wider form beside it.
    let whole = c.str() == Some("AnyNumber") || c.get("UpTo") == Some(amount);
    let kind = if !triggered
        && !at_most
        && c.get("Exactly")
            .is_some_and(|e| crate::lower::kind(e) == Some("AnnouncedX"))
    {
        DivideCount::ExactX
    } else if whole {
        DivideCount::Uncapped
    } else {
        let k = (!triggered && !at_most)
            .then(|| c.get("UpTo").and_then(crate::lower::constant))
            .flatten()
            .filter(|&k| (1..=8).contains(&k))?;
        DivideCount::Cap(k)
    };
    let total = in_event(a, || crate::lower::filter::number(amount)).ok()?;
    // CR 601.2c, 602.2b: read as a spell is cast or an ability activated, a number names neither
    // a target nor (except as the whole of X or under a fixed target cap) the announced X.
    let early = names(amount, "Target")
        || (!matches!(kind, DivideCount::Cap(_)) && names(amount, "AnnouncedX"));
    if (!triggered && total != Num::X && early)
        || (matches!(kind, DivideCount::ExactX) && !matches!(total, Num::Fixed(n) if n >= 1))
        || (matches!(kind, DivideCount::Cap(_)) && matches!(total, Num::Fixed(_)))
    {
        return None;
    }
    Some((kind, total))
}

fn divided_rewrite(
    c: &Value,
    amount: Value,
    kind: DivideCount,
    total: &Num,
    triggered: bool,
    skip_small: bool,
) -> Option<(Value, Option<Num>, Num)> {
    match kind {
        DivideCount::ExactX => Some((c.clone(), None, total.clone())),
        DivideCount::Cap(k) => Some((
            Value::Obj(vec![("UpTo".into(), amount)]),
            Some(total.clone()),
            Num::Fixed(k as i32),
        )),
        DivideCount::Uncapped => match total {
            Num::Fixed(n) if skip_small && *n < 8 => None,
            Num::Fixed(_) => Some((Value::Str("AnyNumber".into()), None, total.clone())),
            n => {
                // CR 107.3m, 603.3d: a trigger announces no X; its X is that of its source's cast.
                let read = (triggered || *n != Num::X).then(|| n.clone());
                Some((Value::Obj(vec![("UpTo".into(), amount)]), read, n.clone()))
            }
        },
    }
}

fn divided_in(a: &Value, allow_small: bool) -> Option<Ability> {
    let since = crate::fields::mark();
    let mut out = a.clone();
    let x = inner(&mut out)?;
    let triggered = x.get("kind")?.str() == Some("Triggered");
    let ann = field_mut(field_mut(x, "args")?, "announcement")?;
    let Value::Arr(specs) = field_mut(ann, "targets")? else {
        return None;
    };
    let skip_small = !allow_small && specs.len() == 1;
    let t = specs.last_mut()?;
    let raw_dist = t.get("distribute").filter(|d| !d.is_null())?.clone();
    let (amount, at_most) = if crate::lower::kind(&raw_dist) == Some("DistributionUpTo") {
        (crate::lower::args(&raw_dist).clone(), true)
    } else {
        (raw_dist, false)
    };
    let c = t.get("count")?;
    let (kind, total) = divided_shape(a, c, &amount, triggered, at_most)?;
    let (count, read, up_to) = divided_rewrite(c, amount, kind, &total, triggered, skip_small)?;
    *field_mut(t, "count")? = count;
    *field_mut(t, "distribute")? = Value::Null;
    let mut lowered = lone(&out, read)?;
    let body = body_mut(&mut lowered)?;
    let spec = body.targets.last()?.clone();
    body.divided = Some(if at_most {
        TargetForm::DividedUpTo { spec, up_to, total }
    } else {
        TargetForm::Divided { spec, up_to, total }
    });
    crate::fields::read_rewritten(since, a, &out);
    Some(lowered)
}

/// [`ability`], or with `read` [`read`].
fn lone(a: &Value, read: Option<gx_ir::value::Value>) -> Option<Ability> {
    let mut out = a.clone();
    let x = inner(&mut out)?;
    let k = x.get("kind").and_then(Value::str)?.to_owned();
    if !matches!(k.as_str(), "Spell" | "Activated" | "Triggered") {
        return None;
    }
    let args = field_mut(x, "args")?;
    let ann = args.get("announcement")?;
    if !ann.get("modes").is_none_or(Value::is_null) {
        return None;
    }
    // CR 115.1, 601.2c: the word is the last spec; any before it is one fixed target, or up to one.
    let (t, others) = ann.get("targets")?.arr()?.split_last()?;
    let mut others = others.to_vec();
    let at = others.len();
    let p = i64::try_from(at).ok()?;
    let place = u8::try_from(at).ok()?;
    let places = before(&mut others)?;
    let (mut spec, (min_x, max_x), total) = own_place(t, p, read.is_some(), k == "Triggered")?;
    // CR 603.3d, 107.3: a triggered ability announces no X, so its "X target" and "up to
    // X target" words keep their refusal (`total_word`).
    if k == "Triggered" && max_x {
        return None;
    }
    *field_mut(&mut spec, "count")? = Value::Null;
    let looped = Looped::over(args, p);
    let Value::Obj(fields) = args else {
        return None;
    };
    others.push(spec);
    let specs = Value::Arr(others);
    for (key, v) in fields.iter_mut() {
        if key == "announcement" {
            *field_mut(v, "targets")? = specs.clone();
        } else {
            rewrite(v, p);
        }
    }
    let since = crate::fields::mark();
    let mut lowered = crate::lower::ability::ability(&out).ok()?;
    let body = body_mut(&mut lowered)?;
    mark(&mut body.targets, &places).ok()?;
    // CR 601.2c, 107.3a: the number of picks is bounded by the announced X, read once as
    // announced; an "any number" word is bounded by nothing but its candidates (115.1d).
    body.counts.push(TargetCount {
        start: place,
        places: 1,
        min_x,
        max_x,
    });
    row(body, total, place);
    // CR 601.2c, 603.3d: a number read from the game bounds the picks; the engine reads
    // it once, as the targets are chosen.
    body.read = read.map(|max| gx_ir::effect::TargetRead {
        start: place,
        places: 1,
        max,
    });
    if !supported(body, place) {
        return None;
    }
    // #3536: the rewritten copy lowered in `a`'s place, so the members the rewrite
    // changed (the word's count, each reference to it in the body) were read.
    crate::fields::read_rewritten(since, a, &out);
    looped.credit(since, a, &out)?;
    Some(lowered)
}

/// The instructions of a body that were rewritten so that they read the word one pick at a time, or as a set
/// with other targets.
struct Looped {
    rewrote: Rewrote,
    sourced: Vec<usize>,
    given: Vec<usize>,
}

impl Looped {
    /// Rewrites the instructions of ability arguments `args` that name the word (slot `p`).
    fn over(args: &mut Value, p: i64) -> Self {
        let mut out = Self {
            rewrote: Vec::new(),
            sourced: Vec::new(),
            given: Vec::new(),
        };
        of_tapped(args, p, &mut out.rewrote);
        of_prevented(args, p, &mut out.rewrote);
        of_sources(args, p, &mut out.sourced);
        of_given(args, p, &mut out.given);
        out
    }

    /// Credits to the instructions of `a` what lowering `out` read of the rewritten ones (#3536).
    fn credit(&self, since: crate::fields::Mark, a: &Value, out: &Value) -> Option<()> {
        credit_looped(since, a, out, &self.rewrote);
        for k in &self.sourced {
            let k = k.to_string();
            let at = [
                "args",
                "body",
                "instructions",
                &k,
                "args",
                "operation",
                "args",
                "sources",
            ];
            crate::fields::consume(member(a, &at)?, "CR 608.2c: lowered as the set it filters");
        }
        for k in &self.given {
            let at = ["args", "body", "instructions", &k.to_string(), "args"];
            crate::fields::consume(
                member(a, &at)?,
                "CR 608.2f: lowered as one instruction for each pick",
            );
        }
        Some(())
    }
}

/// The word `t` at slot `p` of a `triggered` ability or another: its spec without a total or comparison of the picks (CR
/// 601.2c), its count flags, and that total. `read`: its number is read from the game.
pub(in crate::lower) fn own_place(
    t: &Value,
    p: i64,
    read: bool,
    triggered: bool,
) -> Option<(Value, (bool, bool), Option<Total>)> {
    let total = match read {
        true => total_of(t, triggered)
            .filter(|&(prop, cap)| (prop, cap) != (TotalProp::Controller, TotalCap::Apart)),
        false => summed(t, triggered),
    };
    let mut spec = t.clone();
    if total.is_some() {
        *field_mut(&mut spec, "constraints")? = Value::Null;
    }
    let count = match read {
        true => read_word(&spec, p)?,
        false => word(&spec, p)?,
    };
    Some((spec, count, total))
}

/// The one total or comparison that a variable object word `t` carries (CR 601.2c), of an ability that is
/// `triggered` or not. A word of targets of different players has a place for each player there can be, and keeps them.
pub(in crate::lower) fn summed(t: &Value, triggered: bool) -> Option<Total> {
    variable_with(t, Some(triggered))?;
    total_of(t, triggered)
        .filter(|&(prop, cap)| (prop, cap) != (TotalProp::Controller, TotalCap::Apart))
}

/// Gives `body` the row `total` of its run word at `place`.
pub(in crate::lower) fn row(body: &mut Body, total: Option<Total>, place: u8) {
    let total = total.filter(|_| !crate::toggle::on("total-dropped"));
    body.totals.extend(total.map(|(prop, cap)| TargetTotal {
        start: place,
        places: 1,
        prop,
        cap,
    }));
}

/// An ability with such words: the run word's shape, else the spread of `total_word`.
pub(in crate::lower) fn hook(a: &Value) -> Answer<Ability> {
    let run = ability(a).or_else(|| m1_t4_read::totaled(a));
    run.map(Ok).or_else(|| total_word::ability(a))
}

/// The set such a word is: the run word's mark, else the union of `total_word`; and the targets of the modes
/// chosen, which an instruction said before the modes names (CR 700.2c, `modal::said_before`).
pub(in crate::lower) fn set(v: &Value) -> Answer<ObjSet> {
    if super::kind(v) == Some("ChosenModeTargets") {
        return super::each_object::OF_MODES
            .with_borrow(Clone::clone)
            .map(Ok);
    }
    if v.get(MARK).is_some() && v.get(RUN).is_some() {
        return Some(Ok(ObjSet::RunWord));
    }
    total_word::set(v)
}

/// Whether the fields `k` of spec `t` are all empty: no chooser, constraint or division.
fn plain(t: &Value, k: &[&str]) -> bool {
    k.iter()
        .all(|k| t.get(k).is_none_or(|v| v.is_null() || v.arr() == Some(&[])))
}

/// The places of the specs `others` before the word, and the word's own last: each is one fixed target or "up
/// to one", which becomes an optional place (CR 601.2c). `None`: another spec is before it.
fn before(others: &mut [Value]) -> Option<Vec<Option<u8>>> {
    let mut places = Vec::with_capacity(others.len() + 1);
    for (i, o) in others.iter_mut().enumerate() {
        let up = one_of(o, i, "UpTo");
        if !up && !one(o, i) {
            return None;
        }
        if up {
            *field_mut(o, "count")? = Value::Null;
        }
        // Wrong lowering (CR 601.2c): the target of "up to one" must be chosen.
        let asked = up && !crate::toggle::on("one-before-run-is-required");
        places.push(asked.then_some(0));
    }
    places.push(Some(0));
    Some(places)
}

/// Whether spec `t` is one fixed target at slot `i` before the word (CR 115.1): exactly
/// one, with no chooser, constraint or division, so it keeps its own place.
pub(in crate::lower) fn one(t: &Value, i: usize) -> bool {
    one_of(t, i, "Exactly")
}

/// [`one`] whose count is `how` one: `Exactly`, or `UpTo` (CR 601.2c).
fn one_of(t: &Value, i: usize, how: &str) -> bool {
    let n = t.get("count").and_then(|c| c.get(how));
    n.and_then(|n| n.get("kind")).and_then(Value::str) == Some("Constant")
        && n.and_then(|n| n.get("args")).and_then(Value::int) == Some(1)
        && t.get("slot").and_then(Value::int) == i64::try_from(i).ok()
        && plain(t, &["chooser", "constraints", "distribute"])
}

/// The count flags of `t`, the spec at slot `p`, when it is an "up to N target" or "N target" object word
/// whose N is read from the game (`lanes::m1_t4_read` checked N): no X bounds it either way, and
/// the first flag says that it takes no fewer than N.
fn read_word(t: &Value, p: i64) -> Option<(bool, bool)> {
    let exact = t.get("count")?.get("Exactly").is_some();
    ((exact || t.get("count")?.get("UpTo").is_some())
        && names_objects(t)
        && t.get("slot").and_then(Value::int) == Some(p)
        && plain(t, &["chooser", "constraints", "distribute"]))
    .then_some((exact, false))
}
