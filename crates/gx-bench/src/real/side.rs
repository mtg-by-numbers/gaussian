//! `gx-bench::real::side`: the side tables of a real program (`gx_prog::side`):
//! rows only a few cards have, found by a packed key.
//!
//! Each table is filled by its own file here from the compiled rows, so a lane that
//! fills one edits neither `real.rs` nor another lane's file.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

mod cast_extra;
mod part;
pub mod permit;
mod pick_rules;
mod shield_row;
mod trigger_other;

use super::statics::Statics;
use gx_compile::layout::Row;
use gx_prog::filter::Filter;
use gx_prog::side::{self, CastExtra, PickRules};
use permit::Permits;

/// Rows of one kind by key: sorted keys beside their rows, found by binary search.
pub struct SideTable<T> {
    keys: Vec<u32>,
    rows: Vec<T>,
}

impl<T> SideTable<T> {
    /// The table of these rows, in any order; two rows of one key are an error.
    pub fn of(mut rows: Vec<(u32, T)>) -> Result<Self, String> {
        rows.sort_by_key(|r| r.0);
        if let Some(w) = rows.windows(2).find(|w| w[0].0 == w[1].0) {
            return Err(format!("two side table rows of key {:#010x}", w[0].0));
        }
        let (keys, rows) = rows.into_iter().unzip();
        Ok(Self { keys, rows })
    }

    /// The row of `key`.
    #[inline]
    pub fn get(&self, key: u32) -> Option<&T> {
        self.rows.get(self.keys.binary_search(&key).ok()?)
    }

    /// Whether it has no row.
    pub fn is_empty(&self) -> bool {
        self.keys.is_empty()
    }
}

/// Every side table of a program.
pub struct Side {
    /// The tables that have a row (`Program::side_flags`).
    flags: u32,
    /// The tables of filters, by number.
    filters: [SideTable<Filter>; side::FILTERS as usize],
    cast_extra: SideTable<CastExtra>,
    pick_rules: SideTable<PickRules>,
    words: SideTable<u16>,
    pub(super) permits: Permits,
}

impl Side {
    /// The side tables of `rows` (card id = index + 1), whose statics are `statics`.
    pub fn of(rows: &[Row], statics: &Statics) -> Result<Self, String> {
        let mut s = Self {
            flags: 0,
            filters: [
                SideTable::of(part::rows(rows, statics))?,
                SideTable::of(shield_row::rows(rows)?)?,
                SideTable::of(trigger_other::rows(rows)?)?,
            ],
            cast_extra: SideTable::of(cast_extra::rows(rows))?,
            pick_rules: SideTable::of(pick_rules::rows(rows))?,
            words: SideTable::of(words(rows))?,
            permits: Permits::of(permit::rows(rows)?)?,
        };
        let empty = (0u8..)
            .zip(s.filters.iter().map(SideTable::is_empty))
            .chain([
                (side::CAST_EXTRA, s.cast_extra.is_empty()),
                (side::PICK_RULES, s.pick_rules.is_empty()),
                (side::WORDS, s.words.is_empty()),
                (side::PERMIT, s.permits.is_empty()),
                (side::GIVEN_RULES, !statics.any_granted_rules()),
                (side::TARGET_WATCH, !trigger_other::asks_targeted(rows)),
                (
                    side::EXILE_OWN,
                    !rows
                        .iter()
                        .any(|r| r.casting.records.iter().any(|c| c.exile_own)),
                ),
                (side::PLAYER_AURA, !rows.iter().any(Row::enchants_player)),
                (
                    side::LAST_ATTACKS,
                    !rows.iter().any(Row::reads_last_attacks),
                ),
                (side::HAS_DEALT, !rows.iter().any(Row::reads_has_dealt)),
                (
                    side::DONE_THIS_TURN,
                    !rows.iter().any(Row::reads_done_this_turn),
                ),
                (
                    side::ATTACKED_PLAYERS,
                    !rows.iter().any(Row::reads_attacked_players),
                ),
                (
                    side::COMBAT_HISTORY,
                    !rows.iter().any(Row::reads_combat_history),
                ),
                (
                    side::ZONE_SCOPE,
                    !s.filters[usize::from(side::PART)]
                        .rows
                        .iter()
                        .any(Filter::reads_zone),
                ),
                (side::WORN_KEPT, !rows.iter().any(Row::tests_worn)),
                (side::ACTS_ON, !rows.iter().any(Row::hears_acts_on)),
                (side::PAY_GRANT, !rows.iter().any(Row::gives_a_way_to_pay)),
            ]);
        s.flags = empty.fold(0, |w, (t, none)| if none { w } else { w | side::flag(t) });
        Ok(s)
    }

    /// `Program::side_flags`.
    #[inline]
    pub fn flags(&self) -> u32 {
        self.flags
    }

    /// `Program::side_filter`.
    #[inline]
    pub fn filter(&self, table: u8, key: u32) -> Option<&Filter> {
        self.filters.get(usize::from(table))?.get(key)
    }

    /// `Program::cast_extra` of record `record` of card row `card`.
    #[inline]
    pub fn cast_extra(&self, card: u16, record: u8) -> Option<&CastExtra> {
        self.cast_extra.get(side::key(card, 0, record))
    }

    /// `Program::words` of card row `card`.
    #[inline]
    pub fn words(&self, card: u16) -> u16 {
        self.words.get(side::key(card, 0, 0)).copied().unwrap_or(0)
    }

    /// `Program::pick_rules`.
    #[inline]
    pub fn pick_rules(&self, routine: u16) -> Option<&PickRules> {
        self.pick_rules.get(side::key(routine, 0, 0))
    }

    /// These tables with `permits` in place of the permissions the cards have.
    fn with_permits(mut self, permits: Permits) -> Self {
        let bit = side::flag(side::PERMIT);
        self.flags = (self.flags & !bit) | if permits.is_empty() { 0 } else { bit };
        self.permits = permits;
        self
    }
}

/// The [`side::WORDS`] rows: the words of each card row that names one.
fn words(rows: &[Row]) -> Vec<(u32, u16)> {
    (1u16..)
        .zip(rows)
        .filter(|(_, r)| r.keyword_words != 0)
        .map(|(card, r)| (side::key(card, 0, 0), r.keyword_words))
        .collect()
}
