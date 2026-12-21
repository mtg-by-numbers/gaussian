//! `template::discard_watch::read`: a discard trigger read from the printed record of the
//! card-data release: its event, its body as one fact, a cycling cost, one target.

use super::model::{Out, Who};
use crate::template::face::{Sym, arr_at, at, int_at, plain_syms, str_at, sym};
use crate::template::two::{Eff, plain_ann, single_effect};
use gx_front::json::Value;

fn you(v: Option<&Value>) -> bool {
    v.is_some_and(|v| {
        str_at(v, &["kind"]) == Some("One")
            && str_at(v, &["args", "kind"]) == Some("AbilityController")
    })
}

fn source(v: Option<&Value>) -> bool {
    v.is_some_and(|v| {
        str_at(v, &["kind"]) == Some("One") && str_at(v, &["args", "kind"]) == Some("Source")
    })
}

fn constant(v: Option<&Value>) -> Option<i64> {
    let v = v?;
    (str_at(v, &["kind"]) == Some("Constant")).then(|| int_at(v, &["args"]))?
}

/// The one operation of `body`, and whether it is optional ("you may").
fn one_op(body: &Value) -> Option<(&Value, bool)> {
    let [ins] = arr_at(body, &["instructions"])? else {
        return None;
    };
    match str_at(ins, &["kind"])? {
        "Effect" => Some((body, false)),
        "Optional" if str_at(ins, &["args", "decider", "kind"]) == Some("AbilityController") => {
            let inner = at(ins, &["args", "body"])?;
            let [one] = arr_at(inner, &["instructions"])? else {
                return None;
            };
            (str_at(one, &["kind"]) == Some("Effect")).then_some((inner, true))
        }
        _ => None,
    }
}

/// What a trigger body does ([`Out`]) and whether it is optional; `None` for a body the
/// template does not read. `damage` is false for a source whose damage is not a plain loss
/// of life (lifelink, infect, wither).
pub fn out(body: &Value, damage: bool) -> Option<(Out, bool)> {
    let (body, may) = one_op(body)?;
    let life = |e| match e {
        Eff::Gain(n) => Some(Out::Life(n)),
        Eff::Lose(n) => Some(Out::Life(-n)),
        Eff::Draw(_) => None,
    };
    if let Some(o) = single_effect(Some(body), false, false).and_then(life) {
        return Some((o, may));
    }
    if let Some(Eff::Lose(n)) = single_effect(Some(body), true, damage) {
        return Some((Out::That(n), may));
    }
    let op = at(body, &["instructions"])?.arr()?.first()?;
    let op = at(op, &["args", "operation"])?;
    let a = op.get("args")?;
    let o = match str_at(op, &["kind"])? {
        "DealDamage" if damage => each_damage(a)?,
        "CreateContinuousEffect" => pump(a)?,
        "PutCounters" => plus_counters(a)?,
        "CreateTokens" => plain_tokens(a)?,
        _ => return None,
    };
    Some((o, may))
}

/// Damage to each opponent of the ability's controller, a fixed amount and nothing else.
fn each_damage(a: &Value) -> Option<Out> {
    let r = a.get("recipients")?;
    let each = str_at(r, &["kind"]) == Some("Players")
        && str_at(r, &["args", "kind"]) == Some("OpponentsOf")
        && str_at(r, &["args", "args", "kind"]) == Some("AbilityController")
        && arr_at(a, &["additional"]).is_some_and(<[_]>::is_empty)
        && a.get("rider").is_some_and(Value::is_null);
    let n = each.then(|| constant(a.get("amount")))??;
    (n > 0).then_some(Out::Each(n))
}

/// A fixed pump of the source until end of turn.
fn pump(a: &Value) -> Option<Out> {
    let [ch] = arr_at(a, &["changes"])? else {
        return None;
    };
    let me = source(at(a, &["affected", "Objects"]))
        && str_at(a, &["duration"]) == Some("EndOfTurn")
        && str_at(ch, &["kind"]) == Some("Pump");
    let p = me.then(|| constant(at(ch, &["args", "power"])))??;
    let t = constant(at(ch, &["args", "toughness"]))?;
    (p > 0 && t >= 0).then_some(Out::Power(p))
}

