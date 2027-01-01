//! `ObjectSet::Union` and `Recipients::Union` in an operation's objects or
//! recipients: all arms of one union wrapped in one simultaneous batch
//! (CR 608.2f), for [`super::effects_of`].

use super::super::filter::player_ref;
use super::*;
use crate::lower::lanes::m1_thisway::with;
use gx_ir::filter::{ObjSet, PlayerRef};
use gx_ir::flow::Cond;
use gx_ir::players::{ForEach, Seats};

/// Wraps two or more arms of a union in one simultaneous batch (CR 608.2f)
/// using `Effect::If` with an empty `Cond::OnEvent(Cond::All([]))` sentinel
/// (which a real `If` can never produce; `gx-compile::routine::flow` lowers
/// it to a single `BATCH_OPEN`..`BATCH_CLOSE`). A single arm is returned bare.
pub(crate) fn batch(arms: Vec<Effect>) -> Vec<Effect> {
    if arms.len() <= 1 {
        return arms;
    }
    vec![sentinel(arms)]
}

fn sentinel(then: Vec<Effect>) -> Effect {
    Effect::If {
        cond: Cond::OnEvent(Box::new(Cond::All(Vec::new()))),
        then,
        otherwise: Vec::new(),
    }
}

/// Wraps separate acts of one instruction in one simultaneous batch (CR
/// 608.2f). Each act is its own nested batch, one arm or many: inside an act
/// the arms are a union, whose members act once each; an object that two acts
/// name is acted on by both (CR 608.2c, `gx-compile::routine::flow::union`).
pub(crate) fn acts(acts: Vec<Vec<Effect>>) -> Vec<Effect> {
    let nested = acts.into_iter().map(|mut act| match act.as_slice() {
        [Effect::If { cond, .. }] if is_sentinel(cond) => act.remove(0),
        _ => sentinel(act),
    });
    vec![sentinel(nested.collect())]
}

fn is_sentinel(c: &Cond) -> bool {
    matches!(c, Cond::OnEvent(c) if matches!(&**c, Cond::All(v) if v.is_empty()))
}

pub(in crate::lower) fn recipients_objects_list(
    r: &Value,
    out: &mut Vec<ObjSet>,
) -> Result<(), Refusal> {
    match kind(r) {
        Some("Union") => {
            let xs = args(r).arr().unwrap_or(&[]);
            if xs.is_empty() {
                return Err(shape("recipients"));
            }
            for x in xs {
                recipients_objects_list(x, out)?;
            }
            Ok(())
        }
        Some("Objects") => super::super::filter::set_list(args(r), out),
        _ => {
            out.push(recipients_objects(r)?);
            Ok(())
        }
    }
}

fn recipients_list(r: &Value, out: &mut Vec<Recipient>) -> Result<(), Refusal> {
    match kind(r) {
        Some("Union") => {
            let xs = args(r).arr().unwrap_or(&[]);
            if xs.is_empty() {
                return Err(shape("recipients"));
            }
            for x in xs {
                recipients_list(x, out)?;
            }
            Ok(())
        }
        Some("Objects") => {
            let mut sets = Vec::new();
            super::super::filter::set_list(args(r), &mut sets)?;
            out.extend(sets.into_iter().map(Recipient::Objects));
            Ok(())
        }
        Some("Players") => {
            let sets = expand_players(args(r))?;
            out.extend(sets.into_iter().map(Recipient::Players));
            Ok(())
        }
        _ => {
            out.push(recipient(r)?);
            Ok(())
        }
    }
}

/// Flattens a `Recipients` node (including nested `Union`), refusing unions
/// that combine multiple `Players` arms when any of them is multi-player
/// (e.g. `Opponents(You)` + `One(Target(0))`, or `All` + `One(You)`), because
/// `FOR_EACH_SEAT` in a batch does not deduplicate against sibling seat arms
/// (CR 608.2f).
pub(in crate::lower) fn expand_recipients(r: &Value) -> Result<Vec<Recipient>, Refusal> {
    let mut out = Vec::new();
    recipients_list(r, &mut out)?;
    let mut players = 0usize;
    let mut multi_player = false;
    for rec in &out {
        if let Recipient::Players(ps) = rec {
            players += 1;
            if !matches!(ps, PlayerSet::One(_)) {
                multi_player = true;
            }
        }
    }
    if players > 1 && multi_player {
        return Err(shape("player set union"));
    }
    Ok(out)
}

