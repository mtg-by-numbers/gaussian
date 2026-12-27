//! `gx-front::lower::lanes::prevent_source`: two-instruction lowering for
//! `Operation::ChooseObjects` over `ObjectSet::DamageSources` followed by
//! `Operation::CreateReplacement` with `ReplacementLimit::NextOccurrence` and
//! `Duration::EndOfTurn` (CR 608.2d, 615.1, 615.6, 615.7, 615.9).
//!
//! Preventing the next damage a chosen source (of a filter) would deal this
//! turn, to a recipient or not, lowers to
//! [`Effect::PreventNextFromChosenSource`], across source filters (`Any`,
//! `Color`, `CardType`, `AnyOf`, `Chosen(Color)`) and recipients (`Any`,
//! `Target`, `Objects` `SameObject`, `Players` `One(You | Target)`).
//!
//! A prevention that is followed by as much life, or by as many cards exiled from the
//! top of the library, damage dealt to its source's controller instead (CR 614.9,
//! 615.5), and a source that is a target or this object lower to
//! [`Effect::NextTimeFrom`].
//!
//! `Operation::ChooseObjects`, `ObjectSet::DamageSources` and
//! `ReplacementLimit::NextOccurrence` are exempted via [`exempt`] only inside
//! an ability where every occurrence sits in a matched pair, the last also in a
//! `CreateReplacement` that names its source.
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use super::{Answer, Hooks};
use crate::json::Value;
use crate::lower::{Refusal, args, filter, kind};
use gx_ir::effect::{Effect, Recipient};
use gx_ir::filter::{Filter, ObjRef, ObjSet, PlayerRef, PlayerSet};
use gx_ir::shield::{NextSource, NextThen, NextTime};

/// None globally: all three kinds are [`exempt`]ed only inside matched pairs.
pub const KINDS: &[&str] = &[];

/// Census exemption hook (`pair` is called from `ability::instructions`).
pub const HOOKS: Hooks = Hooks {
    effect: Some(effect),
    exempt: Some(exempt),
    ..Hooks::NONE
};

const UNUSED: u64 = 0x8000_0000;
const CHOOSE_KEYS: &[&str] = &["constraints", "count", "objects", "player"];
const CREATE_KEYS: &[&str] = &["body", "duration", "event", "limit"];
const DAMAGE_KEYS: &[&str] = &[
    "grouping",
    "kind",
    "recipients",
    "source_kind",
    "sources",
    "subject",
];
const RESULT_KEYS: &[&str] = &["index", "phase", "result"];

fn field<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

fn keys(v: &Value, want: &[&str]) -> bool {
    v.obj().is_some_and(|m| {
        m.len() == want.len() && want.iter().all(|k| m.iter().any(|(n, _)| n == k))
    })
}

fn result_id(v: &Value) -> Option<u64> {
    v.uint()
        .or_else(|| v.int().and_then(|i| u64::try_from(i).ok()))
}

fn source_filter_ok(v: &Value) -> bool {
    match kind(v) {
        Some("Any" | "Color" | "CardType") => true,
        Some("Chosen") => args(v).str() == Some("Color"),
        Some("AnyOf") => args(v)
            .arr()
            .is_some_and(|xs| !xs.is_empty() && xs.iter().all(source_filter_ok)),
        _ => false,
    }
}

/// Parses `ChooseObjects` by `AbilityController`, count `Exactly 1`, empty
/// constraints, over `DamageSources(filter)` with result id `< UNUSED`.
fn choose_source(inst: &Value) -> Option<(u64, &Value)> {
    let a = (kind(inst) == Some("Effect")).then(|| args(inst))?;
    if !keys(a, &["operation", "result"]) {
        return None;
    }
    let res = result_id(field(a, "result")).filter(|&r| r < UNUSED)?;
    let op = field(a, "operation");
    let ca = (kind(op) == Some("ChooseObjects")).then(|| args(op))?;
    let count = field(ca, "count");
    let exact = field(count, "Exactly");
    let player = field(ca, "player");
    let objects = field(ca, "objects");
    if !keys(ca, CHOOSE_KEYS)
        || !field(ca, "constraints")
            .arr()
            .is_some_and(<[_]>::is_empty)
        || !keys(count, &["Exactly"])
        || kind(exact) != Some("Constant")
        || args(exact).int() != Some(1)
        || !keys(player, &["kind"])
        || kind(player) != Some("AbilityController")
        || kind(objects) != Some("DamageSources")
    {
        return None;
    }
    let src_filter = args(objects);
    source_filter_ok(src_filter).then_some((res, src_filter))
}

