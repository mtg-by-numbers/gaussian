//! `gx-front::lower::replace_draw`: a draw that becomes no draw, more draws, more
//! draws with a loss of life, a win of the game, or one thing its replacement's controller does,
//! always or when that player so chooses (CR 104.2b, 121.6, 614.1a, 614.10, 614.11). And a loss of the
//! game or a destruction that becomes such a text ([`loss`], [`of_object`]; CR 104.3, 614.6, 701.8a).
//!
//! Design: [07-replacement.md](../../../../docs/hld/07-replacement.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::replace::change;
use super::{args, filter, kind, replace_body};
use crate::json::Value;
use gx_ir::ability::{Ability, DrawnInstead, Repl, Replaced};
use gx_ir::effect::Body;
use gx_ir::filter::{PlayerRef, PlayerSet};
use gx_ir::shield::{BodyAct, BodyOn, BodyStep};

fn field<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

/// `v` as a constant from 1.
fn constant(v: &Value) -> Option<u8> {
    super::constant(v)
        .and_then(|n| u8::try_from(n).ok())
        .filter(|n| *n > 0)
}

/// Whether `who` is the player whose draw is replaced: that player by reference,
/// or this ability's controller when only their draws are.
fn same(who: &Value, yours: bool) -> bool {
    kind(who) == Some("One")
        && match kind(args(who)) {
            Some("EventSubject") => true,
            Some("AbilityController") => yours,
            _ => false,
        }
}

/// The replacement of each single draw by `player`'s players with the rest of its
/// body, `None` for any other event or body.
pub(super) fn repl(player: &Value, x: &Value) -> Option<Repl> {
    let later = match field(player, "event").str()? {
        "Draw" => false,
        // "Except the first one they draw in each of their draw steps".
        "DrawExceptFirstInDrawStep" => true,
        _ => return None,
    };
    let players = filter::player_set(field(player, "players")).ok()?;
    let yours = players == PlayerSet::One(PlayerRef::You);
    if !yours
        && !matches!(
            players,
            PlayerSet::All | PlayerSet::Opponents(PlayerRef::You)
        )
    {
        return None;
    }
    let all = x.get("body")?.get("instructions")?.arr()?;
    let chosen = chosen(all).filter(|_| yours);
    let rest = match &chosen {
        Some(c) => c,
        None => cancelled(all)?,
    };
    let instead = plain(rest, yours).or_else(|| run(rest, yours))?;
    Some(Repl::DrawInstead {
        players,
        later,
        instead,
        optional: chosen.is_some(),
    })
}

/// Your scry with the rest of its body in its place: "that many" is as many cards (CR 614.6, 701.22a).
pub(super) fn scry(player: &Value, x: &Value) -> Option<Repl> {
    let you = filter::player_set(field(player, "players")).ok()? == PlayerSet::One(PlayerRef::You);
    if field(player, "event").str() != Some("Scry") || !you {
        return None;
    }
    let rest = cancelled(x.get("body")?.get("instructions")?.arr()?)?;
    let whole = Value::Obj(vec![("instructions".into(), Value::Arr(rest.to_vec()))]);
    let body = that_many(&whole, whole.clone())?;
    Some(Repl::TextInstead(Replaced::YourScry, Box::new(body)))
}

/// `text`, which says what `whole` does, as the text of an ability: its words mean what they do where your scry
/// triggers one, "that many" as many cards.
fn that_many(whole: &Value, text: Value) -> Option<Body> {
    let named = |k: &str| ("kind".to_owned(), Value::Str(k.into()));
    let you = Value::Obj(vec![
        named("One"),
        ("args".into(), Value::Obj(vec![named("AbilityController")])),
    ]);
    let done = Value::Obj(vec![
        ("event".into(), Value::Str("Scries".into())),
        ("players".into(), you),
    ]);
    let since = crate::fields::mark();
    let body = replace_body::after(Value::Obj(vec![("Player".into(), done)]), text.clone())?;
    crate::fields::read_rewritten(since, whole, &text);
    Some(body)
}