/// Flattens a `PlayerSet::Union` into either one collapsed set or a list of
/// single-player arms (refusing mixed multi-player unions that could overlap).
fn expand_players(v: &Value) -> Result<Vec<PlayerSet>, Refusal> {
    let mut sets = Vec::new();
    super::super::filter::player_set_list(v, &mut sets)?;
    if sets.len() > 1 && sets.iter().any(|s| !matches!(s, PlayerSet::One(_))) {
        return Err(shape("player set union"));
    }
    Ok(sets)
}

/// A `DealDamage` from a target (or the event's object) to a union of
/// recipients: that object deals the damage to every arm (CR 120.2, 120.3),
/// all arms in one simultaneous batch (CR 608.2f). Any other source, an
/// unpreventable clause or a rider stays refused.
fn damage_from_union(a: &Value) -> Result<Vec<Effect>, Refusal> {
    let source = match field(a, "source") {
        s if kind(s) == Some("EventSubject") && super::super::evsubj::in_body() => {
            ObjRef::EventSubject
        }
        s => match obj_ref(s)? {
            o @ ObjRef::Target(_) => o,
            _ => return Err(shape("damage source")),
        },
    };
    if is_false(a.get("preventable")) || !null(a.get("rider")) {
        return Err(shape("damage source"));
    }
    let amount = number(field(a, "amount"))?;
    let tos = expand_recipients(field(a, "recipients"))?;
    // Wrong lowering (scenario mutant): the spell itself deals the damage.
    let itself = crate::toggle::on("damage-union-source-is-spell");
    Ok(batch(
        tos.into_iter()
            .map(|to| {
                if itself {
                    Effect::Damage {
                        to,
                        amount: amount.clone(),
                    }
                } else {
                    Effect::DamageFrom {
                        source,
                        to,
                        amount: amount.clone(),
                    }
                }
            })
            .collect(),
    ))
}

/// A `DealDamage` operation: one `Effect::Damage` per recipient arm of a
/// recipients union (CR 608.2f). A source that is not the ability itself is
/// that object dealing the damage (CR 120.2), which [`super::effect`] lowers.
fn deal_damage(op: &Value, a: &Value) -> Result<Vec<Effect>, Refusal> {
    // CR 603.2, 120.3: the event's object as the source goes to the single arm.
    let event_source = kind(field(a, "source")) == Some("EventSubject");
    if event_source || obj_ref(field(a, "source"))? != ObjRef::Source {
        if kind(field(a, "recipients")) == Some("Union") {
            return damage_from_union(a);
        }
        return super::effect(op).map(|e| vec![e]);
    }
    // CR 615.12: "the damage can't be prevented" wraps the damage; a union
    // batch of such arms stays refused.
    let unpreventable = is_false(a.get("preventable"));
    let amount = number(field(a, "amount"))?;
    let tos = expand_recipients(field(a, "recipients"))?;
    if unpreventable && tos.len() > 1 {
        return Err(shape("unpreventable damage union"));
    }
    Ok(batch(
        tos.into_iter()
            .map(|to| {
                let e = Effect::Damage {
                    to,
                    amount: amount.clone(),
                };
                if unpreventable {
                    Effect::Unpreventable(Box::new(e))
                } else {
                    e
                }
            })
            .collect(),
    ))
}

/// Several placements in one instruction (CR 608.2f, 122.1): each entry lowers
/// as the one placement it is and is its own act ([`acts`]), all in one batch:
/// every amount is read before the first counter goes on, and an object two
/// entries name gets both. "Put a +1/+1 counter on it if it's a creature and a loyalty counter on it if
/// it's a planeswalker": an entry on one target that has to pass a test is on the permanents that are
/// that target and pass it.
fn placements(a: &Value) -> Result<Vec<Effect>, Refusal> {
    let entry = |p: &Value| {
        let tested = tested_target(p);
        let p = tested.as_ref().unwrap_or(p);
        let mut one = a.obj().unwrap_or(&[]).to_vec();
        one.iter_mut()
            .filter(|(k, _)| k == "placements")
            .for_each(|(_, v)| *v = Value::Arr(vec![p.clone()]));
        expand(&Value::Obj(vec![
            ("kind".into(), Value::Str("PutCounters".into())),
            ("args".into(), Value::Obj(one)),
        ]))
    };
    let entries = field(a, "placements").arr().unwrap_or(&[]);
    Ok(acts(entries.iter().map(entry).collect::<Result<_, _>>()?))
}

