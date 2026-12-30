//! `gx-compile::routine::m1p_created`: the M1P-7 lane's compile path (CR 510.2,
//! 614.1a, 614.6, 615.1, 615.1a, 615.3). A replacement a resolving spell or
//! ability creates for the turn is a body shield row (07 "Body shield rows",
//! D-M1S-3): the routine stages `SHIELD recipient, #SHIELD_ALL, #idx`, and the
//! program serves the row's definition through `Program::repl_routine_at`.
//!
//! - [`Effect::PreventToObject`]: a described set of permanents is one row of its
//!   filter, which permanents entering later in the turn meet too (CR 611.2c,
//!   615.3): a fixed code ([`live_affected`]) or a filter row of the routine; named
//!   objects are one `filter::SELF` row each (incarnation-keyed, CR 400.7).
//! - [`Effect::PreventToPlayers`]: stages one `filter::SELF` prevention row per
//!   seat in `players` (CR 615.1, 615.1a, 510.2).
//! - [`Effect::DieExileThisTurn`]: stages one `filter::SELF` die-to-exile
//!   redirect row per object in the set (CR 614.1a, 614.6); one row, as the next, for those the
//!   resolving spell dealt damage to.
//! - [`Effect::DieExileMatching`]: one die-to-exile redirect row of the filter,
//!   in the same way (CR 611.2c, 614.1a, 614.6).
//!
//! Every row ends at cleanup (CR 514.2, `shield_dur::END_OF_TURN`).

use crate::filter::Refusal;
use crate::replace::{self, ReplDef, class, filter, flags, kind, qual, routine};
use crate::routine::{Compiled, Text, each_obj, each_seat, flow, results};
use gx_ir::effect::Effect;
use gx_ir::filter::{
    CardType, Colour, Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Relation, Zone,
};

/// `remaining` of a shield that applies without bound (07-shield.toml).
const SHIELD_ALL: u16 = crate::routine::shield::SHIELD_ALL;

/// The recipient operand of a row with live affected code `affected`: the seat of
/// the effect's controller for a fixed code that reads "you", else no recipient, so
/// that no seat's departure ends the row (CR 611.2a, 800.4a).
fn keyed_to(affected: u16) -> String {
    match affected {
        filter::CREATURE_YOU | filter::YOUR_OBJECT => "ctx.controller".into(),
        _ => format!("#{}", gx_prog::op::SHIELD_NO_RECIPIENT),
    }
}