/// Whether the replacement body is solely one unread `ModifyEvent`
/// `PreventDamage::All` instruction (CR 615.1).
fn prevents_all_only(body: &Value) -> bool {
    if !keys(body, &["instructions"]) {
        return false;
    }
    let Some([one]) = field(body, "instructions").arr() else {
        return false;
    };
    let a = args(one);
    let op = field(a, "operation");
    let ma = args(op);
    kind(one) == Some("Effect")
        && keys(a, &["operation", "result"])
        && result_id(field(a, "result")).is_some_and(|r| r >= UNUSED)
        && kind(op) == Some("ModifyEvent")
        && keys(ma, &["change"])
        && crate::lower::replace::prevents_all(field(ma, "change"))
}

/// What a body that is no prevention or redirect alone does (CR 614.9, 615.5):
/// "that damage is dealt to that source's controller instead", or a prevention of
/// all of it that is followed by as much life or as many exiled cards.
fn followed(body: &Value) -> Option<NextThen> {
    if !keys(body, &["instructions"]) {
        return None;
    }
    let of = |i: &Value| {
        (kind(i) == Some("Effect") && keys(args(i), &["operation", "result"]))
            .then(|| result_id(field(args(i), "result")))
            .flatten()
    };
    let list = field(body, "instructions").arr()?;
    let (first, last) = (list.first()?, list.last()?);
    if of(last)? < UNUSED {
        return None;
    }
    let modify = field(args(first), "operation");
    let change = field(args(modify), "change");
    if kind(modify) != Some("ModifyEvent") || !keys(args(modify), &["change"]) {
        return None;
    }
    if list.len() == 1 {
        return to_dealer(change).then_some(NextThen::ToItsController);
    }
    let much = |n: &Value| {
        kind(n) == Some("Performed") && result_id(args(n)).is_some_and(|r| of(first) == Some(r))
    };
    let then = field(args(last), "operation");
    let a = args(then);
    let you = |p: &Value| filter::player_set(p).ok() == Some(PlayerSet::One(PlayerRef::You));
    if list.len() != 2 || !crate::lower::replace::prevents_all(change) {
        return None;
    }
    match kind(then) {
        Some("GainLife") if keys(a, &["amount", "players"]) => {
            (much(field(a, "amount")) && you(field(a, "players"))).then_some(NextThen::GainLife)
        }
        Some("Move") => exiles_top(a, much, you).then_some(NextThen::ExileTop),
        _ => None,
    }
}

/// Whether `change` deals all the damage to the controller of its source.
fn to_dealer(change: &Value) -> bool {
    let r = field(change, "RedirectDamage");
    let to = field(r, "recipients");
    let who = args(args(to));
    keys(r, &["amount", "recipients"])
        && field(r, "amount").str() == Some("All")
        && kind(to) == Some("Players")
        && kind(args(to)) == Some("One")
        && kind(who) == Some("ControllerOf")
        && kind(args(who)) == Some("Damage")
        && args(args(who)).str() == Some("Source")
}

/// Whether the arguments of a `Move` put `much` cards of the top of your library
/// into exile, face up and nothing more.
fn exiles_top(a: &Value, much: impl Fn(&Value) -> bool, you: impl Fn(&Value) -> bool) -> bool {
    let none = |v: &Value| v.arr().is_some_and(<[_]>::is_empty);
    let exile = field(field(a, "destination"), "Exile");
    let arrival = field(exile, "arrival");
    let take = args(field(a, "objects"));
    let zone = args(field(take, "objects"));
    let owner = field(field(zone, "scope"), "Players");
    keys(a, &["destination", "objects", "qualifiers"])
        && none(field(a, "qualifiers"))
        && field(exile, "visibility").str() == Some("FaceUp")
        && none(field(arrival, "counters"))
        && none(field(arrival, "states"))
        && kind(field(a, "objects")) == Some("Take")
        && much(field(take, "count"))
        && field(take, "from").str() == Some("Top")
        && kind(field(take, "objects")) == Some("Zone")
        && kind(field(zone, "filter")) == Some("Any")
        && field(owner, "zone").str() == Some("Library")
        && you(field(owner, "players"))
}

