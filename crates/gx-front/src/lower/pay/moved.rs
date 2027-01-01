//! `gx-front::lower::pay::moved`: an optional move with what follows from it, as an
//! ability resolves: the one reader of a payment that is a move of one object (CR 118.12,
//! 400.7j, 601.2c, 608.2c, 608.2d).
//!
//! The release spells it as a `PayCost` of the controller whose one cost part is a `Move` of
//! one object, then an `If PaymentChosen` with no else arm. What the payment moved is what an
//! instruction moved, so [`moves`] turns the pair, wherever an instruction list stands, into
//! the plain `Move` and the steps after it, inside one `Optional` when the payment is optional:
//!
//! | The object moved | In the copy |
//! |---|---|
//! | one named object (the source, a target, what the event moved) | the `Move` of it |
//! | one card the controller picks in a zone | a `ChooseObjects` of it and the `Move` of that pick |
//!
//! | A read of what payment `r` moved | In the copy |
//! |---|---|
//! | the set, or the part of it still where the payment put it | the set the `Move` made: `Created(r)` on the battlefield, `One(Result)` for a named object, else `Transition { After, r }` |
//! | the object, where a named object moved | `Result { After, r, 0 }` |
//! | the object, where a picked card moved, in a place that takes a set | that set |
//! | the object, as what something is attached to | each card of that set ([`HOST_OF`]) |
//! | the same in a delayed trigger, on the battlefield | what the trigger holds (CR 603.7c) |
//!
//! Dropping the `If` is right only when nothing moved means nothing after it happens: each
//! step reads what was moved, or the object is one the "may" asks for only while it is there
//! (a target announced as exactly one, CR 608.2b; the card the trigger's own event made, CR
//! 608.2d). Any other target keeps an `If`, on whether one was chosen: "return up to one target
//! permanent. If you do" with no target gives nothing (CR 608.2c).
//!
//! Where something happens though nothing moved, or without a word of what moved (the source goes back to its
//! owner's hand, or a card is drawn because no card was picked), the pick of a card that goes onto the battlefield
//! or into a library is an action of the player: [`taken`] says it as the `PlayerAction` that
//! `lanes::pay_by_doing` reads. What the move becomes counts for nothing: a payment that is changed is paid
//! (CR 118.11, 118.12). Any other pair stays as it is and keeps its refusal by kind.
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use crate::json::Value;
use crate::lower::filter::cost_objects;
use crate::lower::lanes::m1_thisway::with;
use crate::lower::lanes::m1p_delayed;
use crate::lower::{args, kind};

fn field<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

fn obj(members: Vec<(&str, Value)>) -> Value {
    let own = |(k, v): (&str, Value)| (k.to_owned(), v);
    Value::Obj(members.into_iter().map(own).collect())
}

fn node(k: &str, a: Value) -> Value {
    obj(vec![("kind", Value::Str(k.into())), ("args", a)])
}

fn effect(op: Value, r: i64) -> Value {
    node(
        "Effect",
        obj(vec![("operation", op), ("result", Value::Int(r))]),
    )
}

/// What a payment moves and where, and what may be dropped with its `If`.
struct Move<'a> {
    r: i64,
    /// The set the part names.
    objects: &'a Value,
    /// The number of cards picked from `objects`; `None` for a named object.
    pick: Option<&'a Value>,
    destination: &'a Value,
    optional: bool,
}

/// Where a payment stands.
#[derive(Clone, Copy)]
struct At {
    /// Each target announced is exactly that many, so one is there.
    exact: bool,
    /// The ability triggers on a zone change of another object than its source.
    other: bool,
}

impl Move<'_> {
    fn enters(&self) -> bool {
        self.destination.get("Battlefield").is_some()
    }

    /// Whether the object moved has a name of its own after the move (`ObjRef`): the source,
    /// a target, or the object the trigger's event made.
    fn one(&self) -> bool {
        let one = args(self.objects);
        let of = args(field(args(field(args(one), "objects")), "objects"));
        let event = |x: &Value| kind(x) == Some("EventDestination");
        self.pick.is_none()
            && kind(self.objects) == Some("One")
            && (matches!(kind(one), Some("Source" | "Target")) || event(one) || event(of))
    }

    /// Whether the object moved is the one the trigger's event made.
    fn of_event(&self) -> bool {
        self.one() && !matches!(kind(args(self.objects)), Some("Source" | "Target"))
    }

    /// Whether the "may" is asked only while the object is there: nothing of
    /// the steps then follows a move that did not happen.
    fn sure(&self, exact: bool) -> bool {
        let one = args(self.objects);
        let named = self.pick.is_none() && self.optional;
        named
            && match kind(one) {
                Some("Target") => exact,
                Some("EventDestination") => true,
                Some("Query") => {
                    let set = field(args(one), "objects");
                    let held = field(args(set), "objects");
                    kind(set) == Some("InZone") && kind(args(held)) == Some("EventDestination")
                }
                _ => false,
            }
    }
}

