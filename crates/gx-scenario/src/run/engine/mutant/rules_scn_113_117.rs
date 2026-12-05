//! `gx-scenario::run::engine::mutant::rules_scn_113_117`: the wrong engines of
//! the rules chunk for CR 113 to 117 (abilities, targets, priority). Each breaks one
//! mechanism of `gx-core`, `gx-view` or `gx-state` (its `HOMES` row), scoped
//! to the scenarios that prove it.

use super::hooks::Hooks;
use crate::dsl::{Action, Arg, Verb};
use crate::run::Refusal;
use crate::run::engine::{Game, Layout};
use gx_state::event::push_ability::ACTIVATED;
use gx_state::event::{Event, EventKind as K};
use gx_state::store::ObjRef;
use gx_state::zone::{self, Cause};
use std::any::Any;

group! {
    RulesScn113;
    /// An activated ability on the stack names the first permanent as its
    /// source, not the object whose ability was activated (CR 113.7 broken).
    ActivatedSourceIsFirstPermanent,
    /// A triggered ability waiting to go on the stack names the first
    /// permanent as its source, not the object whose ability triggered
    /// (CR 113.7 broken).
    PendingSourceIsFirstPermanent,
    /// A triggered ability on the stack names the first permanent as its
    /// source, not the object whose ability triggered (CR 113.7 broken).
    StackedSourceIsFirstPermanent,
    /// A trigger raised while a spell is being cast is lost, as if the engine
    /// looked for triggers only between actions (CR 117.2a broken).
    CastTimeTriggersAreLost,
    /// A trigger raised while an ability is being activated is lost
    /// (CR 117.2a broken).
    ActivationTimeTriggersAreLost,
    /// A trigger raised while a spell or ability resolves is lost
    /// (CR 117.2a broken).
    ResolutionTimeTriggersAreLost,
    /// Only the first of several waiting triggers is put on the stack when a
    /// player would receive priority (CR 117.2a broken).
    OnlyOneWaitingTriggerIsStacked,
    /// A permanent that enters tapped by its own ability enters untapped and
    /// is tapped afterwards by an event, so the ability does not work as it
    /// enters (CR 113.6h broken).
    EntersTappedByALaterEvent,
    /// The cast listing of a graveyard drops a card whose own ability lets it
    /// be cast from there, so the ability does not work outside the hand
    /// (CR 113.6f broken).
    GraveyardCastPermissionNeedsTheBattlefield,
}

/// This group declares no rule-wide row: each wrong engine is scoped.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong engines: CR ids and the scenario file stems each
/// must kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::ActivatedSourceIsFirstPermanent,
        &["113.7"],
        &["the-source-of-an-activated-ability-is-the-object-that-was-activated"],
    ),
    (
        M::PendingSourceIsFirstPermanent,
        &["113.7"],
        &["the-source-of-a-triggered-ability-is-the-object-whose-ability-triggered"],
    ),
    (
        M::StackedSourceIsFirstPermanent,
        &["113.7"],
        &["the-source-of-a-triggered-ability-is-the-object-whose-ability-triggered"],
    ),
    (
        M::CastTimeTriggersAreLost,
        &["117.2a"],
        &["triggered-abilities-trigger-while-casting-activating-and-resolving"],
    ),
    (
        M::ActivationTimeTriggersAreLost,
        &["117.2a"],
        &["triggered-abilities-trigger-while-casting-activating-and-resolving"],
    ),
    (
        M::ResolutionTimeTriggersAreLost,
        &["117.2a"],
        &["triggered-abilities-trigger-while-casting-activating-and-resolving"],
    ),
    (
        M::OnlyOneWaitingTriggerIsStacked,
        &["117.2a"],
        &["every-triggered-ability-waits-and-goes-on-the-stack-at-the-next-priority"],
    ),
    (
        M::EntersTappedByALaterEvent,
        &["113.6h"],
        &["an-ability-that-changes-how-it-enters-works-as-it-enters"],
    ),
    (
        M::GraveyardCastPermissionNeedsTheBattlefield,
        &["113.6f"],
        &["an-ability-that-allows-a-cast-from-another-zone-works-in-that-zone"],
    ),
];

