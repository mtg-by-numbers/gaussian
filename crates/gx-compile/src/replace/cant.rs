//! `gx-compile::replace::cant`: which definitions say that an event a cost may hold can't happen (CR 614.17,
//! 614.17b), and the statics that say a player can't gain life or draw cards (CR 101.2, 119.7, 121.3).

use super::{ENTER, ReplDef, class, filter, kind, qual, routine};
use crate::filter::Refusal;
use gx_ir::change::Change;
use gx_ir::filter::{PlayerRef, PlayerSet};
use gx_ir::statics::{Scope, StaticAbility};

impl ReplDef {
    /// Whether it says that an object can't move out of the zone it is in
    /// ("can't be sacrificed", CR 614.17), and not only that it can't enter; or
    /// that counters can't be put or removed. A cost may hold any of these events.
    pub fn cant_move(&self) -> bool {
        let moves = self.kind == kind::ZONE_MOVE && self.zq != ENTER;
        let counters = matches!(self.kind, kind::ADD_COUNTERS | kind::REMOVE_COUNTERS);
        self.class == class::CANT && (moves || counters)
    }
}

/// Compiles "`players` can't gain life" and "`players` can't draw cards" (CR 101.2, 119.7,
/// 121.3): one row of the can't class for each change that drops the life gain or the one draw
/// (CR 121.2) whatever would cause it. `Ok(false)` when no change of the static is one; a
/// condition, another subject or a change of another kind beside it refuses.
pub(crate) fn seat_event(s: &StaticAbility, out: &mut Vec<ReplDef>) -> Result<bool, Refusal> {
    let kind_of = |c: &Change| match c {
        Change::NoLifeGain => Some(kind::GAIN_LIFE),
        Change::NoDraws => Some(kind::DRAW),
        _ => None,
    };
    if !s.changes.iter().any(|c| kind_of(c).is_some()) {
        return Ok(false);
    }
    if s.cond.is_some() {
        return Err("engine:player can't condition".into());
    }
    let affected = match &s.scope {
        // Wrong compile (scenario mutant `PlayerCantHitsEveryPlayer`): the players are not read.
        Scope::Players(_) if crate::toggle::on("player-cant-hits-every-player") => filter::ANY,
        Scope::Players(PlayerSet::All) => filter::ANY,
        Scope::Players(PlayerSet::One(PlayerRef::You)) => filter::YOU,
        Scope::Players(PlayerSet::Opponents(PlayerRef::You)) => filter::OPPONENT,
        _ => return Err("engine:player can't scope".into()),
    };
    for c in &s.changes {
        let kind = kind_of(c).ok_or("engine:player can't change")?;
        // Wrong compile (scenario mutant `PlayerCantDrawDropped`): the draw happens.
        if kind == kind::DRAW && crate::toggle::on("player-cant-draw-dropped") {
            continue;
        }
        out.push(ReplDef {
            kind,
            zq: 0,
            qualifier: qual::ANY,
            class: class::CANT,
            flags: 0,
            routine: routine::code(routine::DROP, 0),
            affected,
            source: filter::ANY,
        });
    }
    Ok(true)
}
