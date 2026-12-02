//! `gx-scenario::run::engine::program::keyword_counters`: keyword counter
//! kinds mapped from scenario counter names (CR 122.1b).

use crate::run::engine::mutant::Mutation;

/// Keyword counter kinds (CR 122.1b): each keyword's scenario word
/// (`first-strike`) names counter id `KEYWORD_FROM + bit`, which layer 6
/// reads as that keyword (gx-view `chars::keyword`).
/// Under `KeywordCountersUnread` there are none: each word is then an
/// ordinary counter kind, which no layer reads.
pub fn keyword_counters(mutation: Mutation) -> impl Iterator<Item = (String, u8)> {
    let names: &[&str] = if mutation == Mutation::KeywordCountersUnread {
        &[]
    } else {
        &gx_view::chars::kw::NAMES
    };
    names.iter().zip(0u8..).map(|(n, b)| {
        (
            n.replace('_', "-"),
            gx_state::event::counter::KEYWORD_FROM.saturating_add(b),
        )
    })
}
