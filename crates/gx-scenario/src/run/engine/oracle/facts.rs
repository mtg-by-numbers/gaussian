//! The deck check's facts of each def (CR 903.4, 702.124j).

use gx_front::lower::Lowered;
use gx_front::lower::index::Index;
use gx_prog::card::DeckFacts;
use gx_prog::table::NameId;
use std::collections::{BTreeMap, BTreeSet};

/// Appends the lowered melded back card for any complete meld pair in `cards`
/// whose combined card is not already listed (CR 701.42a, 713.1), so callers
/// that only list starting-zone cards (vizier cases) still populate
/// `RealBook::meld_pair`. Added after `defs` so card ids `1..=defs.len()` do
/// not shift.
pub(super) fn append_meld_results(index: &Index, cards: &mut Vec<Lowered>) {
    let have: BTreeSet<&str> = cards.iter().map(|l| l.name.as_str()).collect();
    let mut need: BTreeSet<String> = BTreeSet::new();
    for l in cards.iter() {
        if let Some((partner, result)) = &l.meld
            && have.contains(partner.as_str())
            && !have.contains(result.as_str())
        {
            need.insert(result.clone());
        }
    }
    let st = gx_compile::filter::Subtypes::default();
    for result in need {
        if let Some(id) = index.id_by_name(&result)
            && let Ok(Some(card)) = index.lower_one(id)
            && gx_compile::layout::compile(&card.card, &st).is_ok()
        {
            cards.push(card);
        }
    }
}

/// Appends the cards the tokens of `cards` are (CR 111.11), and theirs in turn,
/// that no def lists. After every other card, so no id moves. One the front end
/// refuses is left out, and its maker then refuses with the program.
pub(super) fn append_named_tokens(index: &Index, cards: &mut Vec<Lowered>) {
    loop {
        let refs: Vec<&Lowered> = cards.iter().collect();
        let more: Vec<Lowered> = gx_bench::real::faces::named_elsewhere(&refs)
            .into_iter()
            .filter_map(|n| index.id_by_name(n))
            .filter_map(|id| index.lower_one(id).ok().flatten())
            .collect();
        if more.is_empty() {
            return;
        }
        cards.extend(more);
    }
}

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