/// The module (or mechanism) each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::ActivatedSourceIsFirstPermanent, "gx-core::control::activate"),
    (M::PendingSourceIsFirstPermanent, "gx-core::trigger"),
    (M::StackedSourceIsFirstPermanent, "gx-core::trigger"),
    (M::CastTimeTriggersAreLost, "gx-core::trigger"),
    (M::ActivationTimeTriggersAreLost, "gx-core::trigger"),
    (M::ResolutionTimeTriggersAreLost, "gx-core::trigger"),
    (M::OnlyOneWaitingTriggerIsStacked, "gx-core::trigger"),
    (M::EntersTappedByALaterEvent, "gx-core::act::entering"),
    (
        M::GraveyardCastPermissionNeedsTheBattlefield,
        "gx-core::control::cast::origin",
    ),
];

/// The snapshot and hook plan of one of this group's wrong engines
/// (`HookPlan::of`): the `after` hook, reading the slots as they were.
pub(super) const fn plan(_m: M) -> super::HookPlan {
    super::HookPlan::ext(true, false, false)
}

/// The lowest-numbered slot on the battlefield, as an object reference.
fn first_permanent<G: Layout>(g: &mut Game<G>) -> Option<ObjRef> {
    let n = g.n();
    let r = g.g.regions();
    let bf = zone::battlefield(n);
    r.slots
        .iter()
        .enumerate()
        .find(|(_, s)| s.zone == bf)
        .map(|(i, s)| ObjRef {
            slot: i as u16,
            incarnation: s.incarnation,
        })
}

/// Frees pending trigger row `i` outright, as if it was never recorded.
fn drop_pending<G: Layout>(g: &mut Game<G>, i: usize) {
    let r = g.g.regions();
    r.pending[i] = gx_state::store::d08_triggers::Pending::ZERO;
    zone::set_bit(r.pending_free, i, true);
}

/// The live pending trigger rows, lowest first.
fn live_pending<G: Layout>(g: &mut Game<G>) -> Vec<usize> {
    let r = g.g.regions();
    (0..r.pending.len())
        .filter(|&i| !zone::bit(r.pending_free, i))
        .collect()
}

/// What the action just done did to the stack: the triggered abilities newly
/// put on it, and whether a spell was cast (`0`), an ability activated (`1`)
/// or an object left the stack (`2`) in the same action.
fn stack_news<G: Layout>(g: &mut Game<G>, b: &super::Before) -> ([bool; 3], Vec<ObjRef>) {
    let n = g.n();
    let stack = zone::stack(n);
    let r = g.g.regions();
    let mut kinds = [false; 3];
    let mut triggers = Vec::new();
    for (i, now) in r.slots.iter().enumerate() {
        let was_on = b
            .slots
            .get(i)
            .is_some_and(|w| w.zone == stack && w.incarnation == now.incarnation);
        let on = now.zone == stack;
        if on && !was_on {
            if now.stack_source == 0 {
                kinds[0] = true;
            } else if now.cast_flags & ACTIVATED != 0 {
                kinds[1] = true;
            } else {
                triggers.push(ObjRef {
                    slot: i as u16,
                    incarnation: now.incarnation,
                });
            }
        }
        if b.slots.get(i).is_some_and(|w| w.zone == stack) && !was_on {
            kinds[2] = true;
        }
    }
    (kinds, triggers)
}

/// Pops the triggered abilities this action put on the stack, as if they
/// were never recorded (CR 117.2a broken), when the action was of kind `at`.
fn lose_triggers<G: Layout>(g: &mut Game<G>, b: &super::Before, at: usize) -> Result<(), Refusal> {
    let (kinds, triggers) = stack_news(g, b);
    if !kinds[at] {
        return Ok(());
    }
    for o in triggers {
        g.emit(
            Event::new(K::PopStack, 0)
                .with_a(o.to_u32())
                .with_cause(Cause::Counter as u8),
        )?;
    }
    Ok(())
}

