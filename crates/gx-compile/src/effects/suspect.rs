//! `gx-compile::effects::suspect`: the parts of the effect a suspect makes (CR 701.60a, 701.60c).
//!
//! `KeywordAct::Suspect` makes one record per object (`routine::keyword_act::suspect`) of two
//! marked parts: menace, then "can't block". `gx-core::exec::effect` reads the marker: it makes no
//! record for an object that has one (CR 701.60d) or that is not on the battlefield (CR 701.60b), and
//! `UNDESIGNATE o, OBJ_SUSPECT` ends it.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::{EffectPart, Op};
use crate::rule::Suspect;
use gx_ir::effect::{Effect, KeywordAct};

/// The parts of `e` when it suspects, else `None`.
pub(super) fn parts(e: &Effect) -> Option<Vec<EffectPart>> {
    let Effect::KeywordAct(a) = e else {
        return None;
    };
    if !matches!(**a, KeywordAct::Suspect(_)) {
        return None;
    }
    let first = if crate::toggle::on("suspect-real-unmarked") {
        Suspect::Unmarked
    } else {
        Suspect::Menace
    };
    let mut v = vec![EffectPart::new(Op::Suspect(first), false)];
    // Wrong compile: the suspected creature may still block.
    if !crate::toggle::on("suspect-real-blocks") {
        v.push(EffectPart::new(Op::Suspect(Suspect::CantBlock), false));
    }
    Some(v)
}
