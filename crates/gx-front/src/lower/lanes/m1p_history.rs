//! `gx-front::lower::lanes::m1p_history`: the M1P-5c lane's lowering. "An
//! opponent was dealt N or more damage this turn" (CR 102.2, 120.3a, 500.4):
//! an `ExistsPlayer` over the controller's opponents (`m1_l17::condition`
//! asks [`opponent_history`] when the compared side is an event history)
//! whose condition compares the bound player's total damage taken this turn
//! with a constant lowers to [`Cond::OpponentHistory`]. The history is every
//! damage, from any source, dealt to that player: grouping `SourceRecipient`,
//! kind and source `Any`, measure `TotalAmount`, window `ThisTurn`. Any other
//! measure, window, grouping, kind, source, binding or number refuses by
//! shape. "An opponent was dealt damage this turn", a count of those events
//! of at least one, is that total of at least 1: damage is never dealt in 0
//! (CR 120.8).
//!
//! The points of life the controller gained or lost this turn (CR 119.3)
//! lower to the controller's `LifeGained` / `LifeLost` tally, and "if you
//! gained (lost) life this turn", a count of those events of at least one, to
//! that tally of at least 1 point ([`occurred`]): no gain or loss is of 0
//! life (CR 119.10). Another player's tally, another measure or window, or
//! another comparison refuses by shape.
//!
//! A count of this turn's occurrences of a zone change (CR 500.4) lowers to
//! [`Expr::TurnHistory`], the tally the engine keeps: "a creature died this
//! turn" (morbid; from the battlefield to a graveyard, any creature, CR
//! 700.4) to every player's `CreaturesDied`, and "nonland permanents entered
//! the battlefield under your control this turn" (celebration, CR 110.1) to
//! the controller's `NonlandEntered`; "a creature died under your control this
//! turn" (CR 700.4, a creature you control put into a graveyard from the
//! battlefield) to the controller's `CreatureDiedControlled`, and "a creature
//! entered the battlefield under your control this turn" (CR 603.6a) to the
//! controller's `CreatureEntered`. Any other zone change, object filter,
//! measure or window refuses by shape; another event keeps today's refusal.
//!
//! A count of this turn's occurrences of a spell cast (CR 601.2i, 500.4) —
//! any spell (`SpellsCast`), any noncreature spell (`NoncreatureSpellsCast`),
//! or any instant or sorcery spell (`InstantSorcerySpellsCast`) — or of a
//! player's permanent sacrifices (CR 701.21a, 500.4; `Sacrifices`, unrestricted
//! objects) lowers to [`Expr::TurnHistory`] (and [`ActHistory`] /
//! [`Cond::OpponentHistory`]). Any other spell or object filter, player set,
//! measure or window refuses by shape.
//!
//! The condition that you attacked with creatures of total power N or greater
//! this combat (CR 603.4, 508.1, 508.4, 207.2c) is a `PlayerDid` condition for the
//! controller with window `ThisCombat` and event `AttackedWithTotalPower`
//! comparing with a constant; [`player_did`] lowers it to `Cond::OnEvent` over
//! `Expr::Sum(Prop::Power, ...)` of attacking creatures the controller
//! controls. Attack triggers are observed in one closing batch after every
//! declared attacker is attacking, so testing at the event alone reads the
//! declared total and never re-checks after an attacker leaves or is put onto
//! the battlefield attacking later. Any other player, window, event or number
//! refuses by shape, and [`exempt`] lifts `Condition::PlayerDid`,
//! `ObjectWindow::ThisCombat` and `PlayerHistory::AttackedWithTotalPower` only
//! when every `PlayerDid` (and `ThisCombat`) in the ability has this shape.

use super::{Answer, Hooks};
use crate::json::Value;
use crate::lower::filter::{comparison, number, player_ref};
use crate::lower::{Refusal, args, kind, shape};
pub(super) use super::m1p_history_who::watched;
use super::m1p_history_who::{tally_player, watched_by};
use gx_ir::ability::Ability;
use gx_ir::arith::{Expr, History, WatchEdge};
use gx_ir::filter::{CardType, Filter, ObjSet, PlayerRef, PlayerSet, Prop, Relation, Zone};
use gx_ir::flow::Cond;
use gx_ir::value::{Cmp, Value as Num};

/// The parser kinds this lane lowers (joined to `lower::lowered`).
pub const KINDS: &[&str] = &["HistoryMeasure::TotalAmount", "Condition::PlayerIsActive"];

/// This lane's hooks: the zone-change history count as a number and the
/// pack-tactics census exemption; `m1_l17::condition` calls
/// [`opponent_history`], `flow::condition` calls [`player_did`].
pub const HOOKS: Hooks = Hooks {
    ability: Some(ability),
    number: Some(history),
    exempt: Some(exempt),
    ..Hooks::NONE
};

/// The member `k` of object `v`, null when absent.
pub(super) fn at<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

/// Whether member `k` of `v` is the string `want`, else the refusal `why`.
pub(super) fn is(v: &Value, k: &str, want: &str, why: &str) -> Result<(), Refusal> {
    if at(v, k).str() == Some(want) {
        Ok(())
    } else {
        Err(shape(why))
    }
}

/// The history event: all damage dealt to the player bound by loop `b`.
fn damage(ev: &Value, b: i64) -> Result<(), Refusal> {
    let d = ev.get("Damage").ok_or_else(|| shape("history event"))?;
    is(d, "grouping", "SourceRecipient", "history grouping")?;
    is(d, "kind", "Any", "history event")?;
    is(d, "source_kind", "Any", "history source")?;
    is(d, "subject", "Recipient", "history event")?;
    if kind(at(d, "sources")) != Some("Any") {
        return Err(shape("history source"));
    }
    let one = at(d, "recipients")
        .get("Players")
        .ok_or_else(|| shape("history recipient"))?;
    let bound = kind(one) == Some("One")
        && kind(args(one)) == Some("Bound")
        && args(args(one)).int() == Some(b);
    bound
        .then_some(())
        .ok_or_else(|| shape("history recipient"))
}

