//! `gx-front::lower::replace_draw`: a draw that becomes no draw, more draws, more
//! draws with a loss of life, a win of the game, or one thing its replacement's controller does
//! (CR 104.2b, 121.6, 614.1a, 614.11).
//!
//! Design: [07-replacement.md](../../../../docs/hld/07-replacement.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::replace::change;
use super::{args, filter, kind, replace_body};
use crate::json::Value;
use gx_ir::ability::{DrawnInstead, Repl};
use gx_ir::filter::{PlayerRef, PlayerSet};
use gx_ir::shield::{BodyAct, BodyStep};

fn field<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

/// `v` as a constant from 1.
fn constant(v: &Value) -> Option<u8> {
    (kind(v) == Some("Constant"))
        .then(|| args(v).int())
        .flatten()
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
    let (cancel, rest) = x.get("body")?.get("instructions")?.arr()?.split_first()?;
    if change(cancel)?.str() != Some("Cancel") {
        return None;
    }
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
    let instead = match ops?.as_slice() {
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
    };
    Some(Repl::DrawInstead {
        players,
        later,
        instead,
    })
}

/// The one instruction `i` done in place of the draw by the replacement's controller.
fn done(i: &Value) -> Option<BodyStep> {
    let step = replace_body::step(i, None)?;
    // Counters and milled cards in place of a draw: no card that is served has them.
    let known = matches!(
        step.act,
        BodyAct::Draw | BodyAct::GainLife | BodyAct::Tokens(_)
    );
    (known && step.fixed != 0).then_some(step)
}
