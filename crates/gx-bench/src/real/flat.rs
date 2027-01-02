//! `gx-bench::real::flat`: compact contiguous tables for `RealBook`'s hot
//! `Program::ability`, `Program::spell`, `Program::trigger`, `Program::subtypes`,
//! `Program::flex_pips`, and `Program::player_rules` lookups, avoiding 1.5 KB
//! `Row` strides and per-row heap `Vec` pointer chases.
//!
//! Design: [14-speed-alloc.md](../../../../docs/hld/14-speed-alloc.md).

use gx_compile::layout::{Row, types};
use gx_core::control::activate::plain_ability_word;
use gx_prog::filter::{Filter, Subtypes};
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Ability, Cond, Leg, On, Pips, Spell, Target, Timing, Trigger};
use gx_state::event::mana as unit;

use super::case::Cases;
use super::casting::Castings;
use super::class::Levels;
use super::faces::Faces;
use super::statics::Statics;
use super::{ability_routine, trigger_routine, trigger_split};

const AB_ANY_PLAYER: u8 = 1 << 0;
const AB_TAP: u8 = 1 << 1;
const AB_MANA: u8 = 1 << 2;
const AB_SORCERY: u8 = 1 << 3;
const AB_PLAIN: u8 = 1 << 4;

/// Class-and-attributes mask of a mana unit key (mirrors `potential::alts::REST`).
const MANA_REST: u16 = 0xf0ff;

const SP_IS_SPELL: u8 = 1 << 0;
const SP_GIFT: u8 = 1 << 1;
const SP_SORCERY: u8 = 1 << 2;

pub use gx_view::ce::part::CardMasks;

#[derive(Clone, Copy)]
struct RowSpan {
    off: u32,
    own: u16,
    total: u16,
}

#[derive(Clone, Copy)]
struct FlatAbility {
    cost: Pips,
    ops_off: u32,
    consts_off: u32,
    targets_off: u32,
    legs_off: u32,
    plain_word: u32,
    ops_len: u16,
    consts_len: u16,
    targets_len: u16,
    legs_len: u16,
    divide: u16,
    flags: u8,
    regs: u8,
    modes: u8,
    identity: u8,
    zone: u8,
}

#[derive(Clone, Copy, Default)]
struct FlatSpell {
    cost: Pips,
    additional: Pips,
    ops_off: u32,
    consts_off: u32,
    targets_off: u32,
    ops_len: u16,
    consts_len: u16,
    targets_len: u16,
    divide: u16,
    regs: u8,
    modes: u8,
    x: u8,
    flags: u8,
}

#[derive(Clone, Copy)]
struct FlatTrigger {
    filter: Filter,
    cond: Cond,
    members: [Cond; 2],
    ops_off: u32,
    consts_off: u32,
    targets_off: u32,
    ops_len: u16,
    consts_len: u16,
    targets_len: u16,
    divide: u16,
    on: On,
    seat: u8,
    this: u8,
    regs: u8,
    modes: u8,
    zone: u8,
    once_with_prev: bool,
    once_ever: bool,
}

/// Contiguous packed lookup tables for abilities, spells, triggers, subtypes,
/// flex-pip presence, and per-card feature bitsets.
pub(super) struct FlatBook {
    ab_rows: Vec<RowSpan>,
    /// Precomputed `([nonmana, mana, tap], own_count)` masks of the printed
    /// abilities of each card row (`act_sets::fold_masks`).
    ab_masks: Vec<([u8; 3], u8)>,
    abilities: Vec<FlatAbility>,
    spells: Vec<FlatSpell>,
    tr_rows: Vec<RowSpan>,
    triggers: Vec<FlatTrigger>,
    subtypes: Vec<Subtypes>,
    ops: Vec<Op>,
    consts: Vec<u32>,
    targets: Vec<Target>,
    legs: Vec<Leg>,
    /// What `Ability::priced` says of each ability, and of each mana ability ([`priced`]).
    priced: [gx_prog::spell::Pips; 2],
    has_flex: Vec<u64>,
    player_rules_row: Vec<u64>,
    player_rules_mask: Vec<u64>,
    cost_mods_mask: Vec<u64>,
    special_hand_mask: Vec<u64>,
    any_player_mask: Vec<u64>,
    yard_cast_mask: Vec<u64>,
    statics_mask: Vec<u64>,
}

