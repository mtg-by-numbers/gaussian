//! Verifies that `gx_ir::card::Layout` discriminants match the
//! `gx_view::ce::part::layout` constants named in its doc comment (CR 709 to
//! 723; 02-card-def.toml `layout`). Every run is armed: zero allocations.

gx_alloc::install!();

use gx_ir::card::Layout;
use gx_view::ce::part::layout;

const ALL_LAYOUTS: [Layout; 16] = [
    Layout::Normal,
    Layout::Split,
    Layout::Flip,
    Layout::Transforming,
    Layout::Modal,
    Layout::Meld,
    Layout::Adventure,
    Layout::Prototype,
    Layout::Class,
    Layout::Case,
    Layout::Omen,
    Layout::Station,
    Layout::Prepare,
    Layout::Room,
    Layout::Bestow,
    Layout::Mutate,
];

/// Exhaustive mapping from `gx_ir::card::Layout` to `gx_view::ce::part::layout`
/// so adding a new IR layout variant fails to compile until checked here.
const fn program_code(l: Layout) -> u8 {
    match l {
        Layout::Normal => layout::NORMAL,
        Layout::Split => layout::SPLIT,
        Layout::Flip => layout::FLIP,
        Layout::Transforming => layout::TRANSFORMING,
        Layout::Modal => layout::MODAL,
        Layout::Meld => layout::MELD,
        Layout::Adventure => layout::ADVENTURE,
        Layout::Prototype => layout::PROTOTYPE,
        Layout::Class => layout::CLASS,
        Layout::Case => layout::CASE,
        Layout::Omen => layout::OMEN,
        Layout::Station => layout::STATION,
        Layout::Prepare => layout::PREPARE,
        Layout::Room => layout::ROOM,
        Layout::Bestow => layout::BESTOW,
        Layout::Mutate => layout::MUTATE,
    }
}

#[test]
fn layout_discriminants_match_program_codes() {
    let armed = gx_alloc::check::arm();
    assert_eq!(Layout::default(), Layout::Normal);
    let mut seen = 0u32;
    for l in ALL_LAYOUTS {
        let code = program_code(l);
        assert_eq!(l as u8, code, "discriminant mismatch for {l:?}");
        let bit = 1u32 << code;
        assert_eq!(seen & bit, 0, "duplicate program code {code} for {l:?}");
        seen |= bit;
    }
    assert_eq!(seen, (1u32 << ALL_LAYOUTS.len()) - 1);
    assert_eq!(armed.disarm(), 0);
}
