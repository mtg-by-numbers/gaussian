//! `gx-front::lower::players::chosen`: a player chosen and named inside one
//! resolution (CR 608.2c, 608.2d, 102.3).
//!
//! | Instruction | Lowers to |
//! |---|---|
//! | `ChooseValue { kind: Player, choosers: One(p), options: [Players(All or OpponentsOf(p))], count: Exactly 1 }` | [`KeywordAct::ChosePlayer`]; in the instructions after it "the chosen player" (`Chosen`) is [`PlayerRef::Bound`], up to the next such choice |
//! | `ChooseAtRandom { kind: Player, options: [the same] }` | the same with `at_random`: nobody chooses |
//! | `ChooseObjects`, `CreateContinuousEffect` or `Move` with one `OneOf(All or OpponentsOf(p))` ("an opponent chooses", "an opponent gains control") | the same choice by the controller, then the instruction with that player |
//! | the same with `OneOf(One(p))` | the instruction with `p` |
//!
//! `Chosen` outside those instructions (a static, another ability, an
//! instruction before the choice) is the player a permanent keeps and is refused
//! here. A secret choice, two players at once, any other set and a text
//! with two `OneOf`s (one player or two, it does not say) refuse.
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md).

use crate::json::Value;
use crate::lower::filter::{player_ref, player_set};
use crate::lower::{Refusal, args, kind, statics::is_inert};
use gx_ir::effect::{Effect, KeywordAct};
use gx_ir::filter::{PlayerRef, PlayerSet};

/// The first binding number of a chosen player: past every loop's.
const FIRST: usize = 128;

/// A result number at or above this is not read by a later instruction.
const UNUSED: u64 = 0x8000_0000;

fn at<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

/// The operation of the `Effect` instruction `i`, when it is a `k`.
fn op<'a>(i: &'a Value, k: &str) -> Option<&'a Value> {
    let o = args(i).get("operation")?;
    (kind(i) == Some("Effect") && kind(o) == Some(k)).then(|| args(o))
}

/// The words for a choice of a value: by a player, and by chance.
const CHOICES: [&str; 2] = ["ChooseValue", "ChooseAtRandom"];

/// Whether instruction `i` chooses a player.
fn chooses_player(i: &Value) -> bool {
    let of = |k: &&str| op(i, k).is_some_and(|a| at(a, "kind").str() == Some("Player"));
    CHOICES.iter().any(of)
}

/// The players of a `ChooseAtRandom` of a player with arguments `a`.
fn at_random(a: &Value) -> Option<&Value> {
    match a.get("options")?.arr()? {
        [o] if kind(o) == Some("Players") => Some(args(o)),
        _ => None,
    }
}

/// The chooser and the players of a `ChooseValue` of a player with arguments `a`.
fn choice(a: &Value) -> Option<(&Value, &Value)> {
    let (who, t) = (a.get("choosers")?, a.get("terms")?);
    let n = t.get("count")?.get("Exactly")?;
    let [o] = t.get("options")?.arr()? else {
        return None;
    };
    let plain = ["except", "ordered", "random", "secret", "unchosen"];
    (kind(who) == Some("One")
        && kind(n) == Some("Constant")
        && args(n).int() == Some(1)
        && kind(o) == Some("Players")
        && plain.iter().all(|k| t.get(k).is_none_or(is_inert)))
    .then(|| (args(who), args(o)))
}

/// `v` with "the chosen player" as the player `to`, up to the next choice of one in
/// each list of instructions: from there the text means that one.
fn named(v: &Value, to: &Value) -> Value {
    match v {
        _ if kind(v) == Some("Chosen") && is_inert(args(v)) => to.clone(),
        Value::Arr(xs) => {
            let next = xs.iter().position(chooses_player).unwrap_or(xs.len());
            let each = xs.iter().enumerate();
            Value::Arr(
                each.map(|(i, x)| if i < next { named(x, to) } else { x.clone() })
                    .collect(),
            )
        }
        Value::Obj(kv) => Value::Obj(kv.iter().map(|(k, x)| (k.clone(), named(x, to))).collect()),
        _ => v.clone(),
    }
}

/// The operations whose acting player [`rest`] lets the controller pick.
const BY_ONE_OF: [&str; 3] = ["ChooseObjects", "CreateContinuousEffect", "Move"];

