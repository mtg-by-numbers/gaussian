//! Packing of `Face`'s attachment and landwalk facts into the 4-byte reserve
//! of the 48-byte `02-face` record (02-face.toml; CR 301.5, 301.6, 303.4,
//! 702.5a, 702.14a, 702.16a). Every run is armed: zero allocations.

gx_alloc::install!();

use gx_view::ce::part::{Face, attach};

#[test]
fn a_face_round_trips_through_its_mech_bytes() {
    let armed = gx_alloc::check::arm();
    let enchant = 0x1234u16;
    let protection = 0x1fu8;
    for attach_code in [
        attach::NONE,
        attach::AURA,
        attach::EQUIPMENT,
        attach::FORTIFICATION,
    ] {
        for landwalk in [0b11111u8, 0b10101u8] {
            let expected = [attach_code | (landwalk << 2), 0x34, 0x12, protection];
            let face = Face::default().with_mech_bytes(expected);
            assert_eq!(face.mech_bytes(), expected);
            assert_eq!(face.attach, attach_code);
            assert_eq!(face.landwalk, landwalk);
            assert_eq!(face.enchant, enchant);
            assert_eq!(face.protection, protection);
        }
    }
    assert_eq!(armed.disarm(), 0);
}

#[test]
fn attach_and_landwalk_share_byte_zero_without_overlap() {
    let armed = gx_alloc::check::arm();
    let both = Face {
        attach: attach::FORTIFICATION,
        landwalk: 0b11111,
        ..Face::default()
    };
    assert_eq!(both.mech_bytes()[0], 0b0111_1111);

    let walk_only = Face {
        attach: attach::NONE,
        landwalk: 0b11111,
        ..Face::default()
    };
    assert_eq!(walk_only.mech_bytes()[0], 0b0111_1100);

    // Bit 7 is free and does not leak into landwalk when unpacked.
    let with_free_bit = Face::default().with_mech_bytes([0b1111_1111, 0, 0, 0]);
    assert_eq!(with_free_bit.attach, attach::FORTIFICATION);
    assert_eq!(with_free_bit.landwalk, 0b11111);
    assert_eq!(with_free_bit.mech_bytes()[0], 0b0111_1111);

    assert_eq!(armed.disarm(), 0);
}
