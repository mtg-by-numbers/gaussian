//! The deck check's facts of each def (CR 903.4, 702.124j).

use gx_front::lower::Lowered;
use gx_prog::card::DeckFacts;
use gx_prog::table::NameId;
use std::collections::BTreeMap;

/// The deck check's facts of every def. A "partner with" ability names its
/// partner by printed name (CR 702.124j), which a scenario's stand-in def name
/// does not carry, so the names come from the lowered cards.
pub(super) fn all(cards: &[Lowered]) -> Vec<DeckFacts> {
    let printed: BTreeMap<String, usize> = cards
        .iter()
        .enumerate()
        .map(|(i, l)| {
            (
                l.name.split(" // ").next().unwrap_or_default().to_owned(),
                i,
            )
        })
        .collect();
    cards
        .iter()
        .enumerate()
        .map(|(i, l)| of(i, l, &printed))
        .collect()
}

/// The deck check's facts of def `i`: identity, produced colours and land
/// types from the compiler (CR 903.4), kinds from the card's types.
fn of(i: usize, l: &Lowered, names: &BTreeMap<String, usize>) -> DeckFacts {
    // Every face counts (CR 903.4d, 903.4e): the back face or the inset joins the front.
    let faces: Vec<&gx_front::ir::card::Card> = std::iter::once(&l.card).chain(&l.faces).collect();
    let mut f = gx_compile::layout::deck_facts_named(NameId(i as u32), &faces, &|n| {
        names.get(n).map(|&j| NameId(j as u32))
    });
    f.legality = gx_prog::format::Legality::ALL_LEGAL;
    f
}
