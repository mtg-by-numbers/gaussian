//! A changeling spell's payment mask admits mana limited to any chosen creature
//! type (CR 702.73a, 106.6): `control::admit::frame_mask` is the rule the plan of
//! a payment shares with the listing.

gx_alloc::install!();

use gx_compile::layout::types;
use gx_core::control::admit::frame_mask;
use gx_core::control::{FrameKind, FrameRef};
use gx_core::mana::admits;
use gx_state::event::mana::{GENERIC, OF_TYPE, key};
use gx_state::store::d01_store_identity_zones::Slot;
use gx_view::ce::part::{Face, Program};
use gx_view::chars::kw;

/// A program whose one card is a changeling creature with no printed creature
/// type, with mana limited to a chosen creature type.
struct Changeling;

impl Program for Changeling {
    fn face(&self, _: u16, _: u8) -> Face {
        Face {
            types: types::CREATURE,
            keywords: kw::CHANGELING,
            ..Face::default()
        }
    }
    fn chosen_type_mana(&self) -> bool {
        true
    }
    fn creature_rank(&self, id: u16) -> u8 {
        id as u8
    }
}

#[test]
fn a_changeling_spell_admits_every_chosen_type() {
    // The cast of the card in slot 0.
    let f = FrameRef {
        at: 0,
        kind: FrameKind::Cast,
        flags: 0,
        size: 0,
        pc: 0,
        below: 0,
    };
    let m = frame_mask(&Changeling, (2, &[Slot::ZERO], &[0; 128]), None, f, 0).unwrap();
    for rank in [1u8, 7, 100] {
        assert!(admits(m, key(rank, 5, OF_TYPE | GENERIC)), "rank {rank}");
    }
}