fn push_consts(dst: &mut Vec<u32>, adds: &[(u8, u8)], raw: &[u32]) -> (u32, u16) {
    use gx_state::event::mana as m;
    let off = dst.len() as u32;
    dst.extend(
        adds.iter()
            .map(|&(t, n)| m::word(m::key(0, t, m::GENERIC), n)),
    );
    dst.extend_from_slice(raw);
    (off, (dst.len() as u32 - off) as u16)
}

fn push_slice<T: Copy>(dst: &mut Vec<T>, src: &[T]) -> (u32, u16) {
    if src.is_empty() {
        return (0, 0);
    }
    let off = dst.len() as u32;
    dst.extend_from_slice(src);
    (off, src.len() as u16)
}

#[inline]
fn get_slice<T>(buf: &[T], off: u32, len: u16) -> &[T] {
    if len == 0 {
        return &[];
    }
    let s = off as usize;
    buf.get(s..s + usize::from(len)).unwrap_or(&[])
}

#[inline]
fn set_bit(bits: &mut [u64], id: u16) {
    let i = usize::from(id);
    if let Some(w) = bits.get_mut(i / 64) {
        *w |= 1u64 << (i % 64);
    }
}

#[inline]
fn has_row_bit(bits: &[u64], card: u16) -> bool {
    let Some(k) = usize::from(card).checked_sub(1) else {
        return false;
    };
    bits.get(k / 64)
        .is_some_and(|w| w & (1u64 << (k % 64)) != 0)
}

/// What `Ability::priced` says of an ability of `rows`: whether some row changes what abilities cost (CR 602.2b),
/// and for a mana ability whether some row changes what those cost.
fn priced(rows: &[Row], mana: bool) -> gx_prog::spell::Pips {
    use gx_prog::costmod::flag;
    use gx_prog::spell::{ability_sort, priced};
    let given = rows
        .iter()
        .flat_map(|r| &r.statics)
        .flat_map(|s| &s.cost_mods);
    let own = rows.iter().flat_map(|r| &r.cost_mods.mods);
    let mut mods = own.chain(given);
    let open = mods
        .any(|m| m.flags & flag::ABILITIES != 0 && (!mana || m.which & ability_sort::MANA != 0));
    Ability::priced_word(if open { priced::OPEN } else { 0 })
}

impl FlatBook {
    fn push_abilities(&mut self, card: u16, r: &Row, class: &Levels, cases: &Cases) {
        let off = self.abilities.len() as u32;
        let total = r.abilities.len() as u16;
        let own = r
            .abilities
            .len()
            .saturating_sub(usize::from(r.granted_abilities)) as u16;
        self.ab_rows.push(RowSpan { off, own, total });
        let printed = r.abilities.iter().take(usize::from(own));
        self.ab_masks.push(gx_view::act_sets::fold_masks(
            printed.map(|a| (a.mana, a.tap)),
        ));
        for (ai, a) in r.abilities.iter().enumerate() {
            let (ops_off, ops_len) = push_slice(&mut self.ops, &a.ops);
            let (consts_off, consts_len) = push_consts(&mut self.consts, &a.adds, &a.words);
            let (targets_off, targets_len) = push_slice(&mut self.targets, &a.targets);
            let (legs_off, legs_len) = push_slice(&mut self.legs, &a.legs);
            let flags = (u8::from(a.any_player) * AB_ANY_PLAYER)
                | (u8::from(a.tap) * AB_TAP)
                | (u8::from(a.mana) * AB_MANA)
                | (u8::from(a.sorcery) * AB_SORCERY);
            let idx = self.abilities.len();
            self.abilities.push(FlatAbility {
                cost: a.cost,
                ops_off,
                consts_off,
                targets_off,
                legs_off,
                plain_word: 0,
                ops_len,
                consts_len,
                targets_len,
                legs_len,
                divide: a.divide,
                flags,
                regs: a.regs,
                modes: a.modes,
                identity: a.identity,
                zone: a.zone,
            });
            if a.mana && a.tap && ai < usize::from(own) {
                let i = ai as u8;
                let gated = (cases.any() && cases.ability_solved(card, i))
                    || (class.any() && {
                        let (min, up_to) = class.ability_req(card, i);
                        min > 1 || up_to >= 2
                    });
                if let Some(ab) = self.build_ability(card, idx, i)
                    && let Some(w) = plain_ability_word(&ab, gated)
                    && let Some(dst) = self.abilities.get_mut(idx)
                {
                    dst.flags |= AB_PLAIN;
                    dst.plain_word = w;
                }
            }
        }
    }

