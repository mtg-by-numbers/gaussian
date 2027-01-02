//! `gx-compile::routine::flow::may::required`: targets that an optional body cannot act without
//! (CR 608.2b, 608.2d). When an ability has two or more targets, it still resolves if at least one
//! target is legal, leaving any illegal target's register dead.
//!
//! One recursive rule governs every form:
//! - A body needs target `i` when every step that does not hang on an earlier step needs `i`.
//! - A choice needs target `i` when every arm, read with this same rule over all its steps,
//!   needs `i`.
//! - When a form is unknown, it is treated as needing no target: asking once too often is the
//!   smaller fault, whereas suppressing a real choice is worse.
//!
//! Design: [02-ir-program-filters.md](../../../../../../docs/hld/02-ir-program-filters.md) "Routine compile".

use gx_ir::arith::Expr;
use gx_ir::discard::Discard;
use gx_ir::effect::{CounterHolder, Effect, KeywordAct, LifeFor, Recipient};
use gx_ir::filter::{ObjRef, ObjSet, PlayerRef, PlayerSet};
use gx_ir::flow::Cond;
use gx_ir::library::{Chosen, Library};
use gx_ir::value::{Cmp, Value};

use super::up_to;
use crate::routine::Text;

/// The targets, by index, that `steps` cannot be done without (CR 608.2b, 608.2d). None for an
/// ability with one target, which does not resolve without it, and none of the "up to" targets,
/// which `live_guard` checks.
pub(in crate::routine::flow) fn of_steps(steps: &[Effect], t: &Text<'_>) -> Vec<u8> {
    if t.targets.len() < 2 || crate::toggle::on("may-without-target-asks") {
        return Vec::new();
    }
    let mask = of_body(steps);
    (0..8u8)
        .filter(|&i| (mask >> i) & 1 != 0 && !up_to(i, t))
        .collect()
}

/// Emits a register that is 1 when every target in `targets` is still legal (its register is live),
/// and dead otherwise (CR 608.2b). `first`, when present, is multiplied in.
pub(in crate::routine::flow) fn emit_live(
    targets: &[u8],
    first: Option<String>,
    t: &mut Text<'_>,
) -> Result<Option<String>, crate::filter::Refusal> {
    let Some((&one, others)) = targets.split_first() else {
        return Ok(first);
    };
    let d = t.reg()?;
    t.lines.push(format!("EQ r{d}, r{one}, r{one}"));
    for i in others {
        t.lines.push(format!("MIN r{d}, r{d}, r{i}"));
        t.lines.push(format!("EQ r{d}, r{d}, r{d}"));
    }
    if let Some(can) = first {
        t.lines.push(format!("MUL r{d}, r{d}, {can}"));
    }
    Ok(Some(format!("r{d}")))
}

/// Bitmask of targets `0..8` needed by every step of `steps` that does not hang on an earlier one.
fn of_body(steps: &[Effect]) -> u8 {
    let mut acc: Option<u8> = None;
    for step in steps {
        if hangs_on_earlier(step) {
            continue;
        }
        let m = of_effect(step);
        acc = Some(match acc {
            None => m,
            Some(prev) => prev & m,
        });
        if acc == Some(0) {
            return 0;
        }
    }
    acc.unwrap_or(0)
}

/// Bitmask of targets `0..8` needed by every arm of a choice, each read over all its steps.
fn of_arms(lists: &[Vec<Effect>]) -> u8 {
    let Some((first, rest)) = lists.split_first() else {
        return 0;
    };
    let mut acc = of_body(first);
    for arm in rest {
        if acc == 0 {
            return 0;
        }
        acc &= of_body(arm);
    }
    acc
}