/// `v` is `One(Bound(b))`.
fn bound_player(v: &Value, b: i64) -> bool {
    kind(v) == Some("One") && kind(args(v)) == Some("Bound") && args(args(v)).int() == Some(b)
}

/// The condition of an `ExistsPlayer` over the controller's opponents: the
/// bound player `binding`'s damage total, life loss, spell-cast or sacrifice
/// count this turn against a constant.
pub fn opponent_history(binding: &Value, cond: &Value) -> Result<Cond, Refusal> {
    let b = binding
        .int()
        .ok_or_else(|| shape("exists player binding"))?;
    let a = args(cond);
    let (h, t) = (args(at(a, "left")), at(a, "test"));
    if kind(t) != Some("Compare") {
        return Err(shape("history compare"));
    }
    if at(h, "measure").str() == Some("Occurrences") {
        if let Some(s) = at(h, "event").get("Spell") {
            return opponent_spell_cast(h, s, t, b);
        }
        if let Some(z) = at(h, "event").get("ZoneChange") {
            return opponent_zone_change(h, z, t, b);
        }
        if let Some(p) = at(h, "event").get("Player") {
            match at(p, "event").str() {
                Some("Sacrifices") => return opponent_sacrifices(h, p, t, b),
                Some("Draws") => return opp_occ(h, p, t, b, History::Draws, false),
                Some("GainsLife") => return opp_occ(h, p, t, b, History::LifeGained, true),
                _ => {}
            }
        }
        // CR 120.1, 120.8: "an opponent was dealt damage this turn"; damage is
        // never dealt in 0, so one occurrence is a total of at least 1.
        if at(h, "event").get("Damage").is_some() {
            is(h, "window", "ThisTurn", "history window")?;
            damage(at(h, "event"), b)?;
            return at_least_once(History::DamageTaken, t);
        }
        return lost_life(h, t, b);
    }
    is(h, "measure", "TotalAmount", "history measure")?;
    is(h, "window", "ThisTurn", "history window")?;
    // CR 119.3, 119.9: points of life lost or gained by the bound player.
    if at(h, "event").get("Player").is_some() {
        return opponent_cmp(life_points(h, b)?, t);
    }
    damage(at(h, "event"), b)?;
    opponent_cmp(History::DamageTaken, t)
}

fn life_points(h: &Value, b: i64) -> Result<History, Refusal> {
    let p = at(h, "event").get("Player").ok_or_else(|| shape("history event"))?;
    let hist = match at(p, "event").str() { Some("LosesLife") => History::LifeLost, Some("GainsLife") => History::LifeGained, _ => return Err(shape("history event")) };
    (bound_player(at(p, "players"), b) && at(p, "objects").is_null()).then_some(hist).ok_or_else(|| shape("history recipient"))
}

fn opp_occ(h: &Value, p: &Value, t: &Value, b: i64, hist: History, once: bool) -> Result<Cond, Refusal> {
    is(h, "window", "ThisTurn", "history window")?;
    if !bound_player(at(p, "players"), b) || !at(p, "objects").is_null() { return Err(shape("history recipient")); }
    if once { at_least_once(hist, t) } else { opponent_cmp(hist, t) }
}

fn opponent_zone_change(h: &Value, z: &Value, t: &Value, b: i64) -> Result<Cond, Refusal> {
    is(h, "window", "ThisTurn", "history window")?;
    let (from, to, o) = (at(z, "from").str(), at(z, "to").str(), at(z, "objects"));
    let parts = (kind(o) == Some("AllOf")).then(|| args(o).arr()).flatten().unwrap_or(&[]);
    let ctl = |v: &Value| kind(v) == Some("ControlledBy") && bound_player(args(v), b);
    let pair = |pred: fn(&Value) -> bool| matches!(parts, [x, y] if (pred(x) && ctl(y)) || (ctl(x) && pred(y)));
    let hist = match (from, to) {
        (None, Some("Battlefield")) if at(z, "from").is_null() && pair(|v| card_type(v, "Creature")) => History::CreatureEntered,
        (None, Some("Battlefield")) if at(z, "from").is_null() && pair(|v| kind(v) == Some("Not") && card_type(args(v), "Land")) => History::NonlandEntered,
        (Some("Battlefield"), Some("Graveyard")) if pair(|v| card_type(v, "Creature")) => History::CreatureDiedControlled,
        _ => return Err(shape("history event")),
    };
    opponent_cmp(hist, t)
}

/// Compares opponent tally `hist` against the constant in `Compare` test `t`.
fn opponent_cmp(hist: History, t: &Value) -> Result<Cond, Refusal> {
    let (op, n) = (args(t).get("comparison"), at(args(t), "value"));
    let op = comparison(op.unwrap_or(&Value::Null))?;
    match number(n)? {
        n @ Num::Fixed(_) => Ok(Cond::OpponentHistory(hist, op, n)),
        _ => Err(shape("history number")),
    }
}

/// "An opponent cast N or more [filtered] spells this turn" (CR 601.2i, 102.2).
fn opponent_spell_cast(h: &Value, s: &Value, t: &Value, b: i64) -> Result<Cond, Refusal> {
    is(h, "window", "ThisTurn", "history window")?;
    is(s, "event", "Cast", "history event")?;
    if !bound_player(at(s, "players"), b) {
        return Err(shape("history recipient"));
    }
    let hist = spell_history(at(s, "spells"))?;
    opponent_cmp(hist, t)
}

