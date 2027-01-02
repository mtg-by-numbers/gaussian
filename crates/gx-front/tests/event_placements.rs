//! The event's object tested in a trigger that is not a zone change, and
//! several counter placements in one instruction (Part of #2735, #4390):
//! cited by Oracle id from the release. A trigger whose event names one
//! object (an attack, a block, a cast, damage with one source) lowers the
//! condition on "that creature" to `Cond::EventSubjectIs` (CR 603.2,
//! 608.2h), and so does one on a step of the player of what the source is
//! attached to (CR 303.4m, 513.1). Several
//! placements lower as one batch, one entry each (CR 608.2f, 122.1).

gx_alloc::install!();

use gx_front::lower::evsubj::names_one_object;
use gx_front::{lower, ogram};
use gx_ir::ability::{Ability, TriggerEvent};
use gx_ir::dmgtrig::{DamageEvent, Per, Recipients, Subject};
use gx_ir::effect::Effect;
use gx_ir::filter::{Filter, PlayerSet};
use gx_ir::flow::Cond;

/// A trigger on an event with one object, a condition on it in the body.
const SUBJECT: [&str; 4] = [
    "1b162dd3-3be6-406d-bf86-f7cc9eff098d",
    "f58117e4-ba85-41b8-8fd5-4245716a84dc",
    "5fff2bf4-9e26-4815-9bf6-672ed7e55b96",
    "c9db8f36-2c72-403e-b2b7-7cdfba5feaa4",
];
/// A trigger on a step of the enchanted creature's controller, a condition on that creature in the body.
const STEP: [&str; 2] = [
    "0d3e843e-eeb4-421e-b55d-ceb21f51a080",
    "b6c38a2b-2fe8-4080-80ce-cfa12aaf57f0",
];
/// An instruction with two placements on two objects.
const PLACEMENTS: [&str; 3] = [
    "b95a6001-2773-43c1-a5ad-a37ef7c9f054",
    "916cf34a-fd2c-47fe-bebb-f7b52b3dabed",
    "802ff367-e52e-4f79-aa0f-96c45fe477a0",
];
/// Two placements (of two kinds of counter) that name one object.
const ONE_OBJECT: &str = "00f1d167-c143-471d-bd52-da2a65d087c4";

fn release() -> (
    std::sync::Arc<Vec<lower::Lowered>>,
    std::sync::Arc<lower::Verdicts>,
) {
    let dir = ogram::default_dir().expect(ogram::ABSENT);
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    lower::cached_with_verdicts_shared(&rel).expect("the faces decode")
}

fn walk(es: &[Effect], f: &mut impl FnMut(&Effect)) {
    for e in es {
        f(e);
        match e {
            Effect::If {
                then, otherwise, ..
            } => {
                walk(then, f);
                walk(otherwise, f);
            }
            Effect::May(v) | Effect::MayBy(_, v) => walk(v, f),
            Effect::ChooseOne(b) => b.iter().for_each(|v| walk(v, f)),
            Effect::ChooseAmong(b) => b.iter().for_each(|v| walk(v, f)),
            _ => {}
        }
    }
}

fn bodies(l: &lower::Lowered) -> Vec<&[Effect]> {
    l.card
        .abilities
        .iter()
        .filter_map(|a| match a {
            Ability::Triggered { body, .. } | Ability::Spell(body) => Some(body.effects.as_slice()),
            _ => None,
        })
        .collect()
}

/// A test on "that creature" lowers in a trigger on a single-object event.
#[test]
fn a_subject_test_lowers_in_a_single_object_trigger() {
    let (cards, verdicts) = release();
    for id in SUBJECT {
        let l = cards
            .iter()
            .find(|l| l.oracle_id == id)
            .unwrap_or_else(|| panic!("{id} lowers: {:?}", verdicts.get(id)));
        let mut tests = 0;
        for b in bodies(l) {
            walk(b, &mut |e| {
                if let Effect::If { cond, .. } = e
                    && matches!(cond, Cond::EventSubjectIs(_))
                {
                    tests += 1;
                }
            });
        }
        assert!(
            tests > 0,
            "{id}: no EventSubjectIs in {:?}",
            l.card.abilities
        );
    }
}

