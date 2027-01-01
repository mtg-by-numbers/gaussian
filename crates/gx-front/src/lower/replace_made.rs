//! `gx-front::lower::replace_made`: the one reader of a replacement or prevention
//! effect that a resolving spell or ability makes (CR 611.2, 614.1, 615.1), from the
//! arguments of `Operation::CreateReplacement` to a [`MadeReplacement`].
//!
//! Every part is read by the reader the printed effects use ([`super::replace`]): the
//! recipients, the sources, the change. A part it cannot read answers `None`, so the
//! operation keeps its refusal by name.
//!
//! A choice of the damage source stands before the operation it is for, so the two are read
//! together ([`pair`]; CR 608.2d, 609.7a); one source named by the effect is read here too
//! ([`next_time`]).
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::dmgtrig::by_hit;
use super::replace::{
    change, damage_change, damage_class, damage_recipients, damage_sources, prevents_all,
    redirect_to,
};
use super::replace_body::step;
use super::replace_then::{Much, much};
use super::{Refusal, args, filter, kind, shape};
use crate::json::Value;
use gx_ir::ability::{Ability, DrawnInstead, Repl, Replaced};
use gx_ir::continuous::Duration;
use gx_ir::effect::{Effect, Recipient};
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Relation, Zone};
use gx_ir::shield::{
    BodyAct, BodyOn, CreatedShield, DamageClass, DamageHow, MadeChange, MadeEvent, MadePrinted,
    MadeReplacement, MadeTo, NextSource, NextThen, NextTime, PreventToObject, RedirectTo,
    RiderThen, ShieldText,
};
use gx_ir::value::Value as Num;

/// A result id from here up is one no instruction reads.
const UNUSED: u64 = 0x8000_0000;

fn field<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

/// The operation `k` of arguments `a`, a `CreateReplacement` no older lane lowers.
pub(super) fn effect(k: &str, a: &Value) -> Option<Result<Effect, Refusal>> {
    if k != "CreateReplacement" {
        return None;
    }
    if let Some(e) = named_next(a) {
        return Some(Ok(e));
    }
    match super::lanes::effect(k, a) {
        Some(Ok(e)) => Some(Ok(e)),
        other => (each_kind(a).is_none())
            .then(|| {
                made(a, field(a, "event"))
                    .map(effect_of)
                    .or_else(|| die_exile(a))
                    .or_else(|| exile_if_leaves(a))
                    .or_else(|| printed(a))
            })
            .flatten()
            .map(Ok)
            .or(other)
            .or_else(|| read(a)),
    }
}

/// A rule about the game that a resolving spell or ability makes for the turn (CR 611.2a): damage
/// can't be prevented (CR 615.12). Every other one refuses as it did.
pub(super) fn game_effect(a: &Value) -> Result<Effect, Refusal> {
    let term = args(field(a, "effect"));
    let form = field(term, "form").str();
    let none = kind(field(a, "effect")) == Some("Term")
        && field(term, "operands")
            .arr()
            .is_some_and(<[Value]>::is_empty);
    let family = field(term, "family").str();
    if (family, form) != (Some("GameEffect"), Some("DamageCantBePrevented")) || !none {
        return Err("Operation::GameEffect".into());
    }
    super::statics::check_keys(a, &["effect", "until"])?;
    let until = until(field(a, "until")).ok_or_else(|| shape("game effect duration"))?;
    Ok(Effect::MakeReplacement(Box::new(MadeReplacement {
        event: MadeEvent::Damage {
            kind: DamageClass::Any,
            sources: Filter::Any,
            to: MadeTo::Described {
                objects: Some(Filter::Any),
                players: Some(PlayerSet::All),
            },
        },
        change: MadeChange::Edit(DamageHow::CantBePrevented),
        until,
        once: false,
        amount: None,
        whole: false,
        chosen: None,
        then: None,
    })))
}

/// "The next time target creature (this creature) would deal damage this turn, ..." or all the
/// damage it would deal to one recipient this turn (CR 609.7, 615.1, 615.8).
fn named_next(a: &Value) -> Option<Effect> {
    let d = field(a, "event").get("Damage")?;
    let sources = field(d, "sources");
    (kind(sources) == Some("SameObject")).then_some(())?;
    let from = match filter::obj_ref(args(sources)).ok()? {
        o @ (ObjRef::Target(_) | ObjRef::Source) => NextSource::Object(o),
        _ => return None,
    };
    let (to, change) = next_time(a, &["Any", "Permanent"])?;
    let Next::Then(then) = change else {
        return None;
    };
    // All damage it would deal to anyone is a prevention by its source ([`prevented`]).
    if then == NextThen::AllThisTurn && to.is_none() {
        return None;
    }
    Some(Effect::NextTimeFrom(Box::new(NextTime { from, to, then })))
}

/// What happens to the damage of one source.
enum Next {
    Then(NextThen),
    /// It is dealt to the effect's controller instead (CR 614.9).
    ToYou,
}

/// Whom the damage of the one source that the operation `a` is about would be dealt to, `None` for
/// anyone, and what happens to its next damage this turn, or to all of it; `source_kind` is one
/// of `kinds`.
fn next_time(a: &Value, kinds: &[&str]) -> Option<(Option<Recipient>, Next)> {
    let d = field(a, "event").get("Damage")?;
    let (once, amount) = limit(field(a, "limit"))?;
    let plain = by_hit(d, true)
        && field(d, "subject").str() == Some("Recipient")
        && kinds.contains(&field(d, "source_kind").str()?)
        && damage_class(d)? == DamageClass::Any
        && until(field(a, "duration"))? == Duration::EndOfTurn;
    if !plain || amount.is_some() {
        return None;
    }
    Some((whom(d)?, next(field(a, "body"), once)?))
}

