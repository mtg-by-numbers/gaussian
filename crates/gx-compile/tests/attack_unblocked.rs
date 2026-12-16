//! A card whose trigger waits for one or more creatures that attack its controller
//! and are not blocked (#5152; CR 508.1b, 509.1h, 603.2c) compiles as a whole: the
//! declaration-of-blockers row for an attacker nothing blocks, once for the batch.

gx_alloc::install!();

use gx_front::{lower, ogram};
use gx_prog::spell::{On, this};

fn lowered(id: &str) -> gx_ir::card::Card {
    let dir = ogram::default_dir().expect(ogram::ABSENT);
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let (cards, verdicts) = lower::cached_with_verdicts_shared(&rel).expect("the faces decode");
    let l = cards
        .iter()
        .find(|l| l.oracle_id == id)
        .unwrap_or_else(|| panic!("{id} lowers: {:?}", verdicts.get(id)));
    l.card.clone()
}

const CARD: &str = "98492d7d-3b9e-4ae1-ac45-1b508d6d2670";

#[test]
fn the_card_compiles_whole() {
    let st = gx_compile::filter::Subtypes::default();
    assert_eq!(gx_compile::layout::compile(&lowered(CARD), &st).map(drop), Ok(()));
}

/// The row waits for the declaration of blockers and fires once for the batch.
#[test]
fn the_row_is_the_batched_unblocked_row() {
    use gx_ir::ability::Ability;
    let st = gx_compile::filter::Subtypes::default();
    let card = lowered(CARD);
    let (event, body) = card
        .abilities
        .iter()
        .filter_map(|a| match a {
            Ability::Triggered { event, body } => Some((event, body)),
            _ => None,
        })
        .next_back()
        .expect("the attack trigger");
    let row = gx_compile::layout::trigger_row(event, body, &st).expect("the row compiles");
    assert_eq!(row.on, On::Unblocked);
    assert_ne!(row.this & this::BATCH, 0);
}
