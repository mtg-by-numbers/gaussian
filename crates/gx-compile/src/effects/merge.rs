//! `gx-compile::effects::merge`: the parts of one resolved effect, merged (CR 613.1f).
//!
//! Design: [06-layers.md](../../../../docs/hld/06-layers.md).

use super::{EffectPart, Op};

/// `out` with its plain keyword grants (CR 613.1f) as one part: a part holds
/// any number of signature keyword bits, so "gains flying, indestructible and
/// haste" is one layer-6 part, not three. A grant with a payload in the high
/// bits (protection's quality, a landwalk byte) stays a part of its own.
pub(super) fn keywords(out: Vec<EffectPart>) -> Vec<EffectPart> {
    let plain = |p: &EffectPart| {
        matches!(p.op, Op::AddKeywords(m) if m >> 48 == 0)
            && !p.from_regs
            && p.live.is_none()
            && p.block.is_none()
    };
    let mut kept: Vec<EffectPart> = Vec::with_capacity(out.len());
    for p in out {
        if plain(&p)
            && let Op::AddKeywords(m) = p.op
            && let Some(at) = kept.iter().position(plain)
            && let Op::AddKeywords(ref mut into) = kept[at].op
        {
            *into |= m;
            continue;
        }
        kept.push(p);
    }
    kept
}