/// The one object or player that the damage event `d` is dealt to, `None` for anyone.
fn whom(d: &Value) -> Option<Option<Recipient>> {
    let you = PlayerSet::One(PlayerRef::You);
    match recipients(field(d, "recipients"))? {
        to if to == anyone() => Some(None),
        MadeTo::Named(to) => Some(Some(to)),
        MadeTo::Described {
            objects: None,
            players: Some(p),
        } if p == you => Some(Some(Recipient::Players(you))),
        MadeTo::Described { .. } => None,
    }
}

/// What the body `b` does with damage of one source: with the next of it when `once` is set, else
/// with all of it this turn.
fn next(b: &Value, once: bool) -> Option<Next> {
    let (first, rest) = field(b, "instructions").arr()?.split_first()?;
    let result = |i: &Value| field(args(i), "result").uint();
    if result(rest.last().unwrap_or(first))? < UNUSED {
        return None;
    }
    let change = change(first)?;
    if let Some(r) = change
        .get("RedirectDamage")
        .filter(|_| once && rest.is_empty())
    {
        return match redirect(r)? {
            RedirectTo::SourceController => Some(Next::Then(NextThen::ToItsController)),
            RedirectTo::Controller => Some(Next::ToYou),
            _ => None,
        };
    }
    prevents_all(change).then_some(())?;
    Some(Next::Then(match rest {
        [] if once => NextThen::Prevented,
        [] => NextThen::AllThisTurn,
        [last] if once => {
            let s = step(last, i64::try_from(result(first)?).ok())?;
            match (s.act, s.times, s.prevented) {
                (BodyAct::GainLife, 1, true) => NextThen::GainLife,
                (BodyAct::ExileTop(BodyOn::You), 1, true) => NextThen::ExileTop,
                _ => return None,
            }
        }
        _ => return None,
    }))
}

/// "A source of your choice" at `ins[at]` and the effect about its damage after it (CR 608.2d,
/// 609.7a, 615.8); `None` for any other two instructions.
pub(super) fn pair(ins: &[Value], at: usize) -> Option<(usize, Result<Effect, Refusal>)> {
    let (r, of) = chosen_source(ins.get(at)?)?;
    let a = about(ins.get(at + 1)?, r)?;
    if ins[at + 2..].iter().any(|i| reads(i, r)) {
        return None;
    }
    let next = next_time(a, &["Any"]);
    // Wrong lowering (scenario mutant `PreventSourceDropsFilter`): any source is offered
    // (CR 615.9).
    let sources = if crate::toggle::on("prevent-source-drops-filter") {
        Ok(Filter::Any)
    } else {
        filter::filter(of)
    };
    let Some((to, change)) = next else {
        let made = made_of_chosen(a)?;
        return Some((
            2,
            sources.map(|of| {
                Effect::MakeReplacement(Box::new(MadeReplacement {
                    chosen: Some(of),
                    ..made
                }))
            }),
        ));
    };
    Some((
        2,
        sources.map(|sources| match change {
            Next::Then(NextThen::Prevented) => Effect::PreventNextFromChosenSource { sources, to },
            Next::Then(then) => Effect::NextTimeFrom(Box::new(NextTime {
                from: NextSource::Chosen(sources),
                to,
                then,
            })),
            Next::ToYou => redirected(
                Effect::PreventNextFromChosenSource { sources, to },
                Some(RedirectTo::Controller),
            ),
        }),
    ))
}

/// The effect of the arguments `a` ([`about`]) on damage of the source that was just chosen, where
/// [`next_time`] has no name for it: read as one on any source, which is then that one (CR 609.7a).
fn made_of_chosen(a: &Value) -> Option<MadeReplacement> {
    let any = Value::Obj(vec![("kind".into(), Value::Str("Any".into()))]);
    let within = |v: &Value, k: &str, x: Value| {
        let kv = v.obj()?.iter();
        let kv = kv.map(|(n, w)| (n.clone(), if n == k { x.clone() } else { w.clone() }));
        Some(Value::Obj(kv.collect()))
    };
    let event = field(a, "event");
    let of_any = within(event.get("Damage")?, "sources", any)?;
    let copy = within(a, "event", within(event, "Damage", of_any)?)?;
    let since = crate::fields::mark();
    let mut x = made_of(&copy, field(&copy, "event"), true)?;
    crate::fields::read_rewritten(since, a, &copy);
    // The source its controller chooses is one.
    x.whole = false;
    let MadeEvent::Damage { sources, .. } = &mut x.event;
    *sources = Filter::SameObject(ObjRef::Picked(u8::MAX));
    Some(x)
}

/// The arguments of the `CreateReplacement` `i` about damage of the source that result `r` holds.
fn about(i: &Value, r: u64) -> Option<&Value> {
    let op = field(args(i), "operation");
    let a = args(op);
    let sources = field(field(a, "event").get("Damage")?, "sources");
    let it = args(args(sources));
    let is_it = kind(sources) == Some("SameObject")
        && kind(args(sources)) == Some("Result")
        && field(it, "result").uint() == Some(r)
        && (field(it, "index").int(), field(it, "phase").str()) == (Some(0), Some("Before"));
    let whole = kind(i) == Some("Effect")
        && kind(op) == Some("CreateReplacement")
        && field(args(i), "result").uint()? >= UNUSED;
    (is_it && whole).then_some(a)
}

/// The result id and the filter of "choose a source" by the effect's controller (CR 609.7a).
fn chosen_source(i: &Value) -> Option<(u64, &Value)> {
    let op = field(args(i), "operation");
    let a = args(op);
    let from = field(a, "objects");
    let one = field(a, "count").get("Exactly")?;
    let plain = kind(i) == Some("Effect")
        && kind(op) == Some("ChooseObjects")
        && kind(from) == Some("DamageSources")
        && filter::number(one).ok()? == Num::Fixed(1)
        && filter::player_ref(field(a, "player")).ok()? == PlayerRef::You
        && field(a, "constraints").arr()?.is_empty();
    plain.then_some(())?;
    let r = field(args(i), "result").uint().filter(|&r| r < UNUSED)?;
    Some((r, args(from)))
}