/// "An opponent sacrificed N or more permanents this turn" (CR 701.21a, 102.2).
fn opponent_sacrifices(h: &Value, p: &Value, t: &Value, b: i64) -> Result<Cond, Refusal> {
    is(h, "window", "ThisTurn", "history window")?;
    if !bound_player(at(p, "players"), b) {
        return Err(shape("history recipient"));
    }
    if !any_object(at(p, "objects")) {
        return Err(shape("history sacrifice filter"));
    }
    opponent_cmp(History::Sacrifices, t)
}

/// "An opponent lost life this turn" (CR 119.3, 102.2): the bound player's
/// life-loss events this turn, at least one. A loss is never of 0 life, so at
/// least one loss is a this-turn loss tally of at least 1. Any other event,
/// player, window or count refuses by shape.
fn lost_life(h: &Value, t: &Value, b: i64) -> Result<Cond, Refusal> {
    is(h, "window", "ThisTurn", "history window")?;
    let p = at(h, "event")
        .get("Player")
        .ok_or_else(|| shape("history event"))?;
    is(p, "event", "LosesLife", "history event")?;
    let one = at(p, "players");
    let bound = kind(one) == Some("One")
        && kind(args(one)) == Some("Bound")
        && args(args(one)).int() == Some(b)
        && at(p, "objects").is_null();
    if !bound {
        return Err(shape("history recipient"));
    }
    at_least_once(History::LifeLost, t)
}

/// "At least one occurrence" of an event whose tally `hist` counts points (a
/// loss of life, damage dealt), never 0 for one event: the tally at least 1.
/// Any other count of occurrences refuses by shape.
fn at_least_once(hist: History, t: &Value) -> Result<Cond, Refusal> {
    let op = comparison(at(args(t), "comparison"))?;
    match (op, number(at(args(t), "value"))?) {
        (gx_ir::value::Cmp::Ge, Num::Fixed(1)) | (gx_ir::value::Cmp::Gt, Num::Fixed(0)) => Ok(
            Cond::OpponentHistory(hist, gx_ir::value::Cmp::Ge, Num::Fixed(1)),
        ),
        _ => Err(shape("history count")),
    }
}

/// The number of an `EventHistory` `v` as [`history`] reads it, for a caller outside this lane.
pub(crate) fn amount(v: &Value) -> Answer<Num> {
    history(v)
}

/// An `EventHistory` of a zone change, a spell cast, a player's sacrifices, or
/// the points of life its controller gained or lost this turn; `None` for any
/// other number.
fn history(v: &Value) -> Answer<Num> {
    if kind(v) != Some("EventHistory") {
        return None;
    }
    let h = args(v);
    if let Some(p) = at(h, "event").get("Player") {
        if let Some(life) = own_life(p) {
            let total = is(h, "measure", "TotalAmount", "history measure")
                .and_then(|()| is(h, "window", "ThisTurn", "history window"));
            return Some(total.map(|()| turn_life(life)));
        }
        if at(p, "event").str() == Some("Sacrifices") {
            return Some(sacrifices(h, p, true).map(|e| Num::Expr(Box::new(e))));
        }
        if at(p, "event").str() == Some("CreatesToken") {
            return Some(super::m1p_tokens::tokens_created(h, p).map(|e| Num::Expr(Box::new(e))));
        }
        let life = super::m1p_history_who::life_total(h, p)?;
        return Some(life.map(|e| Num::Expr(Box::new(e))));
    }
    if let Some(d) = at(h, "event").get("Damage") {
        let e = super::m1p_history_who::damage_dealt(h, d);
        return Some(e.map(|e| Num::Expr(Box::new(e))));
    }
    if let Some(s) = at(h, "event").get("Spell") {
        if at(s, "event").str() == Some("Cast") {
            return Some(spell_cast(h, s).map(|e| Num::Expr(Box::new(e))));
        }
        return None;
    }
    if let Some(o) = at(h, "event").get("Object")
        && at(o, "event").str() == Some("LeavesBattlefield")
        && kind(at(o, "objects")) == Some("Any")
    {
        return Some(
            is(h, "measure", "Occurrences", "history measure")
                .and_then(|()| is(h, "window", "ThisTurn", "history window"))
                .map(|()| Num::Expr(Box::new(Expr::TurnHistory(PlayerSet::All, History::LeftBattlefield)))),
        );
    }
    if let Some(res) = super::m1p_yard_history::left_graveyard(h) {
        return Some(res.map(|e| Num::Expr(Box::new(e))));
    }
    let z = at(h, "event").get("ZoneChange")?;
    Some(zone_change(h, z).map(|e| Num::Expr(Box::new(e))))
}

/// The tally of a `Player` history event `p` the controller's own life
/// changes keep: "you gained life" (CR 119.9) or "you lost life" (CR 119.3),
/// with no object filter; `None` for any other event or player.
fn own_life(p: &Value) -> Option<History> {
    let you = kind(at(p, "players")) == Some("One")
        && kind(args(at(p, "players"))) == Some("AbilityController")
        && at(p, "objects").is_null();
    match at(p, "event").str() {
        Some("GainsLife") if you => Some(History::LifeGained),
        Some("LosesLife") if you => Some(History::LifeLost),
        _ => None,
    }
}

/// The controller's this-turn tally `h` as a number (CR 500.4).
fn turn_life(h: History) -> Num {
    let you = if crate::toggle::on("own-life-history-every-seat") {
        PlayerSet::All
    } else {
        PlayerSet::One(PlayerRef::You)
    };
    Num::Expr(Box::new(Expr::TurnHistory(you, h)))
}

