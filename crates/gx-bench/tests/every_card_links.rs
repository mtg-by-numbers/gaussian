//! Every card the census compiles links into a game (`gx_bench::real_cmdr::link`, CR 100.2a): the
//! census judges each card against all the release's names (CR 201.4), and a card it compiles that
//! the link then refuses stops every game whose deck holds it. The cards are linked in decks of
//! [`DECK`], one a program, by the call a game makes (cards many decks hold together can pass a
//! limit of the program, which is not a card's fault). A melded card is in no deck
//! (CR 712.1). Prints Oracle ids and counts only; skips, saying so, when the release is absent.

gx_alloc::install!();

use gx_bench::real::{Missing, compile_lowered};
use gx_bench::real_cmdr::link;

/// Cards per program: one list, inside the largest deck.
const DECK: usize = 100;

#[test]
fn every_compiled_card_links() {
    let pool = match link::Pool::load() {
        Ok(p) => p,
        Err(Missing::Absent) => {
            println!("every_card_links: SKIP: {}", gx_front::ogram::ABSENT);
            return;
        }
        Err(Missing::Broken(e)) => panic!("{e}"),
    };
    let all: Vec<_> = pool.all().collect();
    let st = gx_compile::filter::Subtypes::default();
    st.set_card_names(
        all.iter()
            .enumerate()
            .map(|(i, l)| (l.name.as_str(), i as u16 + 1)),
    );
    let compiled: Vec<&str> = all
        .iter()
        .filter(|l| {
            st.next_judged();
            !l.is_meld_result() && compile_lowered(l, &st).is_ok()
        })
        .map(|l| l.oracle_id.as_str())
        .collect();
    let (mut refused, mut too_full) = (Vec::new(), Vec::new());
    let mut decks: Vec<&[&str]> = compiled.chunks(DECK).collect();
    while let Some(cards) = decks.pop() {
        let list = link::List {
            main: cards.iter().map(|id| ((*id).to_owned(), 1)).collect(),
            commanders: Vec::new(),
        };
        let Err(r) = link::link(&pool, &[list]) else {
            continue;
        };
        // A program's own refusal names no card: its halves say whether a card of it is to blame, or only how
        // many of a kind stood together. A card alone has no such excuse.
        let named = |c: &(String, _)| cards.contains(&c.0.as_str());
        if cards.len() > 1 && !r.cards.iter().any(named) {
            too_full.push((cards[0], r.cards));
            let (front, back) = cards.split_at(cards.len() / 2);
            decks.extend([front, back]);
            continue;
        }
        let whole = r.cards.is_empty().then(|| (format!("{:?}", r.by_reason), Vec::new()));
        refused.extend(r.cards.into_iter().chain(whole).map(|c| (cards[0].to_owned(), c)));
    }
    if !too_full.is_empty() {
        println!("every_card_links: decks past a limit of the program, linked in halves: {too_full:?}");
    }
    println!(
        "every_card_links: {} compiled cards, {} refusals",
        compiled.len(),
        refused.len()
    );
    assert!(!compiled.is_empty(), "the release has compiled cards");
    assert!(
        refused.is_empty(),
        "compiled cards that do not link: {refused:?}"
    );
}
