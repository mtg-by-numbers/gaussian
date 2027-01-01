//! `gx-scenario::run::engine::program::player_rule`: the `player-rule` group's
//! card-table words compiled for the engine (CR 402.2, 305.2, 601.3e, 702.11c)
//! and a spell that can't be countered (CR 101.2). `row` runs for every def
//! after the base row is built; the group has no `link` and no `triggered`
//! event word.

use super::{
    ABILITIES, Ids, Row, STATIC_ROUTINES, ScenarioProgram, TRIGGER_ROUTINES, TriggerWord, words,
};
use crate::dsl::Def;
use crate::dsl::RuleWord;
use crate::run::engine::Mutation;
use crate::run::engine::mutant::cr_402_players::M;
use gx_prog::player_rule::{PlayerRule, kind, permit, retain, whom};
use gx_prog::spell::Cond;
use gx_view::ce::part::zone_bit;

/// The `player-rule` group's `triggered` event words: none.
pub(super) const TRIGGERS: &[TriggerWord] = &[];

/// The `player-rule` group adds no links: its rules carry no routine.
pub(super) fn link(
    _p: &mut super::ScenarioProgram,
    _defs: &[&Def],
    _ids: &mut Ids,
    _m: Mutation,
) -> Result<(), (usize, String)> {
    Ok(())
}

/// The `player-rule` group's part of def `i`'s row.
pub(super) fn row(
    d: &Def,
    _i: usize,
    ids: &mut Ids,
    mutation: Mutation,
    row: &mut Row,
) -> Result<(), String> {
    // `PlayerRulesIgnored`: the face serves no rule of a seat, so every
    // reader finds nothing (CR 402.2, 305.2, 601.3e, 702.11c).
    if mutation == Mutation::Cr402Players(M::PlayerRulesIgnored) {
        return Ok(());
    }
    for r in &d.player_rule.rules {
        row.player_rules.push(match r {
            RuleWord::LostManaCostsLife => unspent(retain::COSTS_LIFE, whom::EACH),
            RuleWord::NoMaxHand => PlayerRule {
                kind: kind::HAND_SIZE,
                ..PlayerRule::NONE
            },
            RuleWord::ExtraLands(n) => PlayerRule {
                kind: kind::EXTRA_LANDS,
                n: *n,
                ..PlayerRule::NONE
            },
            RuleWord::FlashFor(f) => PlayerRule {
                kind: kind::FLASH_FOR,
                n: 0,
                filter: words::words_filter(f, zone_bit::STACK, ids, mutation)?,
            },
            RuleWord::Hexproof => PlayerRule {
                kind: kind::HEXPROOF,
                ..PlayerRule::NONE
            },
            RuleWord::PlayFromTop {
                filter,
                look,
                any_mana,
                any_colour,
                grant_haste,
            } => PlayerRule {
                kind: kind::PLAY_FROM_TOP,
                n: if *look { permit::LOOK } else { 0 }
                    | if *any_mana { permit::ANY_MANA } else { 0 }
                    | if *any_colour { permit::ANY_COLOUR } else { 0 }
                    | if *grant_haste { permit::GRANT_HASTE } else { 0 }
                    | if filter.types & gx_prog::subtype_kinds::ty::LAND != 0 {
                        permit::LANDS
                    } else {
                        0
                    },
                filter: words::words_filter(filter, zone_bit::STACK, ids, mutation)?,
            },
            RuleWord::CastFromHandFree(f) => PlayerRule {
                kind: kind::CAST_FROM_HAND_FREE,
                n: 0,
                filter: words::words_filter(f, zone_bit::STACK, ids, mutation)?,
            },
            RuleWord::SpendAnyType(f) => PlayerRule {
                kind: kind::SPEND_ANY_TYPE,
                n: 0,
                filter: words::words_filter(f, zone_bit::STACK, ids, mutation)?,
            },
            RuleWord::RetainMana(ty) => unspent(*ty, 0),
            RuleWord::PlayFromGravePerType => PlayerRule {
                kind: kind::PLAY_FROM_GRAVE_PER_TYPE,
                ..PlayerRule::NONE
            },
            RuleWord::PlayLimited {
                zone,
                filter,
                free,
                your_turn,
            } => PlayerRule {
                kind: kind::PLAY_LIMITED,
                n: gx_prog::player_rule::limited::bits(*zone, *free, *your_turn),
                filter: words::words_filter(filter, zone_bit::STACK, ids, mutation)?,
            },
            RuleWord::PlayLandsFromGrave(f) => PlayerRule {
                kind: kind::PLAY_LANDS_FROM_GRAVE,
                n: 0,
                filter: words::words_filter(f, zone_bit::STACK, ids, mutation)?,
            },
        });
    }
    row.cant_be_countered = d.player_rule.cant_be_countered;
    Ok(())
}

/// A rule about the unspent mana of the players `whom` (CR 106.4).
const fn unspent(n: u8, whom: u8) -> PlayerRule {
    PlayerRule {
        kind: kind::RETAIN_MANA | whom,
        n,
        ..PlayerRule::NONE
    }
}

/// Whether the face can't be countered (CR 101.2), unless the
/// `CounterIgnoresCantBe` wrong engine is on.
pub(super) fn cant_be_countered(p: &ScenarioProgram, card: u16, face: u8) -> Option<&'static Cond> {
    let is = p.mutation != Mutation::Cr402Players(M::CounterIgnoresCantBe)
        && p.face_at(card, face).is_some_and(|r| r.cant_be_countered);
    is.then_some(&Cond::NONE)
}

/// Whether the triggered ability of routine `routine` can't be countered (CR 603.1a,
/// 101.2).
pub(super) fn trigger_cant_be_countered(p: &ScenarioProgram, routine: u16) -> bool {
    let Some(k) = routine.checked_sub(TRIGGER_ROUTINES).map(usize::from) else {
        return false;
    };
    let row = k / ABILITIES;
    routine < STATIC_ROUTINES
        && p.rows
            .get(row)
            .and_then(|r| r.triggers.get(k % ABILITIES))
            .is_some_and(|t| t.cant_be_countered)
}