/// A permanent that entered tapped is untapped and then tapped by an event
/// (CR 113.6h broken).
fn tap_after_entering<G: Layout>(g: &mut Game<G>, b: &super::Before) -> Result<(), Refusal> {
    let bf = zone::battlefield(g.n());
    let entered: Vec<usize> = g
        .g
        .regions()
        .slots
        .iter()
        .enumerate()
        .filter(|(i, s)| {
            s.zone == bf
                && s.status & zone::status::TAPPED != 0
                && b.slots.get(*i).is_some_and(|w| w.zone != bf)
        })
        .map(|(i, _)| i)
        .collect();
    for i in entered {
        let inc = g.g.regions().slots[i].incarnation;
        g.write_slot(i, |s| s.status &= !zone::status::TAPPED);
        let obj = ObjRef {
            slot: i as u16,
            incarnation: inc,
        };
        g.emit(Event::tap(0, obj.to_u32()))?;
    }
    Ok(())
}

/// The stack slots of abilities: activated ones when `activated`, else
/// triggered ones, each with its source.
fn stack_abilities<G: Layout>(g: &mut Game<G>, activated: bool) -> Vec<(usize, u32)> {
    let stack = zone::stack(g.n());
    g.g.regions()
        .slots
        .iter()
        .enumerate()
        .filter(|(_, s)| {
            s.zone == stack
                && s.stack_source != 0
                && (s.cast_flags & ACTIVATED != 0) == activated
        })
        .map(|(i, s)| (i, s.stack_source))
        .collect()
}

/// An activated ability's stack object names the first permanent as its
/// source (CR 113.7 broken).
fn skew_activated<G: Layout>(g: &mut Game<G>) {
    let Some(first) = first_permanent(g) else {
        return;
    };
    for (i, _) in stack_abilities(g, true) {
        g.write_slot(i, |s| s.stack_source = first.to_u32());
    }
}

/// A triggered ability's stack object names the first permanent as its
/// source (CR 113.7 broken).
fn skew_stacked_trigger<G: Layout>(g: &mut Game<G>) {
    let Some(first) = first_permanent(g) else {
        return;
    };
    for (i, _) in stack_abilities(g, false) {
        g.write_slot(i, |s| s.stack_source = first.to_u32());
    }
}

/// A waiting trigger's row names the first permanent as its source
/// (CR 113.7 broken).
fn skew_pending<G: Layout>(g: &mut Game<G>) {
    let Some(first) = first_permanent(g) else {
        return;
    };
    for i in live_pending(g) {
        g.g.regions().pending[i].source = first.to_u32();
    }
}

impl Hooks for M {
    /// CR 113.6f broken: a cast of a card in a graveyard is answered with
    /// nothing, as if the graveyard listing never offered it.
    fn decide<G: Layout>(self, g: &mut Game<G>, a: &Action) -> Option<u32> {
        let (M::GraveyardCastPermissionNeedsTheBattlefield, Verb::Cast, [Arg::Handle(h), ..]) =
            (self, a.verb, a.args.as_slice())
        else {
            return None;
        };
        let n = g.n();
        let si = g.slot_of(h).ok()?;
        let z = g.g.regions().slots.get(si as usize)?.zone;
        (0..n).any(|s| z == zone::graveyard(s)).then_some(0)
    }

    /// Breaks the store after the action, by variant: the controller or the
    /// source an ability holds (CR 113.7), a trigger lost or left
    /// waiting (CR 117.2a), or the tapped bit set by an event (CR 113.6h).
    fn after<G: Layout>(
        self,
        g: &mut Game<G>,
        b: &super::Before,
        _saved: Option<&dyn Any>,
    ) -> Result<(), Refusal> {
        match self {
            M::CastTimeTriggersAreLost => lose_triggers(g, b, 0)?,
            M::ActivationTimeTriggersAreLost => lose_triggers(g, b, 1)?,
            M::ResolutionTimeTriggersAreLost => lose_triggers(g, b, 2)?,
            M::GraveyardCastPermissionNeedsTheBattlefield => {}
            M::EntersTappedByALaterEvent => tap_after_entering(g, b)?,
            M::OnlyOneWaitingTriggerIsStacked => {
                for i in live_pending(g).into_iter().skip(1) {
                    drop_pending(g, i);
                }
            }
            M::ActivatedSourceIsFirstPermanent => skew_activated(g),
            M::StackedSourceIsFirstPermanent => skew_stacked_trigger(g),
            M::PendingSourceIsFirstPermanent => skew_pending(g),
        }
        Ok(())
    }
}