/// "If [player] gained/lost life this turn" or "if [player] didn't lose/gain
/// life this turn" (CR 119.3, 119.9, 119.10). No gain or loss is of 0 life, so
/// at least one event is a tally of at least 1, and zero events is a tally of 0.
pub fn occurred(left: &Value, t: &Value) -> Answer<Cond> {
    if let Some(r) = super::last_turn_casts::none_cast(left, t) {
        return Some(r);
    }
    if kind(left) != Some("EventHistory") {
        return None;
    }
    let h = args(left);
    if at(h, "measure").str() != Some("Occurrences") {
        return None;
    }
    let lhs = if let Some(p) = at(h, "event").get("Player") {
        if let Some(life) = own_life(p) {
            turn_life(life)
        } else {
            if !at(p, "objects").is_null() || kind(at(p, "players")) != Some("One") {
                return None;
            }
            let life = match at(p, "event").str()? {
                "GainsLife" => History::LifeGained,
                "LosesLife" => History::LifeLost,
                _ => return None,
            };
            let r = tally_player(args(at(p, "players"))).ok()?;
            Num::Expr(Box::new(Expr::TurnHistory(PlayerSet::One(r), life)))
        }
    } else {
        // CR 120.8: damage is never dealt in 0, so >= 1 occurrence is total >= 1.
        let d = at(h, "event").get("Damage")?;
        if [("grouping", "SourceRecipient"), ("kind", "Any"), ("source_kind", "Any"), ("subject", "Recipient")]
            .iter().any(|(k, v)| at(d, k).str() != Some(v)) || kind(at(d, "sources")) != Some("Any") { return None; }
        let who = at(d, "recipients").get("Players").filter(|w| kind(w) == Some("One"))?;
        Num::Expr(Box::new(Expr::TurnHistory(PlayerSet::One(tally_player(args(who)).ok()?), History::DamageTaken)))
    };
    let cond = is(h, "window", "ThisTurn", "history window").and_then(|()| {
        let op = comparison(at(args(t), "comparison"))?;
        match (op, number(at(args(t), "value"))?) {
            (Cmp::Ge, Num::Fixed(1)) | (Cmp::Gt, Num::Fixed(0)) => {
                Ok(Cond::Compare(lhs, Cmp::Ge, Num::Fixed(1)))
            }
            (Cmp::Eq, Num::Fixed(0)) | (Cmp::Le, Num::Fixed(0)) | (Cmp::Lt, Num::Fixed(1)) => {
                Ok(Cond::Compare(lhs, Cmp::Eq, Num::Fixed(0)))
            }
            _ => Err(shape("history count")),
        }
    });
    Some(cond)
}

/// "Activate only if a creature died this turn" and its kin (CR 602.5b,
/// 500.4): an `EventHistory` `left` compared by `cmp` with the constant `v`,
/// as the tally the engine keeps, with the players it covers: the
/// controller's own life gained or lost (points, or "at least once"), every
/// player's creatures dying, the controller's nonland entries, spell casts, or
/// sacrifices. `None` for any other left side (another event, such as a
/// discard, keeps the caller's refusal); any other measure, window, object
/// filter or constant refuses.
pub fn activation(left: &Value, cmp: Cmp, v: i32) -> Answer<ActHistory> {
    if kind(left) != Some("EventHistory") {
        return None;
    }
    let h = args(left);
    let tally = if let Some(p) = at(h, "event").get("Player") {
        if let Some(life) = own_life(p) {
            let measure = is(h, "window", "ThisTurn", "history window").and_then(|()| {
                match (at(h, "measure").str(), cmp, v) {
                    (Some("TotalAmount"), _, _) => Ok(cmp),
                    // No gain or loss is of 0 life (CR 119.10): once is a point.
                    (Some("Occurrences"), Cmp::Ge, 1) | (Some("Occurrences"), Cmp::Gt, 0) => {
                        Ok(Cmp::Ge)
                    }
                    _ => Err(shape("history count")),
                }
            });
            measure.map(|op| {
                (
                    PlayerSet::One(PlayerRef::You),
                    life,
                    op,
                    if op == cmp { v } else { 1 },
                )
            })
        } else {
            counted_event(h, p)?.and_then(|e| match e {
                Expr::TurnHistory(who, hist) => Ok((who, hist, cmp, v)),
                _ => Err(shape("history count")),
            })
        }
    } else {
        activation_other(h, cmp, v)?
    };
    Some(tally.and_then(|(who, history, cmp, v)| {
        let n = u8::try_from(v).map_err(|_| shape("history count"))?;
        Ok(ActHistory {
            who,
            history,
            cmp,
            n,
        })
    }))
}

fn activation_other(
    h: &Value,
    cmp: Cmp,
    v: i32,
) -> Option<Result<(PlayerSet, History, Cmp, i32), Refusal>> {
    let as_turn = |res: Result<Expr, Refusal>, tag: &'static str| {
        res.and_then(|e| match e {
            Expr::TurnHistory(who, hist) => Ok((who, hist, cmp, v)),
            // #4400: an activation leg carries a fixed tally id, not a
            // program watch (left for a later slice).
            Expr::Watched { .. } => Err(shape("history watch activation")),
            _ => Err(shape(tag)),
        })
    };
    if let Some(s) = at(h, "event").get("Spell") {
        return (at(s, "event").str() == Some("Cast"))
            .then(|| as_turn(spell_cast(h, s), "history spell cast"));
    }
    if let Some(res) = super::m1p_yard_history::left_graveyard(h) {
        return Some(as_turn(res, "history left graveyard"));
    }
    let z = at(h, "event").get("ZoneChange")?;
    Some(as_turn(zone_change(h, z), "history zone change"))
}

