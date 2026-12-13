//! M1P-10 combat words on real cards of the pinned release: "whenever one or
//! more creatures you control attack" (CR 508.3a, 603.2c) lowers to one
//! counted declaration (`TriggerEvent::AttacksWith`, a minimum of one) and
//! compiles. Selects by Oracle id, never by name. Skips, saying so, when the
//! release is absent.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_front::{lower, ogram};
use gx_ir::ability::{Ability, TriggerEvent};
use gx_ir::filter::PlayerSet;

/// A creature: "whenever one or more creatures you control attack, you gain
/// 1 life for each attacking creature".
const ONE_OR_MORE_ATTACK: &str = "60b03a44-a7bd-48fa-8c8f-1704aed02cd7";

#[test]
fn one_or_more_creatures_attack_is_one_counted_declaration() {
    let Some(dir) = ogram::default_dir() else {
        println!("combat-words: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let (cards, verdicts) = lower::cached_with_verdicts_shared(&rel).expect("the faces decode");
    assert_eq!(
        verdicts.get(ONE_OR_MORE_ATTACK).map(Vec::as_slice),
        Some(&[][..]),
        "the card lowers"
    );
    let l = cards
        .iter()
        .find(|l| l.oracle_id == ONE_OR_MORE_ATTACK)
        .expect("the card is in the pool");
    let events: Vec<&TriggerEvent> = l
        .card
        .abilities
        .iter()
        .filter_map(|a| match a {
            Ability::Triggered { event, .. } => Some(event),
            _ => None,
        })
        .collect();
    assert!(
        matches!(
            events[..],
            [TriggerEvent::AttacksWith {
                players: PlayerSet::All,
                min: 1,
                ..
            }]
        ),
        "{events:?}"
    );
    layout::compile(&l.card, &Subtypes::default()).expect("the card compiles");
}
