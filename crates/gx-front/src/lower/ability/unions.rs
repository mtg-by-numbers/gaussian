//! `ObjectSet::Union` and `Recipients::Union` in an operation's objects or
//! recipients: all arms of one union wrapped in one simultaneous batch
//! (CR 608.2f), for [`super::effects_of`].

use super::*;
use gx_ir::flow::Cond;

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

fn recipients_objects_list(r: &Value, out: &mut Vec<ObjSet>) -> Result<(), Refusal> {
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
/// entries name gets both.
fn placements(a: &Value) -> Result<Vec<Effect>, Refusal> {
    let entry = |p: &Value| {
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

/// One counter put on a permanent the ability's controller picks as it
/// resolves: no target (CR 608.2d), one pick of one battlefield set, then the
/// counters on it. `Picked(u8::MAX)` is the pick just made, which the compiler
/// forgets after the counters, so later picks keep their numbers. Another
/// player choosing, "up to one" and targets keep the refusal.
fn picked_put(a: &Value) -> Result<Vec<Effect>, Refusal> {
    use gx_ir::filter::{PlayerRef, Zone};
    let [p] = field(a, "placements").arr().unwrap_or(&[]) else {
        return Err(shape("placements"));
    };
    let refused = || shape("counter selection");
    let sel = field(p, "selection");
    let count = field(sel, "count");
    let n = count.get("AsManyAsCan").or_else(|| count.get("Exactly"));
    let one = n.is_some_and(|n| kind(n) == Some("Constant") && args(n).int() == Some(1));
    let rec = field(p, "recipients");
    if !one
        || kind(field(sel, "player")) != Some("AbilityController")
        || kind(rec) != Some("Objects")
    {
        return Err(refused());
    }
    let set = super::super::filter::set(args(rec))?;
    if !matches!(
        set,
        ObjSet::Zone {
            zone: Zone::Battlefield,
            players: None,
            ..
        }
    ) {
        return Err(refused());
    }
    Ok(vec![
        Effect::ChoosePermanent(PlayerRef::You, set),
        Effect::AddCounters {
            on: ObjSet::One(ObjRef::Picked(u8::MAX)),
            counter: super::super::counter::object_kind(field(p, "kind"))?,
            count: number(field(p, "amount"))?,
        },
    ])
}

/// Whether `v` is an object/player union to batch (excluding a 5+-target word
/// gathered as one set by `gx-compile::routine::word`, CR 601.2c, 608.2b).
fn is_union(v: &Value) -> bool {
    (kind(v) == Some("Union") && !super::super::lanes::m1_t4::big_word(v))
        || super::super::filter::is_zone_player_union(v)
}

/// One `Operation` whose object set or recipients may be a union, lowered as
/// one simultaneous batch when it expands to multiple arms (CR 608.2f); any
/// other operation goes to [`super::effect`].
pub(super) fn expand(op: &Value) -> Result<Vec<Effect>, Refusal> {
    let a = args(op);
    match kind(op) {
        Some("CreateContinuousEffect")
            if a.get("affected")
                .and_then(|x| x.get("Objects"))
                .is_some_and(is_union) =>
        {
            if super::super::untap_next::lasts_to_next_untap(a) {
                return super::super::untap_next::effects_of(a).map(batch);
            }
            super::super::effects::effects_of(a).map(batch)
        }
        Some("Destroy") if is_union(field(a, "objects")) => {
            let destroy = super::destroy(a)?;
            let mut sets = Vec::new();
            super::super::filter::set_list(field(a, "objects"), &mut sets)?;
            Ok(batch(sets.into_iter().map(destroy).collect()))
        }
        Some("SetTapped") if is_union(field(a, "objects")) => {
            let tapped = match a.get("tapped") {
                Some(Value::Bool(b)) => *b,
                _ => return Err(shape("tapped")),
            };
            let mut sets = Vec::new();
            super::super::filter::set_list(field(a, "objects"), &mut sets)?;
            Ok(batch(
                sets.into_iter()
                    .map(|s| {
                        if tapped {
                            Effect::Tap(s)
                        } else {
                            Effect::Untap(s)
                        }
                    })
                    .collect(),
            ))
        }
        Some("Move")
            if is_union(field(a, "objects"))
                && empty(a.get("qualifiers"))
                && super::super::library::effect("Move", a).is_none() =>
        {
            let dest = destination(field(a, "destination"))?;
            let mut sets = Vec::new();
            super::super::filter::set_list(field(a, "objects"), &mut sets)?;
            Ok(batch(
                sets.into_iter().map(|s| Effect::Move(s, dest)).collect(),
            ))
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
        Some("PutCounters") => {
            // A named counter this engine has an id for (CR 122.1, 122.1d) is
            // the M1 counter lane's; `None` keeps the `±1/±1` arm below.
            if let Some(r) = super::super::lanes::effect("PutCounters", a) {
                return r.map(|e| vec![e]);
            }
            let [p] = field(a, "placements").arr().unwrap_or(&[]) else {
                return Err(shape("placements"));
            };
            let counter = counter(field(p, "kind"))?;
            let count = number(field(p, "amount"))?;
            let mut ons = Vec::new();
            recipients_objects_list(field(p, "recipients"), &mut ons)?;
            Ok(batch(
                ons.into_iter()
                    .map(|on| Effect::AddCounters {
                        on,
                        counter,
                        count: count.clone(),
                    })
                    .collect(),
            ))
        }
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
        Some("CreateReplacement") => match super::super::lanes::m1p_created::multi(a)
            .or_else(|| super::super::lanes::prevent_next::multi(a))
            .or_else(|| super::super::lanes::m1_t8::either_colour(a))
        {
            Some(r) => r,
            None => effect(op).map(|e| vec![e]),
        },
        _ => effect(op).map(|e| vec![e]),
    }
}