/// Whether `v` reads the result `r` of a choice.
fn reads(v: &Value, r: u64) -> bool {
    let is = match kind(v) {
        Some("Result") => field(args(v), "result").uint() == Some(r),
        Some("Selected") => args(v).uint() == Some(r),
        _ => false,
    };
    is || match v {
        Value::Arr(xs) => xs.iter().any(|x| reads(x, r)),
        Value::Obj(kv) => kv.iter().any(|(_, x)| reads(x, r)),
        _ => false,
    }
}

/// The recipients of arguments `a` that are "each creature and each player" (CR 615.11).
fn each_kind(a: &Value) -> Option<&Value> {
    field(a, "limit").get("DamageToEach")?;
    field(field(a, "event").get("Damage")?, "recipients").get("ObjectsAndPlayers")
}

/// The effects of arguments `a` that are one for each part of what they name, asked before
/// [`effect`]: "to and by it" (CR 615.1a), players and permanents, sources of either colour,
/// each of several targets, and "each creature and each player" (CR 615.11).
pub(super) fn effects(a: &Value) -> Option<Vec<Effect>> {
    let event = field(a, "event");
    // Damage two of them name would meet two effects, which only leaves the same when each
    // prevents all of it (CR 616.1f).
    let whole = |x: &MadeReplacement| {
        x.change == MadeChange::Prevent(None) && x.amount.is_none() && x.then.is_none()
    };
    let all = |e: &Value| made(a, e).filter(|x| whole(x) && splits(x));
    if let Some(alts) = event.get("Either").and_then(Value::arr) {
        let mut parts = alts.iter().map(all).collect::<Option<Vec<_>>>()?;
        // Whom it is dealt to first: the order of the rows.
        parts.sort_by_key(|x| {
            let MadeEvent::Damage { to, .. } = &x.event;
            *to == anyone()
        });
        return Some(parts.into_iter().map(effect_of).collect());
    }
    if let Some(parts) = all(event).and_then(|x| in_parts(&x)) {
        return Some(parts.into_iter().map(effect_of).collect());
    }
    let both = each_kind(a)?;
    let x = made(a, event).filter(|x| splits(x) && x.then.is_none())?;
    let players = match field(both, "players") {
        // A union of one set is that set.
        p if kind(p) == Some("Union") => match args(p).arr() {
            Some([one]) => one,
            _ => return None,
        },
        p => p,
    };
    let players = Recipient::Players(filter::player_set(players).ok()?);
    let objects = each_of(field(both, "objects"))?;
    // Wrong lowering (scenario mutant `PreventEachForgetsPlayers`): the creatures alone are
    // shielded (CR 615.11).
    let to = if crate::toggle::on("prevent-each-forgets-players") {
        vec![objects]
    } else {
        vec![players, objects]
    };
    let of = |to| {
        let mut x = x.clone();
        let MadeEvent::Damage { to: t, .. } = &mut x.event;
        *t = MadeTo::Named(to);
        effect_of(x)
    };
    Some(to.into_iter().map(of).collect())
}

/// Damage to any object or player.
fn anyone() -> MadeTo {
    MadeTo::Described {
        objects: Some(Filter::Any),
        players: Some(PlayerSet::All),
    }
}

/// `x`, a prevention of all of it this turn, as one for each part of what a row has one code
/// for: players and permanents, the named objects, the colours of the sources (CR 105.2).
fn in_parts(x: &MadeReplacement) -> Option<Vec<MadeReplacement>> {
    let MadeEvent::Damage { sources, to, .. } = &x.event;
    if x.until != Duration::EndOfTurn || x.once {
        return None;
    }
    let with = |sources: &Filter, to: MadeTo| {
        let mut y = x.clone();
        let MadeEvent::Damage {
            sources: s, to: t, ..
        } = &mut y.event;
        (*s, *t) = (sources.clone(), to);
        y
    };
    if let (Filter::AnyOf(arms), true) = (sources, *to == anyone()) {
        let colours = arms.iter().all(|f| matches!(f, Filter::Colour(_)));
        return colours.then(|| arms.iter().map(|f| with(f, to.clone())).collect());
    }
    let MadeTo::Described { objects, players } = to else {
        return None;
    };
    if *sources != Filter::Any || *to == anyone() {
        return None;
    }
    let mut out = Vec::new();
    if let (Some(_), Some(p)) = (objects, players) {
        out.push(MadeTo::Described {
            objects: None,
            players: Some(*p),
        });
    }
    // Wrong lowering (scenario mutant `PreventObjectsAndPlayersDropsObjects`): drops the
    // permanent half.
    let half = !out.is_empty() && crate::toggle::on("prevent-objects-and-players-drops-objects");
    match objects {
        Some(_) if half => {}
        Some(Filter::AnyOf(of)) if of.iter().all(|f| matches!(f, Filter::SameObject(_))) => {
            out.extend(of.iter().filter_map(|f| match f {
                Filter::SameObject(o) => Some(MadeTo::Named(Recipient::Objects(ObjSet::One(*o)))),
                _ => None,
            }));
        }
        Some(f) if !out.is_empty() => out.push(MadeTo::Described {
            objects: Some(f.clone()),
            players: None,
        }),
        _ => return None,
    }
    Some(out.into_iter().map(|to| with(sources, to)).collect())
}

/// `x` as the effect the compiler has: a shield of one amount or a redirect of damage of any
/// kind from any source to what the effect names is a plain row with no definition, and a
/// prevention of all damage this turn has an effect of its own.
fn effect_of(x: MadeReplacement) -> Effect {
    if x.then.is_some() {
        return Effect::MakeReplacement(Box::new(x));
    }
    plain(&x)
        .or_else(|| prevented(&x))
        .unwrap_or_else(|| Effect::MakeReplacement(Box::new(x)))
}

