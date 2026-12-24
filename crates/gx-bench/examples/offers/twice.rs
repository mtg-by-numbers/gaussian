//! `offers --boards --twice-yard|--twice-life|--twice-fed|--twice-tap|--twice-eased`: the card sets of the boards
//! on which one thing could be counted for two costs of a payment (CR 118.3, 119.4, 601.2g,
//! 601.2h): a graveyard or hand card for a mana ability and for the play's own cost (#6755), life
//! for both (#6761), a creature with restricted mana that feeds a mana ability and helps to pay
//! (#6763), one creature for two taps (#6588), and each of them at a price that a target lowers. Oracle ids of the pinned release, chosen by
//! payment shape; a card that stops linking skips its boards, as in `corpus.rs`.

use super::boards::Corpus;

/// Mana abilities that take a card of the graveyard or the hand, and plays that take one too.
#[rustfmt::skip]
pub const YARD: Corpus = Corpus {
    sources: &[
        // An exile from the graveyard with `{T}`; a discard or an exile from the hand.
        "9a39ca64-e1a9-42ef-8efd-6aa3edde3d93", "9a39ca64-e1a9-42ef-8efd-6aa3edde3d93", "f35aa497-bd0f-4642-8713-820b9f014da5",
        "ba95f24d-42da-48ce-bcf1-1b7c4b3c45b5", "85573cba-07ae-4421-a167-a8569f85c0f7", "fbb0f73b-5e30-4632-99c1-e49582e41f8d",
        "56719f6a-1a6c-4c0a-8d21-18f7d7350b68", "a3fb7228-e76b-4e96-a40e-20b5fed75685", "b2c6aa39-2d2a-459c-a555-fb48ba993373",
    ],
    spells: &[
        // An additional cost of creature cards in the graveyard, and of one or two discards.
        "03025ec0-75fe-439d-b0c1-9bdb0f0ff336", "10fd868f-45b3-4e2f-89d9-5c0b8a92f9fe", "200bbf1d-835d-4d61-a6ab-a0b2abfbed79",
        "203365d4-4793-47af-840e-418bd5569d50", "51f1ceb9-2305-4a4e-b422-7dd7f8deef98",
        "1cb0610b-a731-42c2-b93f-0a29f63cebf4", "0f3c3e5f-6af3-4af2-8703-4ccc8ed8f675", "4f65e6a9-0d90-44b9-9b76-00814db2dbd8",
        // Delve.
        "2da7f1b7-316b-4e8e-9fa3-5880b258d601", "40e5b83e-5f53-4b15-8bfd-c0c0b8355a6f", "315772f2-abd2-4681-b8c8-1db4b0ccbbcd",
        "000d5588-5a4c-434e-988d-396632ade42c",
    ],
    actors: &[
        "e5c15ef5-6795-40c2-a131-a73f74142314", "0a85402a-e3be-4ebb-8001-9d9a20dde7e8", "01d4c859-8b15-4567-a2c4-70a30c709999",
        "0859d16e-2a1f-4b48-8687-99af8a8bdb38", "3fafb6b2-5cae-45b6-8550-3ff8daa02802", "120fa67e-e5e0-4c23-9a78-d6171d357aee",
    ],
    escapes: &[],
    yard_mana: &[],
    reducers: &[],
    bare: true,
};