    fn push_spell(&mut self, card: u16, r: &Row, casting: &Castings) {
        if r.types & types::LAND != 0 {
            self.spells.push(FlatSpell::default());
            return;
        }
        let (ops_off, ops_len) = push_slice(&mut self.ops, &r.ops);
        let (consts_off, consts_len) = push_consts(&mut self.consts, &r.adds, &r.words);
        let (targets_off, targets_len) = push_slice(&mut self.targets, &r.targets);
        let flags = SP_IS_SPELL
            | (u8::from(r.gift) * SP_GIFT)
            | (u8::from(r.timing == Timing::Sorcery) * SP_SORCERY);
        self.spells.push(FlatSpell {
            cost: r.cost,
            additional: casting.additional(card),
            ops_off,
            consts_off,
            targets_off,
            ops_len,
            consts_len,
            targets_len,
            regs: r.regs,
            modes: r.modes,
            x: r.x,
            divide: r.divide,
            flags,
        });
    }

    fn push_triggers(&mut self, r: &Row) {
        let off = self.triggers.len() as u32;
        self.tr_rows.push(RowSpan {
            off,
            own: u16::from(r.own_triggers),
            total: r.triggers.len() as u16,
        });
        for t in &r.triggers {
            let (ops_off, ops_len) = push_slice(&mut self.ops, &t.ops);
            let (consts_off, consts_len) = push_consts(&mut self.consts, &t.adds, &t.words);
            let (targets_off, targets_len) = push_slice(&mut self.targets, &t.targets);
            self.triggers.push(FlatTrigger {
                filter: t.filter,
                cond: t.cond,
                members: t.members,
                ops_off,
                consts_off,
                targets_off,
                ops_len,
                consts_len,
                targets_len,
                divide: t.divide,
                on: t.on,
                seat: t.seat,
                this: t.this,
                regs: t.regs,
                modes: t.modes,
                zone: t.zone,
                once_with_prev: t.once_with_prev,
                once_ever: t.once_ever,
            });
        }
    }

    fn mark_row(&mut self, k: usize, r: &Row, casting: &Castings, statics: &Statics) {
        let card = (k + 1) as u16;
        if !r.flex.is_empty() {
            self.has_flex[k / 64] |= 1u64 << (k % 64);
        }
        if !r.player_rules.is_empty() {
            self.player_rules_row[k / 64] |= 1u64 << (k % 64);
            set_bit(&mut self.player_rules_mask, card);
        }
        if !r.cost_mods.mods.is_empty() {
            set_bit(&mut self.cost_mods_mask, card);
        }
        if casting.suspend(card).is_some()
            || casting.foretell(card).is_some()
            || casting.plot(card).is_some()
        {
            set_bit(&mut self.special_hand_mask, card);
        }
        if r.abilities.iter().any(|a| a.any_player) {
            set_bit(&mut self.any_player_mask, card);
        }
        let has_yard = casting
            .of_card(card)
            .iter()
            .any(gx_prog::casting::Casting::cast_from_yard)
            || r.split & gx_view::ce::part::split::AFTERMATH != 0;
        if has_yard {
            set_bit(&mut self.yard_cast_mask, card);
        }
        if !statics.of_card(card).is_empty() {
            set_bit(&mut self.statics_mask, card);
        }
    }

