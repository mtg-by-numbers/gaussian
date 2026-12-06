//! Opcode headroom (design: engine headroom, "Headroom check"): the opcode space keeps
//! at least `FLOOR` assignable codes, so a PR that spends the last of them fails here
//! and the space is grown (or the growth is rethought) in the same PR.
//!
//! An opcode is assignable when no op row, no planned op and no retired code holds it,
//! and no deferred block (02 "Op catalogue"; D23, D24) reserves it. Every page of the op
//! word counts (1,024 codes, D27), the holes inside a group's own range as well as the
//! free pages; the deferred blocks on page 3 and the retired codes do not. The counts follow
//! `op::TABLE`, `op::DEFERRED` and `op::FREE`, never a literal.

gx_alloc::install!();

use gx_prog::count::{EXT_SUPERTYPES, FREE_EXT};
use gx_prog::op::{CODES, DEFERRED, FREE, TABLE};

/// Every code of the op word.
const ALL: u16 = CODES as u16;

/// The fewest assignable opcodes the space may hold.
const FLOOR: usize = 16;

/// Codes held without a row in the op table: planned ops (02 "Planned ops": `TALLY`) and
/// retired codes (`REVEAL_UNTIL_REST`). They are not assignable.
const HELD: [u16; 2] = [0xA2, 0xA8];

/// Whether a deferred block (eight codes from its start) reserves `code`.
fn deferred(code: u16) -> bool {
    DEFERRED
        .iter()
        .any(|&(start, _)| (start..=start.saturating_add(7)).contains(&code))
}

fn assignable(code: u16) -> bool {
    !HELD.contains(&code) && !deferred(code) && TABLE.iter().all(|r| r.code as u16 != code)
}

/// A space's name, its free count and its floor.
fn report(space: &str, free: usize, floor: usize) -> String {
    format!("headroom: {space}: {free} free, floor {floor}")
}

#[test]
fn assignable_opcodes_stay_above_the_floor() {
    let free = (0..ALL).filter(|&c| assignable(c)).count();
    assert!(free >= FLOOR, "{}", report("opcodes", free, FLOOR));
}

/// The free pages are assignable codes, so the count above includes them.
#[test]
fn free_pages_are_assignable() {
    for c in FREE.0..=FREE.1 {
        assert!(
            assignable(c),
            "FREE holds code {c:#04x}, which is not assignable"
        );
    }
}

/// The count sees every code: rows, held codes, deferred blocks and free codes add up.
#[test]
fn every_code_has_one_state() {
    let rows = TABLE.len();
    let held = HELD
        .iter()
        .filter(|&&c| TABLE.iter().all(|r| r.code as u16 != c))
        .count();
    let blocks = (0..ALL)
        .filter(|&c| deferred(c) && TABLE.iter().all(|r| r.code as u16 != c) && !HELD.contains(&c))
        .count();
    let free = (0..ALL).filter(|&c| assignable(c)).count();
    assert_eq!(
        rows + held + blocks + free,
        CODES,
        "{}",
        report("opcodes", free, FLOOR)
    );
}

/// The fewest count `ext` bits that stay free.
const EXT_FLOOR: u32 = 1;

/// The count `ext` word (`gx_prog::count`) keeps a free bit, and the used and free bits
/// do not overlap.
#[test]
fn count_ext_bits_stay_above_the_floor() {
    assert_eq!(
        FREE_EXT & EXT_SUPERTYPES,
        0,
        "ext: free and used bits overlap"
    );
    let free = FREE_EXT.count_ones();
    assert!(
        free >= EXT_FLOOR,
        "{}",
        report("count ext", free as usize, EXT_FLOOR as usize)
    );
}