/// The placement `p` on one target that passes a test (`Matching`), with the target named by the test of a
/// set of permanents: counters go on a permanent here, as on every set two entries share (CR 122.1).
fn tested_target(p: &Value) -> Option<Value> {
    let on = field(p, "recipients");
    let set = args(on);
    let target = field(args(set), "objects");
    if (kind(on), kind(set), kind(target), kind(args(target)))
        != (
            Some("Objects"),
            Some("Matching"),
            Some("One"),
            Some("Target"),
        )
    {
        return None;
    }
    let node = |k: &str, args| {
        Value::Obj(vec![
            ("kind".into(), Value::Str(k.into())),
            ("args".into(), args),
        ])
    };
    let obj =
        |m: Vec<(&str, Value)>| Value::Obj(m.into_iter().map(|(k, v)| (k.into(), v)).collect());
    let both = vec![
        field(args(set), "filter").clone(),
        node("SameObject", args(target).clone()),
    ];
    let zone = obj(vec![
        ("filter", node("AllOf", Value::Arr(both))),
        ("kind", Value::Str("Permanent".into())),
        (
            "scope",
            obj(vec![("Shared", Value::Str("Battlefield".into()))]),
        ),
    ]);
    crate::fields::read(on);
    Some(with(p, "recipients", node("Objects", node("Zone", zone))))
}

/// A `CreateTokens` for a union of single players: the creation once for each of them, all in
/// one batch (CR 111.2, 608.2f). The compile refuses two arms that may be one player.
pub(super) fn tokens_for_each(a: &Value) -> Result<Vec<Effect>, Refusal> {
    let players = field(a, "players");
    let since = crate::fields::mark();
    let mut arms = Vec::new();
    for p in args(players).arr().unwrap_or(&[]) {
        if kind(p) != Some("One") {
            return Err("engine:token controller".into());
        }
        let mut one = a.obj().unwrap_or(&[]).to_vec();
        one.iter_mut()
            .filter(|(k, _)| k == "players")
            .for_each(|(_, v)| *v = p.clone());
        let one = Value::Obj(one);
        arms.extend(super::super::tokens::effects(&one)?);
        crate::fields::read_rewritten(since, a, &one);
        // The wrong lowering gives the tokens to the first player alone.
        if crate::toggle::on("tokens-for-the-first-player-only") {
            break;
        }
    }
    Ok(batch(arms))
}

/// Whether `players` is every player but one who is not the ability's controller (CR 102.3).
pub(super) fn all_but_one(players: &Value) -> bool {
    matches!(kind(players), Some("OthersThan" | "OpponentsOf"))
        && kind(args(players)) != Some("AbilityController")
}

/// A `CreateTokens` for every player but one ([`all_but_one`]): that one is kept, and each
/// player who is not kept creates theirs, all at once (CR 101.4, 111.2, 608.2h).
pub(super) fn tokens_but_for(a: &Value) -> Result<Vec<Effect>, Refusal> {
    use super::super::tokens::SYNTHETIC_BINDING as EACH;
    let players = field(a, "players");
    // The wrong lowering leaves the ability's controller out.
    let but = match player_ref(args(players))? {
        _ if crate::toggle::on("tokens-for-all-but-you") => PlayerRef::You,
        p => p,
    };
    let me = PlayerRef::Bound(EACH);
    let node = |k: &str, args| {
        Value::Obj(vec![
            ("kind".into(), Value::Str(k.into())),
            ("args".into(), args),
        ])
    };
    let mine = node("One", node("Bound", Value::Int(EACH.into())));
    let since = crate::fields::mark();
    let mut one = a.obj().unwrap_or(&[]).to_vec();
    one.iter_mut()
        .filter(|(k, _)| k == "players")
        .for_each(|(_, v)| *v = mine.clone());
    let one = Value::Obj(one);
    let made = super::super::tokens::effects(&one)?;
    crate::fields::read_rewritten(since, a, &one);
    let each = ForEach {
        binding: EACH,
        seats: Seats::All,
        body: vec![Effect::If {
            cond: Cond::Not(Box::new(Cond::Kept(me))),
            then: made,
            otherwise: Vec::new(),
        }],
    };
    Ok(vec![
        Effect::KeepPlayer(but),
        Effect::ForEachPlayer(Box::new(each)),
    ])
}

