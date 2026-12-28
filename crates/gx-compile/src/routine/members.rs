//! `gx-compile::routine::members`: a battlefield or graveyard set that names
//! its members one by one, as one simultaneous batch of single objects (CR 608.2c,
//! 608.2f, 101.4).
//!
//! The release lowers "destroy target creature and target land" and "return
//! this creature and target creature to their owners' hands" as the
//! permanents that are one of the named objects (`AllOf([Permanent,
//! AnyOf([SameObject(a), SameObject(b)])])`). That is the union of the named
//! objects, each acted on at once: the arms of a union batch
//! (`routine::flow`), one single-object arm each. A target that is no longer
//! legal is a dead register and its arm does nothing (CR 608.2b), as a
//! permanent no longer on the battlefield is no member of the set. The
//! graveyard form is "return up to one target creature card and up to one
//! target land card from your graveyard to your hand" (`AllOf([Card,
//! AnyOf(..)])` over the graveyards): the cards that are one of the named
//! objects, a target that left the graveyard being no member either.
//!
//! "Destroy any of those that are Walls", "one of those cards with mana value 4 or less": a set
//! that names targets beside another test ([`tested`]) is gathered from the target registers and
//! its members are tested. A scan of the zone would find a target that is no longer legal too
//! (CR 608.2b), so any other scan that finds "it", one of two or more targets, is refused by
//! name ([`only_legal`]).

use gx_ir::effect::{Effect, KeywordAct};
use gx_ir::filter::{Filter, ObjRef, ObjSet, PlayerSet, Zone};
use gx_ir::flow::Cond;

use super::{Text, arm_hole, patch_arm, resolve_obj};
use crate::filter::Refusal;

/// The named members of `s`, when it is a battlefield set of exactly the
/// permanents, or a graveyard set of exactly the cards, that are one of the
/// source or a target.
fn members(s: &ObjSet) -> Option<Vec<ObjRef>> {
    let ObjSet::Zone {
        zone,
        players,
        filter: Filter::AllOf(parts),
    } = s
    else {
        return None;
    };
    let word = match (zone, players) {
        (Zone::Battlefield, None) => Filter::Permanent,
        (Zone::Graveyard, Some(PlayerSet::All)) => Filter::Card,
        _ => return None,
    };
    let mut out = None;
    for f in parts {
        match f {
            w if *w == word => {}
            Filter::AnyOf(arms) if out.is_none() && arms.len() > 1 => {
                let refs = arms.iter().map(|a| match a {
                    Filter::SameObject(o @ (ObjRef::Source | ObjRef::Target(_))) => Some(*o),
                    _ => None,
                });
                let mut named = refs.collect::<Option<Vec<_>>>()?;
                if *zone == Zone::Graveyard && crate::toggle::on("named-graveyard-first-only") {
                    named.truncate(1);
                }
                out = Some(named);
            }
            _ => return None,
        }
    }
    out
}

/// The targets of `s`, when it is a union of two or more single targets: the
/// targets of one "up to N target ..." word (CR 601.2c, 608.2c), each acted
/// on at once; an unchosen or no longer legal one is a dead register whose
/// arm does nothing (CR 608.2b).
fn target_union(s: &ObjSet) -> Option<Vec<ObjRef>> {
    let ObjSet::Union(v) = s else {
        return None;
    };
    let refs = v.iter().map(|a| match a {
        ObjSet::One(o @ ObjRef::Target(_)) => Some(*o),
        _ => None,
    });
    refs.collect::<Option<Vec<_>>>().filter(|r| r.len() > 1)
}

/// The targets `f` says an object is one of.
fn one_of(f: &Filter) -> Option<Vec<ObjRef>> {
    match f {
        Filter::SameObject(o @ ObjRef::Target(_)) => Some(vec![*o]),
        Filter::AnyOf(v) if !v.is_empty() => {
            let each: Option<Vec<_>> = v.iter().map(one_of).collect();
            each.map(|v| v.concat())
        }
        _ => None,
    }
}