/// All the cards a player would draw by one instruction, one of them or at least as many as it says, with the rest of
/// the body in their place (CR 121.2a, 614.6, 616.1g). `None` for any other event or body.
pub(super) fn whole(event: &Value, x: &Value) -> Option<Repl> {
    let (event, least) = match event.get("Measured") {
        Some(m) if field(m, "comparison").str() == Some("GreaterOrEqual") => {
            (field(m, "event"), constant(field(m, "amount"))?)
        }
        Some(_) => return None,
        None => (event, 1),
    };
    let player = event.get("Player")?;
    if field(player, "event").str() != Some("DrawCards") {
        return None;
    }
    let players = filter::player_set(field(player, "players")).ok()?;
    let yours = players == PlayerSet::One(PlayerRef::You);
    if !yours && players != PlayerSet::Opponents(PlayerRef::You) {
        return None;
    }
    let rest = cancelled(x.get("body")?.get("instructions")?.arr()?)?;
    let whole = Value::Obj(vec![("instructions".into(), Value::Arr(rest.to_vec()))]);
    // The player who would draw follows the text; who has the effect is then the controller of its permanent.
    let text = if yours {
        whole.clone()
    } else {
        through_it(&whole)
    };
    let body = that_many(&whole, drawer(&text, yours)?)?;
    Some(Repl::TextInstead(
        Replaced::Draws(players, least),
        Box::new(body),
    ))
}

/// `v` with the controller of the ability named as the controller of its permanent.
fn through_it(v: &Value) -> Value {
    match v {
        Value::Obj(_) if kind(v) == Some("AbilityController") => {
            let named = |k: &str| ("kind".to_owned(), Value::Str(k.into()));
            let source = Value::Obj(vec![named("Source")]);
            Value::Obj(vec![named("ControllerOf"), ("args".into(), source)])
        }
        Value::Arr(all) => Value::Arr(all.iter().map(through_it).collect()),
        Value::Obj(all) => Value::Obj(
            all.iter()
                .map(|(k, v)| (k.clone(), through_it(v)))
                .collect(),
        ),
        other => other.clone(),
    }
}

/// Your loss of the game with the rest of its body in its place, always the text of an ability of yours
/// (CR 104.3, 614.6); `None` for any other event or body. What the text moves could be moved at the time of the
/// loss as well, and a player would choose where to (CR 704.7): such a text is not read,
/// but for one that moves its own permanent, which [`super::held`] keeps off where that is a creature.
pub(super) fn loss(player: &Value, x: &Value) -> Option<Repl> {
    let you = filter::player_set(field(player, "players")).ok()? == PlayerSet::One(PlayerRef::You);
    if field(player, "event").str() != Some("LoseGame") || !you {
        return None;
    }
    let rest = cancelled(x.get("body")?.get("instructions")?.arr()?)?;
    let moves = |i: &Value| {
        let k = kind(field(args(i), "operation"));
        let itself = k == Some("Move") && {
            let of = field(args(field(args(i), "operation")), "objects");
            kind(of) == Some("One") && kind(args(of)) == Some("Source")
        };
        kind(i) != Some("Effect") || !itself && matches!(k, Some("Move" | "Sacrifice" | "Destroy"))
    };
    if rest.iter().any(moves) {
        return None;
    }
    match run(rest, true)? {
        DrawnInstead::Run(text) if !rest.is_empty() => {
            Some(Repl::TextInstead(Replaced::YourLoss, text))
        }
        _ => None,
    }
}

/// The destruction, the explore or the connive of an object of `event` with the rest of its body in its place, the text of an ability of
/// yours that names that object (CR 614.6, 701.8a, 701.44a, 701.50a); `None` for any other event or body.
pub(super) fn of_object(event: &Value, x: &Value) -> Option<Repl> {
    let of = filter::filter(field(event, "objects")).ok()?;
    let of = match field(event, "event").str()? {
        "Destroyed" => Replaced::Destroyed(of),
        "Explores" => Replaced::Explores(of),
        "Connives" => Replaced::Connives(of),
        _ => return None,
    };
    let rest = cancelled(x.get("body")?.get("instructions")?.arr()?)?;
    if rest.is_empty() {
        return None;
    }
    let whole = Value::Obj(vec![("instructions".into(), Value::Arr(rest.to_vec()))]);
    let text = it_named(&whole);
    let since = crate::fields::mark();
    let body = super::evsubj::beside(|| super::ability::body(Some(&text), Vec::new())).ok()?;
    crate::fields::read_rewritten(since, &whole, &text);
    Some(Repl::TextInstead(of, Box::new(body)))
}

/// `v` with the object of the event named as what an ability has beside its event's objects, for no event
/// happens that has it.
fn it_named(v: &Value) -> Value {
    match v {
        Value::Str(s) if s == "EventSubject" => Value::Str("EventStackObject".into()),
        Value::Arr(all) => Value::Arr(all.iter().map(it_named).collect()),
        Value::Obj(all) => {
            let one = |(k, v): &(String, Value)| (k.clone(), it_named(v));
            Value::Obj(all.iter().map(one).collect())
        }
        other => other.clone(),
    }
}

