//! A permanent's Class level as the readers of level-gated abilities see it
//! (CR 717.2a, 717.2d).

use crate::ce::part::{Program, level_src};
use crate::repl_index::ReplDef;
use gx_prog::casting::Casting;
use gx_prog::cda::Cda;
use gx_prog::player_rule::PlayerRule;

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
    // Engine point (wrong, CR 717.2a): a cost change works whatever the level of its Class.
    if source == level_src::COST_MOD && gx_state::mutant::on("cost-change-ignores-its-level") {
        return true;
    }
    level == 0 || level >= prog.record_min_level(at.0, at.1, source, i)
}

/// The player rules `list` of the face `at` that function for a permanent with `ctl_base` ([`active`]).
pub fn rules_active<'p>(
    prog: &dyn Program,
    ctl_base: u8,
    at: (u16, u8),
    list: &'p [PlayerRule],
) -> &'p [PlayerRule] {
    if gx_state::mutant::on("player-rule-ignores-its-gate") {
        return list;
    }
    active(prog, ctl_base, (at, level_src::PLAYER_RULE), list)
}

/// The replacement definitions `list` of the face `at` that function for an object with `ctl_base`
/// ([`active`]).
#[inline]
pub fn repl_active<'p>(
    prog: &dyn Program,
    ctl_base: u8,
    at: (u16, u8),
    list: &'p [ReplDef],
) -> &'p [ReplDef] {
    // Engine point (wrong, CR 717.2a): a replacement works whatever the level of its Class.
    if list.is_empty() || gx_state::mutant::on("replacement-ignores-its-gate") {
        return list;
    }
    active(prog, ctl_base, (at, level_src::REPLACEMENT), list)
}

/// The records of `list`, the `source` list ([`level_src`]) of the face `at`, that function for an object
/// with `ctl_base` (CR 717.2a, 717.2d, 720.3c): those before the first one whose level is not reached or
/// whose Case is not solved. The gates of such a list never go down.
fn active<'p, T>(
    prog: &dyn Program,
    ctl_base: u8,
    (at, source): ((u16, u8), u8),
    list: &'p [T],
) -> &'p [T] {
    if list.is_empty() || !(prog.has_class_levels() || prog.has_cases()) {
        return list;
    }
    let level = gx_state::event::emit::class_level(ctl_base);
    let works = |i: u8| match prog.record_min_level(at.0, at.1, source, i) {
        level_src::SOLVED => gx_state::event::emit::is_solved(ctl_base),
        min => level >= min,
    };
    let n = (0u8..).zip(list).take_while(|&(i, _)| works(i)).count();
    list.get(..n).unwrap_or(list)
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