/// A prevention of all of the damage this turn: to players, to one group of permanents, or
/// by what its sources pass (CR 510.2, 615.1, 615.3).
fn prevented(x: &MadeReplacement) -> Option<Effect> {
    let MadeEvent::Damage { kind, sources, to } = &x.event;
    let MadeChange::Prevent(then) = x.change else {
        return None;
    };
    let combat_only = match kind {
        DamageClass::Any => false,
        DamageClass::Combat => true,
        DamageClass::Noncombat => return None,
    };
    if x.once || x.amount.is_some() || x.until != Duration::EndOfTurn {
        return None;
    }
    if *to == anyone() {
        return shield(sources, combat_only, then);
    }
    if then.is_some() {
        return None;
    }
    let set = |set| Effect::PreventToObject(Box::new(PreventToObject { set, combat_only }));
    match to {
        MadeTo::Named(Recipient::Objects(one)) if *sources == Filter::Any => Some(set(one.clone())),
        MadeTo::Described {
            objects: Some(f),
            players: None,
        } if *sources == Filter::Any => Some(set(described(f))),
        MadeTo::Named(Recipient::Players(p))
        | MadeTo::Described {
            objects: None,
            players: Some(p),
        } if !spells(sources) => Some(to_players(p, sources, combat_only)),
        _ => None,
    }
}

/// A prevention of the damage of `sources` to anyone, with what follows it.
fn shield(sources: &Filter, combat_only: bool, then: Option<RiderThen>) -> Option<Effect> {
    Some(Effect::CreateShield(Box::new(CreatedShield {
        // Wrong lowering (scenario mutant `ShieldFromEverySource`): the damage of every
        // source is prevented (CR 615.1).
        sources: if crate::toggle::on("shield-from-every-source") {
            Filter::Any
        } else {
            shield_sources(sources)?
        },
        // Wrong lowering (scenario mutant `CreatedShieldDropsCombatOnly`): noncombat
        // damage is prevented too.
        combat_only: combat_only && !crate::toggle::on("created-shield-drops-combat-only"),
        gain_prevented: match then {
            None => false,
            Some(RiderThen::GainLife) => true,
            Some(_) => return None,
        },
    })))
}

/// The permanents that `f` describes: the objects it names one by one, or all that pass it.
fn described(f: &Filter) -> ObjSet {
    match f {
        Filter::AnyOf(of) if of.iter().all(|f| matches!(f, Filter::SameObject(_))) => {
            ObjSet::Union(
                of.iter()
                    .filter_map(|f| match f {
                        Filter::SameObject(o) => Some(ObjSet::One(*o)),
                        _ => None,
                    })
                    .collect(),
            )
        }
        f => ObjSet::Zone {
            zone: Zone::Battlefield,
            players: None,
            filter: f.clone(),
        },
    }
}

/// Whether `f` describes spells, which are on the stack and no permanents (CR 109.2).
fn spells(f: &Filter) -> bool {
    matches!(f, Filter::AllOf(parts) if parts.contains(&Filter::Zone(Zone::Stack)))
}

/// A prevention for `players` by the sources that pass `sources`.
fn to_players(players: &PlayerSet, sources: &Filter, combat_only: bool) -> Effect {
    Effect::PreventToPlayers {
        players: *players,
        // Wrong lowering (scenario mutant `PreventToPlayersDropsSource`): the damage of every
        // source is prevented.
        sources: if crate::toggle::on("prevent-to-players-drops-source") {
            Filter::Any
        } else {
            match on_battlefield(sources) {
                Some(Filter::Any) => Filter::Permanent,
                // A word with a code of its own is that code (CR 109.2).
                Some(
                    f @ (Filter::Type(CardType::Creature | CardType::Artifact)
                    | Filter::Colour(_)
                    | Filter::Controller(Relation::Opponent)),
                ) => f,
                Some(Filter::AllOf(mut parts)) => {
                    parts.push(Filter::Zone(Zone::Battlefield));
                    Filter::AllOf(parts)
                }
                _ => sources.clone(),
            }
        },
        combat_only,
    }
}

/// `f` of "`f` on the battlefield", as `damage_sources` writes it.
fn on_battlefield(f: &Filter) -> Option<Filter> {
    let here = Filter::Zone(Zone::Battlefield);
    match f {
        f if *f == here => Some(Filter::Any),
        Filter::AllOf(parts) => match &parts[..] {
            [f, z] if *z == here => Some(f.clone()),
            _ => None,
        },
        _ => None,
    }
}

/// The sources of a shield by its sources: permanents, one colour, every source, or one
/// object the effect names.
fn shield_sources(sources: &Filter) -> Option<Filter> {
    let named = |f: &Filter| matches!(f, Filter::SameObject(_));
    match sources {
        Filter::Any | Filter::Colour(_) | Filter::SameObject(_) => Some(sources.clone()),
        Filter::AnyOf(of) if of.iter().all(named) => Some(sources.clone()),
        Filter::AllOf(parts) if named(parts.first()?) => Some(sources.clone()),
        f => on_battlefield(f),
    }
}

/// A death this turn that becomes an exile (CR 614.1a, 614.6), of one object or of every
/// permanent that passes a filter as it dies.
fn die_exile(a: &Value) -> Option<Effect> {
    let z = field(a, "event").get("ZoneChange")?;
    let ends = (until(field(a, "duration"))?, limit(field(a, "limit"))?);
    let [one] = field(field(a, "body"), "instructions").arr()? else {
        return None;
    };
    if ends != (Duration::EndOfTurn, (false, None))
        || field(z, "from").str() != Some("Battlefield")
        || field(z, "to").str() != Some("Graveyard")
        || change(one)?.get("SetDestination")?.str() != Some("Exile")
        || field(args(one), "result").uint()? < UNUSED
    {
        return None;
    }
    if let Some(those) = super::results::heard_set(field(z, "objects")) {
        return those.ok().map(Effect::DieExileThisTurn);
    }
    Some(match filter::filter(field(z, "objects")).ok()? {
        Filter::SameObject(o) => Effect::DieExileThisTurn(ObjSet::One(o)),
        // Wrong lowering (scenario mutant `DieExileMatchingDropsFilter`): every permanent.
        _ if crate::toggle::on("die-exile-matching-drops-filter") => Effect::DieExileMatching {
            objects: Filter::Any,
        },
        objects => Effect::DieExileMatching { objects },
    })
}

