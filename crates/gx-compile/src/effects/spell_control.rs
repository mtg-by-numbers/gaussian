//! `gx-compile::effects::spell_control`: a card that gives control of a spell is refused by name.
//!
//! "If you cast it" is read as "it was cast": the engine keeps no record of who cast a spell
//! (#2733), so [`gx_ir::flow::Cond::SourceCast`] is right only while a spell stays with its caster
//! (CR 109.5, 601.2a, 603.4). An effect that gives a spell to a player makes the permanent it becomes
//! enter under one who did not cast it (CR 608.3a, 613.1b).
//!
//! | The spell is | Read by |
//! |---|---|
//! | a target on the stack, or what it became | [`targets`], for every body with an effect table |
//! | one of the objects of the stack | [`targets`] |
//! | the spell a cast trigger is about, or the one that targets something | [`of_event`], for every trigger row |
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use crate::filter::Refusal;
use gx_ir::ability::TriggerEvent;
use gx_ir::change::Change;
use gx_ir::effect::{Body, Effect, Recipient, Target, TargetBase, TargetKind};
use gx_ir::filter::{Filter, ObjRef, ObjSet, Zone};

/// Refuses a body that gives control of one of its targets on the stack, or of a set of objects there.
pub(super) fn targets(b: &Body) -> Result<(), Refusal> {
    let on_stack = |i: u8| b.targets.get(usize::from(i)).is_some_and(may_be_a_spell);
    let spell = |o| matches!(o, ObjRef::Target(i) | ObjRef::TargetBecame(i) if on_stack(i));
    let run = b.targets.iter().any(may_be_a_spell);
    refuse(b, |s| set_has(s, &spell, run, false), spell)
}

/// Refuses a trigger on a spell being cast, or on something becoming a target of one, whose body gives control of
/// that spell.
pub(crate) fn of_event(ev: &TriggerEvent, b: &Body) -> Result<(), Refusal> {
    use TriggerEvent as T;
    if matches!(ev, T::BecomesTarget { .. } | T::PlayerBecomesTarget { .. }) {
        let subject = matches!(ev, T::PlayerBecomesTarget { .. });
        let spell = |o| o == ObjRef::EventOther || subject && o == ObjRef::EventSubject;
        return refuse(b, |s| set_has(s, &spell, false, false), spell);
    }
    let (T::Cast { spells, .. }
    | T::CastGiven { spells, .. }
    | T::CastTargeting { spells, .. }
    | T::CastTargetingOnly { spells, .. }) = ev
    else {
        return Ok(());
    };
    let own = *spells == Filter::SameObject(ObjRef::Source);
    // The group of a spell cast with a target is what it targets (CR 601.2c), else the spell.
    let group = matches!(ev, T::Cast { .. } | T::CastGiven { .. });
    let spell = |o| o == ObjRef::EventSubject || own && o == ObjRef::Source;
    refuse(b, |s| set_has(s, &spell, false, group), spell)
}

/// Refuses `b` when it gives control of an object that `spell` names, or of a set that `spells` names.
fn refuse(
    b: &Body,
    spells: impl Fn(&ObjSet) -> bool,
    spell: impl Fn(ObjRef) -> bool,
) -> Result<(), Refusal> {
    let taken = crate::walk::all(&b.effects).into_iter().any(|e| match e {
        Effect::Continuous(x) if x.changes.iter().any(|c| matches!(c, Change::Control)) => {
            match &x.on {
                Recipient::Target(i) => spell(ObjRef::Target(*i)),
                Recipient::Objects(s) | Recipient::Live(s) => spells(s),
                Recipient::Players(_)
                | Recipient::AttackedBy(_)
                | Recipient::PlayerOrPlaneswalker(_) => false,
            }
        }
        Effect::GainControlThen(_, o, _) => spell(*o),
        Effect::ExchangeControl(x, y) => spell(*x) || spell(*y),
        _ => false,
    });
    if taken {
        return Err("engine:cast by another player".into());
    }
    Ok(())
}

/// Whether a set names a spell: the one object, the objects of the stack, the body's run of targets when `run`,
/// or the event's group when `group`.
fn set_has(s: &ObjSet, spell: &impl Fn(ObjRef) -> bool, run: bool, group: bool) -> bool {
    match s {
        ObjSet::One(o) => spell(*o),
        ObjSet::Zone { zone, .. } => *zone == Zone::Stack,
        ObjSet::RunWord => run,
        ObjSet::EventGroup => group,
        ObjSet::Union(v) => v.iter().any(|s| set_has(s, spell, run, group)),
        _ => false,
    }
}

/// Whether the target may be an object on the stack.
fn may_be_a_spell(t: &Target) -> bool {
    match t.kind {
        TargetKind::Object(z)
        | TargetKind::GiftOnly(TargetBase::Object(z))
        | TargetKind::KickedOnly(TargetBase::Object(z))
        | TargetKind::UnkickedOnly(TargetBase::Object(z))
        | TargetKind::UpTo(TargetBase::Object(z), _)
        | TargetKind::UnpaidAltOnly(TargetBase::Object(z))
        | TargetKind::PaidAltOnly(TargetBase::Object(z)) => z == Zone::Stack,
        TargetKind::Either(x, y) | TargetKind::UpTo(TargetBase::Either(x, y), _) => {
            x == Zone::Stack || y == Zone::Stack
        }
        TargetKind::Among(zones) => zones.contains(&Zone::Stack),
        _ => false,
    }
}
