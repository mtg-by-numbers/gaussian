//! `gx-bench::real::replace`: the real-card program's replacement and
//! prevention definitions (CR 614.1, 614.1a, 615.1) as `gx-view` reads them:
//! `Program::has_repl_defs` and `Program::repl_defs` of [`super::RealBook`].
//!
//! Each compiled `gx_compile::replace::ReplDef` is one
//! [`gx_view::repl_index::ReplDef`], its event kind mapped from the compile
//! code onto the catalogue's `EventKind` and every other field copied. Event
//! kind ordinals and `ZoneClass` bits stay separate (`gx-compile` has no
//! `gx-state` edge), so the `const` asserts below hold them equal.
//!
//! Cost: the lists are built once with the program; a read is two vector
//! indexes. A card with no definition answers an empty slice.
//!
//! Design: [07-replacement.md](../../../../docs/hld/07-replacement.md);
//! module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use gx_compile::layout::Row;
use gx_compile::replace as c;
use gx_prog::repl::body::{self, Body, act};
use gx_state::event::EventKind;
use gx_state::zone::ZoneClass;
use gx_view::repl_index::ReplDef;

const _: () = assert!(c::kind::DAMAGE_DEALT == EventKind::DamageDealt as u8);
const _: () = assert!(c::kind::UNTAP == EventKind::Untap as u8);
const _: () = assert!(c::kind::GAIN_LIFE == EventKind::GainLife as u8);
const _: () = assert!(c::kind::LOSE_LIFE == EventKind::LoseLife as u8);
const _: () = assert!(c::kind::ZONE_MOVE == EventKind::ZoneMove as u8);
const _: () = assert!(c::kind::SEAT_LEAVES == EventKind::SeatLeaves as u8);
const _: () = assert!(c::kind::CHANCE == EventKind::Chance as u8);
const _: () = assert!(c::kind::ACT == EventKind::Act as u8);
const _: () = assert!(c::kind::GAME_OVER == EventKind::GameOver as u8);
const _: () = assert!(c::LEAVES == gx_view::repl_index::unearth::UNEARTH_ZQ);
const _: () = assert!(c::DIE == 1 << ZoneClass::Die as u16);

/// The replacement definitions of every card, by card id - 1.
pub struct Replaces {
    by_card: Vec<Vec<ReplDef>>,
    /// Per card, the shield its spell's resolution creates
    /// (`Program::repl_routine`, D-M1S-3; CR 615.1), if any.
    created: Vec<Vec<ReplDef>>,
    /// Per card, each activated ability's created shield (in `Row::abilities`
    /// order), served by its routine id (`ability_routine(card, i)`; CR 602.2).
    ability_created: Vec<Vec<Vec<ReplDef>>>,
    /// Per card, each triggered ability's created shield (in `Row::triggers`
    /// order), served by its routine id (`TRIGGERS + card * 8 + i`; CR 603.3).
    trigger_created: Vec<Vec<Vec<ReplDef>>>,
    /// Per card, the token card id of each exile rider (`Program::repl_token`).
    riders: Vec<Vec<u16>>,
    /// The distinct body rows of all cards (`Program::repl_body`).
    bodies: Vec<Body>,
    /// Some card serves a definition (`Program::has_repl_defs`).
    any: bool,
    /// Some card serves a created shield (`Program::has_repl_routines`).
    routines: bool,
    /// The definitions of the given statics that have any, by routine (CR 113.10).
    given: Vec<(u16, Vec<ReplDef>)>,
    /// Some definition says that a move can't happen (`Program::has_cant_move`).
    cant_move: bool,
    /// Some definition says that an object can't enter (`Program::has_cant_enter`).
    cant_enter: bool,
    /// Some definition replaces coin flips or die rolls (`Program::has_chance_rows`).
    chance: bool,
    /// Some definition is of a whole instruction to draw (`Program::has_whole_draws`).
    whole_draws: bool,
}

