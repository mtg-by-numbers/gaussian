//! `gx-scenario::run::engine::program::repl`: a def's replacement
//! definitions (`Program::repl_defs`, `Program::has_repl_defs`) and the wrong
//! engines that serve them wrongly (07 "Data"; CR 614.1, 615.1).

use super::super::mutant::Mutation;
use super::ScenarioProgram;
use crate::dsl::Def;
use gx_view::repl_index::{ReplDef, flags, routine};

/// The replacement definitions of def `d` as the mutation leaves them: no
/// replacement at all under `NoReplacements` (no card is a source) and
/// `ProgramReplDefsIgnored` (a program's definitions are dropped), none that
/// prevent under `PreventionIgnored` (CR 615.1) and none that modify an
/// amount under `ModifyIgnored` (CR 614.1a), and no "instead" exile rider under
/// `InsteadIgnored` (CR 614.1a). A fixture, never a game.
pub(super) fn defs(d: &Def, m: Mutation) -> Vec<ReplDef> {
    match m {
        Mutation::NoReplacements | Mutation::ProgramReplDefsIgnored => Vec::new(),
        Mutation::PreventionIgnored => d
            .repl
            .defs
            .iter()
            .copied()
            .filter(|x| x.flags & flags::PREVENTION == 0)
            .collect(),
        Mutation::ModifyIgnored => d
            .repl
            .defs
            .iter()
            .copied()
            .filter(|x| !matches!(routine::form(x.routine), routine::ADD | routine::MULTIPLY))
            .collect(),
        Mutation::InsteadIgnored => d
            .repl
            .defs
            .iter()
            .copied()
            .filter(|x| routine::form(x.routine) != routine::EXILE_RIDER)
            .collect(),
        _ => d.repl.defs.clone(),
    }
}

/// The replacement definitions of face `face` of card `card`: its own row's
/// for face 0, else the def its `back` or `half` names.
pub(super) fn serve(p: &ScenarioProgram, card: u16, face: u8) -> &[ReplDef] {
    p.face_row(card, face)
        .and_then(|r| p.rows.get(r))
        .map_or(&[], |r| &r.repl_defs)
}

/// The replacement a resolution created, served by the creating routine id
/// (`Program::repl_routine`): the `replacement-routine` def whose row the
/// `SHIELD` op staged (D-M1S-3). None under `BodyDefIgnored`, where the served
/// definition is no source (CR 615.1), under `PreventionIgnored` for a
/// prevention def (a prevention effect is no source, CR 615.1), and for a
/// routine no def created.
pub(super) fn routine(p: &ScenarioProgram, routine: u16) -> Option<ReplDef> {
    let def = p.routine_repls.get(&routine).copied()?;
    if p.mutation == Mutation::BodyDefIgnored
        || (p.mutation == Mutation::PreventionIgnored && def.flags & flags::PREVENTION != 0)
    {
        return None;
    }
    Some(def)
}

/// The token card id of rider `rider` of card `card` (`Program::repl_token`;
/// CR 614.1a, 111.1). None under `ExileInsteadNoToken`: the card is exiled and
/// no token is created.
pub(super) fn token(p: &ScenarioProgram, card: u16, rider: u16) -> u16 {
    if p.mutation == Mutation::ExileInsteadNoToken {
        return 0;
    }
    p.face_row(card, 0)
        .and_then(|r| p.rows.get(r))
        .and_then(|r| r.rider_tokens.get(usize::from(rider)))
        .copied()
        .unwrap_or(0)
}