/// CR 303.4m, 513.1: "that creature" of such a step is the enchanted one, which the trigger's event names.
#[test]
fn a_step_of_the_enchanted_creatures_controller_names_that_creature() {
    let (cards, verdicts) = release();
    for id in STEP {
        let l = cards
            .iter()
            .find(|l| l.oracle_id == id)
            .unwrap_or_else(|| panic!("{id} lowers: {:?}", verdicts.get(id)));
        let text = format!("{:?}", l.card.abilities);
        assert!(text.contains("EventSubjectIs("), "{id}: {text}");
    }
}

/// The arms of `e` when it is a batch.
fn batch(e: &Effect) -> Option<&[Effect]> {
    match e {
        Effect::If { cond, then, .. }
            if *cond == Cond::OnEvent(Box::new(Cond::All(Vec::new()))) =>
        {
            Some(then)
        }
        _ => None,
    }
}

/// Several placements are one batch with one act (a nested batch of
/// `AddCounters`) per entry, also when two entries name one object: an act is
/// never a member of its sibling's union (CR 608.2c, 122.1).
#[test]
fn several_placements_lower_as_one_batch_of_acts() {
    let (cards, verdicts) = release();
    for id in PLACEMENTS.into_iter().chain([ONE_OBJECT]) {
        let l = cards
            .iter()
            .find(|l| l.oracle_id == id)
            .unwrap_or_else(|| panic!("{id} lowers: {:?}", verdicts.get(id)));
        let mut best = 0;
        let mut on_card = |b: &[Effect]| {
            walk(b, &mut |e| {
                let acts = batch(e).unwrap_or(&[]).iter().filter(|act| {
                    batch(act).is_some_and(|arms| {
                        arms.iter().all(|x| matches!(x, Effect::AddCounters { .. }))
                    })
                });
                best = best.max(acts.count());
            });
        };
        for a in &l.card.abilities {
            let a = match a {
                Ability::Scoped(s) => &s.ability,
                a => a,
            };
            if let Ability::Triggered { body, .. }
            | Ability::Spell(body)
            | Ability::Activated { body, .. } = a
            {
                on_card(&body.effects);
            }
        }
        assert!(
            best >= 2,
            "{id}: no batch of two acts: {:?}",
            l.card.abilities
        );
    }
}

fn damage(subject: Subject, recipients: Recipients, per: Per) -> TriggerEvent {
    TriggerEvent::Damage(Box::new(DamageEvent {
        sources: Filter::Any,
        recipients,
        kind: gx_ir::dmgtrig::DamageKind::Any,
        subject,
        per,
    }))
}

/// The one list of events that name exactly one object.
#[test]
fn the_events_that_name_one_object() {
    use TriggerEvent as E;
    let objs = || Recipients::Objects(Filter::Any);
    let yes = [
        E::Attacks(Filter::Any),
        E::Blocks(Filter::Any),
        E::BecomesTapped(Filter::Any),
        E::BecomesUntapped(Filter::Any),
        E::Leaves(Filter::Any),
        E::Cast {
            players: PlayerSet::All,
            spells: Filter::Any,
        },
        E::Sacrifices {
            players: PlayerSet::All,
            objects: Filter::Any,
        },
        E::OnceEachTurn(Box::new(E::Attacks(Filter::Any))),
        damage(
            Subject::Source,
            Recipients::Players(PlayerSet::All),
            Per::SourceRecipient,
        ),
        damage(Subject::Recipient, objs(), Per::SourceRecipient),
    ];
    for e in &yes {
        assert!(names_one_object(e), "{e:?}");
    }
    let no = [
        E::Draws(PlayerSet::All),
        E::Batch(Box::new(E::Attacks(Filter::Any))),
        damage(Subject::Source, objs(), Per::Recipient),
        damage(Subject::Recipient, objs(), Per::Source),
        damage(
            Subject::Recipient,
            Recipients::Players(PlayerSet::All),
            Per::Recipient,
        ),
    ];
    for e in &no {
        assert!(!names_one_object(e), "{e:?}");
    }
}
