//! `gx-core::marks::link::classes`: what a link row's `value` holds for each
//! registered id (an object tag, a timestamp, or neither) and which ids are
//! per-turn; re-exported by [`super`], the registry these name.
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md#linked-ability-record).

#[allow(clippy::wildcard_imports)]
use super::*;

/// Every named link id in [`ALL`] whose `value` is not an object tag
/// (seat masks, choice indices, counters, modes, permits, delayed row
/// indices, activation limits). `tests/marks_registry.rs` requires every
/// id in [`ALL`] to be classified here or in [`TAG_VALUED`].
pub const NON_TAG_VALUED: &[u16] = &[
    ENTERS_WITH_PLUS,
    ENTERS_WITH_LOYALTY,
    ENTERS_WITH_CHARGE,
    ENTERS_WITH_FINALITY,
    ENTERS_WITH_UNDER,
    ENTERS_TAPPED,
    EXERT,
    SECRET_CHOICE,
    SPLICE.0,
    SPLICE.0 + 1,
    SPLICE.0 + 2,
    SPLICE.0 + 3,
    SPLICE.0 + 4,
    SPLICE.1,
    GONE_CARD,
    GONE_LOOKS,
    LATER_TEXT,
    LATER_SEAT,
    ACT_COUNT,
    ACT_COUNT + 1,
    ACT_COUNT + 2,
    ACT_COUNT + 3,
    ACT_COUNT + 4,
    ACT_COUNT + 5,
    ACT_COUNT + 6,
    ACT_COUNT + 7,
    ACT_COUNT_GRANT,
    ACT_COUNT_GRANT + 1,
    ACT_COUNT_GRANT + 2,
    ACT_COUNT_GRANT + 3,
    ACT_COUNT_GRANT + 4,
    ACT_COUNT_GRANT + 5,
    ACT_COUNT_GRANT + 6,
    ACT_COUNT_GRANT + 7,
    ACT_TALLY,
    ACT_TALLY + 1,
    ACT_TALLY + 2,
    ACT_TALLY + 3,
    ACT_TALLY + 4,
    ACT_TALLY + 5,
    ACT_TALLY + 6,
    ACT_TALLY + 7,
    ACT_TALLY + 8,
    ACT_TALLY + 9,
    ACT_TALLY + 10,
    ACT_TALLY + 11,
    ACT_TALLY + 12,
    ACT_TALLY + 13,
    ACT_TALLY + 14,
    ACT_TALLY + 15,
    ACT_TALLY_GRANT,
    ACT_TALLY_GRANT + 1,
    ACT_TALLY_GRANT + 2,
    ACT_TALLY_GRANT + 3,
    ACT_TALLY_GRANT + 4,
    ACT_TALLY_GRANT + 5,
    ACT_TALLY_GRANT + 6,
    ACT_TALLY_GRANT + 7,
    ACT_TALLY_GRANT + 8,
    ACT_TALLY_GRANT + 9,
    ACT_TALLY_GRANT + 10,
    ACT_TALLY_GRANT + 11,
    ACT_TALLY_GRANT + 12,
    ACT_TALLY_GRANT + 13,
    ACT_TALLY_GRANT + 14,
    ACT_TALLY_GRANT + 15,
    ACT_TALLY_OF,
    MANA_WHEN_SPENT,
    ENTRY_COPY,
    DEVOUR,
    AMPLIFY,
    TRIBUTE,
    UNEARTHED,
    ECHO,
    CHOSEN_TYPE,
    CHOSEN_COLOUR,
    CHOSEN_WORD,
    CHOSEN_SIZE,
    CHOSEN_PLAYER,
    CHOSEN_NAME,
    CHOSEN_NUMBER,
    CHOSEN_CARD_TYPE,
    CHOSEN_PARITY,
    MADE_UNLINKED,
    GIVEN_CHOICE,
    RING_LEVEL,
    DAMAGE_SEAT,
    DAMAGE_SEAT_ANY,
    TRIG_ONCE_GRANT,
    ACT_ONCE_TURN_GRANT,
    DISCARDED,
    OWN_ENTRY,
    COUNTERS_PUT,
    LAST_ATTACKS,
    HAS_DEALT,
    READ_AHEAD,
    PLAY_PERMIT,
    PERMIT_TYPES,
    TURN_RULE,
    TURN_RULE_PAGE,
    NEXT_SPELL_TYPE,
    SPELL_UNCOUNTERABLE,
    GAME_RULE,
    UNTAP_SKIP,
    ATTACKED_SEATS,
    EXERT_ATTACK,
    MODES_GAME,
    MODES_TURN,
    ATTACKS_TURN,
    TARGETED_TURN,
    DONE_THIS_TURN,
    EXCESS_DAMAGE,
    DAMAGE_SUM,
    DAMAGE_SUM + 1,
    DAMAGE_SUM + 2,
    DAMAGE_SUM + 3,
    WHILE_OVER,
    LEFT_TYPES,
    LEFT_CONTROLLER,
    ATTACKED_PLAYERS,
    COMBAT_PHASES,
    RIOT,
    ENTER_PRICE,
    COUNTER_CHOICE,
    ENTERS_UNDER,
    ENTERS_WHEN,
    ENTERED_KEYWORD,
    UNLEASH,
    MADNESS,
    REPL_REFLEX,
    COPIED_WHEN,
    GIVEN_SUSPEND,
    FORETOLD,
    PLOTTED,
    ALT_HASTE,
    ACT_ONCE,
    TRIG_ONCE_EVER,
    ACT_ONCE_GRANT,
    MANA_RIDER,
    HELD,
    // Mana counts spent to cast the object (`mana::spent`).
    SPENT_WU,
    SPENT_BR,
    SPENT_GC,
    SPENT_SNOW,
    MANA_FROM,
    // Whose mana is in a player's pool (`mana::spent`).
    PRODUCED,
    WARPED,
    LOYALTY,
];

/// Whether a link row with id `id` holds a timestamp in the low 13 bits of
/// `value` (`gx-blob::canon` mirrors this, pinned by `blob_link_tag`).
#[inline]
pub const fn is_ts_valued(id: u16) -> bool {
    id == ACT_ONCE_GRANT
        || id == TRIG_ONCE_GRANT
        || id == ACT_ONCE_TURN_GRANT
        || (id >= ACT_COUNT_GRANT && id < ACT_COUNT_GRANT + gx_prog::spell_legs::MAX_PER_TURN_N)
        || (id >= ACT_TALLY_GRANT && id <= ACT_TALLY_OF)
}

/// Whether `id` is a per-turn mark, freed when any turn begins.
#[inline]
pub const fn is_per_turn(id: u16) -> bool {
    id >= PER_TURN.0 && id <= PER_TURN.1
}

/// Whether a link row with id `id` stores a 16-bit object tag in `value`
/// (`crate::trigger::link::tag`).
#[inline]
pub const fn is_tag_valued(id: u16) -> bool {
    let mut s = TAG_VALUED;
    while let Some((&(lo, hi), rest)) = s.split_first() {
        if id >= lo && id <= hi {
            return true;
        }
        s = rest;
    }
    false
}