/// One counter put on a permanent a player picks as it
/// resolves: no target (CR 608.2d), one pick of one battlefield set, then the
/// counters on it. `Picked(u8::MAX)` is the pick just made, which the compiler
/// forgets after the counters, so later picks keep their numbers. Every other
/// pick is `lanes::pick_set`'s ([`one_of_yours`]).
fn picked_put(a: &Value) -> Result<Vec<Effect>, Refusal> {
    let [p] = field(a, "placements").arr().unwrap_or(&[]) else {
        return Err(shape("placements"));
    };
    let (who, set) = one_of_chooser(p)?.ok_or_else(|| shape("counter selection"))?;
    Ok(vec![
        Effect::ChoosePermanent(who, set),
        Effect::AddCounters {
            on: ObjSet::One(ObjRef::Picked(u8::MAX)),
            counter: super::super::counter::object_kind(field(p, "kind"))?,
            count: number(field(p, "amount"))?,
        },
    ])
}

/// The battlefield set the chooser picks exactly one permanent of for the placement
/// `p`; `None` for another chooser, another number or another set.
pub(in crate::lower) fn one_of_yours(p: &Value) -> Result<Option<ObjSet>, Refusal> {
    Ok(one_of_chooser(p)?.map(|(_, set)| set))
}

/// The chooser (the ability's controller or a loop's bound player) and battlefield set for a
/// single-permanent counter placement `p`.
fn one_of_chooser(p: &Value) -> Result<Option<(PlayerRef, ObjSet)>, Refusal> {
    let sel = field(p, "selection");
    let count = field(sel, "count");
    let n = count.get("AsManyAsCan").or_else(|| count.get("Exactly"));
    let one = n.is_some_and(|n| kind(n) == Some("Constant") && args(n).int() == Some(1));
    let rec = field(p, "recipients");
    let chooser = field(sel, "player");
    let who = match kind(chooser) {
        Some("AbilityController") => PlayerRef::You,
        Some("Bound") => player_ref(chooser)?,
        _ => return Ok(None),
    };
    if !one || kind(rec) != Some("Objects") {
        return Ok(None);
    }
    Ok(chosen_of(args(rec))?.map(|set| (who, set)))
}

/// The battlefield set `objects` names, which a player picks a permanent of; `None` for any other.
pub(in crate::lower) fn chosen_of(objects: &Value) -> Result<Option<ObjSet>, Refusal> {
    use gx_ir::filter::Zone;
    let set = super::super::filter::set(objects)?;
    let whole = matches!(
        set,
        ObjSet::Zone {
            zone: Zone::Battlefield,
            players: None,
            ..
        }
    );
    Ok(whole.then_some(set))
}

/// Whether `v` is an object/player union to batch (excluding a 5+-target word
/// gathered as one set by `gx-compile::routine::word`, CR 601.2c, 608.2b).
fn is_union(v: &Value) -> bool {
    (kind(v) == Some("Union") && !super::super::total_word::big_word(v))
        || super::super::filter::is_zone_player_union(v)
}

/// The sets a union of the `objects` of `a` names.
fn sets_of(a: &Value) -> Result<Vec<ObjSet>, Refusal> {
    let mut sets = Vec::new();
    super::super::filter::set_list(field(a, "objects"), &mut sets)?;
    Ok(sets)
}

/// "Destroy" of a union of sets (CR 608.2f).
fn destroy_union(a: &Value) -> Result<Vec<Effect>, Refusal> {
    let destroy = super::destroy(a)?;
    Ok(batch(sets_of(a)?.into_iter().map(destroy).collect()))
}