/// Whether `e` happens only if an earlier step in the same body was performed (CR 603.12, 608.2c):
/// a reflexive trigger, an "if you do" guard without an else arm, or an instruction whose objects
/// or amount come solely from an earlier move/performance in the body.
pub(super) fn hangs_on_earlier(e: &Effect) -> bool {
    match e {
        Effect::Reflexive { .. } => true,
        Effect::Kept(_, inner) | Effect::Unpreventable(inner) => hangs_on_earlier(inner),
        Effect::If {
            cond, otherwise, ..
        } => otherwise.is_empty() && cond_hangs(cond),
        Effect::Damage { amount, .. }
        | Effect::DamageFrom { amount, .. }
        | Effect::DamageExcess { amount, .. }
        | Effect::Draw(_, amount)
        | Effect::GainLife(_, amount)
        | Effect::LoseLife(_, amount)
        | Effect::Mill(_, amount)
        | Effect::AddCounters { count: amount, .. } => value_hangs(amount),
        Effect::ReturnAfter { objects, .. }
        | Effect::Move(objects, _)
        | Effect::Destroy(objects)
        | Effect::DestroyNoRegen(objects)
        | Effect::Tap(objects)
        | Effect::Untap(objects) => is_moved_set(objects),
        _ => false,
    }
}

fn is_moved_set(s: &ObjSet) -> bool {
    matches!(
        s,
        ObjSet::Moved(_) | ObjSet::MovedWhere(..) | ObjSet::MovedBefore(..) | ObjSet::Affected(_)
    )
}

fn value_hangs(v: &Value) -> bool {
    match v {
        Value::Count(s) => is_moved_set(s),
        Value::Expr(x) => match &**x {
            Expr::Performed(_) => true,
            Expr::Sum(_, s) | Expr::Most(_, s) => is_moved_set(s),
            _ => false,
        },
        _ => false,
    }
}

fn cond_hangs(c: &Cond) -> bool {
    match c {
        Cond::Paid(_) | Cond::LibrarySearched | Cond::Kept(_) => true,
        Cond::Compare(lhs, cmp, rhs) => {
            (value_hangs(lhs) && positive_cmp(*cmp, rhs))
                || (value_hangs(rhs) && positive_cmp(flip_cmp(*cmp), lhs))
        }
        Cond::All(cs) => cs.iter().any(cond_hangs),
        Cond::Any(cs) => !cs.is_empty() && cs.iter().all(cond_hangs),
        _ => false,
    }
}

fn positive_cmp(cmp: Cmp, rhs: &Value) -> bool {
    let Value::Fixed(n) = *rhs else {
        return false;
    };
    match cmp {
        Cmp::Ge | Cmp::Eq => n >= 1,
        Cmp::Gt => n >= 0,
        Cmp::Ne => n == 0,
        Cmp::Lt | Cmp::Le => false,
    }
}

fn flip_cmp(cmp: Cmp) -> Cmp {
    match cmp {
        Cmp::Lt => Cmp::Gt,
        Cmp::Le => Cmp::Ge,
        Cmp::Gt => Cmp::Lt,
        Cmp::Ge => Cmp::Le,
        Cmp::Eq => Cmp::Eq,
        Cmp::Ne => Cmp::Ne,
    }
}

#[inline]
fn bit(i: u8) -> u8 {
    if i < 8 { 1 << i } else { 0 }
}

fn obj(o: &ObjRef) -> u8 {
    match o {
        ObjRef::Target(i) => bit(*i),
        _ => 0,
    }
}

/// Target whose property is the whole amount of an instruction: when that target is illegal its
/// register is dead, so the amount is 0 and the instruction does nothing (CR 608.2b).
fn value_target(v: &Value) -> u8 {
    match v {
        Value::Expr(x) => match &**x {
            Expr::Of(_, o) | Expr::CountersOn(_, o) => obj(o),
            _ => 0,
        },
        _ => 0,
    }
}

fn player(p: &PlayerRef) -> u8 {
    match p {
        PlayerRef::Target(i) => bit(*i),
        _ => 0,
    }
}

fn set(s: &ObjSet) -> u8 {
    match s {
        ObjSet::One(o) => obj(o),
        _ => 0,
    }
}

