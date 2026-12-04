//! `gx-compile::routine::players`: instructions done for each player (CR 608.2c, 101.4) as routine ops.
//!
//! | IR | Ops | CR |
//! |---|---|---|
//! | `ForEach { binding, seats, body }` | `FOR_EACH_SEAT s, #all or #opponents, #end`, the body, `NEXT` | 608.2c, 101.4 |
//! | the same, body creates or moves objects | `BATCH_OPEN`, `FOR_EACH_SEAT ...`, the body, `NEXT`, `BATCH_CLOSE` | 101.4 |
//!
//! The loop's register `s` holds the seat the body is at: the engine walks
//! seats in turn order from the active player (101.4) and skips one that has
//! left the game (800.4a). Inside the body, each [`PlayerRef::Bound`] of the
//! loop's `binding` reads `s`: the routine compiler names a register for a
//! player by [`PlayerRef::Target`], so the body is compiled with the bound
//! player replaced by the target numbered `s` (a register no target uses),
//! in the effects that name a player: draw, mill, gain and lose life,
//! damage, and the numbers and conditions they read. A bound player in any
//! other place keeps its `engine:players` refusal.
//!
//! A body that creates or moves objects (`CreateTokens`,
//! `CreateTokenAndAttach`, `Move`) is one simultaneous step: the players
//! choose in APNAP order, then the step's actions happen simultaneously (CR
//! 101.4), so one `BATCH_OPEN` opens before the loop and one `BATCH_CLOSE`
//! closes it after `NEXT`. A body of anything else keeps each seat's
//! instructions separate (CR 608.2c); a draw keeps its own rule (CR 121.2).
//! An inner loop in an already open batch opens no second one (batches do not
//! nest).

use super::{Compiled, Text, line as effect};
use crate::filter::Refusal;
use gx_ir::arith::Expr;
use gx_ir::effect::{Effect, Recipient};
use gx_ir::filter::{PlayerRef, PlayerSet};
use gx_ir::flow::Cond;
use gx_ir::players::{ForEach, Seats};
use gx_ir::value::Value;
use gx_prog::filter::seats;

/// Compiles a for-each-player instruction `x` into `t` (CR 608.2c, 101.4).
pub(super) fn line(x: &ForEach, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    let code = match x.seats {
        Seats::All => seats::ALL,
        Seats::Opponents => seats::OPPONENTS,
    };
    // The seat register and every temporary the body takes are dead once the
    // loop exits; the one shared token destination survives only if the body
    // took it (CR 701.16a).
    let mark = t.next;
    let values = t.bound_values.len();
    let batch = !t.batched && x.body.iter().any(makes_or_moves);
    if batch {
        t.lines.push("BATCH_OPEN".into());
    }
    let s = t.reg()?;
    let head = t.pc();
    t.lines.push(String::new());
    t.bound.push((x.binding, s));
    let outer = t.batched;
    if batch {
        t.batched = true;
    }
    let done = x
        .body
        .iter()
        .try_for_each(|e| effect(&bind(e, x.binding, s), c, t));
    t.batched = outer;
    t.bound.pop();
    done?;
    t.lines.push(format!("NEXT #{head}"));
    let end = t.pc();
    if batch {
        t.lines.push("BATCH_CLOSE".into());
    }
    if let Some(l) = t.lines.get_mut(head) {
        *l = format!("FOR_EACH_SEAT r{s}, #{code}, #{end}");
    }
    let taken = t.next;
    // A value bound inside the body is still in scope after the loop, so its
    // register stays taken; otherwise only the seat register and the body's
    // temporaries are freed.
    t.next = if t.bound_values.len() > values {
        taken
    } else {
        mark.max(t.token_dest.map_or(mark, |d| d + 1))
    };
    Ok(())
}

/// The body creates or moves objects, so the seats' actions are one
/// simultaneous step (CR 101.4).
fn makes_or_moves(e: &Effect) -> bool {
    matches!(
        e,
        Effect::CreateTokens(_) | Effect::CreateTokenAndAttach(_) | Effect::Move(..)
    )
}