/// The `CreateReplacement` arguments `ra` of one source's next damage this turn, as
/// its damage event and what it does; `source` tests the event's source kind.
fn next_time(
    ra: &Value,
    source: impl Fn(Option<&str>) -> bool,
) -> Option<(&Value, NextThen)> {
    let ev = field(ra, "event");
    let dmg = field(ev, "Damage");
    let body = field(ra, "body");
    let all_turn = field(ra, "limit").str() == Some("UntilExpired");
    let ok = keys(ra, CREATE_KEYS)
        && field(ra, "duration").str() == Some("EndOfTurn")
        && (field(ra, "limit").str() == Some("NextOccurrence") || all_turn)
        && keys(ev, &["Damage"])
        && keys(dmg, DAMAGE_KEYS)
        && field(dmg, "grouping").str() == Some("SourceRecipient")
        && field(dmg, "kind").str() == Some("Any")
        && source(field(dmg, "source_kind").str())
        && field(dmg, "subject").str() == Some("Recipient");
    let then = if all_turn {
        prevents_all_only(body).then_some(NextThen::AllThisTurn)?
    } else {
        match followed(body) {
            Some(then) => then,
            None if prevents_all_only(body) => NextThen::Prevented,
            None => return None,
        }
    };
    ok.then_some((dmg, then))
}

/// "The next time target creature (this creature) would deal damage this turn,
/// prevent that damage" and what follows, or "prevent all damage target creature
/// would deal to this creature this turn" (CR 609.7, 615.5, 615.8).
fn named(ra: &Value) -> Option<Result<Effect, Refusal>> {
    let (dmg, then) = next_time(ra, |k| matches!(k, Some("Any" | "Permanent")))?;
    let sources = field(dmg, "sources");
    if kind(sources) != Some("SameObject") {
        return None;
    }
    let from = match filter::obj_ref(args(sources)) {
        Ok(o @ (ObjRef::Target(_) | ObjRef::Source)) => NextSource::Object(o),
        _ => return None,
    };
    let to = recipient(field(dmg, "recipients"))?;
    // Leave unfiltered `UntilExpired` ("all damage target creature would deal") to `replace_made`.
    if then == NextThen::AllThisTurn && matches!(to, Ok(None)) {
        return None;
    }
    Some(to.map(|to| Effect::NextTimeFrom(Box::new(NextTime { from, to, then }))))
}

/// This lane's operation hook: a [`named`] source.
fn effect(k: &str, a: &Value) -> Answer<Effect> {
    (k == "CreateReplacement").then(|| named(a)).flatten()
}

/// Where a body that is one redirect of all of the damage sends it (CR 614.9).
fn redirect_dest(body: &Value) -> Option<gx_ir::shield::RedirectTo> {
    let [one] = field(body, "instructions").arr()? else {
        return None;
    };
    let change = crate::lower::replace::change(one)?;
    crate::lower::replace_made::redirect(change.get("RedirectDamage")?)
}

fn matches_chosen_source(sources: &Value, res: u64) -> bool {
    let inner = args(sources);
    let ra = args(inner);
    kind(sources) == Some("SameObject")
        && kind(inner) == Some("Result")
        && keys(ra, RESULT_KEYS)
        && field(ra, "index").int() == Some(0)
        && field(ra, "phase").str() == Some("Before")
        && result_id(field(ra, "result")) == Some(res)
}

fn recipient(r: &Value) -> Option<Result<Option<Recipient>, Refusal>> {
    if r.str() == Some("Any") {
        return Some(Ok(None));
    }
    if keys(r, &["Target"]) {
        return Some(filter::target_index(field(r, "Target")).map(|i| Some(Recipient::Target(i))));
    }
    if keys(r, &["Objects"]) {
        let o = field(r, "Objects");
        return (kind(o) == Some("SameObject")).then(|| {
            filter::obj_ref(args(o)).map(|x| Some(Recipient::Objects(ObjSet::One(x))))
        });
    }
    if keys(r, &["Players"]) {
        let ps = filter::player_set(field(r, "Players")).ok()?;
        return matches!(ps, PlayerSet::One(PlayerRef::You | PlayerRef::Target(_)))
            .then_some(Ok(Some(Recipient::Players(ps))));
    }
    None
}

fn reads_result(v: &Value, res: u64) -> bool {
    match v {
        Value::Arr(xs) => xs.iter().any(|x| reads_result(x, res)),
        Value::Obj(kv) => {
            let hit = match kind(v) {
                Some("Result") => result_id(field(args(v), "result")) == Some(res),
                Some("Selected") => result_id(args(v)) == Some(res),
                _ => false,
            };
            hit || kv.iter().any(|(_, x)| reads_result(x, res))
        }
        _ => false,
    }
}