/// The count of a sacrifice or a token created, for an activation condition.
fn counted_event(h: &Value, p: &Value) -> Option<Result<Expr, Refusal>> {
    match at(p, "event").str() {
        Some("Sacrifices") => Some(sacrifices(h, p, false)),
        Some("CreatesToken") => Some(super::m1p_tokens::tokens_created(h, p)),
        _ => None,
    }
}

/// The tally an activation condition reads ([`activation`]).
pub struct ActHistory {
    /// Whose tally.
    pub who: PlayerSet,
    /// Which tally.
    pub history: History,
    /// How it compares with `n`.
    pub cmp: Cmp,
    /// The constant.
    pub n: u8,
}

/// `v` is an unrestricted object filter (`null` or `Any`).
pub(super) fn any_object(v: &Value) -> bool {
    v.is_null() || kind(v) == Some("Any")
}

/// The players a spell-cast or sacrifice turn tally covers: `All` or `One(r)`.
pub(super) fn history_players(v: &Value) -> Result<PlayerSet, Refusal> {
    match kind(v) {
        Some("All") => Ok(PlayerSet::All),
        Some("One") => player_ref(args(v)).map(PlayerSet::One),
        _ => Err(shape("history players")),
    }
}

/// The spell-cast tally for object filter `v`: any spell, any noncreature
/// spell, or any instant or sorcery spell (CR 601.2i, 205.2a).
fn spell_history(v: &Value) -> Result<History, Refusal> {
    let h = if super::m1p_yard_history::cast_from_graveyard(v) {
        History::CastFromGraveyard
    } else if kind(v) == Some("Any") {
        History::SpellsCast
    } else if kind(v) == Some("Not") && card_type(args(v), "Creature") {
        History::NoncreatureSpellsCast
    } else if kind(v) == Some("AnyOf")
        && matches!(
            args(v).arr().unwrap_or(&[]),
            [a, b]
                if (card_type(a, "Instant") && card_type(b, "Sorcery"))
                    || (card_type(a, "Sorcery") && card_type(b, "Instant"))
        )
    {
        History::InstantSorcerySpellsCast
    } else {
        return Err(shape("history spell filter"));
    };
    // Wrong compile (CR 601.2i, 205.2a): drops the noncreature or instant/sorcery
    // filter and reads every spell cast.
    if h != History::SpellsCast && crate::toggle::on("spell-cast-history-drops-filter") {
        Ok(History::SpellsCast)
    } else {
        Ok(h)
    }
}

/// This turn's count of spells cast by `players` matching `spells` (CR 601.2i,
/// 500.4).
fn spell_cast(h: &Value, s: &Value) -> Result<Expr, Refusal> {
    is(h, "measure", "Occurrences", "history measure")?;
    is(h, "window", "ThisTurn", "history window")?;
    is(s, "event", "Cast", "history event")?;
    let who = history_players(at(s, "players"))?;
    let hist = spell_history(at(s, "spells"))?;
    Ok(Expr::TurnHistory(who, hist))
}

/// This turn's count of permanents sacrificed by `players` (CR 701.21a, 500.4).
fn sacrifices(h: &Value, p: &Value, allow_toggle: bool) -> Result<Expr, Refusal> {
    is(h, "measure", "Occurrences", "history measure")?;
    is(h, "window", "ThisTurn", "history window")?;
    is(p, "event", "Sacrifices", "history event")?;
    if !any_object(at(p, "objects")) {
        return Err(shape("history sacrifice filter"));
    }
    let who = history_players(at(p, "players"))?;
    // Wrong compile (CR 701.21a, 500.4): reads every seat's sacrifices instead
    // of the named player's.
    let who = if allow_toggle && crate::toggle::on("sacrifice-history-every-seat") {
        PlayerSet::All
    } else {
        who
    };
    Ok(Expr::TurnHistory(who, History::Sacrifices))
}

/// `v` is `CardType` of `t`.
fn card_type(v: &Value, t: &str) -> bool {
    kind(v) == Some("CardType") && args(v).str() == Some(t)
}

/// `v` is "not a land, controlled by you", in either order.
fn nonland_yours(v: &Value) -> bool {
    let parts = args(v).arr().unwrap_or(&[]);
    let nonland = |p: &Value| kind(p) == Some("Not") && card_type(args(p), "Land");
    let yours = |p: &Value| {
        kind(p) == Some("ControlledBy")
            && kind(args(p)) == Some("One")
            && kind(args(args(p))) == Some("AbilityController")
    };
    kind(v) == Some("AllOf")
        && matches!(parts, [a, b] if (nonland(a) && yours(b)) || (yours(a) && nonland(b)))
}

/// `v` is `ControlledBy(One(AbilityController))`.
fn yours(v: &Value) -> bool {
    kind(v) == Some("ControlledBy")
        && kind(args(v)) == Some("One")
        && kind(args(args(v))) == Some("AbilityController")
}

/// `v` is "a creature, controlled by you", in either order.
fn creature_yours(v: &Value) -> bool {
    let parts = args(v).arr().unwrap_or(&[]);
    kind(v) == Some("AllOf")
        && matches!(parts, [a, b] if (card_type(a, "Creature") && yours(b))
            || (yours(a) && card_type(b, "Creature")))
}