/// The targets that make `f` hold for them ("or it"), added to `out`.
fn says_targets(f: &Filter, not: bool, out: &mut Vec<u8>) {
    match f {
        Filter::SameObject(ObjRef::Target(i)) if !not => out.push(*i),
        Filter::AllOf(v) | Filter::AnyOf(v) => v.iter().for_each(|x| says_targets(x, not, out)),
        Filter::Not(x) => says_targets(x, !not, out),
        _ => {}
    }
}

/// How many targets are chosen together with target `i`, itself one: those of its mode in a body
/// of which one mode is chosen (CR 700.2c), else every target of the body.
fn chosen_with(i: u8, t: &Text<'_>) -> usize {
    let [Effect::Modal(x)] = t.effects else {
        return t.targets.len();
    };
    let starts = x.modes.iter().map(|m| usize::from(m.0));
    let at = usize::from(i);
    let next = starts.clone().filter(|&s| s > at).min();
    let first = starts.filter(|&s| s <= at).max();
    next.unwrap_or(t.targets.len()) - first.unwrap_or(0)
}

/// Refuses a scan of a zone for "it" of a target that may be illegal while the body goes on, as
/// another target is legal: the scan compares with what was chosen, legal or not. A body whose
/// only target is illegal does not resolve (CR 608.2b).
pub(super) fn only_legal(f: &Filter, t: &Text<'_>) -> Result<(), Refusal> {
    let mut named = Vec::new();
    says_targets(f, false, &mut named);
    // Scoped wrong compile (CR 608.2b): the scan finds a target that is no longer legal too.
    if named.iter().any(|&i| chosen_with(i, t) > 1)
        && !crate::toggle::on("illegal-target-in-the-set")
    {
        return Err("engine:filter one of the targets".into());
    }
    Ok(())
}

/// The parts of `f` that all have to hold.
fn parts(f: &Filter) -> Vec<&Filter> {
    match f {
        Filter::AllOf(v) => v.iter().flat_map(parts).collect(),
        f => vec![f],
    }
}

/// The targets a zone's filter `f` names and the test they still have to pass; `None` when it
/// names none.
pub(super) fn of_targets(f: &Filter) -> Option<(Vec<ObjRef>, Filter)> {
    let all = parts(f);
    let at = all.iter().position(|x| one_of(x).is_some())?;
    let refs = one_of(all[at])?;
    let rest = all.iter().enumerate().filter(|(i, _)| *i != at);
    Some((
        refs,
        Filter::AllOf(rest.map(|(_, x)| (*x).clone()).collect()),
    ))
}

/// The targets among which the members of `s` are, and the test each has to pass where it is now
/// (CR 608.2b, 608.2c). A set of one player's zone is not one: no test here says whose it is.
pub(super) fn tested(s: &ObjSet) -> Option<(Vec<ObjRef>, Filter)> {
    let ObjSet::Zone {
        zone,
        players: None | Some(PlayerSet::All),
        filter,
    } = s
    else {
        return None;
    };
    let (refs, rest) = of_targets(filter)?;
    Some((refs, Filter::AllOf(vec![Filter::Zone(*zone), rest])))
}

/// The named members of `s` (`members` or `target_union`).
pub(super) fn named(s: &ObjSet) -> Option<Vec<ObjRef>> {
    members(s).or_else(|| target_union(s))
}