    pub(super) fn of(
        rows: &[Row],
        casting: &Castings,
        dfc: &Faces,
        class: &Levels,
        cases: &Cases,
        statics: &Statics,
    ) -> Self {
        let n = rows.len();
        let (row_words, mask_words) = (n.div_ceil(64), (n + 1).div_ceil(64));
        let mut book = Self {
            ab_rows: Vec::with_capacity(n),
            ab_masks: Vec::with_capacity(n),
            abilities: Vec::new(),
            spells: Vec::with_capacity(n),
            tr_rows: Vec::with_capacity(n),
            triggers: Vec::new(),
            subtypes: Vec::with_capacity(n),
            ops: Vec::new(),
            consts: Vec::new(),
            targets: Vec::new(),
            legs: Vec::new(),
            priced: [priced(rows, false), priced(rows, true)],
            has_flex: vec![0u64; row_words],
            player_rules_row: vec![0u64; row_words],
            player_rules_mask: vec![0u64; mask_words],
            cost_mods_mask: vec![0u64; mask_words],
            special_hand_mask: vec![0u64; mask_words],
            any_player_mask: vec![0u64; mask_words],
            yard_cast_mask: vec![0u64; mask_words],
            statics_mask: vec![0u64; mask_words],
        };
        for (k, r) in rows.iter().enumerate() {
            let card = (k + 1) as u16;
            book.subtypes.push(r.subtypes);
            book.mark_row(k, r, casting, statics);
            book.push_abilities(card, r, class, cases);
            book.push_spell(card, r, casting);
            book.push_triggers(r);
        }
        // Fold back faces into their front card id so one bit-test covers all faces.
        for card in 1..=(n as u16) {
            for f in 1..=2u8 {
                let back = dfc.row_of(card, f);
                if back == card {
                    continue;
                }
                for mask in [
                    &mut book.player_rules_mask,
                    &mut book.cost_mods_mask,
                    &mut book.any_player_mask,
                    &mut book.statics_mask,
                ] {
                    if CardMasks::has(mask, back) {
                        set_bit(mask, card);
                    }
                }
            }
        }
        book
    }