fn plain(x: &MadeReplacement) -> Option<Effect> {
    let MadeEvent::Damage {
        kind: DamageClass::Any,
        sources: Filter::Any,
        to,
    } = &x.event
    else {
        return None;
    };
    let you = PlayerSet::One(PlayerRef::You);
    let to = match to {
        MadeTo::Named(to) => to.clone(),
        MadeTo::Described {
            objects: None,
            players: Some(p),
        } if *p == you => Recipient::Players(you),
        MadeTo::Described { .. } => return None,
    };
    let dest = match x.change {
        MadeChange::Prevent(None) => None,
        MadeChange::Redirect(
            to @ (RedirectTo::Source | RedirectTo::Controller | RedirectTo::Target(_)),
        ) => Some(to),
        _ => return None,
    };
    let amount = match (&x.amount, dest) {
        (Some(n), _) => n.clone(),
        // A redirect of all the damage this turn has no amount (CR 614.9).
        (None, Some(_)) => Num::Fixed(i32::from(u16::MAX)),
        (None, None) => return None,
    };
    (!x.once && x.until == Duration::EndOfTurn)
        .then(|| redirected(Effect::PreventNext { to, amount }, dest))
}

/// `shield`, or the shield that deals its damage to `dest` instead (CR 614.9).
fn redirected(shield: Effect, dest: Option<RedirectTo>) -> Effect {
    match dest {
        Some(dest) => Effect::RedirectNext {
            shield: Box::new(shield),
            dest,
        },
        None => shield,
    }
}

/// The refusal of a prevention alone whose result another instruction reads: a shield row
/// has no place for it (CR 615.5).
fn read(a: &Value) -> Option<Result<Effect, Refusal>> {
    let [one] = field(field(a, "body"), "instructions").arr()? else {
        return None;
    };
    let live = field(args(one), "result").uint()? < UNUSED;
    (live && prevents_all(change(one)?)).then(|| Err(shape("prevention result")))
}

/// Whether `x` may be made as several effects: one that a use ends only for one named source, since another
/// may deal damage at the same time that one of them would still meet (CR 615.8).
fn splits(x: &MadeReplacement) -> bool {
    let MadeEvent::Damage { sources, .. } = &x.event;
    !x.once || matches!(sources, Filter::SameObject(_))
}

/// The record of the `CreateReplacement` arguments `a` with `event` as its event, `None`
/// for a part no reader has.
fn made(a: &Value, event: &Value) -> Option<MadeReplacement> {
    made_of(a, event, false)
}

/// [`made`], of the damage of `one_source` when that is set: "the next time" is then one event with one text
/// (CR 615.8).
fn made_of(a: &Value, event: &Value, one_source: bool) -> Option<MadeReplacement> {
    let (once, mut amount) = limit(field(a, "limit"))?;
    let each = field(a, "limit").get("DamageToEach").is_some();
    let d = event.get("Damage")?;
    // "Damage would be dealt to it" is all of one time; "a source would deal damage" is that source's.
    let mut event = damage(d, each)?;
    let MadeEvent::Damage { sources, .. } = &event;
    let one = matches!(sources, Filter::SameObject(_));
    let whole = field(d, "grouping").str() == Some("Recipient") && !one;
    // The counters of a prevention as a permanent has it count all the damage of one time, not the next so much.
    let some = |c: &MadeChange| {
        let put = Some(RiderThen::PutCounters);
        amount.is_some() && *c == MadeChange::Prevent(put)
    };
    // CR 107.3a, 614.1a: "that much damage plus X", the X of the ability.
    let more = plus_x(field(a, "body")).filter(|_| !once && amount.is_none());
    let (change, then) = match body(field(a, "body"), &event).filter(|c| !some(c)) {
        _ if more.is_some() => {
            amount = more;
            (MadeChange::More, None)
        }
        Some(change) => (change, None),
        None if once && !one_source => return None,
        None => {
            let (change, then) = text(field(a, "body"), one_source)?;
            (change, Some(Box::new(then)))
        }
    };
    if let MadeChange::Redirect(RedirectTo::Target(i)) = change {
        // Damage already dealt to where it goes is not replaced, so "other than it" is said.
        let MadeEvent::Damage { to, .. } = &mut event;
        drop_other(to, &Filter::SameObject(ObjRef::Target(i)));
    }
    Some(MadeReplacement {
        change,
        event,
        until: until(field(a, "duration"))?,
        once,
        whole: whole && once,
        amount,
        chosen: None,
        then,
    })
}

/// The X of a body `b` that has only "it deals that much damage plus X instead" (CR 107.3a, 614.1a).
fn plus_x(b: &Value) -> Option<Num> {
    let [one] = field(b, "instructions").arr()? else {
        return None;
    };
    let [much, more] = args(change(one)?.get("SetAmount")?).arr()? else {
        return None;
    };
    let result = field(args(one), "result").int()?;
    let is_sum = kind(change(one)?.get("SetAmount")?) == Some("Add") && result >= UNUSED as i64;
    (is_sum && kind(much) == Some("EventAmount") && kind(more) == Some("AnnouncedX"))
        .then_some(Num::X)
}

/// The text that the body `b` has after a prevention of all of the damage (CR 615.5), or, for damage of
/// `one_source`, beside damage that is dealt as it is (CR 614.1a), with what happens to the damage. The next
/// damage of one time is read by the reader of a permanent's own words ([`printed`]).
fn text(b: &Value, one_source: bool) -> Option<(MadeChange, ShieldText)> {
    use super::replace_body::beside_damage;
    let ins = field(b, "instructions").arr()?;
    let (first, rest) = ins.split_first()?;
    let Some(change) = change(first) else {
        let then = one_source.then(|| beside_damage(ins, (Much::There, None), true))??;
        // All of it is dealt, so that nothing else is done to it.
        return Some((MadeChange::Edit(DamageHow::Times(1)), then));
    };
    (!rest.is_empty() && prevents_all(change)).then_some(())?;
    let result = field(args(first), "result").int();
    let then = beside_damage(rest, (Much::Prevented, result), one_source)?;
    Some((MadeChange::Prevent(None), then))
}