/// `e` as a union batch of single-object arms (the sentinel `If` that
/// `routine::flow` opens one batch for), when its set names its members.
pub(super) fn as_batch(e: &Effect) -> Option<Effect> {
    let (s, arm): (&ObjSet, &dyn Fn(ObjSet) -> Effect) = match e {
        Effect::Destroy(s) => (s, &Effect::Destroy),
        Effect::DestroyNoRegen(s) => (s, &Effect::DestroyNoRegen),
        Effect::Tap(s) => (s, &Effect::Tap),
        Effect::Untap(s) => (s, &Effect::Untap),
        Effect::Move(s, d) => (s, &|x| Effect::Move(x, *d)),
        Effect::KeywordAct(a) => match &**a {
            KeywordAct::PhaseOut(s) => (s, &|x| {
                Effect::KeywordAct(Box::new(KeywordAct::PhaseOut(x)))
            }),
            _ => return None,
        },
        Effect::AddCounters { on, counter, count } => {
            let then = target_union(on)?.into_iter().map(|o| Effect::AddCounters {
                on: ObjSet::One(o),
                counter: *counter,
                count: count.clone(),
            });
            return Some(batch(then.collect()));
        }
        Effect::PutOntoBattlefieldWithCounters {
            set,
            controller,
            tapped,
            counter,
            count,
        } => {
            let then = members(set)
                .or_else(|| target_union(set))?
                .into_iter()
                .map(|o| Effect::PutOntoBattlefieldWithCounters {
                    set: ObjSet::One(o),
                    controller: *controller,
                    tapped: *tapped,
                    counter: *counter,
                    count: count.clone(),
                });
            return Some(batch(then.collect()));
        }
        _ => return None,
    };
    let then = named(s)?.into_iter().map(|o| arm(ObjSet::One(o))).collect();
    Some(batch(then))
}

/// The sentinel `If` that `routine::flow` opens one batch for.
fn batch(then: Vec<Effect>) -> Effect {
    Effect::If {
        cond: Cond::OnEvent(Box::new(Cond::All(Vec::new()))),
        then,
        otherwise: Vec::new(),
    }
}

/// Scratch register `i` of the single-object arms ([`Text::arm_regs`]): each
/// arm writes it and reads it back before the next op, so one register serves
/// every arm of the routine.
fn arm_reg(t: &mut Text<'_>, i: usize) -> Result<u8, Refusal> {
    if let Some(&Some(r)) = t.arm_regs.get(i) {
        return Ok(r);
    }
    let r = t.reg()?;
    if let Some(slot) = t.arm_regs.get_mut(i) {
        *slot = Some(r);
    }
    Ok(r)
}

fn has_not_target(f: &Filter, lo: u8) -> bool {
    match f {
        Filter::Not(b) => matches!(&**b, Filter::SameObject(ObjRef::Target(k)) if *k == lo),
        Filter::AllOf(v) => v.iter().any(|x| has_not_target(x, lo)),
        _ => false,
    }
}

fn targets_distinct(targets: &[gx_ir::effect::Target], a: ObjRef, b: ObjRef) -> bool {
    match (a, b) {
        (ObjRef::Target(i), ObjRef::Target(j)) if i != j => {
            let (lo, hi) = (i.min(j), i.max(j));
            targets.get(usize::from(hi)).is_some_and(|t| {
                // CR 601.2c, 115.3: a later place of an "up to N" word never names
                // an earlier place of its word again (the engine's up-to mask).
                // Applies where a set register cannot hold the word (owner-target
                // graveyard words and DamageRecipient `Any` words).
                let no_set = super::dest::filter_owner_target(&t.filter).is_some()
                    || matches!(
                        t.kind,
                        gx_ir::effect::TargetKind::UpTo(gx_ir::effect::TargetBase::Any, _)
                    );
                (no_set && same_word(targets, lo, hi)) || has_not_target(&t.filter, lo)
            })
        }
        _ => false,
    }
}

/// Whether `hi` continues the same "up to N" word as `lo` (`TargetKind::UpTo(_, place)`
/// with a positive continuation place on every step from `lo + 1` through `hi`).
fn same_word(targets: &[gx_ir::effect::Target], lo: u8, hi: u8) -> bool {
    (lo + 1..=hi).all(|k| {
        targets
            .get(usize::from(k))
            .is_some_and(|t| matches!(t.kind, gx_ir::effect::TargetKind::UpTo(_, p) if p > 0))
    })
}

