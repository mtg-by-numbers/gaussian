//! "That creature" of a block pair's trigger, read by a delayed trigger at the end of
//! combat (CR 509.1h, 509.3d, 511.2, 603.7c): the pinned cards whose one trigger on a
//! block pair acts on the other creature at end of combat (or at once, for the one that
//! exiles it) lower and compile to a program. Counts at the pinned release: 17 cards
//! refused on `ObjectRef::BlockPair` before; 16 lower now and 15 compile; the one that lowers
//! and does not gains control of the creature (`engine:held set`), and the one left reads
//! "until this creature leaves the battlefield". Prints counts only. Skips, saying so,
//! when the release is absent.

gx_alloc::install!();

mod pinned_cards;

use gx_bench::real::RealBook;

/// The 16 that lower: the Oracle ids of the cards that name the creature across a block.
const LOWER: [&str; 16] = [
    "0f772f35-6d98-4ac8-88e5-02539737078b",
    "2c57c4e9-0a46-45d6-92db-9203fb722b60",
    "2cf5ce1f-d5f6-44cd-96e5-87d990d7e770",
    "473c9f27-2091-4d87-b279-64b3662c9af8",
    "50c8c7e2-1b45-44b2-a50b-3b514d4c4c42",
    "5825d718-6a32-4f4c-9b56-1a50051cfe28",
    "5efea57b-937d-46ac-999e-490316e0f820",
    "6e7bb687-8243-4377-80b5-67ce6b65f9b7",
    "8e3e5264-d472-41ce-ad65-a53f8b24fc40",
    "af354337-424c-4c7e-8ca5-6149261368d2",
    "b9ea2e9c-a83b-40dd-ad52-b16d65989ba3",
    "c4822813-cd81-465d-9fe8-3a4c2dcd31ef",
    "cd8bab2c-b04f-43a2-9786-df5f7411bf16",
    "da21c21c-88d8-4a93-b2b4-6d7bb28959c9",
    "e6c9a699-0468-42f8-aad5-b9d45a3c1d37",
    "ee55ca31-73f3-4e9d-8373-0a44009a25bd",
];

#[test]
fn the_block_pair_cards_lower_and_fifteen_compile() {
    let Some(rel) = pinned_cards::release("real_block_pair") else {
        return;
    };
    // The index holds lowered cards only: the one left (Oracle id d601a28d, "until this
    // creature leaves the battlefield") is not in it, so it would panic here.
    let pool = pinned_cards::lower_ids(&rel, &LOWER);
    let mut compiled = 0;
    for card in &pool {
        match RealBook::of(&[card]) {
            Ok(_) => compiled += 1,
            // "gain control of that creature" holds a set the compiler has no operand for.
            Err(e) => assert_eq!(
                (card.oracle_id.as_str(), e.as_str()),
                ("50c8c7e2-1b45-44b2-a50b-3b514d4c4c42", "engine:held set")
            ),
        }
    }
    println!("real_block_pair: {compiled} of {} compile", pool.len());
    assert_eq!(compiled, 15);
}
