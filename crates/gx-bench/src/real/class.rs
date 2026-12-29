//! `gx-bench::real::class`: the real-card program's Class level gates (CR
//! 717.2a, 717.2d, 717.3) as `gx-view` reads them: `Program::has_class_levels`,
//! `Program::static_min_level`, `Program::trigger_min_level` and
//! `Program::ability_level_req` of [`super::RealBook`].
//!
//! A row compiled with a lowered Class face's level bars carries
//! `gx_compile::class::ClassRows`: the minimum level of every static and
//! trigger, and the `(min, up_to)` requirement of every activated ability
//! (level-gated rows carry `(min, 0)`, a level-up bar carries `(0, N)`,
//! `N >= 2`). [`Levels`] keeps those rows by card id and answers `0` / `(0, 0)`
//! for a card with none, which gates nothing and bars nothing.
//!
//! Cost: one table built with the program (the rows' own `Row::class`, moved
//! in); each read is one index and one slice. A card whose row has no class
//! rows answers the defaults, and such a program says so once, through
//! `any()`, so `ce` and the trigger index never ask per slot.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use gx_compile::class::ClassRows;
use gx_compile::layout::Row;

/// The Class level gates of every row, by card id - 1.
pub struct Levels {
    /// Each row's `Row::class` (`None` for a card with no level gates).
    by_card: Vec<Option<ClassRows>>,
    /// Some row carries level gates (`Program::has_class_levels`): a fact of
    /// the table, so a program whose cards have none keeps the per-slot level
    /// reads off (CR 717.2d, 603.2).
    any: bool,
}

impl Levels {
    /// The level gates of `rows` (card id = index + 1).
    pub fn of(rows: &[Row]) -> Self {
        let by_card: Vec<Option<ClassRows>> = rows.iter().map(|r| r.class.clone()).collect();
        let any = by_card.iter().any(Option::is_some);
        Self { by_card, any }
    }

    /// The class rows of card id `card`, if its row has any.
    fn of_card(&self, card: u16) -> Option<&ClassRows> {
        usize::from(card)
            .checked_sub(1)
            .and_then(|k| self.by_card.get(k))
            .and_then(Option::as_ref)
    }

    /// Whether some card has Class level gates (`Program::has_class_levels`,
    /// CR 717.2a).
    pub fn any(&self) -> bool {
        self.any
    }

    /// The minimum Class level of static `i` of card id `card`
    /// (`Program::static_min_level`, CR 717.2a, 717.2d): `0` or `1` when
    /// always, `N >= 2` while the level is at least `N`, `0` for a card with
    /// no class rows.
    pub fn static_min(&self, card: u16, i: u8) -> u8 {
        self.of_card(card)
            .and_then(|c| c.static_min.get(usize::from(i)))
            .copied()
            .unwrap_or(0)
    }

    /// The minimum Class level of trigger `i` of card id `card`
    /// (`Program::trigger_min_level`, CR 717.2a, 717.3).
    pub fn trigger_min(&self, card: u16, i: u8) -> u8 {
        self.of_card(card)
            .and_then(|c| c.trigger_min.get(usize::from(i)))
            .copied()
            .unwrap_or(0)
    }

    /// The minimum Class level of player rule `i` of card id `card`
    /// (`Program::record_min_level`, CR 717.2a).
    pub fn rule_min(&self, card: u16, i: u8) -> u8 {
        self.of_card(card)
            .and_then(|c| c.rule_min.get(usize::from(i)))
            .copied()
            .unwrap_or(0)
    }

    /// The minimum Class level of replacement definition `i` of card id `card`
    /// (`Program::record_min_level`, CR 717.2a).
    pub fn repl_min(&self, card: u16, i: u8) -> u8 {
        self.of_card(card)
            .and_then(|c| c.repl_min.get(usize::from(i)))
            .copied()
            .unwrap_or(0)
    }

    /// The minimum Class level of cost modifier `i` of card id `card`
    /// (`Program::record_min_level`, CR 717.2a).
    pub fn cost_min(&self, card: u16, i: u8) -> u8 {
        self.of_card(card)
            .and_then(|c| c.cost_min.get(usize::from(i)))
            .copied()
            .unwrap_or(0)
    }

    /// The `(min, up_to)` Class level requirement of ability `i` of card id
    /// `card` (`Program::ability_level_req`, CR 717.2a): `(N, 0)` while the
    /// level is at least `N`, `(0, N)` for the level-up bar to level `N`, and
    /// `(0, 0)` for an ungated ability or a card with no class rows.
    pub fn ability_req(&self, card: u16, i: u8) -> (u8, u8) {
        self.of_card(card)
            .and_then(|c| c.ability_req.get(usize::from(i)))
            .copied()
            .unwrap_or((0, 0))
    }
}