fn needs_target_copy(t: &Text<'_>, oref: ObjRef) -> bool {
    matches!(oref, ObjRef::Target(_))
        && (u16::from(t.next) < gx_prog::op::REGS
            || t.batch_zone_skip
                .iter()
                .any(|&other| other != oref && !targets_distinct(t.targets, oref, other)))
}

/// Emits `op` for one single-object arm. Inside a simultaneous union batch
/// (`alone`), skips if `oref` matches an earlier single-object arm (live
/// equality only, so an illegal earlier target's dead register never skips a
/// remaining legal target, CR 608.2b), and when `moves` is true copies a
/// target register so `exec::moved` does not clobber it for later arms in the
/// same batch.
pub(super) fn one_obj(
    oref: ObjRef,
    alone: bool,
    moves: bool,
    t: &mut Text<'_>,
    op: impl Fn(&str) -> String,
) -> Result<(), Refusal> {
    one_obj_ops(oref, (alone, moves, false), t, |o, lines| lines.push(op(o)))
}

/// Direct single-object emission; `batch_one` loads non-registers and wraps in a batch.
fn one_obj_direct(
    oref: ObjRef,
    batch_one: bool,
    t: &mut Text<'_>,
    emit: impl Fn(&str, &mut Vec<String>),
) -> Result<(), Refusal> {
    let mut o = resolve_obj(oref, t)?;
    if !batch_one {
        return super::if_there(&o, t, |t| {
            emit(&o, &mut t.lines);
            Ok(())
        });
    }
    if !o.starts_with('r') {
        let tmp = t.reg()?;
        t.lines.push(format!("LOAD r{tmp}, {o}"));
        o = format!("r{tmp}");
    }
    super::if_there(&o, t, |t| {
        t.lines.push("BATCH_OPEN".into());
        emit(&o, &mut t.lines);
        t.lines.push("BATCH_CLOSE".into());
        Ok(())
    })
}

/// Multi-op single-object emission; `opts` is `(alone, moves, batch_one)`.
pub(super) fn one_obj_ops(
    oref: ObjRef,
    (alone, moves, batch_one): (bool, bool, bool),
    t: &mut Text<'_>,
    emit: impl Fn(&str, &mut Vec<String>),
) -> Result<(), Refusal> {
    if !alone {
        return one_obj_direct(oref, batch_one, t, emit);
    }
    if t.batch_ones.contains(&oref) {
        return Ok(());
    }
    let o = resolve_obj(oref, t)?;
    let mut skips = Vec::new();
    let mut cmp_reg = None;
    let prevs: Vec<ObjRef> = t
        .batch_ones
        .iter()
        .copied()
        .filter(|&p| !targets_distinct(t.targets, oref, p))
        .collect();
    if !prevs.is_empty() {
        let k = arm_reg(t, 0)?;
        cmp_reg = Some(k);
        for prev in prevs {
            let p = resolve_obj(prev, t)?;
            if prev == ObjRef::AttachedToSource {
                t.lines.push(format!("LOAD r{k}, #0"));
            }
            t.lines.push(format!("EQ r{k}, {o}, {p}"));
            skips.push(arm_hole(&mut t.lines, k));
        }
    }
    let need_copy = (moves && needs_target_copy(t, oref)) || (batch_one && !o.starts_with('r'));
    let operand = if need_copy {
        let tmp = arm_reg(t, 1)?;
        t.lines.push(format!("LOAD r{tmp}, {o}"));
        format!("r{tmp}")
    } else {
        o
    };
    emit(&operand, &mut t.lines);
    let after = t.lines.len();
    patch_arm(&mut t.lines, &skips, cmp_reg, after);
    t.batch_ones.push(oref);
    Ok(())
}