/// Mana abilities that cost life, and plays that cost life: an additional cost, a Phyrexian symbol,
/// an ability's own cost.
#[rustfmt::skip]
pub const LIFE: Corpus = Corpus {
    sources: &[
        "026f4a4b-eedd-44e1-9d37-ca4fb8d6db98", "262a5d83-506c-4781-9bc9-1a2b5d83955c", "8ed932ff-986c-4592-ad70-53b3fac80d69",
        "d0ee5bdc-2b69-4b73-9a20-ffcc18783b29", "995c8dac-fd27-468a-abd4-02372cf0c850",
        "351091cb-1263-4202-9447-021c6019cff1", "6abf433e-27da-4abb-b262-3af792a1db23", "695ce90b-a5a2-4d8c-ac05-07f04010603e",
        "6766c5e4-baa7-4db4-a900-c08fbcd98f5d", "2cc8c24f-cca8-462c-a5ad-1f8662e69a8a", "49f92c0b-16ac-4cf0-8ec3-e3638990ee75",
        "56719f6a-1a6c-4c0a-8d21-18f7d7350b68", "a3fb7228-e76b-4e96-a40e-20b5fed75685",
    ],
    spells: &[
        "6d87415b-0618-48e1-9510-320c4611ecda", "a9e33138-e1c0-4b69-b868-1ce8493c073d",
        "1d67f5ff-1fce-45e5-b6a1-416c569351e2",
        "45f2af87-0235-49f8-a63d-370faff3a097", "487382ea-0050-4a3f-bcf6-0ce41d6f4ebf", "64cf5d59-7bcd-4b0b-a160-c8468d4c0f60",
        "66442396-f804-47f3-8daa-0d43d8cfb482", "9afb3b6e-4909-4efa-aa79-81c0229411c9",
        "6143073f-4110-4a37-bc0c-89fbda2fc839",
    ],
    actors: &[
        "1ff62220-be95-4901-b8d8-812b9a1a1b0a", "320820e4-3c7e-4e4d-b23c-63bf13a68e73",
        "5bf93d4f-be59-4aa7-83d5-7c35d1f07fae", "647ca69e-cc01-4b2b-b376-bee2a98331e8", "63788566-e25a-44bb-bb55-197e1b93b3e8",
        "0e8ae1f7-8926-414a-8434-db0b0f877505",
    ],
    escapes: &[],
    yard_mana: &[],
    reducers: &[],
    bare: true,
};

/// Creatures whose mana only pays for some things, mana abilities that cost mana, and convoke.
#[rustfmt::skip]
pub const FED: Corpus = Corpus {
    sources: &[
        "215fd0b4-5817-4335-a0ed-1694e44bde41", "215fd0b4-5817-4335-a0ed-1694e44bde41",
        "600e1093-5619-49b3-b193-bd263e4fde33", "045488b3-0206-4dcd-91ab-59ec542f06c0",
        "1d07856b-d9ef-418c-bd06-3888dbcaddf4",
        // Filters.
        "0a28dff0-2bd6-4105-b73a-b6c4735833fd", "23bbd091-f6ff-4514-97aa-42c08164b4eb", "1436dd81-496e-42a5-b210-fb5b9cdf073f",
        "44503105-3e13-408d-a44f-37d503c61d72", "1f085c2d-bd1b-4889-882f-367e0e970f44", "84a666a0-e453-4b34-815c-48dbfc9b4f4b",
        "56719f6a-1a6c-4c0a-8d21-18f7d7350b68", "ec49dfcf-d16d-4621-af4b-4a6f09043221",
    ],
    spells: &[
        "5307a61f-2142-4e12-8329-ceb729f6eb79", "072288da-5ba0-4176-b0e6-b3e43ecab2ec", "0a2e2d97-1348-4fa6-ad94-4da23ad8f43b",
        "132c8a62-00bc-4b89-b775-099d8909f200", "17bd7ef7-8b4b-4a2d-a667-c751e10e2a47", "1800ae74-0b54-4547-ab8f-ea61418d73e8",
        "2249001c-08d5-4c0a-86f8-d97519a39f37", "3b91dc3e-46ef-4a68-829f-ef7d79598cf7", "361b0d7f-1e43-45c5-92c2-92baacaf326f",
        "254f133a-eee5-48b9-b19f-110555e49300",
    ],
    actors: &["02dbb6f8-ef84-4156-87dc-34033e64fdb7"],
    escapes: &[],
    yard_mana: &[],
    reducers: &[],
    bare: true,
};