/// This turn's count of the zone change `z` (CR 500.4): creatures put into a
/// graveyard from the battlefield (CR 700.4), those that did so under the
/// controller's control, or nonland permanents entering under the
/// controller's control (CR 110.1), or creatures entering under it (CR
/// 603.6a).
fn zone_change(h: &Value, z: &Value) -> Result<Expr, Refusal> {
    is(h, "measure", "Occurrences", "history measure")?;
    is(h, "window", "ThisTurn", "history window")?;
    let (from, to, o) = (at(z, "from").str(), at(z, "to").str(), at(z, "objects"));
    match (from, to) {
        (Some("Battlefield"), Some("Graveyard")) if card_type(o, "Creature") => {
            Ok(Expr::TurnHistory(PlayerSet::All, History::CreaturesDied))
        }
        (Some("Battlefield"), Some("Graveyard")) if creature_yours(o) => {
            // Wrong compile (CR 700.4): the owner's tally, not the controller's.
            let h = if crate::toggle::on("creature-died-under-any-control") {
                History::CreaturesDied
            } else {
                History::CreatureDiedControlled
            };
            let who = if h == History::CreaturesDied {
                PlayerSet::All
            } else {
                PlayerSet::One(PlayerRef::You)
            };
            Ok(Expr::TurnHistory(who, h))
        }
        (None, Some("Battlefield")) if at(z, "from").is_null() && nonland_yours(o) => Ok(
            Expr::TurnHistory(PlayerSet::One(PlayerRef::You), History::NonlandEntered),
        ),
        (None, Some("Battlefield")) if at(z, "from").is_null() && creature_yours(o) => Ok(
            Expr::TurnHistory(PlayerSet::One(PlayerRef::You), History::CreatureEntered),
        ),
        (Some("Battlefield"), Some("Graveyard")) => watched_by(WatchEdge::Died, o),
        (None, Some("Battlefield")) if at(z, "from").is_null() => {
            watched_by(WatchEdge::Entered, o)
        }
        _ => Err(shape("history zone change")),
    }
}

/// The condition of a held play permission's terms (#4402, CR 611.2a, 508.1a):
/// "during any turn you attacked with a [filter]", the count of this turn's
/// `Attacks` of objects you control that pass the filter (as in [`watched`]),
/// at least 1. Any other event, window, measure, comparison or number refuses
/// by shape `impulse permission`.
pub fn held_condition(c: &Value) -> Result<Cond, Refusal> {
    let deny = || shape("impulse permission");
    let (l, t) = (at(args(c), "left"), at(args(c), "test"));
    if kind(c) != Some("Compare") || kind(l) != Some("EventHistory") || kind(t) != Some("Compare")
    {
        return Err(deny());
    }
    let h = args(l);
    let attacks = at(h, "event")
        .get("Object")
        .filter(|o| at(o, "event").str() == Some("Attacks"))
        .ok_or_else(deny)?;
    if at(h, "measure").str() != Some("Occurrences") || at(h, "window").str() != Some("ThisTurn") {
        return Err(deny());
    }
    let one = comparison(at(args(t), "comparison")).is_ok_and(|op| op == Cmp::Ge)
        && matches!(number(at(args(t), "value")), Ok(Num::Fixed(1)));
    if !one {
        return Err(deny());
    }
    let e = watched(WatchEdge::Attacked, at(attacks, "objects")).map_err(|_| deny())?;
    Ok(Cond::Compare(Num::Expr(Box::new(e)), Cmp::Ge, Num::Fixed(1)))
}

/// `PlayerIsActive` of player `p` (CR 102.1): "during your turn".
pub fn active(p: &Value) -> Result<Cond, Refusal> {
    player_ref(p).map(Cond::ActivePlayerIs)
}

/// The condition of an `ExistsPlayer` over the controller's opponents that
/// the bound player is the active player: "during an opponent's turn". In a
/// free-for-all game every other player is an opponent (CR 102.3), so it is
/// the controller not being the active player (CR 102.1).
pub fn opponent_active(binding: &Value, cond: &Value) -> Result<Cond, Refusal> {
    let b = binding
        .int()
        .ok_or_else(|| shape("exists player binding"))?;
    let p = args(cond);
    if kind(p) != Some("Bound") || args(p).int() != Some(b) {
        return Err(shape("exists player active"));
    }
    Ok(Cond::Not(Box::new(Cond::ActivePlayerIs(PlayerRef::You))))
}

/// The condition that you attacked with creatures of total power N or greater
/// this combat (CR 603.4, 508.1, 508.4, 207.2c): a `PlayerDid` whose event is
/// `AttackedWithTotalPower` for `AbilityController` in `ThisCombat` against a
/// constant lowers to an event-time sum of powers of attacking creatures the
/// controller controls. `None` for any other `PlayerDid` event (which keeps
/// its `Condition::PlayerDid` refusal); any other player, window or number on
/// `AttackedWithTotalPower` refuses by shape.
pub fn player_did(a: &Value) -> Answer<Cond> {
    if at(a, "event").str() == Some("ActivatedGraveyardAbility") {
        return Some(super::m1p_yard_history::activated(a));
    }
    let raw = at(a, "event").get("AttackedWithTotalPower")?;
    Some(attacked_total_power(a, raw))
}

/// Lowers an `AttackedWithTotalPower` `PlayerDid` (`a`, with its event payload
/// `raw`), refusing any other player, window or number by shape.
fn attacked_total_power(a: &Value, raw: &Value) -> Result<Cond, Refusal> {
    if kind(at(a, "player")) != Some("AbilityController") {
        return Err(shape("player did player"));
    }
    is(a, "window", "ThisCombat", "player did window")?;
    let Some([cmp_v, num_v]) = raw.arr() else {
        return Err(shape("player did event"));
    };
    let op = comparison(cmp_v)?;
    let n = match number(num_v)? {
        n @ Num::Fixed(_) => n,
        _ => return Err(shape("player did number")),
    };
    let mut parts = vec![Filter::Permanent, Filter::Type(CardType::Creature)];
    // Wrong compile (CR 603.4, 508.1): counts every creature the controller
    // controls instead of only attacking creatures.
    if !crate::toggle::on("pack-tactics-counts-every-creature") {
        parts.push(Filter::Attacking);
    }
    parts.push(Filter::Controller(Relation::You));
    let set = ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter: Filter::AllOf(parts),
    };
    let cond = Cond::Compare(Num::Expr(Box::new(Expr::Sum(Prop::Power, set))), op, n);
    // Wrong compile (CR 603.4, 508.4): drops the event-time wrapper so the
    // total power is re-checked on resolution.
    if crate::toggle::on("pack-tactics-rechecked-on-resolution") {
        Ok(cond)
    } else {
        Ok(Cond::OnEvent(Box::new(cond)))
    }
}