/// The move of one object `inst` is when it is the controller's payment of it.
fn payment(inst: &Value) -> Option<Move<'_>> {
    let op = field(args(inst), "operation");
    let a = args(op);
    if kind(inst) != Some("Effect")
        || kind(op) != Some("PayCost")
        || kind(field(a, "player")) != Some("AbilityController")
    {
        return None;
    }
    let Value::Bool(optional) = field(a, "optional") else {
        return None;
    };
    let [part] = field(field(a, "cost"), "parts").arr()? else {
        return None;
    };
    let mv = part.get("Move")?;
    let [sel] = field(mv, "selections").arr()? else {
        return None;
    };
    let objects = field(sel, "objects");
    let one = |n: &&Value| kind(n) == Some("Constant") && args(n).int() == Some(1);
    let pick = match (kind(objects)?, field(sel, "choose")) {
        ("One", Value::Null) => None,
        // "Up to one target": the word is the object, or none.
        ("Targets", n) if n.get("Exactly").filter(one).is_some() => None,
        ("Zone", n) if *optional => Some(n.get("Exactly").filter(one)?),
        _ => return None,
    };
    Some(Move {
        r: field(args(inst), "result").int()?,
        objects,
        pick,
        destination: field(mv, "destination"),
        optional: *optional,
    })
}

/// Whether `v` reads the cards an instruction showed.
fn shows(v: &Value) -> bool {
    kind(v) == Some("Observed")
        || match v {
            Value::Arr(xs) => xs.iter().any(shows),
            Value::Obj(m) => m.iter().any(|(_, x)| shows(x)),
            _ => false,
        }
}

/// The steps of the `If` that tests payment `r` and has no else arm; `None` when one of them
/// reads cards a step showed: the move and that step would be one effect, whose sets are
/// told apart by no number (CR 608.2c).
fn steps(iff: &Value, r: i64) -> Option<&[Value]> {
    let a = args(iff);
    let cond = field(a, "condition");
    let tests = kind(cond) == Some("PaymentChosen") && args(cond).int() == Some(r);
    let otherwise = field(field(a, "otherwise"), "instructions").arr()?;
    let then = field(a, "then");
    (kind(iff) == Some("If") && tests && otherwise.is_empty() && !shows(then))
        .then(|| field(then, "instructions").arr())?
}

/// Whether `v` reads payment `r` anywhere: what it took, or whether it was made.
fn reads(v: &Value, r: i64) -> bool {
    match v {
        Value::Arr(xs) => xs.iter().any(|x| reads(x, r)),
        Value::Obj(m) => {
            (kind(v) == Some("CostObjects")
                && field(field(args(v), "payment"), "Resolution").int() == Some(r))
                || (kind(v) == Some("PaymentChosen") && args(v).int() == Some(r))
                || m.iter().any(|(_, x)| reads(x, r))
        }
        _ => false,
    }
}

/// Whether `v` is the set payment `r` moved, as it is after the move.
fn is_set(v: &Value, r: i64) -> bool {
    matches!(cost_objects(v), Some((pay, 0, "After", "Performed"))
        if field(pay, "Resolution").int() == Some(r))
}

/// Whether `v` is the one object of that set.
fn is_object(v: &Value, r: i64) -> bool {
    let a = args(v);
    kind(v) == Some("Query") && field(a, "index").int() == Some(0) && is_set(field(a, "objects"), r)
}

