//! `gx-compile::routine::targets::seam`: the target reads of the seam
//! effects (seams M1T-IR, SK-CHOOSE, M1-IR2, M1P): what each names, though a
//! lane may still refuse it in compile. Moved out of `targets.rs` whole.

use super::{Seen, filter, obj_ref, obj_set, player_ref, player_set, value};
use gx_ir::ability::Followed;
use gx_ir::effect::{ChooseCards, CounterAct, CounterHolder, Effect, Pick, PickRule, RestChooser};
use gx_ir::filter::{ObjRef, ObjSet};
use gx_ir::secret::Secret;
use gx_ir::tokens::EnterState;

/// CR 610.3a: the returning objects and the object whose leaving returns them.
pub(super) fn return_after(objects: &ObjSet, until: ObjRef, seen: &mut Seen) {
    obj_set(objects, seen);
    obj_ref(until, seen);
}

/// Dispatches seam and M1P effects out of `targets::effects`.
pub(super) fn other(e: &Effect, seen: &mut Seen) {
    match e {
        Effect::Fight { a, b } | Effect::Attach { what: a, to: b } => {
            obj_ref(*a, seen);
            obj_ref(*b, seen);
        }
        Effect::AttachToPlayer(o, p) => {
            obj_ref(*o, seen);
            player_ref(*p, seen);
        }
        Effect::MoveCounters {
            from, to, count, ..
        } => {
            obj_ref(*from, seen);
            obj_ref(*to, seen);
            if let Some(n) = count {
                value(n, seen);
            }
        }
        Effect::PickedCounter(x) => {
            match x.on {
                CounterHolder::Object(o) => obj_ref(o, seen),
                CounterHolder::Player(p) => player_ref(p, seen),
            }
            if let CounterAct::Move(to) | CounterAct::Missing(to) = x.act {
                obj_ref(to, seen);
            }
        }
        Effect::SharedCounters(x) => {
            obj_set(&x.on, seen);
            value(&x.total, seen);
            x.always.iter().for_each(|o| obj_ref(*o, seen));
        }
        Effect::PutCountersPerColour { on, .. } => obj_set(on, seen),
        Effect::PickedCounters(x) => {
            obj_set(&x.from, seen);
            x.to.iter().for_each(|to| obj_set(to, seen));
            x.most.iter().for_each(|n| value(n, seen));
        }
        Effect::PutAttacking { from } => filter(from, seen),
        Effect::LosePlayerCounters(players, _) => player_set(players, seen),
        Effect::PutPlayerCounters { players, count, .. } => {
            player_set(players, seen);
            value(count, seen);
        }
        Effect::PutOntoBattlefieldWithCounters {
            set,
            controller,
            count,
            ..
        } => {
            obj_set(set, seen);
            player_ref(*controller, seen);
            value(count, seen);
            if let ObjSet::One(ObjRef::Target(i)) = set
                && *i < 8
            {
                seen.moved_any |= 1 << *i;
                seen.returned |= 1 << *i;
            }
        }
        Effect::PutSelfAttacking { paid } => {
            if *paid < 8 {
                seen.paid_attacked |= 1 << *paid;
            } else {
                seen.paid_other = true;
            }
        }
        _ => delayed_and_attached(e, seen),
    }
}

/// The rest of `other`'s arms: delayed and skipped effects, prevention, token
/// copies and attachments; what is not here is a planned effect.
fn delayed_and_attached(e: &Effect, seen: &mut Seen) {
    match e {
        Effect::DieExileThisTurn(s)
        | Effect::ExileIfLeaves(s)
        | Effect::ReturnAtNextEndStep { set: s, .. }
        | Effect::SkipNextUntap(s)
        | Effect::SkipYourNextUntap(s)
        | Effect::SkipNextUntapLive(s)
        | Effect::BecomeRenowned(s)
        | Effect::MayPlayThisTurn(s, _) => obj_set(s, seen),
        Effect::ExiledGains(s, _) => acted(s, seen),
        Effect::SkipSeatsNextUntap(p, s) | Effect::SkipSeatsNextUntapSnapshot(p, s) => {
            player_ref(*p, seen);
            obj_set(s, seen);
        }
        Effect::PlayGrant(x) => {
            match &x.cards {
                ObjSet::One(ObjRef::Paid(k)) if *k < 8 => held_paid(*k, true, seen),
                s => obj_set(s, seen),
            }
            player_ref(x.play.player, seen);
        }
        Effect::PreventToObject(x) => obj_set(&x.set, seen),
        Effect::PreventToPlayers {
            players, sources, ..
        } => {
            player_set(players, seen);
            filter(sources, seen);
        }
        Effect::DieExileMatching { objects } | Effect::OwnersGainControl(objects) => {
            filter(objects, seen)
        }
        Effect::GainControlThen(p, o, v) => {
            player_ref(*p, seen);
            obj_ref(*o, seen);
            super::effects(v, seen);
        }
        Effect::CreateTokenCopies(k) => {
            match k.of {
                ObjRef::Paid(p) if p < 8 => held_paid(p, true, seen),
                o => super::leaf::copied(o, seen),
            }
            player_ref(k.who, seen);
            value(&k.count, seen);
        }
        Effect::CreateTokenCopiesEach(k) => {
            obj_set(&k.of, seen);
            player_ref(k.who, seen);
        }
        Effect::TokensEnter(x) => {
            super::effects(std::slice::from_ref(&x.make), seen);
            match x.state {
                EnterState::Attacking(at) => at.iter().for_each(|p| player_ref(*p, seen)),
                EnterState::AttackingOrWalker(p) | EnterState::AttachedToPlayer(p) => {
                    player_ref(p, seen);
                }
                EnterState::Blocking(o) | EnterState::AttachedTo(o) => obj_ref(o, seen),
            }
        }
        Effect::PutAttached {
            set,
            controller,
            host,
        } => {
            obj_set(set, seen);
            player_ref(*controller, seen);
            super::attach_host(host, seen);
            if let ObjSet::One(ObjRef::Target(i)) = set
                && *i < 8
            {
                seen.moved_any |= 1 << *i;
                seen.returned |= 1 << *i;
            }
        }
        _ => planned(e, seen),
    }
}

