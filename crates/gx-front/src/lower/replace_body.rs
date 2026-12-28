//! `gx-front::lower::replace_body`: damage that is replaced, or prevented whole, and what
//! happens then (CR 614.1a, 614.6, 615.5), as [`DamageBody`].
//!
//! The first instruction of the body cancels the damage or prevents all of it; each other
//! one puts or removes counters, moves cards from the top of a library or creates one kind of
//! token, as many as the damage, a constant times that, or a constant. Or the change itself leaves
//! damage: a number read as it would be dealt is added to it, or prevented. An instruction that asks
//! a player anything, and any other one, keeps the refusal of the ability.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::dmgtrig::by_hit;
use super::replace_then::{Much, field, much, times};
use super::{args, counter, filter, kind, replace};
use crate::json::Value;
use gx_ir::ability::Repl;
use gx_ir::arith::Expr;
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Prop, Relation, Zone};
use gx_ir::shield::{BodyAct, BodyNumber, BodyOn, BodyStep, DamageBody};
use gx_ir::value::Value as Num;

/// The most steps a body has (`gx_prog::repl::body::STEPS`).
const STEPS: usize = 2;

/// The replacement a `Damage` event `damage` with body `x` lowers to.
pub(super) fn repl(damage: &Value, x: &Value) -> Option<Repl> {
    if !by_hit(damage, true) || field(damage, "subject").str() != Some("Recipient") {
        return None;
    }
    let (first, rest) = x.get("body")?.get("instructions")?.arr()?.split_first()?;
    let change = replace::change(first)?;
    if let (Some(act), []) = (amount(change), rest) {
        return body(
            damage,
            matches!(act, BodyAct::PreventSome(_)),
            vec![one(act)],
        );
    }
    let prevents = replace::prevents_all(change);
    if !prevents && change.str() != Some("Cancel") {
        return None;
    }
    // Damage that never happens is not damage prevented (CR 614.6).
    let result = field(args(first), "result").int().filter(|_| prevents);
    if rest.is_empty() || rest.len() > STEPS {
        return None;
    }
    let steps = rest.iter().map(|i| step(i, result));
    let steps = steps.collect::<Option<Vec<_>>>()?;
    // A fixed number is for one hit; one for all the damage of one time has no reading here.
    let one = !by_hit(damage, false);
    // No card read here draws or gains life for damage.
    let drawn = |s: &BodyStep| matches!(s.act, BodyAct::Draw | BodyAct::GainLife);
    if steps.iter().any(|s| drawn(s) || (one && s.fixed != 0)) {
        return None;
    }
    body(damage, prevents, steps)
}

/// The replacement of the `Damage` event `damage` by `steps`.
fn body(damage: &Value, prevents: bool, steps: Vec<BodyStep>) -> Option<Repl> {
    let (objects, players) = replace::damage_recipients(field(damage, "recipients"))?;
    Some(Repl::DamageBody(Box::new(DamageBody {
        sources: replace::damage_sources(damage)?,
        objects,
        players,
        kind: replace::damage_class(damage)?,
        prevents,
        steps,
    })))
}

/// The step `act` of a change that is the whole body.
fn one(act: BodyAct) -> BodyStep {
    BodyStep {
        act,
        times: 1,
        fixed: 0,
        prevented: false,
    }
}

/// A change that leaves damage: a number read as it would be dealt is added to it, or prevented.
fn amount(change: &Value) -> Option<BodyAct> {
    if let Some(n) = replace::prevents_up_to(change) {
        return number(n).map(BodyAct::PreventSome);
    }
    let sum = change.get("SetAmount").filter(|s| kind(s) == Some("Add"))?;
    match args(sum).arr()? {
        [e, n] | [n, e] if replace::is_event_amount(e) => number(n).map(BodyAct::More),
        _ => None,
    }
}

/// Whether `f` is "creatures you control", among permanents.
fn your_creatures(f: &Filter) -> bool {
    fn leaves<'a>(f: &'a Filter, out: &mut Vec<&'a Filter>) {
        match f {
            Filter::AllOf(fs) => fs.iter().for_each(|f| leaves(f, out)),
            Filter::Permanent => {}
            f => out.push(f),
        }
    }
    let mut parts = Vec::new();
    leaves(f, &mut parts);
    let (creature, you) = (
        Filter::Type(CardType::Creature),
        Filter::Controller(Relation::You),
    );
    parts.len() == 2 && parts.contains(&&creature) && parts.contains(&&you)
}

/// The counters on the replacement's permanent, its power, or the creatures you control.
fn number(n: &Value) -> Option<BodyNumber> {
    match filter::number(n).ok()? {
        Num::Count(s) => match *s {
            ObjSet::Zone {
                zone: Zone::Battlefield,
                players: None,
                ref filter,
            } => your_creatures(filter).then_some(BodyNumber::Creatures),
            _ => None,
        },
        Num::Expr(e) => match *e {
            Expr::Of(Prop::Power, ObjRef::Source) => Some(BodyNumber::Power),
            Expr::CountersOn(Some(k), ObjRef::Source) => Some(BodyNumber::Counters(k)),
            _ => None,
        },
        _ => None,
    }
}