fn pset(ps: &PlayerSet) -> u8 {
    match ps {
        PlayerSet::One(p) => player(p),
        _ => 0,
    }
}

fn recip(r: &Recipient) -> u8 {
    match r {
        Recipient::Target(i) => bit(*i),
        Recipient::Objects(s) | Recipient::Live(s) => set(s),
        Recipient::Players(ps) => pset(ps),
        Recipient::AttackedBy(o) => obj(o),
        Recipient::PlayerOrPlaneswalker(p) => player(p),
    }
}

fn of_keyword(k: &KeywordAct) -> u8 {
    match k {
        KeywordAct::Connive(o, _) | KeywordAct::Airbend(o) => obj(o),
        KeywordAct::ExtraTurn(p) | KeywordAct::RingTempts(p) => player(p),
        KeywordAct::PhaseOut(s)
        | KeywordAct::PhaseOutUntilLeaves { objects: s, .. }
        | KeywordAct::AirbendEach(s)
        | KeywordAct::TurnFaceUp(s)
        | KeywordAct::Suspect(s) => set(s),
        _ => 0,
    }
}

/// Bitmask of targets `0..8` that `e` acts on directly and cannot do anything without.
fn of_effect(e: &Effect) -> u8 {
    match e {
        Effect::Kept(_, inner)
        | Effect::Unpreventable(inner)
        | Effect::AddManaPersists(inner, _)
        | Effect::AddManaOnly(inner, _)
        | Effect::AddManaMarked(inner, _) => of_effect(inner),
        Effect::AddManaFor(p, inner) => player(p) | of_effect(inner),
        Effect::ChooseOne(arms) | Effect::MayElse(arms) | Effect::MayByElse(_, arms) => {
            of_arms(&arms[..])
        }
        Effect::ChooseAmong(arms) | Effect::ChooseAmongBy(_, arms) | Effect::ChooseSubset(arms) => {
            of_arms(arms)
        }
        Effect::May(steps) | Effect::MayBy(_, steps) | Effect::MayOnceEachTurn(steps) => {
            of_body(steps)
        }
        Effect::GainControlThen(to, on, _) => player(to) | obj(on),
        Effect::ExchangeControl(a, b)
        | Effect::Attach { what: a, to: b }
        | Effect::Fight { a, b }
        | Effect::MoveCounters { from: a, to: b, .. } => obj(a) | obj(b),
        Effect::DamageExcess {
            source: a,
            to: b,
            amount,
        } => obj(a) | obj(b) | value_target(amount),
        Effect::AttachToPlayer(what, to)
        | Effect::AttachToChosen {
            what, player: to, ..
        } => obj(what) | player(to),
        Effect::Damage { to, amount } => recip(to) | value_target(amount),
        Effect::PreventNext { to, .. } => recip(to),
        Effect::DamageFrom { source, to, amount } => obj(source) | recip(to) | value_target(amount),
        Effect::Continuous(x) => recip(&x.on),
        Effect::CopySpell(x) => obj(&x.spell) | player(&x.controller),
        Effect::CreateTokenCopies(x) => obj(&x.of) | player(&x.who),
        Effect::PreventToObject(x) => set(&x.set),
        Effect::KeywordAct(k) => of_keyword(k),
        Effect::Library(l) => match &**l {
            Library::Put {
                from: Chosen::Set(s),
                ..
            } => set(s),
            _ => 0,
        },
        Effect::Discard(d) => match &**d {
            Discard::Cards { players, .. } => pset(players),
            Discard::Picked { player: p, .. } => player(p),
            _ => 0,
        },
        _ => of_object(e),
    }
}