/// `r`, read from `x`, as an effect makes it for a draw to come: a token in the draw's place is the text of an
/// ability too, since the rows of an effect name no token of the card (CR 111.4, 614.11).
pub(super) fn made(r: Repl, x: &Value) -> Repl {
    let all = |x: &Value| {
        x.get("body")?
            .get("instructions")?
            .arr()
            .map(<[Value]>::to_vec)
    };
    match r {
        Repl::DrawInstead {
            players,
            later,
            instead:
                DrawnInstead::Step(BodyStep {
                    act: BodyAct::Tokens(_),
                    ..
                }),
            optional: false,
        } if let Some(text) = all(x)
            .as_deref()
            .and_then(cancelled)
            .and_then(|rest| run(rest, players == PlayerSet::One(PlayerRef::You))) =>
        {
            Repl::DrawInstead {
                players,
                later,
                instead: text,
                optional: false,
            }
        }
        r => r,
    }
}

/// What needs no question and no result in place of a draw: no draw, more draws, a loss of life with
/// them, a win, or one thing done a fixed number of times.
fn plain(rest: &[Value], yours: bool) -> Option<DrawnInstead> {
    let ops: Option<Vec<&Value>> = rest
        .iter()
        .map(|i| (kind(i) == Some("Effect")).then(|| field(args(i), "operation")))
        .collect();
    // The number of an operation `name` done by the drawing player.
    let number = |op: &Value, name: &str| {
        let a = args(op);
        (kind(op) == Some(name) && same(field(a, "players"), yours))
            .then(|| constant(field(a, "amount")))
            .flatten()
    };
    Some(match ops?.as_slice() {
        [] => DrawnInstead::Nothing,
        [one] => {
            let a = args(one);
            let wins = kind(one) == Some("Keyword")
                && field(a, "action").str() == Some("WinGame")
                && same(field(a, "actor"), yours);
            if wins {
                DrawnInstead::Win
            } else {
                match number(one, "Draw") {
                    Some(n) => DrawnInstead::Draw(n),
                    None => DrawnInstead::Step(done(rest.first()?)?),
                }
            }
        }
        [draw, lose] => DrawnInstead::DrawAndLose(number(draw, "Draw")?, number(lose, "LoseLife")?),
        _ => return None,
    })
}

/// Anything else that `rest` has the player who would draw do in its place, as the text of an ability of
/// that player (CR 614.11). `yours`: only your draws are replaced. A text that names this permanent's
/// controller beside another player's draw is not read.
fn run(rest: &[Value], yours: bool) -> Option<DrawnInstead> {
    let steps: Vec<Value> = rest.iter().map(drawn_not).collect();
    let steps = super::pay::moved::must(&steps).unwrap_or(steps);
    let whole = Value::Obj(vec![("instructions".into(), Value::Arr(steps.clone()))]);
    let steps = revealed(&steps).unwrap_or(steps);
    let text = Value::Obj(vec![("instructions".into(), Value::Arr(steps))]);
    let text = drawer(&text, yours)?;
    let since = crate::fields::mark();
    let body = crate::fields::attempt(|| super::ability::body(Some(&text), Vec::new()).ok())
        .or_else(|| shown(&text))?;
    crate::fields::read_rewritten(since, &whole, &text);
    Some(DrawnInstead::Run(Box::new(body)))
}

/// `text` as the body of a spell with no target: what a card revealed in it is, is read there.
fn shown(text: &Value) -> Option<Body> {
    let args = Value::Obj(vec![("body".into(), text.clone())]);
    let whole = Value::Obj(vec![
        ("kind".into(), Value::Str("Spell".into())),
        ("args".into(), args),
    ]);
    match super::lanes::ability(&whole)?.ok()? {
        Ability::Spell(body) => Some(body),
        _ => None,
    }
}

/// `steps`, which reveal the top card and then ask what it is, with a move of the top card, named anew where it is
/// what was asked for, as a move of the card revealed: nothing moved between the two (CR 608.2c, 701.20b).
fn revealed(steps: &[Value]) -> Option<Vec<Value>> {
    let [show, ask] = steps else { return None };
    let op = |i: &Value| args(i).get("operation").cloned();
    let shown = op(show).filter(|o| kind(show) == Some("Effect") && kind(o) == Some("Reveal"))?;
    let card = field(args(&shown), "objects");
    let then = field(args(ask), "then");
    let (first, more) = field(then, "instructions").arr()?.split_first()?;
    let moved = op(first).filter(|o| kind(first) == Some("Effect") && kind(o) == Some("Move"))?;
    if kind(ask) != Some("If") || field(args(&moved), "objects") != card {
        return None;
    }
    let put = |v: &Value, k: &str, new: Value| super::anyof::with(v, k, &new);
    let it = Value::Obj(vec![
        ("kind".into(), Value::Str("Observed".into())),
        ("args".into(), field(args(show), "result").clone()),
    ]);
    let moved = put(&moved, "args", put(args(&moved), "objects", it));
    let first = put(first, "args", put(args(first), "operation", moved));
    let all = Value::Arr([&[first], more].concat());
    let then = put(then, "instructions", all);
    let ask = put(ask, "args", put(args(ask), "then", then));
    Some(vec![show.clone(), ask])
}