/// Takes "other than `it`" out of the objects `to` describes.
fn drop_other(to: &mut MadeTo, it: &Filter) {
    if let MadeTo::Described {
        objects: Some(Filter::AllOf(parts)),
        ..
    } = to
    {
        parts.retain(|p| !matches!(p, Filter::Not(x) if **x == *it));
    }
}

fn until(d: &Value) -> Option<Duration> {
    super::effects::clock(d)
}

/// Whether the first use ends it, and the damage it is limited to (CR 615.7, 615.8).
fn limit(l: &Value) -> Option<(bool, Option<Num>)> {
    match l.str() {
        Some("UntilExpired") => Some((false, None)),
        Some("NextOccurrence") => Some((true, None)),
        Some(_) => None,
        None => {
            let n = l.get("TotalDamage").or_else(|| l.get("DamageToEach"))?;
            Some((false, Some(total(filter::number(n).ok()?)?)))
        }
    }
}

/// The damage total `n`, from 1 on when it is a constant (CR 615.7).
fn total(n: Num) -> Option<Num> {
    let Num::Fixed(k) = n else { return Some(n) };
    (k > 0 && k < i32::from(u16::MAX)).then(|| {
        // Wrong lowering (scenario mutant `PreventNextClampedToOne`): clamps a
        // multi-point prevention total to 1 (CR 615.7).
        Num::Fixed(if crate::toggle::on("prevent-next-clamped-to-one") {
            1
        } else {
            k
        })
    })
}

/// "Damage [these sources] would deal to [these]" (CR 120.1, 614.1a), to `each` of them
/// for a limit that counts for each.
fn damage(d: &Value, each: bool) -> Option<MadeEvent> {
    if !by_hit(d, true) || field(d, "subject").str() != Some("Recipient") {
        return None;
    }
    let to = field(d, "recipients");
    let mut sources = match named_set(field(d, "sources")) {
        Some(of) if matches!(field(d, "source_kind").str(), Some("Any" | "Permanent")) => of,
        _ => own(damage_sources(d)?),
    };
    if field(d, "source_kind").str() == Some("Spell") && matches!(sources, Filter::SameObject(_)) {
        // "Damage target spell would deal": the compile reads the target's own filter
        // (CR 400.7b).
        sources = Filter::AllOf(vec![sources, Filter::Zone(Zone::Stack)]);
    }
    Some(MadeEvent::Damage {
        kind: damage_class(d)?,
        sources,
        to: if each {
            each_recipient(to)?
        } else {
            recipients(to)?
        },
    })
}

/// The recipients of a limit that counts for each: a target with its share, or every
/// permanent of a set as the effect is made (CR 601.2d, 615.11).
fn each_recipient(r: &Value) -> Option<MadeTo> {
    if let Some(i) = r.get("Targets") {
        return Some(MadeTo::Named(Recipient::Target(
            u8::try_from(i.int()?).ok()?,
        )));
    }
    // "Each creature and each player" is one effect for each kind ([`effects`]).
    let objects = r.get("Objects");
    let both = || r.get("ObjectsAndPlayers")?.get("objects");
    Some(MadeTo::Named(each_of(objects.or_else(both)?)?))
}

/// Every permanent `f` passes as the effect is made; an object it names is no such set.
fn each_of(f: &Value) -> Option<Recipient> {
    if kind(f) == Some("SameObject") {
        return None;
    }
    // Wrong lowering (scenario mutant `PreventEachDropsFilter`): shields every
    // permanent, not the set the card names (CR 615.11).
    let f = if crate::toggle::on("prevent-each-drops-filter") {
        Filter::Any
    } else {
        filter::filter(f).ok()?
    };
    Some(Recipient::Objects(ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter: filter::and(Filter::Permanent, f),
    }))
}

/// The objects a set names one by one, as targets of one word do (CR 115.1).
fn named_set(f: &Value) -> Option<Filter> {
    if kind(f) != Some("InSet") {
        return None;
    }
    let mut sets = Vec::new();
    filter::set_list(args(f), &mut sets).ok()?;
    let one = |s: ObjSet| match s {
        ObjSet::One(o) => Some(own(Filter::SameObject(o))),
        _ => None,
    };
    let mut of = sets.into_iter().map(one).collect::<Option<Vec<_>>>()?;
    match of.len() {
        0 => None,
        1 => of.pop(),
        _ => Some(Filter::AnyOf(of)),
    }
}

/// `f`, where the subject of the trigger's event is its own source: that source (CR 603.2).
fn own(f: Filter) -> Filter {
    if f == Filter::SameObject(ObjRef::EventSubject) && super::evsubj::own_event() {
        return Filter::SameObject(ObjRef::Source);
    }
    f
}

/// One object or player the effect names, or whatever passes as the damage would be dealt.
fn recipients(r: &Value) -> Option<MadeTo> {
    // "Those permanents": the ones an earlier effect of the text was for (CR 608.2c, 611.2c).
    if let Some(of) = r.get("Objects").filter(|f| kind(f) == Some("InSet"))
        && kind(args(of)) == Some("Affected")
        && let Ok(set @ ObjSet::Affected(_)) = filter::set(args(of))
    {
        return Some(MadeTo::Named(Recipient::Objects(set)));
    }
    if let Some(t) = r.get("Target") {
        return Some(MadeTo::Named(Recipient::Target(
            filter::target_index(t).ok()?,
        )));
    }
    let (objects, players) = match r.get("Objects").and_then(named_set) {
        Some(of) => (Some(of), None),
        None => damage_recipients(r)?,
    };
    Some(match (objects.map(own), players) {
        (Some(Filter::SameObject(o)), None) => MadeTo::Named(Recipient::Objects(ObjSet::One(o))),
        (None, Some(PlayerSet::One(p))) if p != PlayerRef::You => {
            MadeTo::Named(Recipient::Players(PlayerSet::One(p)))
        }
        (objects, players) => MadeTo::Described { objects, players },
    })
}

