//! Every count behind a mana ability, over every card of the release that compiles: none reads
//! a part the count does not fill (`gx_prog::filter::parts::MANA_COUNT`), so none is "not
//! known" and left out of the mana potential (CR 601.2g, 605.3a). A card that makes this list
//! needs that part filled in `gx-core` `activate::potential::branch::cond`. Prints Oracle ids
//! only; skips, saying so, when the release is absent.

gx_alloc::install!();

mod pinned_cards;

use gx_bench::real::RealBook;
use gx_front::lower;
use gx_prog::filter::{self as pf, parts};
use gx_prog::op::{Arg, Instr, Opcode};
use gx_view::ce::part::Program;

/// The filters an ability's `COUNT` and `FOR_EACH_OBJ` ops name, when it adds mana.
fn counts(ab: &gx_prog::spell::Ability<'_>) -> Vec<pf::Filter> {
    let ops = ab.effect.ops;
    if !ops.iter().any(|o| o.is(Opcode::AddMana)) {
        return Vec::new();
    }
    ops.iter()
        .filter(|o| o.is(Opcode::Count) || o.is(Opcode::ForEachObj))
        .map(|&o| {
            let ins = Instr::decode(o).expect("a compiled op decodes");
            let Some(&Arg::Imm(k)) = ins.args.get(1) else {
                panic!("a count names its filter");
            };
            let words = ab.effect.consts.get(usize::from(k)..);
            words.and_then(pf::Filter::decode).expect("a filter")
        })
        .collect()
}

#[test]
fn no_mana_count_of_the_release_reads_an_unfilled_part() {
    let Some(rel) = pinned_cards::release("real_mana_parts") else {
        return;
    };
    let all = lower::cached(&rel).expect("the release lowers");
    let (mut counted, mut unfilled) = (0u32, Vec::new());
    for l in all.iter() {
        // Only a card whose text adds mana somewhere is linked: linking all takes minutes.
        if !format!("{l:?}").contains("AddMana") {
            continue;
        }
        // A card that does not compile is no card of a game.
        let Ok(book) = RealBook::of(&[l]) else {
            continue;
        };
        // The card, its other face and the tokens it makes.
        let faces = (1..40u16).flat_map(|c| [(c, 0u8), (c, 1)]);
        for (card, face) in faces {
            for f in (0..64u8)
                .filter_map(|i| book.ability(card, face, i))
                .flat_map(|ab| counts(&ab))
            {
                counted += 1;
                if f.parts() & !parts::MANA_COUNT != 0 {
                    unfilled.push((l.oracle_id.clone(), f.parts()));
                }
            }
        }
    }
    println!("real_mana_parts: {counted} counts, unfilled {unfilled:?}");
    assert!(counted > 100, "the release has counted mana abilities: {counted}");
    assert_eq!(unfilled, Vec::new());
}