impl Replaces {
    /// The definitions of `rows` (card id = index + 1); a kind code with no
    /// `EventKind` is an error.
    pub fn of(
        rows: &[Row],
        riders: Vec<Vec<u16>>,
        statics: &super::statics::Statics,
    ) -> Result<Self, String> {
        let mut by_card = Vec::with_capacity(rows.len());
        let mut created = Vec::with_capacity(rows.len());
        let mut ability_created = Vec::with_capacity(rows.len());
        let mut trigger_created = Vec::with_capacity(rows.len());
        let (mut any, mut routines) = (false, false);
        let (mut bodies, mut given) = (Vec::new(), Vec::new());
        for (i, r) in rows.iter().enumerate() {
            let tokens = riders.get(i).map_or(&[][..], Vec::as_slice);
            let v: Vec<ReplDef> = (r.repl.iter())
                .map(|d| numbered(def(d)?, (i, &r.repl_bodies), tokens, &mut bodies))
                .collect::<Result<_, _>>()?;
            any |= !v.is_empty();
            by_card.push(v);
            for (routine, s) in statics.of_row(i, r).filter(|(_, s)| !s.repl.is_empty()) {
                given.push((routine, made(&s.repl, (i, &s.repl_bodies), &mut bodies)?));
            }
            let one = made(&r.created, (i, &r.created_bodies), &mut bodies)?;
            routines |= !one.is_empty();
            created.push(one);
            ability_created.push(created_list(
                (r.abilities.iter()).map(|a| (&a.created[..], &a.created_bodies[..])),
                (i, &mut routines, &mut bodies),
            )?);
            trigger_created.push(created_list(
                (r.triggers.iter()).map(|t| (&t.created[..], &t.created_bodies[..])),
                (i, &mut routines, &mut bodies),
            )?);
        }
        let chance = by_card
            .iter()
            .any(|defs| defs.iter().any(|d| d.kind == EventKind::Chance));
        Ok(Self {
            cant_move: rows.iter().any(Row::cant_move),
            cant_enter: rows.iter().any(Row::cant_enter),
            chance,
            whole_draws: rows.iter().any(Row::whole_draws),
            by_card,
            created,
            ability_created,
            trigger_created,
            riders,
            given,
            bodies,
            any,
            routines,
        })
    }

    /// Whether some card serves a created shield (`Program::has_repl_routines`).
    pub fn routines(&self) -> bool {
        self.routines
    }

    /// Whether some definition replaces coin flips or die rolls (`Program::has_chance_rows`).
    pub fn chance(&self) -> bool {
        self.chance
    }

    /// The shield routine `routine` creates (`Program::repl_routine`), or
    /// `None` for a routine that creates none: a spell's routine id is its
    /// card id, an activated ability's decodes through `trig::printed_ability`
    /// (`ability_routine(card, i)`), and a triggered ability's is
    /// `TRIGGERS + card * 8 + i` below `ENGINE_BASE`.
    pub fn created(&self, routine: u16) -> Option<ReplDef> {
        self.created_at(routine, 0)
    }

    pub fn created_at(&self, routine: u16, index: u16) -> Option<ReplDef> {
        let idx = usize::from(index);
        if routine < super::statics::BASE {
            let i = usize::from(routine).checked_sub(1)?;
            return self.created.get(i)?.get(idx).copied();
        }
        if let Some((card, i)) = super::ability_split(routine) {
            let c = usize::from(card).checked_sub(1)?;
            return self
                .ability_created
                .get(c)?
                .get(usize::from(i))?
                .get(idx)
                .copied();
        }
        let (c, i) = super::trigger_split(routine)?;
        let c = usize::from(c).checked_sub(1)?;
        self.trigger_created
            .get(c)?
            .get(usize::from(i))?
            .get(idx)
            .copied()
    }

    /// The definitions the given static `routine` has (`GrantedStatic::repl`).
    pub fn of_static(&self, routine: u16) -> &[ReplDef] {
        super::statics::row(&self.given, routine).map_or(&[], Vec::as_slice)
    }

    /// Whether some given static has a definition (`Program::gives_replacement`).
    pub fn gives(&self) -> bool {
        !self.given.is_empty()
    }

    /// Body row `k` (`Program::repl_body`).
    pub fn body(&self, k: u8) -> Option<&Body> {
        self.bodies.get(usize::from(k))
    }

    /// Whether some definition says that a move can't happen (`Program::has_cant_move`, CR 614.17).
    pub fn cant_move(&self) -> bool {
        self.cant_move
    }

    /// Whether some definition is of a whole instruction to draw (`Program::has_whole_draws`, CR 121.2a).
    pub fn whole_draws(&self) -> bool {
        self.whole_draws
    }

    /// Whether some definition says that an object can't enter (`Program::has_cant_enter`, CR 614.17d).
    pub fn cant_enter(&self) -> bool {
        self.cant_enter
    }

    /// Whether any card serves a definition.
    pub fn any(&self) -> bool {
        self.any
    }

    /// The token card id of rider `rider` of card id `card`; `0` for none.
    pub fn token(&self, card: u16, rider: u16) -> u16 {
        usize::from(card)
            .checked_sub(1)
            .and_then(|i| self.riders.get(i))
            .and_then(|v| v.get(usize::from(rider)))
            .copied()
            .unwrap_or(0)
    }

    /// The definitions of card id `card`, in printed order.
    pub fn of_card(&self, card: u16) -> &[ReplDef] {
        usize::from(card)
            .checked_sub(1)
            .and_then(|i| self.by_card.get(i))
            .map_or(&[], Vec::as_slice)
    }
}