/// One instruction after the change; `result` is the number the change's result has.
pub(super) fn step(i: &Value, result: Option<i64>) -> Option<BodyStep> {
    if kind(i) != Some("Effect") {
        return None;
    }
    let op = field(args(i), "operation");
    let a = args(op);
    let (act, n) = match kind(op)? {
        "PutCounters" => {
            let p = only(field(a, "placements"))?;
            (BodyAct::Put(counters(p)?, on(p)?), field(p, "amount"))
        }
        "RemoveCounters" => {
            let p = only(field(a, "removals"))?;
            let you = filter::player_ref(field(p, "player")).ok()? == PlayerRef::You;
            let n = field(p, "amount").get("Count")?.get("Exactly")?;
            (BodyAct::Remove(counters(p)?, on(p)?), you.then_some(n)?)
        }
        "Mill" => (BodyAct::Mill(who(field(a, "players"))?), field(a, "amount")),
        "Move" => {
            let (of, n) = top_exiled(a)?;
            (BodyAct::ExileTop(of), n)
        }
        "CreateTokens" => {
            let made = only(field(a, "tokens"))?;
            (you(a) && plain_entry(field(a, "entry"))).then_some(())?;
            let token = replace::change_token(made, PlayerRef::You).ok()?;
            (BodyAct::Tokens(token), field(made, "amount"))
        }
        "Draw" => (you(a).then_some(BodyAct::Draw)?, field(a, "amount")),
        "GainLife" => (you(a).then_some(BodyAct::GainLife)?, field(a, "amount")),
        _ => return None,
    };
    let (times, fixed, prevented) = count(n, result)?;
    // No card says how a fixed number of cards goes with damage of several sources at one time.
    let moves = matches!(act, BodyAct::Mill(_) | BodyAct::ExileTop(_));
    (!moves || fixed == 0).then_some(BodyStep {
        act,
        times,
        fixed,
        prevented,
    })
}

/// How many: for each 1 damage, and whatever the damage; and whether that is the damage prevented.
fn count(n: &Value, result: Option<i64>) -> Option<(u8, u8, bool)> {
    if kind(n) == Some("Constant") {
        let n = u8::try_from(args(n).int()?).ok()?;
        return (n > 0).then_some((0, n, false));
    }
    if much(n, result) == Some(Much::Prevented) {
        return Some((1, 0, true));
    }
    times(n).map(|n| (n, 0, false))
}

fn only(list: &Value) -> Option<&Value> {
    match list.arr()? {
        [one] => Some(one),
        _ => None,
    }
}

/// The counter kind of the placement or removal `p` that nobody chooses.
fn counters(p: &Value) -> Option<gx_ir::effect::Counter> {
    field(p, "selection").is_null().then_some(())?;
    counter::object_kind(field(p, "kind")).ok()
}

/// The one object the placement or removal `p` is about.
fn on(p: &Value) -> Option<BodyOn> {
    let on = field(p, "recipients");
    if kind(on) != Some("Objects") {
        return None;
    }
    match filter::set(args(on)).ok()? {
        ObjSet::One(ObjRef::Source) => Some(BodyOn::Source),
        ObjSet::EventGroup | ObjSet::One(ObjRef::EventSubject) => Some(BodyOn::Affected),
        _ => None,
    }
}

/// Whether the replacement's controller does the operation of arguments `a`.
fn you(a: &Value) -> bool {
    who(field(a, "players")) == Some(BodyOn::You)
}

/// The one player of the set `p`.
fn who(p: &Value) -> Option<BodyOn> {
    match filter::player_set(p).ok()? {
        PlayerSet::One(PlayerRef::You) => Some(BodyOn::You),
        PlayerSet::One(PlayerRef::EventSubject) => Some(BodyOn::Affected),
        _ => None,
    }
}

/// "Exile the top N cards of that player's library": whose, and how many.
fn top_exiled(a: &Value) -> Option<(BodyOn, &Value)> {
    let take = field(a, "objects");
    let from = field(args(take), "objects");
    let exile = field(field(a, "destination"), "Exile");
    let arrival = field(exile, "arrival");
    let plain = kind(take) == Some("Take")
        && field(args(take), "from").str() == Some("Top")
        && kind(from) == Some("Zone")
        && field(args(from), "kind").str() == Some("Card")
        && kind(field(args(from), "filter")) == Some("Any")
        && empty(field(a, "qualifiers"))
        && empty(field(arrival, "counters"))
        && empty(field(arrival, "states"))
        && field(exile, "visibility").str() == Some("FaceUp");
    plain.then_some(())?;
    let scope = field(args(from), "scope").get("Players")?;
    (field(scope, "zone").str() == Some("Library")).then_some(())?;
    Some((who(field(scope, "players"))?, field(args(take), "count")))
}

fn empty(list: &Value) -> bool {
    list.arr().is_some_and(<[Value]>::is_empty)
}

/// Tokens that enter with nothing said about it.
fn plain_entry(e: &Value) -> bool {
    field(e, "controller").is_null()
        && empty(field(e, "counters"))
        && empty(field(e, "states"))
        && matches!(field(e, "tapped"), Value::Bool(false))
}