/// Whether `v` is a set that is the object or objects moved: the set, that of
/// its one object, or the part of it still where the payment put it.
fn is_moved(v: &Value, m: &Move<'_>) -> bool {
    let a = args(v);
    match kind(v) {
        Some("CostObjects") => is_set(v, m.r),
        Some("One") => is_object(a, m.r),
        Some("InZone") => {
            let there = if m.enters() { "Battlefield" } else { "Exile" };
            field(a, "zone").str() == Some(there) && is_moved(field(a, "objects"), m)
        }
        _ => false,
    }
}

/// The set the copy names for what `m` moved.
fn made(m: &Move<'_>) -> Value {
    if m.enters() && m.pick.is_some() {
        return node("Created", Value::Int(m.r));
    }
    if m.one() {
        return node("One", result(m));
    }
    let set = after(m);
    if kind(m.objects) == Some("Targets") {
        let zone = Value::Str("Exile".into());
        return node("InZone", obj(vec![("objects", set), ("zone", zone)]));
    }
    set
}

/// What the `Move` moved, as it is after it.
fn after(m: &Move<'_>) -> Value {
    node(
        "Transition",
        obj(vec![
            ("phase", Value::Str("After".into())),
            ("result", Value::Int(m.r)),
        ]),
    )
}

fn result(m: &Move<'_>) -> Value {
    node(
        "Result",
        obj(vec![
            ("index", Value::Int(0)),
            ("phase", Value::Str("After".into())),
            ("result", Value::Int(m.r)),
        ]),
    )
}

/// A test of the picked card where it went: `Matching` over the set, or `ObjectMatches` of its
/// one object, which is whether any of the set passes (CR 608.2c).
fn tested(v: &Value, m: &Move<'_>) -> Option<Value> {
    m.pick?;
    let a = args(v);
    let matching = |f: &Value| {
        let of = obj(vec![("filter", f.clone()), ("objects", after(m))]);
        node("Matching", of)
    };
    if kind(v) == Some("Matching") && is_moved(field(a, "objects"), m) {
        crate::fields::read(field(a, "objects"));
        return Some(matching(field(a, "filter")));
    }
    if kind(v) != Some("ObjectMatches") || !is_object(field(a, "object"), m.r) {
        return None;
    }
    crate::fields::read(field(a, "object"));
    let more = obj(vec![
        ("comparison", Value::Str("Greater".into())),
        ("value", node("Constant", Value::Int(0))),
    ]);
    Some(node(
        "Compare",
        obj(vec![
            ("left", node("CountObjects", matching(field(a, "filter")))),
            ("test", node("Compare", more)),
        ]),
    ))
}

/// The member of an `Attach` of the copy for the set whose one card is the host.
pub(in crate::lower) const HOST_OF: &str = "host_of";

/// `v` with each read of what `m` moved as the copy names it. A read with no
/// name in the copy stays, and the pair with it.
fn swap(v: &Value, m: &Move<'_>) -> Value {
    if is_moved(v, m) {
        crate::fields::read(v);
        return made(m);
    }
    if m.one() && is_object(v, m.r) {
        crate::fields::read(v);
        return result(m);
    }
    if let Some(new) = tested(v, m) {
        return new;
    }
    match v {
        Value::Arr(xs) => Value::Arr(xs.iter().map(|x| swap(x, m)).collect()),
        // A token copy of the one card is a copy of each card of its set (CR 707.2).
        Value::Obj(kv) => {
            let copied = |x: &Value| is_object(field(x, "object"), m.r) && m.pick.is_some();
            let each = |(k, x): &(String, Value)| {
                if k == "Copy" && copied(x) {
                    crate::fields::read(x);
                    let of = field(x, "object");
                    crate::fields::read(of);
                    let new = obj(vec![
                        ("exceptions", field(x, "exceptions").clone()),
                        ("objects", made(m)),
                    ]);
                    return ("CopyEach".to_owned(), new);
                }
                // CR 701.3a: what is attached to the one card is attached to each card of its set.
                if k == "host" && is_object(x, m.r) && m.pick.is_some() {
                    crate::fields::read(x);
                    return (HOST_OF.to_owned(), made(m));
                }
                if reads(x, m.r) {
                    crate::fields::read(x);
                }
                (k.clone(), swap(x, m))
            };
            Value::Obj(kv.iter().map(each).collect())
        }
        _ => v.clone(),
    }
}

