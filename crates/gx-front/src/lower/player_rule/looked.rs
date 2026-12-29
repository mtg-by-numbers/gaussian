//! `gx-front::lower::player_rule::looked`: who may look at the cards that an instruction exiles face down, when
//! a permission of the same body lets that player play them (CR 406.3, 701.20e).
//!
//! The leave to look is said in one of four places. Each is the permission's own term `may_look`, which
//! [`super::named`] reads:
//!
//! | Said | Form |
//! |---|---|
//! | before the exile, with the exile of what was seen | `LookAt(p, top n)`, `Move(Observed)` |
//! | before the exile, with the exile of the same cards of that library | `LookAt(p, top n)`, `Move(top n)` |
//! | after it, for as long as they stay | `CreateContinuousEffect` of one `Visibility` over the moved cards |
//! | beside the permission, which ends before they leave | `Visibility` as a change of that effect |
//!
//! A player who may look at a card may go on looking while it stays in exile (CR 406.3), so the look has no end
//! of its own. Of those the third stands without a permission too ([`alone`]: `Effect::ExiledGains(cards, Look)`).
//! Any other look that no permission of the same player over the same cards takes keeps the refusal, and so does a
//! look at some of the cards.
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use super::named::{cards_of, permission, player};
use super::only;
use crate::fields;
use crate::json::Value;
use crate::lower::effect_on::in_exile;
use crate::lower::lanes::m1_thisway::with;
use crate::lower::library::look_read::exiled_as;
use crate::lower::{args, kind};

/// A player who may look at the cards that the instruction with that result exiles.
type Look<'a> = (&'a Value, &'a Value);

/// The operation of the instruction `i` of kind `k`, by its arguments.
fn operation<'a>(i: &'a Value, k: &str) -> Option<&'a Value> {
    let op = args(i).get("operation")?;
    (kind(i) == Some("Effect") && kind(op) == Some(k)).then(|| args(op))
}

/// The look of `[LookAt(top n of a library, by p), Move(those cards, exile face down)]`, with the exile of the
/// top cards itself. All that `p` saw is what `p` may look at.
fn before<'a>(look: &'a Value, exile: &'a Value) -> Option<(Look<'a>, Value)> {
    let (l, a) = (operation(look, "LookAt")?, operation(exile, "Move")?);
    let seen = a.get("objects")?;
    let cards = l.get("objects").filter(|o| kind(o) == Some("Take"))?;
    let same = match kind(seen) {
        Some("Observed") => args(look).get("result") == Some(args(seen)),
        _ => seen == cards,
    };
    let down = exiled_as(a.get("destination")?, "FaceDown");
    let r = args(exile).get("result")?;
    (same && down).then_some(())?;
    let op = args(exile).get("operation")?;
    let op = with(op, "args", with(a, "objects", cards.clone()));
    let new = with(exile, "args", with(args(exile), "operation", op));
    Some(((r, l.get("player")?), new))
}

/// The look that the change `c` of the effect `a` gives its player: all the cards of one move.
fn seen<'a>(a: &'a Value, c: &'a Value) -> Option<Look<'a>> {
    let ("Visibility", v) = (kind(c) == Some("PlayerRule")).then(|| only(args(c)))?? else {
        return None;
    };
    let whole = v
        .obj()?
        .iter()
        .all(|(k, _)| k == "audience" || k == "objects");
    let own = v.get("audience").and_then(Value::str) == Some("AffectedPlayer");
    (whole && own).then_some(())?;
    Some((cards_of(v.get("objects")?)?, player(a)?))
}

/// The look that the instruction `i` is, for as long as the cards stay in exile.
fn after(i: &Value) -> Option<Look<'_>> {
    let a = operation(i, "CreateContinuousEffect")?;
    let [c] = a.get("changes")?.arr()? else {
        return None;
    };
    let ("WhileExiled" | "WhileAnyExiled", d) = only(a.get("duration")?)? else {
        return None;
    };
    let look = seen(a, c)?;
    (cards_of(d) == Some(look.0)).then_some(look)
}