/// "Tap" or "untap" of a union of sets (CR 608.2f, 701.26a).
fn tap_union(a: &Value) -> Result<Vec<Effect>, Refusal> {
    let tapped = match a.get("tapped") {
        Some(Value::Bool(b)) => *b,
        _ => return Err(shape("tapped")),
    };
    let arm = |s| {
        if tapped {
            Effect::Tap(s)
        } else {
            Effect::Untap(s)
        }
    };
    Ok(batch(sets_of(a)?.into_iter().map(arm).collect()))
}

/// A move of a union of sets to one place (CR 608.2f).
fn move_union(a: &Value) -> Result<Vec<Effect>, Refusal> {
    let dest = destination(field(a, "destination"))?;
    let arms = sets_of(a)?.into_iter().map(|s| Effect::Move(s, dest));
    Ok(batch(arms.collect()))
}

/// One placement of counters (CR 122.1).
fn counters(a: &Value) -> Result<Vec<Effect>, Refusal> {
    let [p] = field(a, "placements").arr().unwrap_or(&[]) else {
        return Err(shape("placements"));
    };
    super::super::counter::placed(p).map(batch)
}

/// One `Operation` whose object set or recipients may be a union, lowered as
/// one simultaneous batch when it expands to multiple arms (CR 608.2f); any
/// other operation goes to [`super::effect`].
pub(super) fn expand(op: &Value) -> Result<Vec<Effect>, Refusal> {
    let a = args(op);
    if kind(op) == Some("CreateContinuousEffect")
        && let Some(r) = super::super::effects::protection_from_colours(a)
    {
        return r;
    }
    if let Some(r) = super::super::counter::missing(op) {
        return r;
    }
    if let Some(r) = super::super::player_rule::turn::apart(op) {
        return r;
    }
    match kind(op) {
        Some("CreateContinuousEffect")
            if a.get("affected")
                .and_then(|x| x.get("Objects"))
                .is_some_and(|o| is_union(o) || super::super::effects::each_named(o).is_some()) =>
        {
            if super::super::untap_next::lasts_to_next_untap(a) {
                return super::super::untap_next::effects_of(a).map(batch);
            }
            super::super::effects::effects_of(a).map(batch)
        }
        Some("Destroy") if is_union(field(a, "objects")) => destroy_union(a),
        Some("SetTapped") if is_union(field(a, "objects")) => tap_union(a),
        Some("Move")
            if is_union(field(a, "objects"))
                && empty(a.get("qualifiers"))
                && super::super::library::effect("Move", a).is_none() =>
        {
            move_union(a)
        }
        // A rider is `super::effect`'s alone (until schema 238 its own
        // operation, `DealDamageWith`): no union arm carries one.
        Some("DealDamage") if null(a.get("rider")) => deal_damage(op, a),
        // Several placements in one instruction (CR 608.2f, 122.1).
        Some("PutCounters") if field(a, "placements").arr().is_some_and(|p| p.len() > 1) => {
            placements(a)
        }
        // CR 608.2d: "put a counter on a creature you control" (`picked_put`).
        Some("PutCounters")
            if field(a, "placements")
                .arr()
                .is_some_and(|p| matches!(p, [p] if !null(p.get("selection")))) =>
        {
            picked_put(a)
        }
        Some("PutCounters") => counters(a),
        Some(k @ ("Draw" | "GainLife" | "LoseLife" | "Mill")) if is_union(field(a, "players")) => {
            let sets = expand_players(field(a, "players"))?;
            let n = number(field(a, "amount"))?;
            let arms = sets
                .into_iter()
                .map(|p| match k {
                    "Draw" => Effect::Draw(p, n.clone()),
                    "GainLife" => Effect::GainLife(p, n.clone()),
                    "LoseLife" => Effect::LoseLife(p, n.clone()),
                    _ => Effect::Mill(p, n.clone()),
                })
                .collect();
            Ok(batch(arms))
        }
        Some("CreateReplacement") => match super::super::replace_made::effects(a) {
            Some(r) => Ok(r),
            None => effect(op).map(|e| vec![e]),
        },
        Some("CreateContinuousEffect") => effect(op).map(super::super::effects::of_chosen_colour),
        _ => effect(op).map(|e| vec![e]),
    }
}