/// A fixed number of +1/+1 counters on the source.
fn plus_counters(a: &Value) -> Option<Out> {
    let [pl] = arr_at(a, &["placements"])? else {
        return None;
    };
    let plus = arr_at(pl, &["kind", "PowerToughness"])
        .is_some_and(|x| x.iter().map(Value::int).eq([Some(1), Some(1)]));
    let me = plus
        && str_at(pl, &["recipients", "kind"]) == Some("Objects")
        && source(at(pl, &["recipients", "args"]))
        && pl.get("selection").is_some_and(Value::is_null);
    let n = me.then(|| constant(pl.get("amount")))??;
    (n > 0).then_some(Out::Power(n))
}

/// A fixed number of creature tokens with no abilities and toughness over 0, for the
/// ability's controller.
fn plain_tokens(a: &Value) -> Option<Out> {
    let [tok] = arr_at(a, &["tokens"])? else {
        return None;
    };
    let d = at(tok, &["recipe", "Defined"])?;
    let creature =
        arr_at(d, &["card_types"]).is_some_and(|t| t.iter().map(Value::str).eq([Some("Creature")]));
    let lives = arr_at(d, &["power_toughness"])
        .and_then(|pt| constant(pt.get(1)))
        .is_some_and(|t| t > 0);
    let plain = you(a.get("players"))
        && at(a, &["entry", "controller"]).is_some_and(Value::is_null)
        && arr_at(d, &["abilities"]).is_some_and(<[_]>::is_empty)
        && d.get("abilities_of").is_some_and(Value::is_null);
    let n = (creature && lives && plain).then(|| constant(tok.get("amount")))??;
    (n > 0).then_some(Out::Tokens(n))
}

/// The discard event of a triggered ability `t`: who, whether only a cycled card, and
/// whether only its own card. One trigger for each card, of any kind; nothing else is read.
pub fn event(t: &Value) -> Option<(Who, bool, bool)> {
    let d = at(t, &["event", "Discard"])?;
    let cycled = match str_at(d, &["kind"])? {
        "Any" => false,
        "Cycling" => true,
        _ => return None,
    };
    let p = d.get("players")?;
    let who = match str_at(p, &["kind"])? {
        "All" => Who::Any,
        "One" if you(Some(p)) => Who::You,
        "OpponentsOf" if str_at(p, &["args", "kind"]) == Some("AbilityController") => Who::Opponent,
        _ => return None,
    };
    let Value::Bool(own) = *d.get("source_only")? else {
        return None;
    };
    let plain = str_at(d, &["grouping"]) == Some("Card")
        && str_at(d, &["cards", "kind"]) == Some("Any")
        && (plain_ann(t) || aim(t).is_some())
        && t.get("intervening_if").is_some_and(Value::is_null)
        && at(t, &["limits", "per_turn"]).is_some_and(Value::is_null)
        && at(t, &["limits", "total"]).is_some_and(Value::is_null);
    plain.then_some((who, cycled, own))
}

/// The mana of a cycling ability `s` (a hand scope around an activated ability of cycling
/// origin with no search, whose cost is mana and the discard of the card itself).
pub fn cycling(s: &Value) -> Option<Vec<Sym>> {
    let hand = arr_at(s, &["zones"]).is_some_and(|z| z.iter().map(Value::str).eq([Some("Hand")]));
    let a = at(s, &["ability"])?;
    let act = (hand && str_at(a, &["kind"]) == Some("Activated")).then(|| a.get("args"))??;
    at(act, &["origin", "Cycling", "search"]).filter(|v| v.is_null())?;
    let [mana, disc] = arr_at(act, &["cost", "parts"])? else {
        return None;
    };
    let me = str_at(disc, &["Discard", "filter", "kind"]) == Some("SameObject")
        && str_at(disc, &["Discard", "filter", "args", "kind"]) == Some("Source");
    let syms: Vec<Sym> = arr_at(mana, &["Mana"])?.iter().map(sym).collect();
    (me && plain_syms(&syms, false)).then_some(syms)
}

/// The trigger of a scope `s` of every zone around a triggered ability ("when you cycle
/// this card").
pub(super) fn scoped_trigger(s: &Value) -> Option<&Value> {
    let every = arr_at(s, &["zones"]).is_some_and(|z| z.len() == 8);
    let a = at(s, &["ability"])?;
    (every && str_at(a, &["kind"]) == Some("Triggered") && s.get("condition")?.is_null())
        .then(|| a.get("args"))?
}

