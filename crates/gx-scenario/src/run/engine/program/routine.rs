//! `gx-scenario::run::engine::program::routine`: a def's effect text as ops
//! and the `regs` byte its text asks for, split out of `program` for the
//! file-length ratchet.

use super::OPS;
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;

/// A routine's `regs` byte (gx-prog `Spell::regs`): one scalar register in
/// the low nibble, and in the high nibble the set registers its text names
/// (`s0` to `s5`), so the `Resolve` frame gets its set tail (02 "Set
/// registers"; without one every set op is refused).
pub(super) fn regs_of(text: Option<&str>) -> u8 {
    let raw = text.unwrap_or("");
    let sets = raw
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter_map(|w| w.strip_prefix('s')?.parse::<u8>().ok())
        .filter(|&i| i < 6)
        .map(|i| i + 1)
        .max()
        .unwrap_or(0);
    // `MANIFEST` `#2` (manifest dread, CR 701.62a) delivers its library pick into `s0`.
    let sets = if raw.contains("MANIFEST") {
        sets.max(1)
    } else {
        sets
    };
    sets << 4 | 1
}

/// A def's effect: `;`-separated assembly, then the zero terminator.
pub(super) fn routine(text: Option<&str>) -> Result<Vec<Op>, String> {
    let mut ops = vec![Op::ZERO; OPS];
    let src = text.unwrap_or("RET").replace(';', "\n");
    let n = assemble(&src, &mut ops).map_err(|e| format!("does: {e:?}"))?;
    ops.truncate(n + 1);
    Ok(ops)
}