/// The sets of the `OneOf`s in `v`, in the order they are met.
fn one_ofs<'a>(v: &'a Value, out: &mut Vec<&'a Value>) {
    match v {
        _ if kind(v) == Some("OneOf") => out.push(args(v)),
        Value::Arr(xs) => xs.iter().for_each(|x| one_ofs(x, out)),
        Value::Obj(kv) => kv.iter().for_each(|(_, x)| one_ofs(x, out)),
        _ => {}
    }
}

/// `v` with its `OneOf` as the player `to`.
fn one_as(v: &Value, to: &Value) -> Value {
    match v {
        _ if kind(v) == Some("OneOf") => to.clone(),
        Value::Arr(xs) => Value::Arr(xs.iter().map(|x| one_as(x, to)).collect()),
        Value::Obj(kv) => Value::Obj(kv.iter().map(|(k, x)| (k.clone(), one_as(x, to))).collect()),
        _ => v.clone(),
    }
}

/// The choice of one of `from` by `chooser`, or by chance (`None`), bound to `binding`.
fn pick(chooser: Option<PlayerRef>, from: &Value, binding: u8) -> Result<Effect, Refusal> {
    let from = match player_set(from)? {
        s @ (PlayerSet::All | PlayerSet::Opponents(_)) => s,
        _ => return Err("shape:chosen player set".into()),
    };
    Ok(Effect::KeywordAct(Box::new(KeywordAct::ChosePlayer {
        binding,
        chooser: chooser.unwrap_or(PlayerRef::You),
        from,
        at_random: chooser.is_none(),
    })))
}

/// What `f` finds, with nothing it read credited: a look at the text, not its lowering.
fn look<R>(f: impl FnOnce() -> R) -> Option<R> {
    let mut out = None;
    crate::fields::attempt(|| {
        out = Some(f());
        None::<()>
    });
    out
}

/// The effects of the instructions from `ins[i]`, which land at index `base` of the
/// body, when `ins[i]` chooses a player or is done by one its controller chooses.
pub(crate) fn rest(ins: &[Value], i: usize, base: usize) -> Option<Result<Vec<Effect>, Refusal>> {
    let inst = ins.get(i)?;
    let binding = u8::try_from(FIRST + base).ok()?;
    let bound = crate::json::parse(format!(r#"{{"kind":"Bound","args":{binding}}}"#).as_bytes());
    let bound = bound.ok()?;
    // Lowers `copy`, the instructions from `ins[from]` with the player named.
    let go = |first: Option<Result<Effect, Refusal>>, from: usize, copy: Value| {
        let mut out: Vec<Effect> = first.into_iter().collect::<Result<_, _>>()?;
        let since = crate::fields::mark();
        let list = copy.arr().unwrap_or(&[]);
        out.extend(crate::lower::ability::instructions_at(
            list,
            base + out.len(),
        )?);
        for (o, c) in ins[from..].iter().zip(list) {
            crate::fields::read_rewritten(since, o, c);
        }
        Ok(out)
    };
    if look(|| chooses_player(inst))? {
        return crate::fields::attempt(|| {
            let (who, from) = match op(inst, "ChooseAtRandom") {
                Some(a) => (None, at_random(a)?),
                None => choice(op(inst, "ChooseValue")?).map(|(w, from)| (Some(w), from))?,
            };
            // No later instruction reads the choice by its number.
            args(inst).get("result")?.uint().filter(|&r| r >= UNUSED)?;
            let who = who.map(player_ref).transpose();
            let first = who.and_then(|w| pick(w, from, binding));
            let copy = look(|| named(&Value::Arr(ins[i + 1..].to_vec()), &bound))?;
            Some(go(Some(first), i + 1, copy))
        });
    }
    let set = look(|| {
        let mut sets = Vec::new();
        BY_ONE_OF.iter().find_map(|k| op(inst, k))?;
        one_ofs(inst, &mut sets);
        <[&Value; 1]>::try_from(sets).ok().map(|[s]| s)
    })??;
    let (first, by) = if look(|| kind(set) == Some("One"))? {
        (None, args(set).clone())
    } else {
        (Some(pick(Some(PlayerRef::You), set, binding)), bound)
    };
    let mut list = ins[i..].to_vec();
    list[0] = look(|| one_as(inst, &by))?;
    Some(go(first, i, Value::Arr(list)))
}
