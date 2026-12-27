//! A split card's face 0 (CR 709.4, 702.102, 702.127): the `split` byte and,
//! with fuse, the spell a fused cast puts on the stack, split out of
//! [`super::faces`].

use gx_ir::ability::Ability;
use gx_ir::card::Card;
use gx_ir::keyword::Keyword;

use super::{MAX_TARGETS, Row};
use crate::filter::Refusal;
use crate::routine;

/// `Row::split`: the card has fuse (CR 702.102a); `gx_view::ce::part::split::FUSE`.
pub const FUSE: u8 = 1;
/// `Row::split`: face 2 has aftermath (CR 702.127a);
/// `gx_view::ce::part::split::AFTERMATH`.
pub const AFTERMATH: u8 = 2;

fn has(c: &Card, k: Keyword) -> bool {
    c.abilities
        .iter()
        .any(|a| matches!(a, Ability::Keyword(x) if *x == k))
}

/// `c` without its Fuse and Aftermath keywords: face-0 facts of a split card
/// (read by [`split_byte`]), which the keyword compiler refuses elsewhere.
pub(super) fn stripped(c: &Card) -> Card {
    let mut c = c.clone();
    c.abilities
        .retain(|a| !matches!(a, Ability::Keyword(Keyword::Fuse | Keyword::Aftermath)));
    c
}

/// Face 0's `split` byte from the halves (CR 702.102a, 702.127a); aftermath
/// belongs on the right half only.
pub(super) fn split_byte(left: &Card, right: &Card) -> Result<u8, Refusal> {
    if has(left, Keyword::Aftermath) {
        return Err("engine:aftermath left half".into());
    }
    Ok(
        (u8::from(has(left, Keyword::Fuse) || has(right, Keyword::Fuse)) * FUSE)
            | (u8::from(has(right, Keyword::Aftermath)) * AFTERMATH),
    )
}

/// CR 702.102b-c: face 0 of a fuse card becomes the spell a fused cast puts
/// on the stack: the left half's target specs then the right's, a lone `RET`
/// (the engine runs each half's own routine) and the larger of the halves'
/// scalar and set register counts. Its cost and types stay the combination's.
pub(super) fn fuse(row: &mut Row, left: &Row, right: &Row) -> Result<(), Refusal> {
    for h in [left, right] {
        if h.modes != 0 || h.x != 0 || h.gift || !h.casting.records.is_empty() {
            return Err("engine:fused spell".into());
        }
        // CR 601.2c: "any number of targets" keeps its picks in a run the fused row does not
        // carry, so its right half would find none of them.
        if h.run_word != 0 || h.counts != 0 {
            return Err("engine:fused target count".into());
        }
    }
    let targets: Vec<_> = left.targets.iter().chain(&right.targets).cloned().collect();
    if targets.len() > MAX_TARGETS {
        return Err("engine:fused targets".into());
    }
    row.targets = targets;
    row.regs =
        (left.regs & 0xf).max(right.regs & 0xf) | ((left.regs >> 4).max(right.regs >> 4) << 4);
    row.ops = routine::assemble_text("RET")?;
    row.adds = Vec::new();
    row.words = Vec::new();
    Ok(())
}