/// The look beside the permission of the instruction `i`, and the instruction without it. One that lasts as long as
/// the cards stay is [`super::top`]'s to read.
fn beside(i: &Value) -> Option<(Look<'_>, Value)> {
    let a = operation(i, "CreateContinuousEffect")?;
    let [look, play] = a.get("changes")?.arr()? else {
        return None;
    };
    let lasts = only(a.get("duration")?).is_some_and(|(d, _)| d.ends_with("Exiled"));
    let look = seen(a, look).filter(|_| !lasts)?;
    let a = with(a, "changes", Value::Arr(vec![play.clone()]));
    let op = with(args(i).get("operation")?, "args", a);
    Some((look, with(i, "args", with(args(i), "operation", op))))
}

/// The looks of an ability, and the instructions that say them.
#[derive(Default)]
struct Found<'a> {
    looks: Vec<Look<'a>>,
    said: Vec<&'a Value>,
}

impl<'a> Found<'a> {
    fn add(&mut self, look: Look<'a>, said: &'a Value) {
        self.looks.push(look);
        self.said.push(said);
    }
}

/// The instructions `xs` without the looks they say, which `found` takes.
fn list<'a>(xs: &'a [Value], found: &mut Found<'a>) -> Vec<Value> {
    let (mut out, mut i) = (Vec::with_capacity(xs.len()), 0);
    while let Some(x) = xs.get(i) {
        i += 1;
        if let Some((look, exile)) = xs.get(i).and_then(|y| before(x, y)) {
            found.add(look, x);
            out.push(exile);
            i += 1;
        } else if let Some(look) = after(x) {
            found.add(look, x);
        } else if let Some((look, play)) = beside(x) {
            found.add(look, x);
            out.push(play);
        } else {
            out.push(without(x, found));
        }
    }
    out
}

/// `v` without the looks it says ([`list`]).
fn without<'a>(v: &'a Value, found: &mut Found<'a>) -> Value {
    match v {
        Value::Obj(m) => {
            let new = m.iter().map(|(k, x)| (k.clone(), without(x, found)));
            Value::Obj(new.collect())
        }
        Value::Arr(xs) => Value::Arr(list(xs, found)),
        _ => v.clone(),
    }
}