/// Bitmask of targets required by direct object-set or single-object effects.
fn of_object(e: &Effect) -> u8 {
    match e {
        Effect::Destroy(s)
        | Effect::DestroyNoRegen(s)
        | Effect::Tap(s)
        | Effect::Untap(s)
        | Effect::Move(s, _)
        | Effect::Counter(s, _)
        | Effect::CounterWhen { on: s, .. }
        | Effect::Regenerate(s)
        | Effect::RemoveDamage(s)
        | Effect::CantBeRegenerated(s)
        | Effect::Transform(s)
        | Effect::Convert(s)
        | Effect::Flip(s)
        | Effect::UnlockDoor(s)
        | Effect::LockOrUnlockDoor(s)
        | Effect::Prepare(s)
        | Effect::Unprepare(s)
        | Effect::DieExileThisTurn(s)
        | Effect::ReturnAtNextEndStep { set: s, .. }
        | Effect::PutWithCounter { set: s, .. }
        | Effect::SkipNextUntap(s)
        | Effect::SkipYourNextUntap(s)
        | Effect::SkipNextUntapLive(s)
        | Effect::RemoveCounters(s, ..)
        | Effect::AddCountersEach { on: s, .. }
        | Effect::CountersWhole(s, ..)
        | Effect::Reveal(s)
        | Effect::BecomeRenowned(s)
        | Effect::ExileIfLeaves(s)
        | Effect::MayPlayThisTurn(s, _)
        | Effect::ExiledGains(s, _) => set(s),
        Effect::AddCounters { on: s, count, .. } => set(s) | value_target(count),
        // CR 301.5c: an Equipment put onto the battlefield with an illegal host enters unattached,
        // so `PutAttached` does not require its host target.
        Effect::SkipSeatsNextUntap(p, s)
        | Effect::SkipSeatsNextUntapSnapshot(p, s)
        | Effect::PutOntoBattlefieldWithCounters {
            set: s,
            controller: p,
            ..
        }
        | Effect::PutAttached {
            set: s,
            controller: p,
            ..
        } => player(p) | set(s),
        Effect::PutSticker(ps) => player(&ps.who) | set(&ps.on),
        Effect::RemoveFromCombat(o)
        | Effect::BecomeBlocked(o)
        | Effect::ReselectAttack(o, _)
        | Effect::Explore(o)
        | Effect::ChangeTargets(o)
        | Effect::MustChangeTarget(o)
        | Effect::SpellEntersWith(o, ..) => obj(o),
        _ => of_player(e),
    }
}

/// Bitmask of targets required by direct player-set or single-player effects.
fn of_player(e: &Effect) -> u8 {
    match e {
        Effect::Draw(ps, v)
        | Effect::GainLife(ps, v)
        | Effect::LoseLife(ps, v)
        | Effect::Mill(ps, v) => pset(ps) | value_target(v),
        Effect::SetLife(ps, _)
        | Effect::LoseGame(ps)
        | Effect::WinGame(ps)
        | Effect::PutPlayerCounters { players: ps, .. }
        | Effect::LosePlayerCounters(ps, _)
        | Effect::PreventToPlayers { players: ps, .. }
        | Effect::EmblemFor(ps, _) => pset(ps),
        Effect::Sacrifice {
            players, set: s, ..
        }
        | Effect::SacrificeN {
            players, set: s, ..
        }
        | Effect::SacrificeAny { players, set: s } => pset(players) | set(s),
        Effect::DrawUpTo { player: p, .. }
        | Effect::BecomeMonarch(p)
        | Effect::Proliferate(p)
        | Effect::Venture(p)
        | Effect::Populate(p)
        | Effect::TakeInitiative(p)
        | Effect::LookAtHand(p)
        | Effect::LookAtRandomInHand { player: p, .. }
        | Effect::ChooseMove { player: p, .. } => player(p),
        Effect::LookAtTop { by, whose, .. } => player(by) | player(whose),
        Effect::LookAtObjects(s) => set(s),
        Effect::ExchangeLife(p, other) => {
            let b = match other {
                LifeFor::Life(q) => player(q),
                LifeFor::Power(o) | LifeFor::Toughness(o) => obj(o),
            };
            player(p) | b
        }
        Effect::PickedCounter(pc) => match &pc.on {
            CounterHolder::Object(o) => obj(o),
            CounterHolder::Player(p) => player(p),
        },
        _ => 0,
    }
}