/// What the body does with the damage, and what follows it (CR 614.1a, 615.5).
fn body(b: &Value, event: &MadeEvent) -> Option<MadeChange> {
    let ins = field(b, "instructions").arr()?;
    let (first, rest) = ins.split_first()?;
    let result = |i: &Value| field(args(i), "result").uint();
    let change = change(first)?;
    if !prevents_all(change) {
        let how = match change.get("RedirectDamage") {
            Some(r) => MadeChange::Redirect(redirect(r)?),
            None => MadeChange::Edit(damage_change(change)?.how()?),
        };
        return (rest.is_empty() && result(first)? >= UNUSED).then_some(how);
    }
    let then = match rest {
        [] => None,
        [last] if kind(last) == Some("Effect") => Some(follow(
            field(args(last), "operation"),
            result(first)?,
            event,
        )?),
        _ => return None,
    };
    // A result something else reads has no place in the row.
    (result(ins.last()?)? >= UNUSED).then_some(MadeChange::Prevent(then))
}

/// An effect worded as a permanent's own replacement is, read by the reader of those
/// ([`super::replace::ability`]).
fn printed(a: &Value) -> Option<Effect> {
    let (once, amount) = limit(field(a, "limit"))?;
    let until = until(field(a, "duration"))?;
    let body = field(a, "body");
    // What an instruction that is no effect holds has no result outside it.
    let unread = |i: &Value| {
        kind(i) != Some("Effect") || field(args(i), "result").uint().is_some_and(|n| n >= UNUSED)
    };
    if amount.is_some() {
        return None;
    }
    let (event, on) = named_player(field(a, "event"));
    // What happens each time for one object is a [`MadeReplacement`], or has no reading.
    let (event, it) = if once {
        named_object(event)
    } else {
        (event, None)
    };
    let whole =
        (event.get("Damage")).is_some_and(|d| field(d, "grouping").str() == Some("Recipient"));
    let x = Value::Obj(vec![
        ("active".into(), Value::Str("Battlefield".into())),
        ("event".into(), event),
        ("body".into(), body.clone()),
    ]);
    // "If damage is prevented this way" of the next damage of one source: one text for all of it.
    let text = it
        .is_some()
        .then(|| super::replace_body::followed(field(field(&x, "event"), "Damage"), &x, true))
        .flatten()
        .map(|b| Ok(Ability::Replacement(Repl::DamageBody(Box::new(b)))));
    let read = text.or_else(|| super::replace::ability(&x)).or_else(|| {
        super::lanes::ability(&Value::Obj(vec![
            ("kind".into(), Value::Str("Replacement".into())),
            ("args".into(), x.clone()),
        ]))
    });
    let Ability::Replacement(repl) = read?.ok()? else {
        return None;
    };
    let mut repl = super::replace_draw::made(repl, &x);
    // The tokens that follow damage are a permanent's own, or a text makes them.
    if let Repl::DamageBody(b) = &mut repl
        && b.steps.iter().any(|s| matches!(s.act, BodyAct::Tokens(_)))
    {
        **b = super::replace_body::followed(field(field(&x, "event"), "Damage"), &x, false)?;
    }
    // A result something else reads has no place in the row, but in the text of a routine, which has its
    // own, and in what follows damage, which reads how much was prevented.
    let ins = field(body, "instructions").arr()?;
    let own = match &repl {
        Repl::DrawInstead { instead, .. } => matches!(instead, DrawnInstead::Run(_)),
        Repl::DamageBody(b) => !b.steps.is_empty() && ins.last().is_some_and(unread),
        Repl::TextInstead(..) => true,
        Repl::MovedThen { then, .. } => then.iter().all(|s| matches!(s.act, BodyAct::Run(_))),
        _ => false,
    };
    if !own && !ins.iter().all(unread) {
        return None;
    }
    // What an effect makes has no permanent for the counters, and its player is not asked.
    if let Repl::DrawInstead {
        instead, optional, ..
    } = &repl
        && (*optional || super::replace_draw::on_source(instead))
    {
        return None;
    }
    // The permanent of a step is what made the effect, not the object it names.
    if it.is_some() && !matches!(&repl, Repl::DamageBody(b) if b.steps.iter().all(names_no_source))
    {
        return None;
    }
    // "The next time" is one event: cards are drawn one at a time (CR 121.2), a player loses once,
    // and simultaneous entries share one batch (CR 614.1c).
    let one = matches!(
        &repl,
        Repl::DrawInstead { .. } | Repl::TextInstead(Replaced::YourLoss, _) | Repl::Entering(_)
    );
    if once && !one && it.is_none() {
        return None;
    }
    Some(Effect::MakePrinted(Box::new(MadePrinted {
        repl,
        on,
        it,
        until,
        once,
        whole: once && whole,
    })))
}

/// Whether step `s` is about nothing of the permanent that a printed replacement belongs to.
fn names_no_source(s: &gx_ir::shield::BodyStep) -> bool {
    matches!(
        s.act,
        BodyAct::Run(_)
            | BodyAct::Destroy
            | BodyAct::DealerDraws
            | BodyAct::Mill(BodyOn::You | BodyOn::Affected)
    )
}

/// The damage event `event`, and the one target it is dealt to or by, which is then written as the source of a
/// printed replacement; an event that names its source as well is as it was.
fn named_object(event: Value) -> (Value, Option<ObjRef>) {
    let Some(d) = event.get("Damage") else {
        return (event, None);
    };
    let target = |f: &Value| {
        let it =
            (kind(f) == Some("SameObject") && kind(args(f)) == Some("Target")).then(|| args(f));
        it.and_then(|o| filter::obj_ref(o).ok())
    };
    let (to, by) = (
        field(d, "recipients").get("Objects").and_then(target),
        target(field(d, "sources")),
    );
    let (key, it) = match (to, by) {
        (Some(o), None) => ("recipients", o),
        (None, Some(o)) => ("sources", o),
        _ => return (event, None),
    };
    if names_source(d) {
        return (event, None);
    }
    let node = |k: &str, a: Value| {
        Value::Obj(vec![
            ("kind".into(), Value::Str(k.into())),
            ("args".into(), a),
        ])
    };
    let source = Value::Obj(vec![("kind".into(), Value::Str("Source".into()))]);
    let this = node("SameObject", source);
    let this = match key {
        "recipients" => Value::Obj(vec![("Objects".into(), this)]),
        _ => this,
    };
    let d = d.obj().unwrap_or(&[]).iter().map(|(k, v)| {
        let v = if k == key { &this } else { v };
        (k.clone(), v.clone())
    });
    let event = Value::Obj(vec![("Damage".into(), Value::Obj(d.collect()))]);
    (event, Some(it))
}