    #[inline]
    pub(super) fn card_masks(&self) -> CardMasks<'_> {
        CardMasks {
            player_rules: &self.player_rules_mask,
            cost_mods: &self.cost_mods_mask,
            special_hand: &self.special_hand_mask,
            any_player: &self.any_player_mask,
            yard_cast: &self.yard_cast_mask,
            statics: &self.statics_mask,
        }
    }

    #[inline]
    pub(super) fn subtypes(&self, card: u16) -> Subtypes {
        usize::from(card)
            .checked_sub(1)
            .and_then(|i| self.subtypes.get(i))
            .copied()
            .unwrap_or([0; gx_prog::filter::SUBTYPE_CELLS])
    }

    #[inline]
    pub(super) fn has_flex_row(&self, card: u16) -> bool {
        has_row_bit(&self.has_flex, card)
    }

    #[inline]
    pub(super) fn has_player_rules_row(&self, card: u16) -> bool {
        has_row_bit(&self.player_rules_row, card)
    }

    #[inline]
    fn build_ability(&self, card: u16, idx: usize, i: u8) -> Option<Ability<'_>> {
        let a = self.abilities.get(idx)?;
        Some(Ability {
            any_player: a.flags & AB_ANY_PLAYER != 0,
            cost: a.cost,
            tap: a.flags & AB_TAP != 0,
            mana: a.flags & AB_MANA != 0,
            effect: Spell {
                ops: get_slice(&self.ops, a.ops_off, a.ops_len),
                consts: get_slice(&self.consts, a.consts_off, a.consts_len),
                regs: a.regs,
                targets: get_slice(&self.targets, a.targets_off, a.targets_len),
                timing: if a.flags & AB_SORCERY != 0 {
                    Timing::Sorcery
                } else {
                    Timing::Instant
                },
                routine: ability_routine(card, i)?,
                additional: self.priced[usize::from(a.flags & AB_MANA != 0)],
                modes: a.modes,
                divide: a.divide,
                ..Spell::EMPTY
            },
            costs: get_slice(&self.legs, a.legs_off, a.legs_len),
            identity: a.identity,
            zone: a.zone,
        })
    }

    #[inline]
    pub(super) fn ability_printed(&self, card: u16, i: u8) -> Option<Ability<'_>> {
        let span = *self.ab_rows.get(usize::from(card).checked_sub(1)?)?;
        (u16::from(i) < span.own)
            .then(|| self.build_ability(card, span.off as usize + usize::from(i), i))?
    }

    #[inline]
    pub(super) fn printed_ability_masks(&self, card: u16) -> ([u8; 3], u8) {
        usize::from(card)
            .checked_sub(1)
            .and_then(|i| self.ab_masks.get(i))
            .copied()
            .unwrap_or(([0; 3], 0))
    }

    #[inline]
    pub(super) fn plain_mana_word(&self, card: u16, i: u8) -> Option<(u32, u8)> {
        let span = *self.ab_rows.get(usize::from(card).checked_sub(1)?)?;
        if u16::from(i) >= span.own {
            return None;
        }
        let a = self.abilities.get(span.off as usize + usize::from(i))?;
        (a.flags & AB_PLAIN != 0).then_some((a.plain_word, a.identity))
    }

    #[inline]
    pub(super) fn plain_mana_multi(
        &self,
        card: u16,
        mut want: u8,
        seat_id: u8,
    ) -> Option<(u32, u8)> {
        let span = *self.ab_rows.get(usize::from(card).checked_sub(1)?)?;
        let (mut w0, mut rest, mut mask) = (0u32, 0u16, 0u8);
        while want != 0 {
            let i = want.trailing_zeros() as u8;
            want &= want - 1;
            if u16::from(i) >= span.own {
                return None;
            }
            let a = self.abilities.get(span.off as usize + usize::from(i))?;
            if a.flags & AB_PLAIN == 0 {
                return None;
            }
            if a.identity != 0 && seat_id & a.identity == 0 {
                continue;
            }
            if a.plain_word == u32::MAX {
                return None;
            }
            let w = a.plain_word;
            let key = unit::key_of(w);
            let ty = usize::from(unit::ty(key));
            let r = key & MANA_REST;
            if ((w >> 16) & 0xff) != 1 || ty >= unit::TYPES || (mask != 0 && r != rest) {
                return None;
            }
            if mask == 0 {
                (w0, rest) = (w, r);
            }
            mask |= 1u8 << ty;
        }
        Some((w0, mask))
    }

    #[inline]
    pub(super) fn ability_row(&self, card: u16, i: u8) -> Option<Ability<'_>> {
        let span = *self.ab_rows.get(usize::from(card).checked_sub(1)?)?;
        (u16::from(i) < span.total)
            .then(|| self.build_ability(card, span.off as usize + usize::from(i), i))?
    }

    #[inline]
    pub(super) fn spell_row(&self, card: u16) -> Option<Spell<'_>> {
        let sp = self.spells.get(usize::from(card).checked_sub(1)?)?;
        if sp.flags & SP_IS_SPELL == 0 {
            return None;
        }
        Some(Spell {
            cost: sp.cost,
            additional: sp.additional,
            targets: get_slice(&self.targets, sp.targets_off, sp.targets_len),
            timing: if sp.flags & SP_SORCERY != 0 {
                Timing::Sorcery
            } else {
                Timing::Instant
            },
            ops: get_slice(&self.ops, sp.ops_off, sp.ops_len),
            consts: get_slice(&self.consts, sp.consts_off, sp.consts_len),
            regs: sp.regs,
            routine: card,
            modes: sp.modes,
            x: sp.x,
            divide: sp.divide,
            gift: sp.flags & SP_GIFT != 0,
        })
    }

    #[inline]
    fn get_trigger(&self, card: u16, i: u8, own_only: bool) -> Option<&FlatTrigger> {
        let span = *self.tr_rows.get(usize::from(card).checked_sub(1)?)?;
        let lim = if own_only { span.own } else { span.total };
        (u16::from(i) < lim).then(|| self.triggers.get(span.off as usize + usize::from(i)))?
    }

    #[inline]
    fn build_trigger<'a>(&'a self, card: u16, i: u8, t: &'a FlatTrigger) -> Option<Trigger<'a>> {
        let routine = trigger_routine(card, i)?;
        Some(Trigger {
            on: t.on,
            seat: t.seat,
            this: t.this,
            filter: t.filter,
            effect: Spell {
                ops: get_slice(&self.ops, t.ops_off, t.ops_len),
                consts: get_slice(&self.consts, t.consts_off, t.consts_len),
                regs: t.regs,
                targets: get_slice(&self.targets, t.targets_off, t.targets_len),
                routine,
                modes: t.modes,
                divide: t.divide,
                ..Spell::EMPTY
            },
        })
    }

    #[inline]
    pub(super) fn trigger_printed(&self, card: u16, i: u8) -> Option<Trigger<'_>> {
        self.build_trigger(card, i, self.get_trigger(card, i, true)?)
    }

    #[inline]
    pub(super) fn trigger_row(&self, card: u16, i: u8) -> Option<Trigger<'_>> {
        self.build_trigger(card, i, self.get_trigger(card, i, false)?)
    }

    #[inline]
    pub(super) fn trigger_zone(&self, card: u16, i: u8) -> u8 {
        self.get_trigger(card, i, false).map_or(0, |t| t.zone)
    }

    #[inline]
    pub(super) fn trigger_cond(&self, routine: u16) -> Cond {
        trigger_split(routine)
            .and_then(|(c, i)| self.get_trigger(c, i, false))
            .map_or(Cond::NONE, |t| t.cond)
    }

    #[inline]
    pub(super) fn once_with_prev(&self, routine: u16) -> bool {
        trigger_split(routine)
            .and_then(|(c, i)| self.get_trigger(c, i, false))
            .is_some_and(|t| t.once_with_prev)
    }

    #[inline]
    pub(super) fn once_ever(&self, routine: u16) -> bool {
        trigger_split(routine)
            .and_then(|(c, i)| self.get_trigger(c, i, false))
            .is_some_and(|t| t.once_ever)
    }

    #[inline]
    pub(super) fn trigger_members(&self, routine: u16) -> [Cond; 2] {
        trigger_split(routine)
            .and_then(|(c, i)| self.get_trigger(c, i, false))
            .map_or([Cond::NONE; 2], |t| t.members)
    }
}

impl super::RealBook {
    #[inline]
    pub(super) fn flex_pips_of(&self, row: u16) -> &[gx_prog::spell::FlexPip] {
        if self.flat.has_flex_row(row) {
            self.row(row).map_or(&[], |r| &r.flex)
        } else {
            &[]
        }
    }

    #[inline]
    pub(super) fn player_rules_of(&self, row: u16) -> &[gx_prog::player_rule::PlayerRule] {
        if self.flat.has_player_rules_row(row) {
            self.row(row).map_or(&[], |r| &r.player_rules)
        } else {
            &[]
        }
    }
}