/// `p` with the loop's bound player `k` read from register `r`.
fn player(p: &PlayerRef, k: u8, r: u8) -> PlayerRef {
    match p {
        PlayerRef::Bound(b) if *b == k => PlayerRef::Target(r),
        other => *other,
    }
}

fn set(p: &PlayerSet, k: u8, r: u8) -> PlayerSet {
    match p {
        PlayerSet::One(x) => PlayerSet::One(player(x, k, r)),
        PlayerSet::Opponents(x) => PlayerSet::Opponents(player(x, k, r)),
        PlayerSet::All => PlayerSet::All,
    }
}

fn number(v: &Value, k: u8, r: u8) -> Value {
    let Value::Expr(x) = v else {
        return v.clone();
    };
    let two = |a: &Value, b: &Value| (number(a, k, r), number(b, k, r));
    Value::Expr(Box::new(match &**x {
        Expr::Mul(a, b) => {
            let (a, b) = two(a, b);
            Expr::Mul(a, b)
        }
        Expr::Add(a, b) => {
            let (a, b) = two(a, b);
            Expr::Add(a, b)
        }
        Expr::Sub(a, b) => {
            let (a, b) = two(a, b);
            Expr::Sub(a, b)
        }
        Expr::Div(a, b, m) => {
            let (a, b) = two(a, b);
            Expr::Div(a, b, *m)
        }
        Expr::Players(p) => Expr::Players(set(p, k, r)),
        Expr::Life(p) => Expr::Life(player(p, k, r)),
        other => other.clone(),
    }))
}

fn cond(c: &Cond, k: u8, r: u8) -> Cond {
    match c {
        Cond::Compare(a, m, b) => Cond::Compare(number(a, k, r), *m, number(b, k, r)),
        Cond::Not(x) => Cond::Not(Box::new(cond(x, k, r))),
        Cond::All(v) => Cond::All(v.iter().map(|x| cond(x, k, r)).collect()),
        Cond::Any(v) => Cond::Any(v.iter().map(|x| cond(x, k, r)).collect()),
        other => other.clone(),
    }
}

/// `e` with the bound player `k` read from register `r`, through nested
/// conditions, optional steps and inner loops (an inner loop that rebinds `k`
/// keeps its own).
fn bind(e: &Effect, k: u8, r: u8) -> Effect {
    let all = |v: &[Effect]| v.iter().map(|x| bind(x, k, r)).collect();
    match e {
        Effect::Damage { to, amount } => Effect::Damage {
            to: match to {
                Recipient::Players(p) => Recipient::Players(set(p, k, r)),
                other => other.clone(),
            },
            amount: number(amount, k, r),
        },
        Effect::Draw(p, n) => Effect::Draw(set(p, k, r), number(n, k, r)),
        Effect::Mill(p, n) => Effect::Mill(set(p, k, r), number(n, k, r)),
        Effect::GainLife(p, n) => Effect::GainLife(set(p, k, r), number(n, k, r)),
        Effect::LoseLife(p, n) => Effect::LoseLife(set(p, k, r), number(n, k, r)),
        Effect::If {
            cond: c,
            then,
            otherwise,
        } => Effect::If {
            cond: cond(c, k, r),
            then: all(then),
            otherwise: all(otherwise),
        },
        Effect::May(v) => Effect::May(all(v)),
        Effect::ChooseOne(a) => Effect::ChooseOne(Box::new([all(&a[0]), all(&a[1])])),
        Effect::DamageFrom { source, to, amount } => Effect::DamageFrom {
            source: *source,
            to: match to {
                Recipient::Players(p) => Recipient::Players(set(p, k, r)),
                other => other.clone(),
            },
            amount: number(amount, k, r),
        },
        Effect::ForEachPlayer(x) if x.binding != k => Effect::ForEachPlayer(Box::new(ForEach {
            body: all(&x.body),
            ..(**x).clone()
        })),
        Effect::BindValue(id, v) => Effect::BindValue(*id, number(v, k, r)),
        Effect::BecomeMonarch(p) => Effect::BecomeMonarch(player(p, k, r)),
        other => other.clone(),
    }
}
