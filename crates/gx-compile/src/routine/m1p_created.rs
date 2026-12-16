//! `gx-compile::routine::m1p_created`: the M1P-7 lane's compile path (CR 510.2,
//! 614.1a, 614.6, 615.1, 615.1a, 615.3). A replacement a resolving spell or
//! ability creates for the turn is a body shield row (07 "Body shield rows",
//! D-M1S-3): the routine stages `SHIELD recipient, #SHIELD_ALL, #idx`, and the
//! program serves the row's definition through `Program::repl_routine_at`.
//!
//! - [`Effect::PreventToObject`]: when its set is a battlefield filter with a
//!   live `repl_index::filter` code (`CREATURE`, `CREATURE_YOU`,
//!   `OPPONENT_CREATURE`, `YOUR_OBJECT`, `OPPONENT_NONTOKEN_CREATURE`,
//!   `OPPONENT_OWNED_NONTOKEN_CREATURE`), stages one row keyed to
//!   `ctx.controller` so permanents entering later in the turn are covered
//!   (CR 615.1, 615.3); otherwise stages one `filter::SELF` row per object in
//!   the set (incarnation-keyed, CR 400.7).
//! - [`Effect::PreventToPlayers`]: stages one `filter::SELF` prevention row per
//!   seat in `players` (CR 615.1, 615.1a, 510.2).
//! - [`Effect::DieExileThisTurn`]: stages one `filter::SELF` die-to-exile
//!   redirect row per object in the set (CR 614.1a, 614.6).
//! - [`Effect::DieExileMatching`]: stages one live filtered die-to-exile
//!   redirect row keyed to `ctx.controller`, covering permanents that enter
//!   later in the turn (CR 614.1a, 614.6).
//!
//! Every row ends at cleanup (CR 514.2, `shield_dur::END_OF_TURN`).

use crate::filter::Refusal;
use crate::replace::{self, ReplDef, class, filter, flags, kind, qual, routine};
use crate::routine::{Compiled, Text, each_obj, each_seat};
use gx_ir::effect::Effect;
use gx_ir::filter::{CardType, Colour, Filter, ObjSet, PlayerRef, PlayerSet, Relation, Zone};

/// `remaining` of a shield that applies without bound (07-shield.toml).
const SHIELD_ALL: u16 = crate::routine::shield::SHIELD_ALL;

/// Compiles a created replacement/prevention effect into `SHIELD` ops and
/// appends its [`ReplDef`] to `c.created`.
pub(crate) fn line(e: &Effect, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    let alone = t.batched;
    match e {
        // CR 603.2h: the once-each-turn action is the flow family's.
        Effect::MayOnceEachTurn(_) | Effect::MayCast(_) => crate::routine::flow::line(e, c, t),
        Effect::CreateTokenCopiesEach(k) => crate::routine::m1p::copytok::each(k, c, t),
        Effect::LookAtTop { whose, n } => crate::routine::m1p::look::look_top(whose, n, c, t),
        Effect::LookAtHand(whose) => crate::routine::m1p::look::look_hand(whose, c, t),
        Effect::GainControlThen(..) => crate::routine::seam::line(e, c, t),
        Effect::DieExileThisTurn(set) => {
            let idx = c.push_shield(die_exile_def(filter::SELF))?;
            each_obj(set, alone, false, t, c, |o| {
                format!("SHIELD {o}, #{SHIELD_ALL}, #{idx}")
            })
        }
        Effect::LeaveExileNext(set) => {
            // Wrong compile (scenario mutant `NextLeaveExileDiesOnly`): watches
            // only `ZoneClass::Die`, missing hand/library/other departures (CR 614.1, 614.6).
            let zq = if crate::toggle::on("leave-exile-next-dies-only") {
                replace::DIE
            } else {
                replace::LEAVE_NON_EXILE
            };
            // Wrong compile (scenario mutant `NextLeaveExileAnyObject`): drops
            // `filter::SELF` to `filter::ANY`, exiling other departing permanents (CR 614.1, 400.7).
            let affected = if crate::toggle::on("leave-exile-next-any-object") {
                filter::ANY
            } else {
                filter::SELF
            };
            let idx = c.push_shield(leave_exile_def(zq, affected))?;
            each_obj(set, alone, false, t, c, |o| {
                format!("SHIELD {o}, #1, #{idx}")
            })
        }
        Effect::DieExileMatching { objects } => {
            let affected = live_affected(objects, true).ok_or("engine:die exile filter")?;
            let idx = c.push_shield(die_exile_def(affected))?;
            t.lines
                .push(format!("SHIELD ctx.controller, #{SHIELD_ALL}, #{idx}"));
            Ok(())
        }
        Effect::PreventToObject(x) => {
            if let ObjSet::Zone {
                zone: Zone::Battlefield,
                players: None,
                filter: f,
            } = &x.set
                && let Some(affected) = live_affected(f, false)
            {
                let idx = c.push_shield(prevent_def(x.combat_only, affected, filter::ANY))?;
                t.lines
                    .push(format!("SHIELD ctx.controller, #{SHIELD_ALL}, #{idx}"));
                return Ok(());
            }
            let idx = c.push_shield(prevent_def(x.combat_only, filter::SELF, filter::ANY))?;
            each_obj(&x.set, alone, false, t, c, |o| {
                format!("SHIELD {o}, #{SHIELD_ALL}, #{idx}")
            })
        }
        Effect::PreventToPlayers {
            players,
            sources,
            combat_only,
        } => {
            let source = player_source(sources, players)?;
            let idx = c.push_shield(prevent_def(*combat_only, filter::SELF, source))?;
            each_seat(players, alone, t, |s| {
                format!("SHIELD {s}, #{SHIELD_ALL}, #{idx}")
            })
        }
        _ => Err("compile:not an m1p line".into()),
    }
}