/// `v` with the term `may_look` in each permission of a player over cards they may look at; `taken` are
/// the looks that some permission has.
fn granted(v: &Value, looks: &[Look<'_>], taken: &mut [bool]) -> Value {
    if kind(v) == Some("CreateContinuousEffect")
        && let Some(p) = permission(args(v))
        && let Some(r) = p.get("cards").and_then(cards_of)
        && let who = player(args(v))
        && let Some(i) = looks.iter().position(|l| l.0 == r && Some(l.1) == who)
    {
        taken[i] = true;
        let terms = match p.get("terms") {
            Some(t @ Value::Obj(_)) => t.clone(),
            _ => Value::Obj(Vec::new()),
        };
        let p = with(p, "terms", with(&terms, "may_look", Value::Bool(true)));
        let rule = Value::Obj(vec![("PlayPermission".into(), p)]);
        let change = args(v).get("changes").and_then(Value::arr);
        let change = change.and_then(<[_]>::first).unwrap_or(&Value::Null);
        let changes = Value::Arr(vec![with(change, "args", rule)]);
        return with(v, "args", with(args(v), "changes", changes));
    }
    match v {
        Value::Obj(m) => {
            let new = m.iter().map(|(k, x)| (k.clone(), granted(x, looks, taken)));
            Value::Obj(new.collect())
        }
        Value::Arr(xs) => Value::Arr(xs.iter().map(|x| granted(x, looks, taken)).collect()),
        _ => v.clone(),
    }
}

/// The ability `a` with each look as a term of the permission; `None` when it says none here, or one that no
/// permission of the player over the cards takes.
pub(super) fn one_form(a: &Value) -> Option<Value> {
    let mut found = Found::default();
    let copy = without(a, &mut found);
    let looks = found.looks;
    let mut taken = vec![false; looks.len()];
    let copy = granted(&copy, &looks, &mut taken);
    (!looks.is_empty() && taken.iter().all(|x| *x)).then_some(copy)
}

/// The instructions `ins` of the ability `a` with each look of its controller that stands without a permission as
/// the effect the cards in exile gain (CR 406.3), which [`crate::lower::effect_on`] reads; `None` without one.
pub(in crate::lower) fn alone(a: &Value, ins: &[Value]) -> Option<Vec<Value>> {
    let gained = |i: &Value| {
        let (cards, who) = after(i)?;
        (kind(who) == Some("AbilityController")).then(|| with(i, "args", gains(args(i), cards)))
    };
    let new: Vec<_> = ins.iter().map(gained).collect();
    if new.iter().all(Option::is_none) || one_form(a).is_some() {
        return None;
    }
    let kept = new.into_iter().zip(ins);
    Some(kept.map(|(n, i)| n.unwrap_or_else(|| i.clone())).collect())
}

/// The arguments `i` of an instruction with its operation as the look that `cards` gain in exile.
fn gains(i: &Value, cards: &Value) -> Value {
    let obj =
        |m: Vec<(&str, Value)>| Value::Obj(m.into_iter().map(|(k, v)| (k.to_owned(), v)).collect());
    let text = |s: &str| Value::Str(s.to_owned());
    let look = obj(vec![
        ("family", text("ExiledCardEffect")),
        ("form", text("IsLookedAt")),
        ("operands", Value::Arr(Vec::new())),
    ]);
    let on = obj(vec![
        ("subject", obj(vec![("Objects", in_exile(cards))])),
        (
            "effects",
            Value::Arr(vec![obj(vec![("kind", text("Term")), ("args", look)])]),
        ),
    ]);
    let op = obj(vec![("kind", text("EffectOn")), ("args", on)]);
    with(i, "operation", op)
}

/// Credits the looks of the ability `a` that [`one_form`] says another way.
pub(super) fn credit(a: &Value) {
    if one_form(a).is_none() {
        return;
    }
    let mut found = Found::default();
    without(a, &mut found);
    for x in &found.said {
        // Beside a permission the look alone is said another way.
        let changes = operation(x, "CreateContinuousEffect").and_then(|a| a.get("changes"));
        let it = match changes.and_then(Value::arr) {
            Some([look, _]) => look,
            _ => x,
        };
        let why = "CR 406.3: who looked at the cards is who may look at them in exile";
        fields::consume(it, why);
    }
    beside_no_term(a, &found.looks);
}

/// Credits the term `may_look` of each permission in `v` that says no, where one of `looks` says it for the same
/// player and the same cards ([`granted`]).
fn beside_no_term(v: &Value, looks: &[Look<'_>]) {
    if kind(v) == Some("CreateContinuousEffect")
        && let Some(c) = args(v)
            .get("changes")
            .and_then(Value::arr)
            .and_then(<[_]>::last)
        && let Some(p) = args(c).get("PlayPermission")
        && let Some(r) = p.get("cards").and_then(cards_of)
        && let who = player(args(v))
        && looks.iter().any(|l| l.0 == r && Some(l.1) == who)
        && let Some(no) = p.get("terms").and_then(|t| t.get("may_look"))
    {
        fields::consume(
            no,
            "CR 406.3: the leave to look is said by an instruction or a change of its own",
        );
    }
    match v {
        Value::Obj(m) => m.iter().for_each(|(_, x)| beside_no_term(x, looks)),
        Value::Arr(xs) => xs.iter().for_each(|x| beside_no_term(x, looks)),
        _ => {}
    }
}