/// One step after the move: a delayed trigger that names a permanent the move
/// put onto the battlefield holds it (CR 603.7c), any other step reads it.
fn step(st: &Value, m: &Move<'_>) -> Value {
    let op = field(args(st), "operation");
    let d = args(op);
    let delayed = kind(st) == Some("Effect") && kind(op) == Some("CreateDelayedTrigger");
    if !(delayed && m.enters() && m.pick.is_some() && m1p_delayed::can_hold(d)) {
        return swap(st, m);
    }
    let mut seen = None;
    let take = |v: &Value| {
        is_moved(v, m).then(|| {
            crate::fields::read(v);
            m.r
        })
    };
    let body = field(d, "body");
    match m1p_delayed::swap_outer(body, &mut seen, &take) {
        Some(new) if seen.is_some() => {
            for x in [st, body, field(body, "instructions")] {
                crate::fields::read(x);
            }
            m1p_delayed::wrap_held(st, d, new, m.r, "created")
        }
        _ => st.clone(),
    }
}

/// Whether step `i` is a continuous effect on the tokens that a step before it made of what payment `r` moved: with
/// nothing moved there is none, and it does nothing (CR 608.2c).
fn of_token(then: &[Value], i: usize, r: i64) -> bool {
    let op = |x| field(args(x), "operation");
    let on = field(args(op(&then[i])), "affected").get("Objects");
    let made = on
        .filter(|s| kind(s) == Some("Created"))
        .and_then(|s| args(s).int());
    kind(op(&then[i])) == Some("CreateContinuousEffect")
        && made.is_some_and(|n| {
            then[..i].iter().any(|x| {
                field(args(x), "result").int() == Some(n)
                    && kind(op(x)) == Some("CreateTokens")
                    && reads(x, r)
            })
        })
}

/// The instructions the payment `ins[0]` and its `If` `ins[1]` are in the copy.
fn pair(ins: &[Value], at: At) -> Option<Vec<Value>> {
    let [pay, iff, rest @ ..] = ins else {
        return None;
    };
    let m = payment(pay)?;
    let then = steps(iff, m.r)?;
    let follows = (0..then.len()).all(|i| reads(&then[i], m.r) || of_token(then, i, m.r));
    // With nothing read, the move of a card that is the source's own is a payment as any other.
    let read = then.iter().any(|x| reads(x, m.r));
    let aimed = kind(m.objects) == Some("Targets");
    let read = read || aimed || kind(args(m.objects)) == Some("Target");
    let read = read || (at.other && m.of_event());
    // A step that would happen though nothing moved asks first whether something did (CR 608.2c): so does a
    // delayed trigger, which is made whatever its set holds (CR 603.7a), where the target may be left out.
    let made = |x: &Value| kind(field(args(x), "operation")) == Some("CreateDelayedTrigger");
    let anyway = aimed && !at.exact && then.iter().any(made);
    let asks = anyway || !(follows || m.sure(at.exact));
    if then.is_empty() || !read || (asks && !aimed) || rest.iter().any(|x| reads(x, m.r)) {
        return None;
    }
    let after: Vec<Value> = then.iter().map(|x| step(x, &m)).collect();
    if after.iter().any(|x| reads(x, m.r)) {
        return None;
    }
    crate::fields::read(pay);
    crate::fields::read(iff);
    let you = node("AbilityController", Value::Null);
    let mut body = Vec::new();
    let objects = match m.pick {
        None => m.objects.clone(),
        Some(n) => {
            let r = m.r + 1000;
            body.push(effect(choose(m.objects, ("AsManyAsCan", n), &you), r));
            node("Selected", Value::Int(r))
        }
    };
    body.push(move_of(&m, objects));
    // Wrong lowering (scenario mutant): the steps sit beside the optional
    // move, so declining the move still does them (CR 608.2c).
    let beside = crate::toggle::on("may-move-effect-always");
    let mut out = Vec::new();
    let (inside, outside) = if beside {
        (Vec::new(), after)
    } else {
        (after, Vec::new())
    };
    body.extend(inside);
    // Wrong lowering (scenario mutant, CR 608.2c): "if you do" holds though nothing was chosen.
    if asks && !crate::toggle::on("paid-move-nothing-counts") {
        body = vec![if_chosen(iff, body, m.objects)];
    }
    if m.optional {
        let body = obj(vec![("instructions", Value::Arr(body))]);
        out.push(node(
            "Optional",
            obj(vec![("body", body), ("decider", you)]),
        ));
    } else {
        out.extend(body);
    }
    out.extend(outside);
    Some(out)
}

