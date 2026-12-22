//! `offers --boards --taps`: the card set of the boards whose costs tap other permanents (#6735,
//! #6734; CR 601.2g, 601.2h, 602.2b, 605.3a). Every actor's ability costs mana and taps one or
//! more other permanents, and most sources can pay that tap or be its mana, never both. Oracle
//! ids of the pinned release, chosen by payment shape; a card that stops linking skips its
//! boards, as in `corpus.rs`.

use super::boards::Corpus;

#[rustfmt::skip]
pub const TAPS: Corpus = Corpus {
    sources: &[
        // Creatures with `{T}`: one colour, colourless, two units, any colour, or a sacrifice.
        "069f6530-e65c-4d52-85f3-e0a2acd148c5", "3f3b2c10-21f8-4e13-be83-4ef3fa36e123", "389a9d46-d3fb-47f0-91cd-f6d487636916",
        "6c5cbab6-ee27-46f5-97a7-df85698d1e9f", "0b9a4e06-b21d-4cbe-906f-9dbd08dbe5d3", "165c1b17-2bde-4c96-892d-4a8fdc7a57b7",
        "5e35a7c9-1e6e-41a7-9f59-5ea1bc53bc65", "24472823-d33c-4d96-add1-233116f6f4f7",
        // Lands of the subtype a tap cost names, one of them with such a cost itself.
        "361f534b-39d1-4421-b5a8-d3813c62f86d", "57b37df5-fee4-4720-931f-f0cb0a8b338c", "75b235d3-595a-4859-be45-9559d8445db5",
        "35922a30-6b84-44dd-a2f0-306554a1ae90",
        // Artifacts that are no creatures.
        "c97361b5-af16-4a7b-af85-a429dbaf4ad2", "6ad8011d-3471-4369-9d68-b264cc027487", "376ee366-e082-402f-b4db-6592fcfcacd2",
        "1ce6ae30-33c3-4f05-9286-69b0871b1c2d",
        // Mana abilities that tap another permanent.
        "5e2736e6-b812-43a4-bd79-6f6095344fe1", "152e7e91-4eda-4e72-a9fb-bd5cb2e68239", "0a356d04-2e86-435b-9766-27b93b468a61",
        "7af1d7f9-058a-4ccb-96b7-fc391b615c09",
        // A creature with no mana ability, to pay the taps.
        "ec49dfcf-d16d-4621-af4b-4a6f09043221", "ec49dfcf-d16d-4621-af4b-4a6f09043221",
    ],
    spells: &[
        "68954295-54e3-4303-a6bc-fc4547a4e3a3", "069f6530-e65c-4d52-85f3-e0a2acd148c5", "4aab6794-506f-413c-91e0-d886e0019dce",
        "6c5cbab6-ee27-46f5-97a7-df85698d1e9f", "389a9d46-d3fb-47f0-91cd-f6d487636916",
    ],
    actors: &[
        "0d80841e-7a33-4b7f-b061-fa2f87f596de", "10a52a73-157f-475e-975a-eb00c80573d4", "35922a30-6b84-44dd-a2f0-306554a1ae90",
        "44924f1e-edc4-481b-93f3-78606d4fd691", "488ff0d9-a74c-4ba9-9c10-3aa88230c2bd", "4a2fea39-99d6-4766-9f2c-0a63925349cb",
        "5fc888d1-241f-45e1-9c20-3c5ae0aadc30", "66793ddf-aca3-44cb-8742-4eee178f31c6", "6a4ee425-b3b8-487d-866c-9e2d73682466",
        "915d70ac-46ce-41d0-a137-f17e7aaea87d", "9abf9a0e-8e7d-406b-a01d-d4870b30134e", "9aff3d55-e25d-4f06-a783-c3aa9eb9fd50",
        "a0eb1d5b-2c54-44fa-b7ad-bdd4b1147929", "a6872d7a-b647-4baf-bd1e-06707ccbb71a", "d80d87f5-af9e-404b-88e3-7a4b419dc32c",
        "f746612a-fbed-44ca-b2cc-5928e10cf4bb", "ff99337e-410c-43af-9475-7995d690bcef",
    ],
    escapes: &[],
    yard_mana: &[],
    reducers: &[],
    bare: false,
};
