//! `plan::assign` keeps chosen flexible candidates aligned with the supply's
//! flexible units (CR 106.5, 601.2g): a chosen flexible yield with no mana-type
//! bit adds no unit, so it is assigned no type and the next candidate gets the
//! type its own unit was assigned. Every call is armed: zero allocations.

gx_alloc::install!();

use gx_core::control::cast::autopay::plan::{self, Cand, Yield};
use gx_state::event::mana;

/// `{G}`.
const COST_G: [u8; 8] = [0, 0, 0, 0, 1, 0, 0, 0];
const R: u8 = 1 << 3;
const G: u8 = 1 << 4;
const GREEN: u8 = 4;

/// A flexible candidate with its mask as given (no type-bit masking, as a
/// caller building the `Yield` itself may pass).
fn raw_flex(key: u32, mask: u8) -> Cand {
    Cand {
        key,
        creature: false,
        yield_: Yield::Flex {
            rest: mana::key(0, 0, mana::GENERIC) & 0xf0ff,
            mask,
            abil: [0, 1, 2, 3, 4, 5],
        },
    }
}

fn assign(cands: &[Cand]) -> [u8; 2] {
    let pool = [0u32; mana::CELLS];
    let chosen = [true, true];
    let mut ty = [0u8; 2];
    let armed = gx_alloc::check::arm();
    let ok = plan::assign(&pool, &COST_G, cands, &chosen, &mut ty);
    assert_eq!(armed.disarm(), 0, "assign allocated");
    assert!(ok, "the chosen set pays {{G}}");
    ty
}

/// CR 106.5, 601.2g: a zero-mask flexible candidate before an `{R|G}` one:
/// the zero-mask one gets no type and the `{R|G}` one pays `{G}`.
#[test]
fn a_zero_mask_flex_candidate_keeps_no_type() {
    assert_eq!(
        assign(&[raw_flex(10, 0), raw_flex(20, R | G)]),
        [mana::NO_TYPE, GREEN]
    );
}

/// CR 106.5: a mask bit past the mana types (`0x40`) names no type: that
/// candidate adds nothing and gets no type.
#[test]
fn a_mask_with_no_type_bit_gives_no_type() {
    assert_eq!(
        assign(&[raw_flex(10, 0x40), raw_flex(20, G)]),
        [mana::NO_TYPE, GREEN]
    );
}
