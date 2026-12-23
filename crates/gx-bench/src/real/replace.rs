//! `gx-bench::real::replace`: the real-card program's replacement and
//! prevention definitions (CR 614.1, 614.1a, 615.1) as `gx-view` reads them:
//! `Program::has_repl_defs` and `Program::repl_defs` of [`super::RealBook`].
//!
//! Each compiled `gx_compile::replace::ReplDef` is one
//! [`gx_view::repl_index::ReplDef`], its event kind mapped from the compile
//! code onto the catalogue's `EventKind` and every other field copied. The
//! two tables' codes are separate (`gx-compile` has no `gx-view` edge), so
//! the `const` asserts below hold them equal.
//!
//! Cost: the lists are built once with the program; a read is two vector
//! indexes. A card with no definition answers an empty slice.
//!
//! Design: [07-replacement.md](../../../../docs/hld/07-replacement.md);
//! module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use gx_compile::layout::Row;
use gx_compile::replace as c;
use gx_state::event::EventKind;
use gx_state::zone::ZoneClass;
use gx_view::repl_index::{ReplDef, class, filter, flags, program, qual, routine};

const _: () = assert!(c::kind::DAMAGE_DEALT == EventKind::DamageDealt as u8);
const _: () = assert!(c::kind::GAIN_LIFE == EventKind::GainLife as u8);
const _: () = assert!(c::kind::ZONE_MOVE == EventKind::ZoneMove as u8);
const _: () = assert!(c::kind::SEAT_LEAVES == EventKind::SeatLeaves as u8);
const _: () = assert!(c::kind::GAME_OVER == EventKind::GameOver as u8);
const _: () = assert!(c::filter::OPPONENT_NONTOKEN_CREATURE == filter::OPPONENT_NONTOKEN_CREATURE);
const _: () = assert!(c::routine::EXILE_RIDER == routine::EXILE_RIDER);
const _: () = assert!(c::routine::DROP == routine::DROP);
const _: () = assert!(c::DIE == 1 << ZoneClass::Die as u16);
const _: () = assert!(c::class::CANT == class::CANT);
const _: () = assert!(c::class::OTHER == class::OTHER);
const _: () = assert!(c::flags::PREVENTION == flags::PREVENTION);
const _: () = assert!(c::qual::ANY == qual::ANY);
const _: () = assert!(c::qual::LOST == qual::LOST);
const _: () = assert!(c::qual::COMBAT == qual::COMBAT);
const _: () = assert!(c::qual::WON == qual::WON);
const _: () = assert!(c::filter::ANY == filter::ANY);
const _: () = assert!(c::filter::SELF == filter::SELF);
const _: () = assert!(c::filter::YOU == filter::YOU);
const _: () = assert!(c::filter::OPPONENT == filter::OPPONENT);
const _: () = assert!(c::filter::NON_SUBTYPE_CREATURE == filter::NON_SUBTYPE_CREATURE);
const _: () = assert!(c::filter::PROGRAM == program::PROGRAM);
const _: () = assert!(c::filter::PLAYER_BIT == program::PLAYER_BIT);
const _: () = assert!(c::filter::PLAYER_YOU == program::PLAYER_YOU);
const _: () = assert!(c::filter::PLAYER_OPPONENT == program::PLAYER_OPPONENT);
const _: () = assert!(c::filter::PLAYER_ANY == program::PLAYER_ANY);
const _: () = assert!(c::routine::SHIELD == routine::SHIELD);
const _: () = assert!(c::routine::PREVENT == routine::PREVENT);
const _: () = assert!(c::routine::ADD == routine::ADD);
const _: () = assert!(c::routine::ALL == routine::ALL);