/// The `If` `iff` of a payment as one that runs `steps` where the target of `slot`, a `Targets` word, was
/// chosen. Asked before the move: a commander that goes to the command zone instead has still been
/// returned (CR 118.11, 903.9b).
fn if_chosen(iff: &Value, steps: Vec<Value>, slot: &Value) -> Value {
    let at = obj(vec![("index", Value::Int(0)), ("slot", args(slot).clone())]);
    let any = obj(vec![("kind", Value::Str("Any".into()))]);
    let test = obj(vec![("filter", any), ("object", node("Target", at))]);
    let then = obj(vec![("instructions", Value::Arr(steps))]);
    let a = with(args(iff), "condition", node("ObjectMatches", test));
    with(iff, "args", with(&a, "then", then))
}

/// A `ChooseObjects` of `you`, the controller, from `objects`, `count` of them.
fn choose(objects: &Value, count: (&str, &Value), you: &Value) -> Value {
    let pick = obj(vec![
        ("constraints", Value::Arr(Vec::new())),
        ("count", obj(vec![(count.0, count.1.clone())])),
        ("objects", objects.clone()),
        ("player", you.clone()),
    ]);
    node("ChooseObjects", pick)
}

/// The `Move` of `objects` that `m` is.
fn move_of(m: &Move<'_>, objects: Value) -> Value {
    let mv = obj(vec![
        ("destination", m.destination.clone()),
        ("objects", objects),
        ("qualifiers", Value::Arr(Vec::new())),
    ]);
    effect(node("Move", mv), m.r)
}

/// The payment `ins` begins with as an action of its player, where the arms of its `If` read nothing
/// of what moved (see the module docs).
fn taken(ins: &[Value]) -> Option<Vec<Value>> {
    let [pay, iff, rest @ ..] = ins else {
        return None;
    };
    let m = payment(pay)?;
    let n = m.pick?;
    let a = args(iff);
    let arms = ["then", "otherwise"].map(|k| field(a, k));
    let read = arms.iter().any(|x| reads(x, m.r) || shows(x));
    let from = field(field(field(args(m.objects), "scope"), "Players"), "zone").str();
    if !(m.enters() && from == Some("Hand") || m.destination.get("Library").is_some())
        || kind(iff) != Some("If")
        || read
        || rest.iter().any(|x| reads(x, m.r))
    {
        return None;
    }
    crate::fields::read(pay);
    let you = field(args(field(args(pay), "operation")), "player");
    let r = m.r + 1000;
    let body = vec![
        effect(choose(m.objects, ("AsManyAsCan", n), you), r),
        move_of(&m, node("Selected", Value::Int(r))),
    ];
    let act = obj(vec![
        ("body", obj(vec![("instructions", Value::Arr(body))])),
        ("player", you.clone()),
    ]);
    let cost = obj(vec![(
        "parts",
        Value::Arr(vec![obj(vec![("PlayerAction", act)])]),
    )]);
    let new = obj(vec![
        ("cost", cost),
        ("optional", Value::Bool(true)),
        ("player", you.clone()),
    ]);
    Some(vec![effect(node("PayCost", new), m.r), iff.clone()])
}

/// An instruction list with each pair of a move read, and those inside them.
fn list(ins: &[Value], at: At) -> Option<Vec<Value>> {
    let mut out = Vec::new();
    let mut hit = false;
    let mut i = 0;
    while i < ins.len() {
        if let Some(new) = pair(&ins[i..], at).or_else(|| taken(&ins[i..])) {
            out.extend(new.iter().map(|x| walk(x, at).unwrap_or_else(|| x.clone())));
            hit = true;
            i += 2;
            continue;
        }
        let new = walk(&ins[i], at);
        hit |= new.is_some();
        out.push(new.unwrap_or_else(|| ins[i].clone()));
        i += 1;
    }
    hit.then_some(out)
}