/// The object or set a copy goes to (CR 707.10d, 707.10e).
fn copy_to(to: &gx_ir::effect::CopyTo, seen: &mut Seen) {
    match to {
        gx_ir::effect::CopyTo::One(o) => obj_ref(*o, seen),
        gx_ir::effect::CopyTo::Each(set) => obj_set(set, seen),
    }
}

/// The chooser and the set of each pick.
fn picks(picks: &[ChooseCards], seen: &mut Seen) {
    for x in picks {
        player_ref(x.player, seen);
        obj_set(&x.set, seen);
    }
}

/// The chooser, the set and the number of a pick into a set (CR 608.2c).
fn pick(x: &Pick, seen: &mut Seen) {
    player_ref(x.by, seen);
    obj_set(&x.from, seen);
    x.also.iter().chain(&x.whole).for_each(|s| obj_set(s, seen));
    if let Some(n) = &x.n {
        value(n, seen);
    }
    if let Some(PickRule::TotalAtMost(_, n)) = &x.rule {
        value(n, seen);
    }
}

/// The players a [`Secret`] names: who chooses, for whom, and who may be chosen.
fn secret(s: &Secret, seen: &mut Seen) {
    if let Secret::Word { of, .. } = s {
        player_ref(*of, seen);
    }
    if let Secret::Player(_, among) = s {
        player_set(among, seen);
    }
    if let Some(p) = s.by() {
        player_ref(p, seen);
    }
}