/// Compiled replacement filter row `k` of card id `card` (`Program::repl_filter`).
pub fn filter(rows: &[Row], card: u16, k: u16) -> Option<&gx_prog::filter::Filter> {
    usize::from(card)
        .checked_sub(1)
        .and_then(|i| rows.get(i))
        .and_then(|r| r.repl_filters.get(usize::from(k)))
}

/// Conditional replacement row `k` of card id `card` (`Program::repl_cond`).
pub fn cond(rows: &[Row], card: u16, k: u16) -> Option<(&gx_prog::spell::Cond, u16)> {
    usize::from(card)
        .checked_sub(1)
        .and_then(|i| rows.get(i))
        .and_then(|r| r.repl_conds.get(usize::from(k)))
        .map(|(c, a)| (c, *a))
}

/// Maps each ability or trigger row's created definitions, returning an empty
/// vector when no row on the face creates one.
fn created_list<'a>(
    items: impl ExactSizeIterator<Item = (&'a [c::ReplDef], &'a [Body])> + Clone,
    (card, routines, all): (usize, &mut bool, &mut Vec<Body>),
) -> Result<Vec<Vec<ReplDef>>, String> {
    if !items.clone().any(|(x, _)| !x.is_empty()) {
        return Ok(Vec::new());
    }
    items
        .map(|(x, own)| {
            let defs = made(x, (card, own), all)?;
            *routines |= !defs.is_empty();
            Ok(defs)
        })
        .collect()
}

/// The definitions `of` a routine as the engine's, `own` the body rows they name and the place of their card.
fn made(
    of: &[c::ReplDef],
    own: (usize, &[Body]),
    all: &mut Vec<Body>,
) -> Result<Vec<ReplDef>, String> {
    of.iter()
        .map(|d| numbered(def(d)?, own, &[], all))
        .collect()
}

/// One compiled definition as the engine's, its kind code mapped onto the
/// catalogue's event kind.
fn def(d: &c::ReplDef) -> Result<ReplDef, String> {
    let kind = match d.kind {
        c::kind::DAMAGE_DEALT => EventKind::DamageDealt,
        c::kind::GAIN_LIFE => EventKind::GainLife,
        c::kind::LOSE_LIFE => EventKind::LoseLife,
        c::kind::ADD_COUNTERS => EventKind::AddCounters,
        c::kind::ZONE_MOVE => EventKind::ZoneMove,
        c::kind::DRAW => EventKind::Draw,
        c::kind::UNTAP => EventKind::Untap,
        c::kind::PHASE_IN => EventKind::PhaseIn,
        c::kind::TURN_FACE_UP => EventKind::TurnFaceUp,
        c::kind::DESIGNATE => EventKind::Designate,
        c::kind::SEAT_LEAVES => EventKind::SeatLeaves,
        c::kind::CHANCE => EventKind::Chance,
        c::kind::ACT => EventKind::Act,
        c::kind::GAME_OVER => EventKind::GameOver,
        c::kind::TURN_BEGIN => EventKind::TurnBegin,
        k => return Err(format!("replacement kind code {k}")),
    };
    Ok(ReplDef {
        kind,
        zq: d.zq,
        qualifier: d.qualifier,
        class: d.class,
        flags: d.flags,
        routine: d.routine,
        affected: d.affected,
        source: d.source,
    })
}

/// `d` with the program's number of the body row it names, if it names one of its face's rows
/// `own`: equal rows of all cards are one. `tokens` has the card ids of the face's rider tokens.
fn numbered(
    mut d: ReplDef,
    (card, own): (usize, &[Body]),
    tokens: &[u16],
    all: &mut Vec<Body>,
) -> Result<ReplDef, String> {
    let Some(k) = body::row(d.routine).or(body::shield_row(d.routine)) else {
        return Ok(d);
    };
    let k = usize::from(k) & usize::from(body::BODY_TOKENS - body::BODY - 1);
    let mut b = *own.get(k).ok_or("replacement body row")?;
    for s in b.steps.iter_mut().filter(|s| s.act == act::TOKENS) {
        s.what = *tokens
            .get(usize::from(s.what))
            .ok_or("replacement body token")?;
    }
    for s in b.steps.iter_mut().filter(|s| s.act == act::RUN) {
        s.what = (u16::try_from(card + 1).ok())
            .zip(u8::try_from(s.what).ok())
            .and_then(|(card, k)| super::trigger_routine(card, k))
            .ok_or("replacement body routine")?;
    }
    let at = all.iter().position(|x| *x == b).unwrap_or_else(|| {
        all.push(b);
        all.len() - 1
    });
    let at = u8::try_from(at).map_err(|_| "replacement bodies in one program")?;
    d.routine = body::renumbered(d.routine, at);
    Ok(d)
}
