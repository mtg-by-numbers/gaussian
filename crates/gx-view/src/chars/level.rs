//! A permanent's Class level as the readers of level-gated abilities see it
//! (CR 717.2a, 717.2d).

use crate::ce::part::{Program, level_src};
use gx_prog::casting::Casting;
use gx_prog::cda::Cda;

/// The Class level the abilities of a slot with `ctl_base` are gated at: its
/// level (1 when none is set, CR 717.2d; a card off the battlefield has none,
/// CR 400.7), or 0 for a program with no Class level, which gates nothing.
/// Cost: one program read.
pub fn level_of(prog: &dyn Program, ctl_base: u8) -> u8 {
    if prog.has_class_levels() {
        let level = gx_state::event::emit::class_level(ctl_base);
        // Engine point (CR 717.2d): a permanent with no level set is no level at
        // all, and every ability it has works.
        if level == 1 && gx_state::mutant::on("levelless-class-has-every-ability") {
            return 0;
        }
        level
    } else {
        0
    }
}

/// Whether record `i` of the `source` list ([`level_src`]) of `(card, face)`
/// functions for an object at `level` ([`level_of`]): its minimum level is
/// met, or the program has none (`level` 0).
pub fn record_active(prog: &dyn Program, level: u8, at: (u16, u8), source: u8, i: u8) -> bool {
    level == 0 || level >= prog.record_min_level(at.0, at.1, source, i)
}

/// The casting records of `(card, face)` that function for an object not on
/// the battlefield, which has no Class level (CR 400.7, 717.2d): the ones
/// with no level requirement above 1.
pub fn casting_active(
    prog: &dyn Program,
    card: u16,
    face: u8,
) -> impl Iterator<Item = &Casting> + '_ {
    let level = level_of(prog, 0);
    let at = (card, face);
    (0u8..)
        .zip(prog.casting(card, face))
        .filter(move |&(i, _)| record_active(prog, level, at, level_src::CASTING, i))
        .map(|(_, c)| c)
}

/// The characteristic-defining abilities of `(card, face)` that function for
/// an object at `level` ([`level_of`]), as the layer walk reads them
/// (CR 604.3, 613.3).
pub fn cda_active(
    prog: &dyn Program,
    level: u8,
    (card, face): (u16, u8),
) -> impl Iterator<Item = &Cda> + '_ {
    (0u8..)
        .zip(prog.cda(card, face))
        .filter(move |&(i, _)| record_active(prog, level, (card, face), level_src::CDA, i))
        .map(|(_, c)| c)
}