/// Counts in `v`: `[PlayerDid nodes, matching AttackedWithTotalPower nodes,
/// ThisCombat window strings]`.
fn tally_player_did(v: &Value, n: &mut [u32; 3]) {
    if v.str() == Some("ThisCombat") {
        n[2] += 1;
        return;
    }
    if let Some(items) = v.arr() {
        items.iter().for_each(|x| tally_player_did(x, n));
        return;
    }
    let Some(members) = v.obj() else {
        return;
    };
    if kind(v) == Some("PlayerDid") {
        n[0] += 1;
        if matches!(player_did(args(v)), Some(Ok(_))) {
            n[1] += 1;
        }
    }
    for (_, x) in members {
        tally_player_did(x, n);
    }
}

/// Exempts `Condition::PlayerDid`, `ObjectWindow::ThisCombat` and
/// `PlayerHistory::AttackedWithTotalPower` inside ability `a` only when every
/// `PlayerDid` in `a` (and every `ThisCombat` for the window kind) is the
/// exact shape [`player_did`] lowers.
fn exempt(a: &Value, k: &str) -> bool {
    if !matches!(
        k,
        "Condition::PlayerDid"
            | "ObjectWindow::ThisCombat"
            | "ObjectWindow::ThisTurn"
            | "PlayerHistory::AttackedWithTotalPower"
            | "PlayerHistory::ActivatedGraveyardAbility"
    ) {
        return false;
    }
    let mut n = [0; 3];
    tally_player_did(a, &mut n);
    n[0] > 0 && n[0] == n[1] && (k != "ObjectWindow::ThisCombat" || n[2] == n[1])
}

use super::player_took::{bind_val, has_kind, if_stmt, map_json, node as mk_node, obj as mk_obj, set_field};

fn ability(a: &Value) -> Answer<Ability> {
    let copy = rewrite_ability(a)?;
    let since = crate::fields::mark();
    let res = crate::lower::ability::ability(&copy);
    if res.is_ok() {
        crate::fields::read_rewritten(since, a, &copy);
        let (mut oa, mut ca) = (a, &copy);
        while matches!(kind(oa), Some("WithPresentation" | "Scoped")) { oa = at(args(oa), "ability"); ca = at(args(ca), "ability"); }
        if kind(oa) == Some("Spell") && let (Some(oi), Some(ci)) = (at(at(args(oa), "body"), "instructions").arr(), at(at(args(ca), "body"), "instructions").arr()) && ci.len() == oi.len() + 1 {
            for (o, c) in oi.iter().zip(ci.iter().skip(1)) {
                crate::fields::read_rewritten(since, o, c);
                if has_kind(o, "EventHistory") { crate::fields::consume(o, "CR 601.2i: other-object EventHistory rewritten via BindValue"); }
            }
        }
    }
    Some(res)
}

fn is_not_same(v: &Value, obj_kind: &str) -> bool {
    kind(v) == Some("Not") && kind(args(v)) == Some("SameObject") && kind(args(args(v))) == Some(obj_kind)
}

fn strip_other_spell(h: &Value, obj_kind: &str) -> Option<Value> {
    if at(h, "measure").str() != Some("Occurrences") || at(h, "window").str() != Some("ThisTurn") {
        return None;
    }
    let s = at(h, "event").get("Spell").filter(|s| at(s, "event").str() == Some("Cast"))?;
    let (players, spells) = (at(s, "players"), at(s, "spells"));
    let any = mk_obj(&[("kind", Value::Str("Any".into()))]);
    let (new_p, new_s) = if is_not_same(spells, obj_kind) {
        (players.clone(), any)
    } else if kind(spells) == Some("AllOf") {
        let items = args(spells).arr()?;
        if !items.iter().any(|x| is_not_same(x, obj_kind)) { return None; }
        let mut rest: Vec<Value> = items.iter().filter(|x| !is_not_same(x, obj_kind)).cloned().collect();
        if kind(players) == Some("All")
            && let [one] = rest.as_slice()
            && kind(one) == Some("Cast") && at(args(one), "from").is_null()
            && kind(at(args(one), "by")) == Some("One")
            && kind(args(at(args(one), "by"))) == Some("AbilityController")
        {
            (at(args(one), "by").clone(), any)
        } else {
            let sp = match rest.len() { 0 => any, 1 => rest.remove(0), _ => mk_node("AllOf", Value::Arr(rest)) };
            (players.clone(), sp)
        }
    } else { return None };
    spell_history(&new_s).ok()?;
    let ns = set_field(&set_field(s, "players", new_p)?, "spells", new_s)?;
    Some(mk_node("EventHistory", set_field(h, "event", set_field(at(h, "event"), "Spell", ns)?)?))
}

fn bump_compare(cond: &Value, new_left: Value) -> Option<Value> {
    let ta = (kind(at(args(cond), "test")) == Some("Compare")).then(|| args(at(args(cond), "test")))?;
    if !matches!(at(ta, "comparison").str(), Some("GreaterOrEqual" | "Greater")) { return None; }
    let val = at(ta, "value");
    let n = (kind(val) == Some("Constant")).then(|| args(val).int()?.checked_add(1))??;
    let nt = mk_node("Compare", set_field(ta, "value", mk_node("Constant", Value::Int(n)))?);
    Some(mk_node("Compare", set_field(&set_field(args(cond), "left", new_left)?, "test", nt)?))
}

