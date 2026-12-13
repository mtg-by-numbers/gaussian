//! Backup N (CR 702.165a-d, 611.2a, 611.2c) through the release's own cards, cited by
//! Oracle id: the keyword lowers to one enter trigger that puts N +1/+1 counters on
//! target creature and, if that is another creature, makes one until-end-of-turn
//! continuous effect of the abilities printed below it; an activated or a static
//! ability below refuses by name.

gx_alloc::install!();

use gx_front::{lower, ogram};
use gx_ir::ability::{Ability, TriggerEvent};
use gx_ir::change::Change;
use gx_ir::continuous::Duration;
use gx_ir::effect::{Counter, Effect, Recipient};
use gx_ir::filter::{Filter, ObjRef, ObjSet, Zone};
use gx_ir::flow::Cond;

/// Backup 1, one keyword below it.
const KEYWORD_ONLY: &str = "79c90a68-1c31-4e16-be53-1304132da80f";
/// Backup 1, a keyword and a triggered ability below it.
const WITH_TRIGGERED: &str = "d6c7d7a6-2d38-4c06-ab83-bee9cc18de52";
/// Backup 2, one activated ability below it.
const ACTIVATED: &str = "b3cc2ed9-1da3-4ad2-a9a7-de7665d800ff";
/// Backup 1, one static ability below it.
const STATIC: &str = "20a362c3-d278-437f-881c-e7d9fe78fc2d";

fn release() -> (std::sync::Arc<Vec<lower::Lowered>>, std::sync::Arc<lower::Verdicts>) {
    let dir = ogram::default_dir().expect(ogram::ABSENT);
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    lower::cached_with_verdicts_shared(&rel).expect("the faces decode")
}

/// The backup trigger of `l`: its enter ability ending in the continuous effect.
fn backup_of(l: &lower::Lowered) -> &Ability {
    l.card
        .abilities
        .iter()
        .find(|a| {
            matches!(a, Ability::Triggered { body, .. }
                if matches!(body.effects.last(), Some(Effect::If { then, .. })
                    if matches!(then.as_slice(), [Effect::Continuous(_)])))
        })
        .expect("the card has its backup trigger")
}

/// Checks the trigger's shape and returns the changes of its continuous effect.
fn changes_of(a: &Ability) -> Vec<Change> {
    let Ability::Triggered { event, body } = a else {
        panic!("{a:?}")
    };
    assert!(
        matches!(
            event,
            TriggerEvent::ZoneChange {
                from: None,
                to: Zone::Battlefield,
                objects: Filter::SameObject(ObjRef::Source)
            }
        ),
        "{event:?}"
    );
    assert_eq!(body.targets.len(), 1, "one target creature");
    let [
        put,
        Effect::If {
            cond,
            then,
            otherwise,
        },
    ] = body.effects.as_slice()
    else {
        panic!("{:?}", body.effects)
    };
    assert!(
        matches!(
            put,
            Effect::AddCounters {
                on: ObjSet::One(ObjRef::Target(0)),
                counter: Counter::PlusOne,
                ..
            }
        ),
        "{put:?}"
    );
    assert_eq!(
        *cond,
        Cond::Is(
            ObjRef::Target(0),
            Filter::Not(Box::new(Filter::SameObject(ObjRef::Source)))
        )
    );
    assert!(otherwise.is_empty());
    let [Effect::Continuous(c)] = then.as_slice() else {
        panic!("{then:?}")
    };
    assert_eq!(c.duration, Duration::EndOfTurn);
    assert_eq!(c.on, Recipient::Target(0));
    c.changes.clone()
}

/// CR 702.165a, 611.2a, 611.2c: a keyword-only Backup, the card's own abilities kept.
#[test]
fn a_keyword_only_backup_lowers() {
    let (cards, _) = release();
    let l = cards
        .iter()
        .find(|l| l.oracle_id == KEYWORD_ONLY)
        .expect("lowers");
    let changes = changes_of(backup_of(l));
    assert!(
        matches!(changes.as_slice(), [Change::GrantKeyword(_)]),
        "{changes:?}"
    );
    // CR 702.165d: the keyword below is also the card's own ability.
    assert!(
        l.card
            .abilities
            .iter()
            .any(|a| matches!(a, Ability::Keyword(_)))
    );
}

/// CR 702.165a, 113.10: a triggered ability below is granted as a whole ability.
#[test]
fn a_triggered_ability_below_is_granted() {
    let (cards, _) = release();
    let l = cards
        .iter()
        .find(|l| l.oracle_id == WITH_TRIGGERED)
        .expect("lowers");
    let changes = changes_of(backup_of(l));
    assert!(
        matches!(changes.as_slice(),
            [Change::GrantKeyword(_), Change::GrantAbility(a)] if matches!(**a, Ability::Triggered { .. })),
        "{changes:?}"
    );
}

/// An activated or a static ability below refuses by name.
#[test]
fn an_activated_or_static_ability_below_refuses() {
    let (cards, verdicts) = release();
    for (id, why) in [
        (ACTIVATED, "engine:backup grants activated"),
        (STATIC, "engine:backup grants static"),
    ] {
        assert!(
            cards.iter().all(|l| l.oracle_id != id),
            "{id} must not lower"
        );
        let v = verdicts
            .get(id)
            .unwrap_or_else(|| panic!("{id} has a verdict"));
        assert!(v.iter().any(|r| r == why), "{id}: {v:?}");
    }
}

/// Counts the release's Backup cards by outcome (run with --nocapture).
#[test]
fn backup_census() {
    let (cards, verdicts) = release();
    let ids = [KEYWORD_ONLY, WITH_TRIGGERED, ACTIVATED, STATIC];
    let enters = |a: &Ability| {
        matches!(
            a,
            Ability::Triggered {
                event: TriggerEvent::ZoneChange {
                    from: None,
                    to: Zone::Battlefield,
                    objects: Filter::SameObject(ObjRef::Source)
                },
                ..
            }
        )
    };
    let backups: Vec<&lower::Lowered> = cards
        .iter()
        .filter(|l| l.card.abilities.iter().any(|a| enters(a) && is_backup(a)))
        .collect();
    let lowered = backups.len();
    let kw = backups
        .iter()
        .filter(|l| {
            let a = l.card.abilities.iter().find(|a| enters(a) && is_backup(a));
            matches!(a, Some(Ability::Triggered { body: b, .. }) if matches!(b.effects.last(),
                Some(Effect::If { then, .. }) if matches!(then.as_slice(),
                    [Effect::Continuous(c)] if c.changes.iter().all(|c| matches!(c, Change::GrantKeyword(_))))))
        })
        .count();
    let act = verdicts
        .values()
        .filter(|v| v.iter().any(|r| r == "engine:backup grants activated"))
        .count();
    let st = verdicts
        .values()
        .filter(|v| v.iter().any(|r| r == "engine:backup grants static"))
        .count();
    println!(
        "backup: lowered={lowered} keyword-only={kw} with-triggered={} refused-activated={act} refused-static={st} ({} sample ids)",
        lowered - kw,
        ids.len()
    );
}

fn is_backup(a: &Ability) -> bool {
    matches!(a, Ability::Triggered { body, .. }
        if matches!(body.effects.last(), Some(Effect::If { then, .. })
            if matches!(then.as_slice(), [Effect::Continuous(_)])))
}