/// Whether `v` names the source of the effect anywhere.
fn names_source(v: &Value) -> bool {
    match v {
        Value::Obj(all) => kind(v) == Some("Source") || all.iter().any(|(_, v)| names_source(v)),
        Value::Arr(all) => all.iter().any(names_source),
        _ => false,
    }
}

/// `event`, and the player other than its controller whom the effect names for it: that player's
/// event is then written as an opponent's, so that what the controller does stays apart from it.
fn named_player(event: &Value) -> (Value, Option<PlayerRef>) {
    let same = || (event.clone(), None);
    let Some(e) = event.get("Player").and_then(Value::obj) else {
        return same();
    };
    let whom = event.get("Player").map(|e| field(e, "players"));
    let Some(Ok(PlayerSet::One(p))) = whom.map(filter::player_set) else {
        return same();
    };
    if p == PlayerRef::You {
        return same();
    }
    let opponents = Value::Obj(vec![
        ("kind".into(), Value::Str("OpponentsOf".into())),
        (
            "args".into(),
            Value::Obj(vec![(
                "kind".into(),
                Value::Str("AbilityController".into()),
            )]),
        ),
    ]);
    let e = e.iter().map(|(k, v)| {
        let v = if k == "players" { &opponents } else { v };
        (k.clone(), v.clone())
    });
    let event = Value::Obj(vec![("Player".into(), Value::Obj(e.collect()))]);
    (event, Some(p))
}

/// Any move off the battlefield that becomes an exile (CR 614.1a), of one object the effect
/// names, for as long as that is there.
fn exile_if_leaves(a: &Value) -> Option<Effect> {
    let e = field(a, "event").get("Object")?;
    let it = field(e, "objects");
    let [one] = field(field(a, "body"), "instructions").arr()? else {
        return None;
    };
    let plain = field(e, "event").str() == Some("LeavesBattlefield")
        && kind(it) == Some("SameObject")
        && field(a, "duration").get("WhileOnBattlefield")? == args(it)
        && limit(field(a, "limit"))? == (false, None)
        && change(one)?.get("SetDestination")?.str() == Some("Exile")
        && field(args(one), "result").uint()? >= UNUSED;
    plain.then_some(())?;
    filter::obj_ref(args(it))
        .ok()
        .map(|o| Effect::ExileIfLeaves(ObjSet::One(o)))
}

/// Where all of the damage goes instead (CR 614.9): the words printed redirects have, or
/// one object or player the effect names.
fn redirect(r: &Value) -> Option<RedirectTo> {
    if field(r, "amount").str() != Some("All") {
        return None;
    }
    let to = field(r, "recipients");
    if let Some(to) = redirect_to(to)
        .filter(|to| !matches!(to, RedirectTo::AttachedHost | RedirectTo::HostController))
    {
        return Some(to);
    }
    match kind(to)? {
        "Targets" => u8::try_from(args(to).int()?).ok().map(RedirectTo::Target),
        "Target" => filter::target_index(args(to)).ok().map(RedirectTo::Target),
        "Objects" if kind(args(to)) == Some("One") => {
            Some(match filter::obj_ref(args(args(to))).ok()? {
                ObjRef::Target(i) => RedirectTo::Target(i),
                o => RedirectTo::Object(o),
            })
        }
        "Players" => match filter::player_set(args(to)).ok()? {
            PlayerSet::One(PlayerRef::Target(i)) => Some(RedirectTo::Target(i)),
            _ => None,
        },
        _ => None,
    }
}

/// "You gain that much life", "put that many +1/+1 counters on it": the operation `op`
/// after a prevention of result `prevented` (CR 615.5).
fn follow(op: &Value, prevented: u64, event: &MadeEvent) -> Option<RiderThen> {
    let result = i64::try_from(prevented).ok();
    let count = |n: &Value| much(n, result);
    let a = args(op);
    match kind(op)? {
        "GainLife" => {
            let you =
                filter::player_set(field(a, "players")).ok()? == PlayerSet::One(PlayerRef::You);
            (you && count(field(a, "amount")) == Some(Much::Prevented))
                .then_some(RiderThen::GainLife)
        }
        "PutCounters" => {
            let [p] = field(a, "placements").arr()? else {
                return None;
            };
            let on = Some(field(p, "recipients"))
                .filter(|on| kind(on) == Some("Objects"))
                .map(args)
                .filter(|s| kind(s) == Some("One"))?;
            let on = Recipient::Objects(ObjSet::One(filter::obj_ref(args(on)).ok()?));
            // The count is of all the damage dealt to it at one time (CR 615.5), so a shield
            // against some sources or one kind only has no reading here.
            let MadeEvent::Damage {
                kind: DamageClass::Any,
                sources: Filter::Any,
                to,
            } = event
            else {
                return None;
            };
            let [x, y] = field(field(p, "kind"), "PowerToughness").arr()? else {
                return None;
            };
            let put = match count(field(p, "amount"))? {
                Much::There => RiderThen::PutThatMany,
                Much::Prevented => RiderThen::PutCounters,
            };
            (*to == MadeTo::Named(on)
                && (x.int(), y.int()) == (Some(1), Some(1))
                && matches!(field(p, "selection"), Value::Null))
            .then_some(put)
        }
        _ => None,
    }
}