/// Damage-prevention [`ReplDef`] with the given combat qualifier, affected
/// filter, and source filter (CR 510.2, 615.1, 615.1a).
const fn prevent_def(combat_only: bool, affected: u16, source: u16) -> ReplDef {
    ReplDef {
        kind: kind::DAMAGE_DEALT,
        zq: 0,
        qualifier: if combat_only { qual::COMBAT } else { qual::ANY },
        class: class::OTHER,
        flags: flags::PREVENTION,
        routine: routine::code(routine::SHIELD, 0),
        affected,
        source,
    }
}

/// Die-to-exile redirect [`ReplDef`] with the given affected filter
/// (CR 614.1a, 614.6).
const fn die_exile_def(affected: u16) -> ReplDef {
    ReplDef {
        kind: kind::ZONE_MOVE,
        zq: replace::DIE,
        qualifier: qual::ANY,
        class: class::OTHER,
        flags: 0,
        routine: routine::code(routine::REDIRECT, routine::ZONE_EXILE),
        affected,
        source: filter::ANY,
    }
}

/// Leave-the-battlefield-to-exile redirect [`ReplDef`] (CR 614.1, 614.5, 614.6).
const fn leave_exile_def(zq: u16, affected: u16) -> ReplDef {
    ReplDef {
        kind: kind::ZONE_MOVE,
        zq,
        qualifier: qual::ANY,
        class: class::OTHER,
        flags: 0,
        routine: routine::code(routine::REDIRECT, routine::ZONE_EXILE),
        affected,
        source: filter::ANY,
    }
}

/// Maps a live battlefield permanent filter to its `repl_index::filter`
/// affected code (CR 614.1a, 615.1a). `allow_any` permits `filter::ANY`
/// (valid for `ZoneClass::Die`, which fires only on permanents; not for
/// `DamageDealt`, where `ANY` would also match players).
fn live_affected(f: &Filter, allow_any: bool) -> Option<u16> {
    let parts: &[Filter] = match f {
        Filter::AllOf(v) => v.as_slice(),
        other => core::slice::from_ref(other),
    };
    let (mut creature, mut ctl, mut owner_opp, mut not_token) = (false, None, false, false);
    for p in parts {
        match p {
            Filter::Any | Filter::Permanent => {}
            Filter::Type(CardType::Creature) => creature = true,
            Filter::Controller(r @ (Relation::You | Relation::Opponent)) => {
                if ctl.replace(*r).is_some_and(|prev| prev != *r) {
                    return None;
                }
            }
            Filter::Owner(Relation::Opponent) => owner_opp = true,
            Filter::Not(inner) if matches!(**inner, Filter::Token) => not_token = true,
            _ => return None,
        }
    }
    match (creature, ctl, owner_opp, not_token) {
        (false, None, false, false) if allow_any => Some(filter::ANY),
        (false, Some(Relation::You), false, false) => Some(filter::YOUR_OBJECT),
        (true, None, false, false) => Some(filter::CREATURE),
        (true, Some(Relation::You), false, false) => Some(filter::CREATURE_YOU),
        (true, Some(Relation::Opponent), false, false) => Some(filter::OPPONENT_CREATURE),
        (true, Some(Relation::Opponent), false, true) => Some(filter::OPPONENT_NONTOKEN_CREATURE),
        (true, None, true, true) => Some(filter::OPPONENT_OWNED_NONTOKEN_CREATURE),
        _ => None,
    }
}

/// Maps a player-prevention shield's source clause to its `repl_index::filter`
/// source code (CR 615.1, 615.2).
fn player_source(sources: &Filter, players: &PlayerSet) -> Result<u16, Refusal> {
    let code = match sources {
        Filter::Any => filter::ANY,
        Filter::Type(CardType::Creature) => filter::CREATURE,
        Filter::Type(CardType::Artifact) => filter::ARTIFACT,
        Filter::Colour(c) => {
            let i = match c {
                Colour::W => 0,
                Colour::U => 1,
                Colour::B => 2,
                Colour::R => 3,
                Colour::G => 4,
            };
            filter::COLOUR_W + i
        }
        // `ReplEntry::source` holds the recipient seat, so `OPPONENT` names an
        // opponent of the spell's controller only when the recipient is `You`.
        Filter::Controller(Relation::Opponent) if *players == PlayerSet::One(PlayerRef::You) => {
            filter::OPPONENT
        }
        _ => return Err("engine:created shield sources".into()),
    };
    Ok(code)
}
