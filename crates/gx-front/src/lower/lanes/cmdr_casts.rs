//! `gx-front::lower::lanes::cmdr_casts`: the times a player cast a commander
//! from the command zone this game (CR 903.8, 601.2i).
//!
//! | Parser shape | IR |
//! |---|---|
//! | `EventHistory { event: Filtered { condition: WasCastFrom { EventSubject, Command }, event: Spell { Cast, players: One(AbilityController), spells: State(Commander) } }, measure: Occurrences, window: ThisGame }` | [`Expr::CommanderCasts`]`(You)` |
//!
//! A cast counts when it is committed, so a countered one does too; a cast
//! from the hand or any other zone does not (CR 903.8). Any other history over
//! `WasCastFrom`, another zone, player, spell filter, measure or window,
//! refuses by shape, and the two kinds are exempt only inside this count.

use super::{Answer, Hooks};
use super::m1p_history::{at, is};
use crate::json::Value;
use crate::lower::{Refusal, args, kind, shape};
use gx_ir::arith::Expr;
use gx_ir::filter::PlayerRef;
use gx_ir::value::Value as Num;

/// The parser kinds this lane lowers: none of its own.
pub const KINDS: &[&str] = &[];

/// The number of commander casts, and the census exemption of its two kinds.
pub const HOOKS: Hooks = Hooks {
    number: Some(number),
    exempt: Some(exempt),
    ..Hooks::NONE
};

/// The cast of a commander from the command zone by the ability's controller.
/// `entering`: the player may also be the entering object's controller, which
/// an entry's lowering reads as the controller (`enter::subject_is_you`).
fn commander_casts(h: &Value, entering: bool) -> Result<Expr, Refusal> {
    is(h, "measure", "Occurrences", "history measure")?;
    is(h, "window", "ThisGame", "history window")?;
    let f = at(at(h, "event"), "Filtered");
    let cond = at(f, "condition");
    let from = args(cond);
    if kind(cond) != Some("WasCastFrom")
        || kind(at(from, "object")) != Some("EventSubject")
        || at(from, "zone").str() != Some("Command")
    {
        return Err(shape("history cast zone"));
    }
    let s = at(f, "event").get("Spell").ok_or_else(|| shape("history event"))?;
    is(s, "event", "Cast", "history event")?;
    let who = at(s, "players");
    let you = |w: &Value| {
        kind(w) == Some("AbilityController")
            || (entering && kind(w) == Some("ControllerOf") && kind(args(w)) == Some("EventSubject"))
    };
    if kind(who) != Some("One") || !you(args(who)) {
        return Err(shape("history players"));
    }
    let spells = at(s, "spells");
    if kind(spells) != Some("State") || args(spells).str() != Some("Commander") {
        return Err(shape("history spell filter"));
    }
    Ok(Expr::CommanderCasts(PlayerRef::You))
}

/// An `EventHistory` over a filtered cast as a number; `None` for any other.
fn history(v: &Value, entering: bool) -> Answer<Num> {
    let on = kind(v) == Some("EventHistory") && at(args(v), "event").get("Filtered").is_some();
    on.then(|| commander_casts(args(v), entering).map(|e| Num::Expr(Box::new(e))))
}

/// Whether `v` is the count of commander casts of the ability's controller,
/// as a cost reduction's amount (CR 903.8, 601.2f); `None` for any other
/// amount, an error for a history over a cast that is not that count.
pub fn is_count(v: &Value) -> Option<Result<(), Refusal>> {
    history(v, false).map(|r| r.map(|_| ()))
}

fn number(v: &Value) -> Answer<Num> {
    history(v, false)
}

/// CR 903.8, 614.12: the casts as a permanent enters (its counters), once or a
/// constant from 1 to 255 times, the entering permanent's controller being the
/// entry's "you"; `None` for any other amount (`lower::enter` refuses it).
pub fn entering(v: &Value) -> Answer<Num> {
    if kind(v) != Some("Multiply") {
        return history(v, true);
    }
    let [k, h] = args(v).arr()? else {
        return None;
    };
    let k = i32::try_from(args(k).int()?).ok().filter(|k| (1..=255).contains(k))?;
    Some(history(h, true)?.map(|n| Num::Expr(Box::new(Expr::Mul(Num::Fixed(k), n)))))
}

/// Counts in `v`: `[WasCastFrom conditions, ThisGame windows of a history,
/// those two inside a count [`commander_casts`] lowers]`.
fn tally(v: &Value, n: &mut [u32; 3]) {
    if let Some(items) = v.arr() {
        items.iter().for_each(|x| tally(x, n));
        return;
    }
    let Some(members) = v.obj() else {
        return;
    };
    if kind(v) == Some("WasCastFrom") {
        n[0] += 1;
    }
    if kind(v) == Some("EventHistory") {
        let ok = commander_casts(args(v), true).is_ok();
        n[1] += u32::from(at(args(v), "window").str() == Some("ThisGame"));
        n[2] += u32::from(ok);
    }
    for (_, x) in members {
        tally(x, n);
    }
}

/// Whether every `WasCastFrom` and every history over `ThisGame` in ability
/// `a` sits in a count [`commander_casts`] lowers, and there is one.
fn exempt(a: &Value, k: &str) -> bool {
    if !matches!(k, "Condition::WasCastFrom" | "HistoryWindow::ThisGame") {
        return false;
    }
    let mut n = [0; 3];
    tally(a, &mut n);
    n[2] > 0 && n[0] == n[2] && n[1] == n[2]
}