/// Mana abilities that tap another creature, and convoke, which taps creatures too.
#[rustfmt::skip]
pub const TAP: Corpus = Corpus {
    sources: &[
        "5e2736e6-b812-43a4-bd79-6f6095344fe1", "5e2736e6-b812-43a4-bd79-6f6095344fe1", "1420b7db-859b-4ad5-9844-10413cc70478",
        "0a356d04-2e86-435b-9766-27b93b468a61", "bdeb440d-a714-40e8-9038-f651e6ae45fb", "7346c266-19d8-4432-acf5-f00aff074ad5",
        "152e7e91-4eda-4e72-a9fb-bd5cb2e68239", "b1266feb-516e-4b44-b750-7988ca6e6e55", "48d9747f-f9eb-4f71-93c9-e5151a7ff3ea",
        // Creatures with `{T}`: green, colourless, only for abilities; and one with no mana ability.
        "3f3b2c10-21f8-4e13-be83-4ef3fa36e123", "68954295-54e3-4303-a6bc-fc4547a4e3a3",
        "ec49dfcf-d16d-4621-af4b-4a6f09043221", "56719f6a-1a6c-4c0a-8d21-18f7d7350b68",
    ],
    spells: &[
        "072288da-5ba0-4176-b0e6-b3e43ecab2ec", "0a2e2d97-1348-4fa6-ad94-4da23ad8f43b", "17bd7ef7-8b4b-4a2d-a667-c751e10e2a47",
        "1800ae74-0b54-4547-ab8f-ea61418d73e8", "2249001c-08d5-4c0a-86f8-d97519a39f37", "361b0d7f-1e43-45c5-92c2-92baacaf326f",
        "68954295-54e3-4303-a6bc-fc4547a4e3a3", "3f3b2c10-21f8-4e13-be83-4ef3fa36e123",
    ],
    actors: &["0d80841e-7a33-4b7f-b061-fa2f87f596de", "02dbb6f8-ef84-4156-87dc-34033e64fdb7"],
    escapes: &[],
    yard_mana: &[],
    reducers: &[],
    bare: true,
};

/// The four shapes, with a creature that makes a spell cost less for a creature target (CR 601.2f).
#[rustfmt::skip]
pub const EASED: Corpus = Corpus {
    sources: &[
        "e233cb5b-7237-4271-8157-9179cc897b6c", "e233cb5b-7237-4271-8157-9179cc897b6c", "e233cb5b-7237-4271-8157-9179cc897b6c",
        "e233cb5b-7237-4271-8157-9179cc897b6c",
        // Mana for life, for a card of the hand or graveyard, through a filter, for a creature tapped.
        "d0ee5bdc-2b69-4b73-9a20-ffcc18783b29", "d0ee5bdc-2b69-4b73-9a20-ffcc18783b29", "9a39ca64-e1a9-42ef-8efd-6aa3edde3d93",
        "ba95f24d-42da-48ce-bcf1-1b7c4b3c45b5", "84a666a0-e453-4b34-815c-48dbfc9b4f4b", "5e2736e6-b812-43a4-bd79-6f6095344fe1",
        "56719f6a-1a6c-4c0a-8d21-18f7d7350b68", "a3fb7228-e76b-4e96-a40e-20b5fed75685",
    ],
    spells: &[
        "a9e33138-e1c0-4b69-b868-1ce8493c073d", "a9e33138-e1c0-4b69-b868-1ce8493c073d", "d7f25f7f-3fa2-47ba-be33-ba0b08f26c94",
        "d7f25f7f-3fa2-47ba-be33-ba0b08f26c94", "2249001c-08d5-4c0a-86f8-d97519a39f37", "361b0d7f-1e43-45c5-92c2-92baacaf326f",
        "5307a61f-2142-4e12-8329-ceb729f6eb79", "072288da-5ba0-4176-b0e6-b3e43ecab2ec", "2da7f1b7-316b-4e8e-9fa3-5880b258d601",
        "40e5b83e-5f53-4b15-8bfd-c0c0b8355a6f",
    ],
    actors: &["1ff62220-be95-4901-b8d8-812b9a1a1b0a"],
    escapes: &[],
    yard_mana: &[],
    reducers: &[],
    bare: true,
};