fn rewrite_ability(a: &Value) -> Option<Value> {
    if let Some(w @ ("WithPresentation" | "Scoped")) = kind(a) {
        let inner = rewrite_ability(at(args(a), "ability"))?;
        return Some(mk_node(w, set_field(args(a), "ability", inner)?));
    }
    match kind(a) {
        Some("Casting") => {
            let if_node = args(a).get("If")?;
            let mut changed = false;
            let nc = map_json(at(if_node, "condition"), &mut |v| {
                (kind(v) == Some("EventHistory")).then(|| strip_other_spell(args(v), "Source")).flatten().inspect(|_| changed = true)
            });
            changed.then(|| mk_node("Casting", set_field(args(a), "If", set_field(if_node, "condition", nc).unwrap()).unwrap()))
        }
        Some("Spell") => rewrite_spell_body(a),
        Some("Triggered") => rewrite_triggered(a),
        _ => None,
    }
}

fn rewrite_spell_body(a: &Value) -> Option<Value> {
    let body = at(args(a), "body");
    let ins = at(body, "instructions").arr()?;
    if has_kind(body, "BindValue") || has_kind(body, "PlayCards") || has_kind(body, "CastSpell") {
        return None;
    }
    let (mut found, mut conflict) = (None, false);
    let rep = map_json(&Value::Arr(ins.to_vec()), &mut |v| {
        let r = (kind(v) == Some("EventHistory")).then(|| strip_other_spell(args(v), "Source"))??;
        if found.as_ref().is_some_and(|p| *p != r) { conflict = true; } else { found = Some(r); }
        Some(mk_node("BoundValue", Value::Int(0)))
    });
    let tally = (!conflict).then_some(found)??;
    let sub = mk_node("Subtract", Value::Arr(vec![tally.clone(), mk_node("Constant", Value::Int(1))]));
    let cast = mk_node("ObjectMatches", mk_obj(&[("object", mk_obj(&[("kind", Value::Str("Source".into()))])), ("filter", mk_node("Cast", mk_obj(&[("by", Value::Null), ("from", Value::Null)])))]));
    let mut out = vec![if_stmt(cast, vec![bind_val(0, sub)], vec![bind_val(0, tally)])];
    out.extend(rep.arr()?.iter().cloned());
    Some(mk_node("Spell", set_field(args(a), "body", mk_obj(&[("instructions", Value::Arr(out))]))?))
}

fn rewrite_triggered(a: &Value) -> Option<Value> {
    rewrite_trig_cast(args(a)).or_else(|| rewrite_trig_enter(args(a))).or_else(|| rewrite_trig_died(a))
}

fn rewrite_trig_enter(ta: &Value) -> Option<Value> {
    let (cond, pe) = (at(ta, "intervening_if"), at(ta, "event").get("Player")?);
    if at(pe, "event").str() != Some("EntersUnderControl") || kind(cond) != Some("Compare") || kind(at(args(cond), "left")) != Some("EventHistory") { return None; }
    let h = args(at(args(cond), "left"));
    let z = at(h, "event").get("ZoneChange")?;
    if at(h, "measure").str() != Some("Occurrences") || at(h, "window").str() != Some("ThisTurn") || !at(z, "from").is_null() || at(z, "to").str() != Some("Battlefield") || kind(at(z, "objects")) != Some("AllOf") { return None; }
    let items = args(at(z, "objects")).arr()?;
    if !items.iter().any(|x| is_not_same(x, "EventSubject")) { return None; }
    let rest = items.iter().filter(|x| !is_not_same(x, "EventSubject")).cloned().collect();
    let nh = mk_node("EventHistory", set_field(h, "event", set_field(at(h, "event"), "ZoneChange", set_field(z, "objects", mk_node("AllOf", Value::Arr(rest)))?)?)?);
    Some(mk_node("Triggered", set_field(ta, "intervening_if", bump_compare(cond, nh)?)?))
}

fn rewrite_trig_cast(ta: &Value) -> Option<Value> {
    let (cond, se) = (at(ta, "intervening_if"), at(ta, "event").get("Spell")?);
    if kind(cond) != Some("Compare") || kind(at(args(cond), "left")) != Some("EventHistory")
        || at(se, "event").str() != Some("Cast") || kind(at(se, "spells")) != Some("SameObject") || kind(args(at(se, "spells"))) != Some("Source")
    { return None; }
    let nc = bump_compare(cond, strip_other_spell(args(at(args(cond), "left")), "EventSubject")?)?;
    Some(mk_node("Triggered", set_field(ta, "intervening_if", nc)?))
}

fn rewrite_trig_died(a: &Value) -> Option<Value> {
    let mut changed = false;
    let out = map_json(a, &mut |v| {
        let h = (kind(v) == Some("EventHistory")).then(|| args(v))?;
        let z = at(h, "event").get("ZoneChange")?;
        if at(h, "measure").str() != Some("Occurrences") || at(h, "window").str() != Some("ThisTurn") || at(z, "from").str() != Some("Battlefield") || at(z, "to").str() != Some("Graveyard") || kind(at(z, "objects")) != Some("AllOf") { return None; }
        let items = args(at(z, "objects")).arr()?;
        if !items.iter().any(|x| is_not_same(x, "Source")) { return None; }
        let mut rest: Vec<Value> = items.iter().filter(|x| !is_not_same(x, "Source")).cloned().collect();
        let obj = if rest.len() == 1 { rest.remove(0) } else { mk_node("AllOf", Value::Arr(rest)) };
        changed = true;
        Some(mk_node("EventHistory", set_field(h, "event", set_field(at(h, "event"), "ZoneChange", set_field(z, "objects", obj)?)?)?))
    });
    changed.then_some(out)
}