/// `v` with every instruction list in it read by [`list`]; `None` when none changed.
fn walk(v: &Value, at: At) -> Option<Value> {
    match v {
        Value::Arr(xs) => {
            let new: Vec<_> = xs.iter().map(|x| walk(x, at)).collect();
            new.iter().any(Option::is_some).then(|| {
                let each = |(n, x): (Option<Value>, &Value)| n.unwrap_or_else(|| x.clone());
                Value::Arr(new.into_iter().zip(xs).map(each).collect())
            })
        }
        Value::Obj(kv) => {
            let at = At {
                exact: at.exact && one_each(v),
                ..at
            };
            let mut out = None;
            for (k, x) in kv {
                let new = match (k.as_str(), x) {
                    ("instructions", Value::Arr(xs)) => list(xs, at).map(Value::Arr),
                    _ => walk(x, at),
                };
                if let Some(new) = new {
                    out = Some(with(out.as_ref().unwrap_or(v), k, new));
                }
            }
            out
        }
        _ => None,
    }
}

/// Whether each target of the announcement of `v`, if it has one, is exactly
/// that many: an "up to" target may be none.
fn one_each(v: &Value) -> bool {
    let targets = field(field(v, "announcement"), "targets");
    let exactly = |t: &Value| field(t, "count").get("Exactly").is_some();
    targets.arr().is_none_or(|ts| ts.iter().all(exactly))
}

/// The ability `a` with each payment that moves one object read as the move it
/// is; `None` when it makes none.
pub(in crate::lower) fn moves(a: &Value) -> Option<Value> {
    let change = field(field(args(a), "event"), "ZoneChange");
    let other = change
        .get("objects")
        .is_some_and(|o| !super::super::lanes::m1_l19::is_self_object(o));
    walk(a, At { exact: true, other })
}

/// The instructions `ins` with what a player must do, spelled as a payment that is not optional, and the `If` of
/// "if you can't" behind it read as the steps themselves and a count of what the last of them moved
/// (CR 118.12, 609.3, 608.2c). A payment of anything but a pick of cards and its move stays, and is refused as before.
///
/// Two gaps (CR 118.12) no compiled card reaches today: the count does not ask how many were demanded, so
/// of two that must be returned one that moved counts as done; and a creature that a replacement effect
/// exiles in place of its entry counts as not done, though the action was taken. A card that brings
/// either case has to close it first.
pub(in crate::lower) fn must(ins: &[Value]) -> Option<Vec<Value>> {
    let [pay, iff] = ins else {
        return None;
    };
    let op = args(field(args(pay), "operation"));
    let r = field(args(pay), "result").int()?;
    let [part] = field(field(op, "cost"), "parts").arr()? else {
        return None;
    };
    let act = part.get("PlayerAction")?;
    let you = |v| kind(field(v, "player")) == Some("AbilityController");
    let [pick, mv] = field(field(act, "body"), "instructions").arr()? else {
        return None;
    };
    let is = |v, k| kind(v) == Some("Effect") && kind(field(args(v), "operation")) == Some(k);
    let a = args(iff);
    let not = args(field(a, "condition"));
    let undone = kind(field(a, "condition")) == Some("Not")
        && kind(not) == Some("PaymentChosen")
        && args(not).int() == Some(r);
    if !(is(pay, "PayCost") && is(pick, "ChooseObjects") && is(mv, "Move"))
        || !matches!(field(op, "optional"), Value::Bool(false))
        || !(you(op) && you(act) && undone)
        || reads(field(a, "then"), r)
    {
        return None;
    }
    [pay, iff, part, not]
        .into_iter()
        .for_each(crate::fields::read);
    let act = field(args(mv), "operation");
    let onto = field(args(act), "destination").get("Battlefield").is_some();
    let moved = match onto {
        true => node("Created", Value::Int(r)),
        false => {
            let phase = Value::Str("After".into());
            node(
                "Transition",
                obj(vec![("phase", phase), ("result", Value::Int(r))]),
            )
        }
    };
    // Wrong lowering (scenario mutant, CR 609.3): who could do it is the one told "if you can't".
    let equal = if crate::toggle::on("cant-is-could") {
        "Greater"
    } else {
        "Equal"
    };
    let none = obj(vec![
        ("comparison", Value::Str(equal.into())),
        ("value", node("Constant", Value::Int(0))),
    ]);
    let nothing = obj(vec![
        ("left", node("CountObjects", moved)),
        ("test", node("Compare", none)),
    ]);
    let test = with(a, "condition", node("Compare", nothing));
    Some(vec![
        pick.clone(),
        effect(act.clone(), r),
        with(iff, "args", test),
    ])
}
