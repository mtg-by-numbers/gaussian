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
use gx_view::repl_index::{ReplDef, class, filter, flags, qual, routine};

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
const _: () = assert!(c::routine::SHIELD == routine::SHIELD);
const _: () = assert!(c::routine::PREVENT == routine::PREVENT);
const _: () = assert!(c::routine::ADD == routine::ADD);
const _: () = assert!(c::routine::ALL == routine::ALL);

/// The replacement definitions of every card, by card id - 1.
pub struct Replaces {
    by_card: Vec<Vec<ReplDef>>,
    /// Per card, the shield its spell's resolution creates
    /// (`Program::repl_routine`, D-M1S-3; CR 615.1), if any.
    created: Vec<Option<ReplDef>>,
    /// Per card, the token card id of each exile rider (`Program::repl_token`).
    riders: Vec<Vec<u16>>,
    /// Some card serves a definition (`Program::has_repl_defs`).
    any: bool,
    /// Some card serves a created shield (`Program::has_repl_routines`).
    routines: bool,
}

impl Replaces {
    /// The definitions of `rows` (card id = index + 1); a kind code with no
    /// `EventKind` is an error.
    pub fn of(rows: &[Row], riders: Vec<Vec<u16>>) -> Result<Self, String> {
        let mut by_card = Vec::with_capacity(rows.len());
        let mut created = Vec::with_capacity(rows.len());
        let mut any = false;
        let mut routines = false;
        for r in rows {
            let mut v = Vec::with_capacity(r.repl.len());
            for d in &r.repl {
                v.push(def(d)?);
            }
            any |= !v.is_empty();
            by_card.push(v);
            // A spell's routine id is its card id, so a face serves one
            // created shield per card; a face that compiled more refuses in
            // `gx-compile`.
            let one = r.created.first().map(def).transpose()?;
            routines |= one.is_some();
            created.push(one);
        }
        Ok(Self {
            by_card,
            created,
            riders,
            any,
            routines,
        })
    }

    /// Whether some card serves a created shield (`Program::has_repl_routines`).
    pub fn routines(&self) -> bool {
        self.routines
    }

    /// The shield the spell routine `routine` creates (`Program::repl_routine`),
    /// or `None` for a routine that creates none: a spell's routine id is its
    /// card id (`gx-bench::real`'s `spell_row`), and an ability's is not.
    pub fn created(&self, routine: u16) -> Option<ReplDef> {
        let i = usize::from(routine).checked_sub(1)?;
        self.created.get(i).copied().flatten()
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

/// One compiled definition as the engine's, its kind code mapped onto the
/// catalogue's event kind.
fn def(d: &c::ReplDef) -> Result<ReplDef, String> {
    let kind = match d.kind {
        c::kind::DAMAGE_DEALT => EventKind::DamageDealt,
        c::kind::GAIN_LIFE => EventKind::GainLife,
        c::kind::ZONE_MOVE => EventKind::ZoneMove,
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
