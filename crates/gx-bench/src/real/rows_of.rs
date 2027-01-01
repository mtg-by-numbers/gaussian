//! `gx-bench::real::rows_of`: a card id's spell and ability views of its
//! compiled row, as `Program::spell` and `Program::ability` of
//! [`super::RealBook`] read them.
//!
//! Moved out of [`super`] unchanged (the file-length cap).

use super::{RealBook, types};
use gx_prog::spell::{Ability, Spell};

/// Whether some row has an ability any player may activate
/// (`Program::has_any_player_abilities`).
pub(super) fn any_player(rows: &[gx_compile::layout::Row]) -> bool {
    rows.iter()
        .any(|r| r.abilities.iter().any(|a| a.any_player))
}

/// Whether some row has a "tapped for mana" trigger, or a "sacrifice" one that
/// is a mana ability (`Program::has_mana_trigger`; CR 106.12a, 605.1b).
pub(super) fn mana_trigger(rows: &[gx_compile::layout::Row]) -> bool {
    use gx_prog::spell::{On, this};
    rows.iter().any(|r| {
        r.triggers
            .iter()
            .any(|t| matches!(t.on, On::Tapped | On::Sacrifice) && t.this & this::FOR_MANA != 0)
    })
}

/// Basic land per colour: a basic land whose only mana is that colour (moved
/// out of [`super::load`] unchanged, the file-length cap).
pub(super) fn basics(rows: &[gx_compile::layout::Row]) -> [Option<u16>; 5] {
    let mut basic = [None::<u16>; 5];
    for (i, r) in rows.iter().enumerate() {
        if r.types & types::LAND != 0 && r.supertypes & 1 != 0 && r.abilities.len() == 1 {
            let c = usize::from(r.abilities[0].adds.first().map_or(u8::MAX, |a| a.0));
            if c < 5 && basic[c].is_none() {
                basic[c] = u16::try_from(i + 1).ok();
            }
        }
    }
    basic
}

impl RealBook {
    #[inline]
    pub(super) fn spell_row(&self, card: u16) -> Option<Spell<'_>> {
        self.flat.spell_row(card)
    }

    #[inline]
    pub(super) fn ability_row(&self, card: u16, i: u8) -> Option<Ability<'_>> {
        self.flat.ability_row(card, i)
    }
}

/// Whether some row has two or more cost-free mana abilities, or a granted one
/// (`Features::flex_mana`). A granted one joins the abilities of whatever it
/// is granted to (CR 113.10a, 605.1a), so it makes the program flexible on its
/// own, and so does a rule that takes mana off what mana abilities cost, which may bring one to nothing (CR
/// 118.5, 601.2f). Moved out of [`super::RealBook::of`] unchanged, the file-length cap.
pub(super) fn flex(rows: &[gx_compile::layout::Row]) -> bool {
    let free = |a: &&gx_compile::layout::AbilityRow| {
        a.mana
            && a.cost == [0; 8]
            && a.legs
                .iter()
                .all(|l| l.kind == gx_prog::spell::leg::REQUIRES_CONTROL)
    };
    let cheaper = |m: &gx_prog::costmod::CostMod| {
        use gx_prog::costmod::flag;
        m.which & gx_prog::spell::ability_sort::MANA != 0
            && m.flags & (flag::ABILITIES | flag::INCREASE) == flag::ABILITIES
    };
    rows.iter().any(|r| {
        if r.cost_mods.mods.iter().any(cheaper) {
            return true;
        }
        let own = r
            .abilities
            .len()
            .saturating_sub(usize::from(r.granted_abilities));
        // A grant may name a printed row the card shares with it (`granted`
        // in gx-compile): the row is granted all the same.
        let names_free = |op: gx_compile::statics::Op| {
            matches!(op, gx_compile::statics::Op::GrantActivated(k)
                if r.abilities.get(usize::from(k)).is_some_and(|a| free(&a)))
        };
        let x = &r.effects;
        r.abilities.iter().filter(free).count() >= 2
            || r.abilities
                .get(own..)
                .is_some_and(|g| g.iter().any(|a| free(&a)))
            || r.statics
                .iter()
                .flat_map(|s| &s.parts)
                .any(|p| names_free(p.op))
            || x.triggers
                .iter()
                .chain(&x.abilities)
                .chain(core::iter::once(&x.spell))
                .flatten()
                .flatten()
                .any(|p| names_free(p.op))
    })
}

/// The dungeons of `rows` (`Program::dungeons`): a row with a room graph is one,
/// its card id the row's (CR 309.2); one the release marks by name is
/// begun only by name (CR 701.49d).
pub(super) fn dungeons(rows: &[gx_compile::layout::Row]) -> Vec<gx_prog::dungeon::Dungeon> {
    (1u16..)
        .zip(rows)
        .filter(|(_, r)| !r.dungeon.is_empty())
        .filter_map(|(id, r)| {
            let d = gx_prog::dungeon::Dungeon::new(id, &r.dungeon)?;
            Some(if r.dungeon_named { d.only_by_name() } else { d })
        })
        .collect()
}