/// The planned effects (seams M1T-IR, SK-CHOOSE, M1-IR2), fights and
/// sacrifices: the players, sets and objects they read, and a delayed
/// trigger's followed target.
fn planned(e: &Effect, seen: &mut Seen) {
    match e {
        Effect::SacrificeAny { players, set } => {
            player_set(players, seen);
            obj_set(set, seen);
        }
        Effect::PutFromHand { filter: f, .. } => filter(f, seen),
        Effect::ChooseMove { player, set, .. } | Effect::ChoosePermanent(player, set) => {
            player_ref(*player, seen);
            obj_set(set, seen);
        }
        // CR 608.2d: the chooser and the set the pick is made from; the
        // attachment is read by name.
        Effect::AttachToChosen { what, player, set } => {
            obj_ref(*what, seen);
            player_ref(*player, seen);
            obj_set(set, seen);
        }
        Effect::ChooseAct(x) => {
            player_ref(x.player, seen);
            obj_set(&x.set, seen);
        }
        Effect::ChooseKinds(x) => [&x.pick, &x.rest]
            .into_iter()
            .for_each(|s| obj_set(s, seen)),
        Effect::ChooseEach(x) => obj_set(&x.set, seen),
        Effect::Pick(x) => pick(x, seen),
        // CR 700.3: who chooses a pile; the piles are the pick's.
        Effect::ChoosePile(x) => player_ref(x.by, seen),
        // CR 608.2h: mana that stays or is restricted is made by the production inside.
        Effect::Kept(_, e)
        | Effect::AddManaPersists(e, _)
        | Effect::AddManaOnly(e, _)
        | Effect::AddManaMarked(e, _) => super::effect(e, seen),
        Effect::ChooseRest(x) => {
            if let RestChooser::Controls(p) = x.chooser {
                player_ref(p, seen);
            }
            obj_set(&x.pick, seen);
            obj_set(&x.rest, seen);
            super::value(&x.n, seen);
        }
        // CR 603.7c: the target a delayed trigger's event follows or the set it
        // holds; its body is its own routine's (`routine::delayed_trigger`).
        Effect::DelayedTrigger(d) => delayed_trigger(d, seen),
        Effect::ChangeTargets(o) | Effect::MustChangeTarget(o) => obj_ref(*o, seen),
        // CR 611.2a: a rule of the controller names no object.
        Effect::TurnRule(_) | Effect::TurnRuleUntilYourNextTurn(_) => {}
        // CR 115.1, 611.2a: the player who has the ability.
        Effect::SeatAbility(x) => player_ref(x.seat, seen),
        // CR 615.1: the sources whose damage the shield prevents.
        Effect::CreateShield(x) => filter(&x.sources, seen),
        // CR 610.3a (M1S-11, seam M1-IR2).
        Effect::ReturnAfter { objects, until } => return_after(objects, *until, seen),
        Effect::BecomeMonarch(p)
        | Effect::TakeInitiative(p)
        | Effect::Venture(p)
        | Effect::Populate(p)
        | Effect::KeepPlayer(p)
        | Effect::LookAtHand(p)
        | Effect::ChooseCardName(p, _)
        | Effect::LookAtRandomInHand { player: p, .. } => player_ref(*p, seen),
        Effect::LookAtTop { by, whose, .. } => players(&[*by, *whose], seen),
        Effect::LookAtObjects(s) => obj_set(s, seen),
        Effect::Secret(s) => secret(s, seen),
        Effect::CopySpell(x) => {
            obj_ref(x.spell, seen);
            player_ref(x.controller, seen);
            value(&x.times, seen);
        }
        Effect::CopySpellTo(x) => {
            obj_ref(x.spell, seen);
            player_ref(x.controller, seen);
            copy_to(&x.to, seen);
        }
        Effect::FightEach { fighters, others } => {
            [fighters, others].iter().for_each(|s| obj_set(s, seen))
        }
        Effect::Sacrifice { players, set, .. } | Effect::SacrificeN { players, set, .. } => {
            player_set(players, seen);
            // CR 608.2h: "its controller sacrifices it" is a move of the target like any other.
            super::note_moved(set, seen);
            obj_set(set, seen);
        }
        // SB-CHOOSE-CARDS: the chooser and the cards chosen among.
        Effect::ChooseCards(x) => picks(core::slice::from_ref(&**x), seen),
        Effect::ChooseCardsTogether(x) => picks(x, seen),
        Effect::AddManaFor(who, made) => {
            super::player_ref(*who, seen);
            super::effect(made, seen);
        }
        // CR 118.9: the linked card is not a target of this instruction; CR
        // 603.12: a reflexive trigger's body is its own routine's; CR
        // 701.34a, 104.3e, 700.2b: these read no target.
        _ => {}
    }
}

/// CR 603.7c, 608.2h: the target, held set, kept player and kept number of a delayed trigger.
fn delayed_trigger(d: &gx_ir::ability::DelayedTrigger, seen: &mut Seen) {
    match d.subject {
        Some(Followed::Target(i) | Followed::Damaged(i)) => obj_ref(ObjRef::Target(i), seen),
        Some(Followed::Affected(k)) => obj_set(&ObjSet::Affected(k), seen),
        Some(Followed::Created(k)) => obj_set(&ObjSet::Created(k), seen),
        None => {}
    }
    match &d.hold {
        Some(ObjSet::One(ObjRef::Paid(k))) if *k < 8 => held_paid(*k, false, seen),
        Some(s) => obj_set(s, seen),
        None => {}
    }
    if let Some(p) = d.player {
        player_ref(p, seen);
    }
    // Wrong compile (scenario mutant): the number is read of the object after its move.
    if let Some(n) = &d.number
        && !crate::toggle::on("kept-number-read-after-the-move")
    {
        super::value(n, seen);
    }
}

/// The objects an instruction acts on, the card a cost exiled among them (CR 118.3, 400.7j).
pub(super) fn acted(s: &ObjSet, seen: &mut Seen) {
    match s {
        ObjSet::One(ObjRef::Paid(p @ 0..8)) => held_paid(*p, true, seen),
        s => obj_set(s, seen),
    }
}

/// Notes the object cost part `k < 8` paid as held by a delayed trigger, or by a token copy
/// or by an instruction on the card itself, when `copy` (CR 603.7c, 400.7j, 707.2): a reference of the body like any other.
pub(super) fn held_paid(k: u8, copy: bool, seen: &mut Seen) {
    seen.refs
        .push((ObjRef::Paid(k), crate::routine::asof::Read::Act));
    match copy {
        true => seen.paid_held.1 |= 1 << k,
        false => seen.paid_held.0 |= 1 << k,
    }
}

fn players(ps: &[gx_ir::filter::PlayerRef], seen: &mut Seen) {
    for &p in ps {
        player_ref(p, seen);
    }
}
