//! "Whenever A or B" (`EventSpec::AnyOf`, CR 603.2) in an ability given to an
//! object (CR 113.10, 613.1f) and under a condition on the whole event
//! (`Filtered { c, AnyOf }`, CR 603.4): one ability for each event, as a
//! printed one is. Cards are cited by Oracle id; skips, saying so, when the
//! release is absent.

gx_alloc::install!();

#[path = "named_faces/mod.rs"]
mod named_faces;

use gx_front::ir::ability::{Ability, TriggerEvent};
use gx_front::ir::card::Card;
use gx_front::ir::change::Change;
use gx_front::lower;
use gx_front::ogram;

/// The pinned release, or `None` when it is absent.
fn release() -> Option<ogram::Release> {
    let Some(dir) = ogram::default_dir() else {
        println!("given_anyof: SKIP: {}", ogram::ABSENT);
        return None;
    };
    Some(ogram::Release::open(&dir).expect("the pinned release checks"))
}

/// Gives "when you draw your third card each turn or cast a noncreature spell,
/// put a counter on this" to the creature it is attached to.
const GIVES_TWO_EVENTS: &str = "4dcd0583-cee0-46a6-ba43-93bca5eb0428";
/// Gives trample and a combat-damage trigger over two kinds of recipient.
const GIVES_DAMAGE_EVENTS: &str = "37a2a31d-51e6-4c07-b4c2-b206ad40eb42";
/// A spell that gives a creature, until end of turn, a trigger on two events.
const SPELL_GIVES: &str = "b623e61a-cdb9-46b0-a443-547be05db877";
/// Its own trigger on gaining or losing life, only in its controller's turn.
const LIFE_IN_YOUR_TURN: &str = "426dbe89-0cbb-4a3b-8812-d9761d063373";
/// Its own trigger on attacking or blocking, only while a condition holds.
const ATTACKS_OR_BLOCKS_IF: &str = "9da7e8b5-887d-4174-b7aa-982fd052fcd1";
/// The same, once each turn: one limit over the two events.
const LIFE_ONCE_EACH_TURN: &str = "fcae4f9d";

fn lowered(id: &str) -> Option<Result<Card, Vec<String>>> {
    let (schema, faces) = named_faces::faces(release, include_str!("given_anyof.rs"))?;
    let mut out = None;
    for f in faces {
        if f.oracle_id.starts_with(id) && f.pool && f.layout == "normal" && f.status == "unique" {
            out = Some(lower::judge(&schema, f).map(|l| l.card));
        }
    }
    Some(out.expect("the card is in the release"))
}

fn given(card: &Card) -> Vec<&Ability> {
    let mut v = Vec::new();
    for a in &card.abilities {
        if let Ability::Static(s) = a {
            for c in &s.changes {
                if let Change::GrantAbility(g) = c {
                    v.push(&**g);
                }
            }
        }
    }
    v
}

fn triggers(card: &Card) -> Vec<&Ability> {
    card.abilities
        .iter()
        .filter(|a| matches!(a, Ability::Triggered { .. }))
        .collect()
}

fn events<'a>(abs: &[&'a Ability]) -> Vec<&'a TriggerEvent> {
    abs.iter()
        .map(|a| match a {
            Ability::Triggered { event, .. } => event,
            other => panic!("not a trigger: {other:?}"),
        })
        .collect()
}

fn body(a: &Ability) -> String {
    match a {
        Ability::Triggered { body, .. } => format!("{body:?}"),
        other => panic!("not a trigger: {other:?}"),
    }
}

/// An Equipment gives its creature one ability for each event, with one body.
#[test]
fn a_given_trigger_on_two_events_is_two_given_abilities() {
    let Some(r) = lowered(GIVES_TWO_EVENTS) else { return };
    let card = r.expect("the card lowers");
    let g = given(&card);
    assert_eq!(g.len(), 2, "{g:?}");
    assert_ne!(events(&g)[0], events(&g)[1]);
    assert_eq!(body(g[0]), body(g[1]));
}

#[test]
fn a_given_damage_trigger_on_two_recipients_is_two_given_abilities() {
    let Some(r) = lowered(GIVES_DAMAGE_EVENTS) else { return };
    let card = r.expect("the card lowers");
    let g = given(&card);
    assert!(
        g.iter()
            .all(|a| matches!(a, Ability::Triggered { event: TriggerEvent::Damage(_), .. })),
        "{g:?}"
    );
    assert_eq!(g.len(), 2, "{g:?}");
    assert_ne!(events(&g)[0], events(&g)[1]);
    assert_eq!(body(g[0]), body(g[1]));
}

/// A spell's effect gives both, and both are changes of the one effect.
#[test]
fn a_spell_that_gives_a_trigger_on_two_events_gives_both_in_one_effect() {
    let Some(r) = lowered(SPELL_GIVES) else { return };
    let card = r.expect("the card lowers");
    let text = format!("{card:?}");
    assert_eq!(text.matches("GrantAbility(").count(), 2, "{text}");
    assert_eq!(text.matches("Continuous(").count(), 2, "{text}");
}

/// The condition goes with each event: both halves test it.
#[test]
fn a_condition_on_the_whole_event_is_on_each_event() {
    for id in [LIFE_IN_YOUR_TURN, ATTACKS_OR_BLOCKS_IF] {
        let Some(r) = lowered(id) else { return };
        let card = r.expect("the card lowers");
        let t = triggers(&card);
        assert_eq!(t.len(), 2, "{t:?}");
        assert_ne!(events(&t)[0], events(&t)[1]);
        assert_eq!(body(t[0]), body(t[1]), "the same condition and effect");
        assert!(body(t[0]).contains("Intervening"), "the condition leads: {}", body(t[0]));
    }
}

/// A limit on the whole ability is on each of its events (CR 603.2h): the rows
/// share it when compiled (`gx-compile`'s `census_shared_limit`).
#[test]
fn a_once_each_turn_limit_over_two_events_is_on_each_event() {
    let Some(r) = lowered(LIFE_ONCE_EACH_TURN) else { return };
    let card = r.expect("the card lowers");
    let t = triggers(&card);
    assert_eq!(t.len(), 2, "{t:?}");
    assert_eq!(body(t[0]), body(t[1]));
    for e in events(&t) {
        assert!(matches!(e, TriggerEvent::OnceEachTurn(_)), "{e:?}");
    }
}
