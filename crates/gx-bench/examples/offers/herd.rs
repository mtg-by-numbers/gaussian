//! `offers --boards --herd`: the card set of the boards whose mana abilities cost only the tap of
//! other permanents, with no `{T}` (#6793; CR 601.2g, 605.3a, 118.3). Most sources can pay that
//! tap or make their own mana, never both. Oracle ids of the pinned release, chosen by payment
//! shape; a card that stops linking skips its boards, as in `corpus.rs`.

use super::boards::Corpus;

#[rustfmt::skip]
pub const HERD: Corpus = Corpus {
    sources: &[
        // The tap of one, two or three permanents of a kind is the whole cost.
        "667c5676-7a18-4fa9-b965-b26797538e23", "667c5676-7a18-4fa9-b965-b26797538e23", "667c5676-7a18-4fa9-b965-b26797538e23",
        "b1266feb-516e-4b44-b750-7988ca6e6e55", "b1266feb-516e-4b44-b750-7988ca6e6e55", "0b7f9c71-6f3c-4056-9bed-04b9f2296f3b",
        "24aaadda-ef1c-44eb-9b01-4847bf454cd5", "48d9747f-f9eb-4f71-93c9-e5151a7ff3ea", "7af1d7f9-058a-4ccb-96b7-fc391b615c09",
        // `{T}` and the tap of another.
        "5e2736e6-b812-43a4-bd79-6f6095344fe1",
        // Creatures of the kinds with `{T}`: green, colourless, any colour, black, two units.
        "3f3b2c10-21f8-4e13-be83-4ef3fa36e123", "68954295-54e3-4303-a6bc-fc4547a4e3a3", "2fcc69ff-8ab5-4e14-afe3-db892049a872",
        "d3a0b660-358c-41bd-9cd2-41fbf3491b1a", "3a48541a-240b-4406-945c-1d0d032eca25", "7b0767b8-b504-456e-93bd-218502f73b3d",
        // Sources that are no creatures: any colour, two units.
        "a2529491-7389-4cfa-92d2-145eda779603", "6ad8011d-3471-4369-9d68-b264cc027487",
        // Creatures of the kinds with no mana ability.
        "da587161-da7e-48ae-8af6-7f02ee71afd8", "e62ec170-c588-41ff-8be8-b05a125693a1", "7663ac7c-1de3-4250-b96a-fae9dbd66a27",
    ],
    spells: &[
        "67a52a74-9474-4f4e-8785-6ff54078a8ca", "22f1a4a4-c423-4d1c-8775-0ed604a9fa51", "bdeb440d-a714-40e8-9038-f651e6ae45fb",
        "da587161-da7e-48ae-8af6-7f02ee71afd8", "5314e57b-107c-4478-9cdb-51d1732f9468", "a35c2e20-eb90-4132-b65f-be1fcb569819",
        "389a9d46-d3fb-47f0-91cd-f6d487636916", "0370afa0-07d3-4787-8a5b-10272cb3a486", "73dc28a7-37ac-4b16-aa00-967c9c44d979",
    ],
    actors: &["7af1d7f9-058a-4ccb-96b7-fc391b615c09", "09aeea91-b1dc-443f-a509-4758f052c0a7"],
    escapes: &[],
    yard_mana: &[],
    reducers: &[],
    bare: false,
};