/// The replacement definitions of every card, by card id - 1.
pub struct Replaces {
    by_card: Vec<Vec<ReplDef>>,
    /// Per card, the shield its spell's resolution creates
    /// (`Program::repl_routine`, D-M1S-3; CR 615.1), if any.
    created: Vec<Vec<ReplDef>>,
    /// Per card, each activated ability's created shield (in `Row::abilities`
    /// order), served by its routine id (`ABILITIES + card * 8 + i`; CR 602.2).
    ability_created: Vec<Vec<Vec<ReplDef>>>,
    /// Per card, each triggered ability's created shield (in `Row::triggers`
    /// order), served by its routine id (`TRIGGERS + card * 8 + i`; CR 603.3).
    trigger_created: Vec<Vec<Vec<ReplDef>>>,
    /// Per card, the token card id of each exile rider (`Program::repl_token`).
    riders: Vec<Vec<u16>>,
    /// Some card serves a definition (`Program::has_repl_defs`).
    any: bool,
    /// Some card serves a created shield (`Program::has_repl_routines`).
    routines: bool,
    /// Some definition says that a move can't happen (`Program::has_cant_move`).
    cant_move: bool,
}

impl Replaces {
    /// The definitions of `rows` (card id = index + 1); a kind code with no
    /// `EventKind` is an error.
    pub fn of(rows: &[Row], riders: Vec<Vec<u16>>) -> Result<Self, String> {
        let mut by_card = Vec::with_capacity(rows.len());
        let mut created = Vec::with_capacity(rows.len());
        let mut ability_created = Vec::with_capacity(rows.len());
        let mut trigger_created = Vec::with_capacity(rows.len());
        let (mut any, mut routines) = (false, false);
        for r in rows {
            let v: Vec<ReplDef> = r.repl.iter().map(def).collect::<Result<_, _>>()?;
            any |= !v.is_empty();
            by_card.push(v);
            let one: Vec<ReplDef> = r.created.iter().map(def).collect::<Result<_, _>>()?;
            routines |= !one.is_empty();
            created.push(one);
            ability_created.push(created_list(
                r.abilities.iter().map(|a| a.created.as_slice()),
                &mut routines,
            )?);
            trigger_created.push(created_list(
                r.triggers.iter().map(|t| t.created.as_slice()),
                &mut routines,
            )?);
        }
        Ok(Self {
            cant_move: rows.iter().any(Row::cant_move),
            by_card,
            created,
            ability_created,
            trigger_created,
            riders,
            any,
            routines,
        })
    }

    /// Whether some card serves a created shield (`Program::has_repl_routines`).
    pub fn routines(&self) -> bool {
        self.routines
    }

    /// The shield routine `routine` creates (`Program::repl_routine`), or
    /// `None` for a routine that creates none: a spell's routine id is its
    /// card id, an activated ability's decodes through `trig::printed_ability`
    /// (`ABILITIES + card * 8 + i`), and a triggered ability's is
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
        if let Some((card, i)) = super::trig::printed_ability(routine) {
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

    /// Whether some definition says that a move can't happen (`Program::has_cant_move`, CR 614.17).
    pub fn cant_move(&self) -> bool {
        self.cant_move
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
    items: impl ExactSizeIterator<Item = &'a [c::ReplDef]> + Clone,
    routines: &mut bool,
) -> Result<Vec<Vec<ReplDef>>, String> {
    if !items.clone().any(|x| !x.is_empty()) {
        return Ok(Vec::new());
    }
    items
        .map(|x| {
            let defs: Vec<ReplDef> = x.iter().map(def).collect::<Result<_, _>>()?;
            *routines |= !defs.is_empty();
            Ok(defs)
        })
        .collect()
}

/// One compiled definition as the engine's, its kind code mapped onto the
/// catalogue's event kind.
fn def(d: &c::ReplDef) -> Result<ReplDef, String> {
    let kind = match d.kind {
        c::kind::DAMAGE_DEALT => EventKind::DamageDealt,
        c::kind::GAIN_LIFE => EventKind::GainLife,
        c::kind::ADD_COUNTERS => EventKind::AddCounters,
        c::kind::ZONE_MOVE => EventKind::ZoneMove,
        c::kind::DRAW => EventKind::Draw,
        c::kind::SEAT_LEAVES => EventKind::SeatLeaves,
        c::kind::GAME_OVER => EventKind::GameOver,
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
