//! `gx-front::lower::players::secret`: numbers that players choose hidden from each other and show together
//! (CR 101.4, 107.1, 608.2d).
//!
//! | The release | Lowers to |
//! |---|---|
//! | `ChooseValue { kind: Number, terms: { secret } }`, any number or one of at least 0 | [`Secret::Number`] from 0 to the most a question offers |
//! | `RevealChoices { kind: Number }` | [`Secret::Reveal`] |
//! | `PlayerNumber { ChosenNumber, p }` | [`Answer::Of`] |
//! | `AmongPlayers { Maximum or Minimum, ChosenNumber, All }` | [`Answer::Highest`], [`Answer::Lowest`] |
//! | `ChoseExtreme { highest, player }` | the player's number is that one |
//! | `PlayerIn { p, Matching { b, ChoseExtreme of b } }` | the same of `p` ([`of_one`]) |
//!
//! What the players chose of words or of the players, secretly or not, is written by [`super::vote`] alone, in the
//! words [`WORD`], [`PLAYER`], [`TIMES`] and [`FOR_PLAYER`] that no parser has.
//!
//! The text has no highest number; a question has ([`gx_prog::op::ANY_MOST`]). A lowest above 0 is refused: a
//! question from there offers too few. So is a secret choice of anything but a number, and a condition on the
//! numbers of some of the players.
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md).

use super::raw;
use crate::json::Value;
use crate::lower::filter::{player_ref, player_set};
use crate::lower::{Refusal, args, kind, shape, statics::is_inert};
use gx_ir::arith::Expr;
use gx_ir::effect::Effect;
use gx_ir::filter::PlayerSet;
use gx_ir::flow::Cond;
use gx_ir::secret::{Answer, Secret};
use gx_ir::value::{Cmp, Value as Num};

/// The choice of a word by one player for one: [`Secret::Word`].
pub(super) const WORD: &str = "ChosenWord";
/// The choice of a player: [`Secret::Player`].
pub(super) const PLAYER: &str = "ChosenPlayer";
/// How many chose a word: [`Answer::Times`].
pub(super) const TIMES: &str = "TimesChosen";
/// How many chose a player: [`Answer::ForPlayer`].
pub(super) const FOR_PLAYER: &str = "TimesChosenFor";

/// The largest number a question offers: `gx_prog::op::ANY_MOST`, which this crate can't name.
const MOST: u8 = 250;

fn at<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

/// The step the operation `k` with arguments `a` is; `None` for no secret choice.
pub(in crate::lower) fn effect(k: &str, a: &Value) -> Option<Result<Effect, Refusal>> {
    let step = match k {
        WORD => word(a),
        PLAYER => among_players(a),
        "ChooseValue" if matches!(raw(raw(a, "terms")?, "secret"), Some(Value::Bool(true))) => {
            choice(a)
        }
        "RevealChoices" => match at(a, "kind").str() {
            Some("Number") => Ok(Secret::Reveal),
            _ => Err(shape("reveal of choices")),
        },
        _ => return None,
    };
    Some(step.map(Effect::Secret))
}

fn word(a: &Value) -> Result<Secret, Refusal> {
    let words = at(a, "words").int().and_then(|n| u8::try_from(n).ok());
    Ok(Secret::Word {
        by: player_ref(at(a, "by"))?,
        of: player_ref(at(a, "of"))?,
        words: words.ok_or_else(|| shape("words of a choice"))?,
        open: matches!(at(a, "open"), Value::Bool(true)),
    })
}

fn among_players(a: &Value) -> Result<Secret, Refusal> {
    let by = player_ref(at(a, "by"))?;
    let set = at(a, "among");
    // CR 102.1: "another player" is any but the one who chooses.
    let set = if kind(set) == Some("OthersThan") && player_ref(args(set))? == by {
        PlayerSet::Opponents(by)
    } else {
        player_set(set)?
    };
    Ok(Secret::Player(by, set))
}

/// How many chose the word or the player that `v` names.
pub(in crate::lower) fn times(v: &Value) -> Option<Result<Expr, Refusal>> {
    match raw(v, "kind")?.str()? {
        TIMES => {
            let word = args(v).int().and_then(|n| u8::try_from(n).ok());
            let word = word.ok_or_else(|| shape("words of a choice"));
            Some(word.map(|w| Expr::Secret(Answer::Times(w))))
        }
        FOR_PLAYER => Some(player_ref(args(v)).map(|p| Expr::Secret(Answer::ForPlayer(p)))),
        _ => None,
    }
}

/// Whether the condition `c` asks what some player chose, or whether one was chosen: settled with the last answer, as
/// nothing a player does then changes it.
pub(super) fn is_settled_test(c: &Value) -> bool {
    let k = |v: &Value| raw(v, "kind").and_then(Value::str).map(str::to_owned);
    let inner = |v| raw(v, "args");
    match k(c).as_deref() {
        Some("ChoseExtreme") => true,
        Some("Not") => inner(c).is_some_and(is_settled_test),
        Some("Compare") => (inner(c).and_then(|a| raw(a, "left"))).is_some_and(|l| {
            let own = inner(l).and_then(|a| raw(a, "number"));
            k(l).as_deref() == Some(FOR_PLAYER)
                || k(l).as_deref() == Some("PlayerNumber")
                    && own.and_then(Value::str) == Some("ChosenNumber")
        }),
        _ => false,
    }
}