/// Compiles a created replacement/prevention effect into `SHIELD` ops and
/// appends its [`ReplDef`] to `c.created`.
pub(crate) fn line(e: &Effect, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    let alone = t.batched;
    match e {
        // CR 603.2h: the once-each-turn action is the flow family's.
        Effect::MayOnceEachTurn(_) | Effect::MayCast(_) => crate::routine::flow::line(e, c, t),
        Effect::CreateTokenCopiesEach(k) => crate::routine::m1p::copytok::each(k, c, t),
        Effect::LookAtTop { by, whose, n } => {
            crate::routine::m1p::look::look_top(by, whose, n, c, t)
        }
        Effect::LookAtHand(whose) => crate::routine::m1p::look::look_hand_effect(whose, c, t),
        Effect::LookAtObjects(set) => crate::routine::m1p::look::look_objects_effect(set, c, t),
        Effect::GainControlThen(..) => crate::routine::seam::line(e, c, t),
        Effect::DieExileThisTurn(set) => {
            if let Some(objects) = hurt_by_spell(set, t) {
                return line(&Effect::DieExileMatching { objects }, c, t);
            }
            // The other tests are asked as it dies (CR 614.1), which a row for one object can't.
            if results::any(set).is_some_and(|r| r.filter.is_some()) {
                return Err("compile:a test of those that would die this turn".into());
            }
            let idx = c.push_shield(die_exile_def(filter::SELF))?;
            each_obj(set, alone, false, t, c, |o| {
                format!("SHIELD {o}, #{SHIELD_ALL}, #{idx}")
            })
        }
        Effect::DieExileMatching { objects } => {
            let affected = affected_code(objects, true, c, t)?;
            let idx = c.push_shield(die_exile_def(affected))?;
            t.lines.push(format!(
                "SHIELD {}, #{SHIELD_ALL}, #{idx}",
                keyed_to(affected)
            ));
            Ok(())
        }
        Effect::PreventToObject(x) => {
            if let ObjSet::Zone {
                zone: Zone::Battlefield,
                players: None,
                filter: f,
            } = &x.set
            {
                let affected = affected_code(f, false, c, t)?;
                let idx = c.push_shield(prevent_def(x.combat_only, affected, filter::ANY))?;
                t.lines.push(format!(
                    "SHIELD {}, #{SHIELD_ALL}, #{idx}",
                    keyed_to(affected)
                ));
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
            let source = match player_source(sources, players) {
                Some(code) => code,
                None => c.made_filters(t.st).made_source(sources, *combat_only)?,
            };
            let idx = c.push_shield(prevent_def(*combat_only, filter::SELF, source))?;
            each_seat(players, alone, t, |s| {
                format!("SHIELD {s}, #{SHIELD_ALL}, #{idx}")
            })
        }
        _ => Err("compile:not an m1p line".into()),
    }
}

/// Those the damage step of the resolving spell hurt, as a test one row asks when they would die
/// (CR 120.3, 614.1). It is the one object that dealt them that damage, so they are what it hurt this
/// turn, when that step has all the damage the spell deals and the spell deals it (CR 400.7, 608.2).
fn hurt_by_spell(set: &ObjSet, t: &Text<'_>) -> Option<Filter> {
    let r = results::any(set).filter(|r| t.spell && !r.before)?;
    let step = t.effects.get(usize::from(r.k))?;
    let own = crate::walk::all(core::slice::from_ref(step));
    let hits = |e: &&Effect| flow::hurts(e);
    let every = crate::walk::all(t.effects).into_iter().filter(hits).count();
    let mut own = own.into_iter().filter(hits).peekable();
    own.peek()?;
    let of_spell = own.clone().all(|e| matches!(e, Effect::Damage { .. }));
    let hurt = Filter::WasDealtDamageBy(ObjRef::Source);
    (of_spell && own.count() == every).then(|| match r.filter {
        Some(f) => Filter::AllOf(vec![f.clone(), hurt]),
        None => hurt,
    })
}

/// The affected code of a row over every permanent passing `f`: a fixed code, else a
/// filter row of the routine, whose "you" is the seat the shield row keeps.
fn affected_code(
    f: &Filter,
    allow_any: bool,
    c: &mut Compiled,
    t: &Text<'_>,
) -> Result<u16, Refusal> {
    match live_affected(f, allow_any) {
        Some(code) => Ok(code),
        None => c.made_filters(t.st).made_affected(f),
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

/// Maps a live battlefield permanent filter to its `repl_index::filter`
/// affected code (CR 614.1a, 615.1a), `None` for one that needs a filter row. `allow_any` permits `filter::ANY`
/// (valid for `ZoneClass::Die`, which fires only on permanents; not for
/// `DamageDealt`, where `ANY` would also match players).
fn live_affected(f: &Filter, allow_any: bool) -> Option<u16> {
    let parts: &[Filter] = match f {
        Filter::AllOf(v) => v.as_slice(),
        other => core::slice::from_ref(other),
    };
    let (mut creature, mut yours) = (false, false);
    for p in parts {
        match p {
            Filter::Any | Filter::Permanent => {}
            Filter::Type(CardType::Creature) => creature = true,
            Filter::Controller(Relation::You) => yours = true,
            _ => return None,
        }
    }
    match (creature, yours) {
        (false, false) => allow_any.then_some(filter::ANY),
        (false, true) => Some(filter::YOUR_OBJECT),
        (true, false) => Some(filter::CREATURE),
        (true, true) => Some(filter::CREATURE_YOU),
    }
}

/// Maps a player-prevention shield's source clause to its `repl_index::filter`
/// source code (CR 615.1, 615.2), or `None` for a source that needs a filter row.
fn player_source(sources: &Filter, players: &PlayerSet) -> Option<u16> {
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
        _ => return None,
    };
    Some(code)
}
