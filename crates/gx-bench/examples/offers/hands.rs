//! `offers --boards --hands`: the card set of the boards whose mana sources are paid with hand
//! cards (#6751, #6755; CR 601.2a, 601.2g, 601.2h, 602.2b, 118.3). Seat 1 holds only the one to
//! three cards the board deals it, not its opening seven: with seven more a source never runs
//! out of cards, so a listing that counts one too many or one too few is not seen. Some spells
//! and abilities discard a card as a cost too. Oracle ids of the pinned release, chosen by
//! payment shape; a card that stops linking skips its boards, as in `corpus.rs`.

use super::boards::Corpus;

#[rustfmt::skip]
pub const HANDS: Corpus = Corpus {
    sources: &[
        // A discard or an exile from the hand for mana, alone, with `{T}` and a mana cost, or with
        // a sacrifice.
        "ba95f24d-42da-48ce-bcf1-1b7c4b3c45b5", "ba95f24d-42da-48ce-bcf1-1b7c4b3c45b5", "85573cba-07ae-4421-a167-a8569f85c0f7",
        "fbb0f73b-5e30-4632-99c1-e49582e41f8d", "3ea71eed-e1ae-4e28-a4f5-44ff115949f4",
        // A creature sacrificed for mana, basic lands, and a land with an activation condition.
        "e05c6c80-a91a-45e0-b991-0014fd5a6472", "56719f6a-1a6c-4c0a-8d21-18f7d7350b68", "a3fb7228-e76b-4e96-a40e-20b5fed75685",
        "b2c6aa39-2d2a-459c-a555-fb48ba993373", "05d24b0c-904a-46b6-b42a-96a4d91a0dd4", "cfdd5dc6-593e-495a-8cfe-3a56b3c4c7df",
    ],
    spells: &[
        "3212e47a-5492-4c50-9d4a-6ea562f1a6e1", "9ac77cfd-7d78-4c8a-bffc-17649a852114", "342199e0-15b6-4824-83da-25caef2592b3",
        "038c0165-32b6-4e81-8180-604b49905207", "7f46839f-175d-4292-8057-c3e0da206075",
        // An additional cost of one or two discards, retrace and jump-start.
        "1cb0610b-a731-42c2-b93f-0a29f63cebf4", "0f3c3e5f-6af3-4af2-8703-4ccc8ed8f675", "a21c85f3-482b-47e5-9321-0ca21e110bd8",
        "fd51dce2-8e8a-4686-910e-1bbc2825d190",
    ],
    actors: &[
        "a5e3ca74-ec33-4679-9366-8b1a45048783",
        // Abilities that discard a card as a cost.
        "16f75a65-d067-4f79-81b9-833c373cf4d2", "3fafb6b2-5cae-45b6-8550-3ff8daa02802", "120fa67e-e5e0-4c23-9a78-d6171d357aee",
        "00e6808c-1f9e-4b6a-807c-83f433b81a41",
    ],
    escapes: &[],
    yard_mana: &[],
    reducers: &[],
    bare: true,
};