/// The one target of a trigger `t` the template reads: one creature on the battlefield.
/// `Some(true)` when it must be one an opponent of the ability's controller controls,
/// `Some(false)` for any creature; `None` for no target or any other.
pub fn aim(t: &Value) -> Option<bool> {
    let ann = t.get("announcement")?;
    let [tg] = arr_at(ann, &["targets"])? else {
        return None;
    };
    let field = arr_at(tg, &["kind", "Object", "zones"])
        .is_some_and(|z| z.iter().map(Value::str).eq([Some("Battlefield")]));
    let plain = ann.get("modes")?.is_null()
        && tg.get("chooser")?.is_null()
        && tg.get("distribute")?.is_null()
        && tg.get("players")?.is_null()
        && arr_at(tg, &["constraints"]).is_some_and(<[_]>::is_empty)
        && constant(at(tg, &["count", "Exactly"])) == Some(1)
        && str_at(tg, &["kind", "Object", "kind"]) == Some("Permanent")
        && field;
    let creature = |f: &Value| {
        str_at(f, &["kind"]) == Some("CardType") && str_at(f, &["args"]) == Some("Creature")
    };
    let f = plain.then(|| tg.get("filter"))??;
    if creature(f) {
        return Some(false);
    }
    // A creature (or one more permanent type) an opponent controls.
    let [kind, ctl] = arr_at(f, &["args"]).filter(|_| str_at(f, &["kind"]) == Some("AllOf"))?
    else {
        return None;
    };
    let either = str_at(kind, &["kind"]) == Some("AnyOf")
        && arr_at(kind, &["args"]).is_some_and(|x| x.iter().any(creature));
    let foes = str_at(ctl, &["kind"]) == Some("ControlledBy")
        && str_at(ctl, &["args", "kind"]) == Some("OpponentsOf")
        && str_at(ctl, &["args", "args", "kind"]) == Some("AbilityController");
    ((either || creature(kind)) && foes).then_some(true)
}

/// Whether `v` names the trigger's one target.
fn target(v: Option<&Value>) -> bool {
    v.is_some_and(|v| {
        str_at(v, &["kind"]) == Some("One")
            && str_at(v, &["args", "kind"]) == Some("Target")
            && int_at(v, &["args", "args", "index"]) == Some(0)
            && int_at(v, &["args", "args", "slot"]) == Some(0)
    })
}

/// What the body of a trigger with one target creature does to it ([`Out::Aimed`]) and
/// whether it is optional: a fixed change of power and toughness until end of turn, or
/// +1/+1 counters. `None` for any other body.
pub fn aimed_out(body: &Value, foes: bool) -> Option<(Out, bool)> {
    let (body, may) = one_op(body)?;
    let op = at(body, &["instructions"])?.arr()?.first()?;
    let op = at(op, &["args", "operation"])?;
    let a = op.get("args")?;
    let (power, toughness) = match str_at(op, &["kind"])? {
        "CreateContinuousEffect" => {
            let [ch] = arr_at(a, &["changes"])? else {
                return None;
            };
            let it = target(at(a, &["affected", "Objects"]))
                && str_at(a, &["duration"]) == Some("EndOfTurn")
                && str_at(ch, &["kind"]) == Some("Pump");
            let p = it.then(|| constant(at(ch, &["args", "power"])))??;
            (p, constant(at(ch, &["args", "toughness"]))?)
        }
        "PutCounters" => {
            let [pl] = arr_at(a, &["placements"])? else {
                return None;
            };
            let plus = arr_at(pl, &["kind", "PowerToughness"])
                .is_some_and(|x| x.iter().map(Value::int).eq([Some(1), Some(1)]));
            let it = plus
                && str_at(pl, &["recipients", "kind"]) == Some("Objects")
                && target(at(pl, &["recipients", "args"]))
                && pl.get("selection").is_some_and(Value::is_null);
            let n = it.then(|| constant(pl.get("amount")))??;
            (n, n)
        }
        _ => return None,
    };
    let out = Out::Aimed {
        power,
        toughness,
        foes,
    };
    Some((out, may))
}