/// The secret choice of one number by one player.
fn choice(a: &Value) -> Result<Secret, Refusal> {
    let (who, t) = (at(a, "choosers"), at(a, "terms"));
    let one = at(at(t, "count"), "Exactly");
    let plain = ["except", "ordered", "random", "unchosen"];
    let from_zero = match at(t, "options").arr().unwrap_or(&[]) {
        [] => true,
        [o] => matches!(args(o).arr(), Some([by, n]) if kind(o) == Some("Comparison")
            && by.str() == Some("GreaterOrEqual")
            && kind(n) == Some("Constant")
            && args(n).int() == Some(0)),
        _ => false,
    };
    let fits = matches!(at(t, "secret"), Value::Bool(true))
        && at(a, "kind").str() == Some("Number")
        && kind(who) == Some("One")
        && kind(one) == Some("Constant")
        && args(one).int() == Some(1)
        && plain.iter().all(|k| t.get(k).is_none_or(is_inert));
    if !fits {
        return Err(shape("secret choice"));
    }
    if !from_zero {
        return Err(shape("secret choice of a number from above 0"));
    }
    Ok(Secret::Number(player_ref(args(who))?, 0, MOST))
}

/// A `PlayerNumber` with arguments `a` that is the number its player chose secretly.
pub(in crate::lower) fn number(a: &Value) -> Option<Result<Expr, Refusal>> {
    (raw(a, "number")?.str() == Some("ChosenNumber")).then(|| {
        let _ = at(a, "number").str();
        player_ref(at(a, "player")).map(|p| Expr::Secret(Answer::Of(p)))
    })
}

/// An `AmongPlayers` with arguments `a` over the numbers all players chose secretly.
pub(in crate::lower) fn among(a: &Value) -> Option<Result<Expr, Refusal>> {
    (raw(a, "number")?.str() == Some("ChosenNumber")).then(|| {
        let _ = at(a, "number").str();
        match (at(a, "aggregation").str(), kind(at(a, "players"))) {
            (Some("Maximum"), Some("All")) => Ok(Expr::Secret(Answer::Highest)),
            (Some("Minimum"), Some("All")) => Ok(Expr::Secret(Answer::Lowest)),
            _ => Err(shape("among secret choices")),
        }
    })
}

/// The condition `c` when it is `ChoseExtreme` (CR 101.4): the number the player chose secretly is the highest, or the
/// lowest, of all. `None` for any other condition.
pub(in crate::lower) fn extreme(c: &Value) -> Option<Result<Cond, Refusal>> {
    let a = args(c);
    (kind(c)? == "ChoseExtreme").then(|| {
        let of = match at(a, "highest") {
            Value::Bool(true) => Answer::Highest,
            Value::Bool(false) => Answer::Lowest,
            _ => return Err(shape("extreme choice")),
        };
        let own = Answer::Of(player_ref(at(a, "player"))?);
        let n = |x| Num::Expr(Box::new(Expr::Secret(x)));
        Ok(Cond::Compare(n(own), Cmp::Eq, n(of)))
    })
}

/// The condition `c` without its `PlayerIn` over the players who chose the highest or the lowest number: that the
/// player is one of them is that condition of the player. `None` when it holds none.
pub(super) fn of_one(c: &Value) -> Option<Value> {
    let copy = |of: Value| {
        Value::Obj(vec![
            ("kind".into(), Value::Str("Not".into())),
            ("args".into(), of),
        ])
    };
    match kind(c)? {
        "Not" => of_one(args(c)).map(copy),
        "PlayerIn" => {
            let (who, set) = (raw(args(c), "player")?, raw(args(c), "players")?);
            let m = (raw(set, "kind")?.str() == Some("Matching")).then(|| raw(set, "args"))??;
            let inner = raw(m, "condition")?;
            let b = raw(m, "binding")?.int()?;
            let own = raw(raw(inner, "args")?, "player")?;
            let its =
                raw(own, "kind")?.str() == Some("Bound") && raw(own, "args")?.int() == Some(b);
            (raw(inner, "kind")?.str() == Some("ChoseExtreme") && its).then(|| {
                // The set is this one now: its members are read, beside what the copy keeps of them.
                let of = [
                    (args(c), "players"),
                    (set, "kind"),
                    (set, "args"),
                    (m, "binding"),
                ];
                let of = of
                    .into_iter()
                    .chain([(m, "condition"), (own, "kind"), (own, "args")]);
                of.for_each(|(v, k)| _ = v.get(k));
                super::swap(inner, own, who)
            })
        }
        _ => None,
    }
}

/// Whether the number `x` is the highest or the lowest of the secret choices: nothing a player does changes it.
pub(super) fn is_settled(x: &Value) -> bool {
    raw(x, "kind").and_then(Value::str) == Some("AmongPlayers")
        && raw(x, "args")
            .and_then(|a| raw(a, "number"))
            .and_then(Value::str)
            == Some("ChosenNumber")
}