/// `v` without the steps that say once more that the draw doesn't happen.
fn drawn_not(v: &Value) -> Value {
    match v {
        Value::Arr(all) => {
            let steps = all.iter().filter(|v| !cancels(v));
            Value::Arr(steps.map(drawn_not).collect())
        }
        Value::Obj(all) => {
            let one = |(k, v): &(String, Value)| (k.clone(), drawn_not(v));
            Value::Obj(all.iter().map(one).collect())
        }
        other => other.clone(),
    }
}

/// `v` with the player who would draw as the ability's controller; `None` when it names this permanent's
/// controller and that may be another player.
fn drawer(v: &Value, yours: bool) -> Option<Value> {
    let you = || Value::Str("AbilityController".into());
    Some(match v {
        Value::Str(s) if s == "EventSubject" => you(),
        Value::Str(s) if s == "AbilityController" => yours.then(you)?,
        Value::Arr(all) => {
            let steps = all.iter().map(|v| drawer(v, yours));
            Value::Arr(steps.collect::<Option<_>>()?)
        }
        Value::Obj(all) => {
            let one = |(k, v): &(String, Value)| Some((k.clone(), drawer(v, yours)?));
            Value::Obj(all.iter().map(one).collect::<Option<_>>()?)
        }
        other => other.clone(),
    })
}

/// The instructions after the change that cancels the draw.
fn cancelled(all: &[Value]) -> Option<&[Value]> {
    let (first, rest) = all.split_first()?;
    cancels(first).then_some(rest)
}

/// Whether `i` is the change that cancels the draw.
fn cancels(i: &Value) -> bool {
    change(i).and_then(Value::str) == Some("Cancel")
}

/// What you may do in place of your draw: of the programs you choose from, those before the last, when
/// the last one draws the card after all; more than one of them are a choice of their own. The data may
/// cancel the draw before the choice too.
fn chosen(all: &[Value]) -> Option<Vec<Value>> {
    let [one] = cancelled(all).unwrap_or(all) else {
        return None;
    };
    let op = args(one).get("operation")?;
    let a = args(op);
    let you = |who: &Value| filter::player_set(who).ok() == Some(PlayerSet::One(PlayerRef::You));
    let (last, first) = field(a, "options").arr()?.split_last()?;
    let steps = |o| {
        (kind(o) == Some("Program"))
            .then(|| args(o).get("instructions")?.arr())
            .flatten()
    };
    let [drawn] = cancelled(steps(last)?)? else {
        return None;
    };
    let draw = args(drawn).get("operation")?;
    let whole = kind(one) == Some("Effect")
        && kind(op) == Some("ChooseAction")
        && you(field(a, "actor"))
        && matches!(field(a, "villainous"), Value::Bool(false))
        && kind(drawn) == Some("Effect")
        && kind(draw) == Some("Draw")
        && you(field(args(draw), "players"))
        && constant(field(args(draw), "amount")) == Some(1);
    if !whole {
        return None;
    }
    let done: Option<Vec<Vec<Value>>> = (first.iter())
        .map(|o| Some(cancelled(steps(o)?)?.to_vec()))
        .collect();
    let mut done = done?;
    if let [_] = done.as_slice() {
        return done.pop();
    }
    let put = |v: &Value, k: &str, new: Value| super::anyof::with(v, k, &new);
    let options = (first.iter().zip(done))
        .map(|(o, d)| put(o, "args", put(args(o), "instructions", Value::Arr(d))))
        .collect();
    let op = put(op, "args", put(a, "options", Value::Arr(options)));
    Some(vec![put(one, "args", put(args(one), "operation", op))])
}

/// Whether `instead` is done to the permanent the replacement belongs to.
pub(super) fn on_source(instead: &DrawnInstead) -> bool {
    matches!(
        instead,
        DrawnInstead::Step(BodyStep {
            act: BodyAct::Put(..),
            ..
        })
    )
}

/// The one instruction `i` done in place of the draw by the replacement's controller.
fn done(i: &Value) -> Option<BodyStep> {
    let step = replace_body::step(i, None)?;
    // Counters elsewhere and milled cards in place of a draw: no card that is served has them.
    let known = matches!(
        step.act,
        BodyAct::Draw | BodyAct::GainLife | BodyAct::Tokens(_) | BodyAct::Put(_, BodyOn::Source)
    );
    (known && step.fixed != 0).then_some(step)
}