fn matched(ins: &[Value], at: usize) -> Option<Result<Effect, Refusal>> {
    let (res, src_filter) = choose_source(ins.get(at)?)?;
    let next = ins.get(at + 1)?;
    let na = (kind(next) == Some("Effect")).then(|| args(next))?;
    if !keys(na, &["operation", "result"])
        || !result_id(field(na, "result")).is_some_and(|r| r >= UNUSED)
    {
        return None;
    }
    let op = field(na, "operation");
    let ra = (kind(op) == Some("CreateReplacement")).then(|| args(op))?;
    let ev = field(ra, "event");
    let dmg = field(ev, "Damage");
    // Only `NextOccurrence` lowers a chosen-source redirect (`UntilExpired` with a
    // destination is refused rather than silently lowered to `ONCE`).
    let limit = field(ra, "limit").str();
    let dest = (limit == Some("NextOccurrence"))
        .then(|| redirect_dest(field(ra, "body")))
        .flatten()
        .filter(|d| {
            matches!(
                d,
                gx_ir::shield::RedirectTo::Source | gx_ir::shield::RedirectTo::Controller
            )
        });
    let then = next_time(ra, |k| k == Some("Any")).map(|(_, then)| then);
    if !keys(ra, CREATE_KEYS)
        || field(ra, "duration").str() != Some("EndOfTurn")
        || !matches!(limit, Some("NextOccurrence" | "UntilExpired"))
        || (then.is_none() && dest.is_none())
        || !keys(ev, &["Damage"])
        || !keys(dmg, DAMAGE_KEYS)
        || field(dmg, "grouping").str() != Some("SourceRecipient")
        || field(dmg, "kind").str() != Some("Any")
        || field(dmg, "source_kind").str() != Some("Any")
        || field(dmg, "subject").str() != Some("Recipient")
        || !matches_chosen_source(field(dmg, "sources"), res)
        || ins[at + 2..].iter().any(|x| reads_result(x, res))
    {
        return None;
    }
    let to = recipient(field(dmg, "recipients"))?;
    let sources = match filter::filter(src_filter) {
        Ok(f) => f,
        Err(e) => return Some(Err(e)),
    };
    // Wrong lowering (scenario mutant `PreventSourceDropsFilter`): drops the
    // source filter to `Filter::Any`, offering non-matching sources (CR 615.9).
    let sources = if crate::toggle::on("prevent-source-drops-filter") {
        Filter::Any
    } else {
        sources
    };
    // The row keeps the one permanent a destination "this" needs apart from the
    // chosen source, so only the controller can be the destination here.
    if dest == Some(gx_ir::shield::RedirectTo::Source) {
        return Some(Err("engine:redirect from a chosen source to this".into()));
    }
    if let Some(
        then @ (NextThen::GainLife
        | NextThen::ExileTop
        | NextThen::ToItsController
        | NextThen::AllThisTurn),
    ) = then
    {
        let from = NextSource::Chosen(sources);
        return Some(to.map(|to| Effect::NextTimeFrom(Box::new(NextTime { from, to, then }))));
    }
    Some(to.map(|to| {
        crate::lower::replace_made::redirected(Effect::PreventNextFromChosenSource { sources, to }, dest)
    }))
}

/// Lowers the chosen-source prevention pair at `ins[at]` and `ins[at + 1]` to
/// [`Effect::PreventNextFromChosenSource`]; `None` for any other instructions.
pub(crate) fn pair(ins: &[Value], at: usize) -> Option<(usize, Result<Effect, Refusal>)> {
    matched(ins, at).map(|res| (2, res))
}

fn exempt(a: &Value, k: &str) -> bool {
    let idx = match k {
        "Operation::ChooseObjects" => 0,
        "ObjectSet::DamageSources" => 1,
        "ReplacementLimit::NextOccurrence" => 2,
        _ => return false,
    };
    let mut counts = [0usize; 5]; // [choose, damage_sources, next_occ, pairs, named]
    tally(a, &mut counts);
    let lowered = counts[3] + if idx == 2 { counts[4] } else { 0 };
    lowered > 0 && counts[idx] == lowered
}

fn tally(v: &Value, n: &mut [usize; 5]) {
    match v {
        Value::Arr(xs) => {
            for (i, x) in xs.iter().enumerate() {
                n[3] += usize::from(matches!(matched(xs, i), Some(Ok(_))));
                tally(x, n);
            }
        }
        Value::Obj(kv) => {
            n[0] += usize::from(kind(v) == Some("ChooseObjects"));
            n[1] += usize::from(kind(v) == Some("DamageSources"));
            n[4] += usize::from(
                kind(v) == Some("CreateReplacement") && matches!(named(args(v)), Some(Ok(_))),
            );
            kv.iter().for_each(|(_, x)| tally(x, n));
        }
        Value::Str(s) if s == "NextOccurrence" => n[2] += 1,
        _ => {}
    }
}
