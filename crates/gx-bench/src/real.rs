//! `gx-bench::real`: a program of real cards, compiled from the pinned oracle-grammar release
//! through the front-end proof of concept (`gx-front::lower`, `gx-compile::poc`), and the four
//! decks the `real_game` bench and test play.
//!
//! Decks are picked deterministically from the lowerable pool: the four colours with the most
//! lowerable mono-coloured nonland cards (ties in WUBRG order) each give one deck of that colour's
//! basic land plus its lowerable mono-coloured and colourless nonland cards, one copy each, in
//! (mana value, Oracle id) order, up to [`SPELLS`] cards; the rest of the 100 are that basic land.
//! Card names stay in memory (and in an optional gitignored deck list); nothing here is card text.
//!
//! Design: [14-speed-alloc.md](../../../docs/hld/14-speed-alloc.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

pub mod case;
pub mod casting;
pub mod cda;
pub mod class;
pub mod cmdr;
pub mod copyex;
pub mod costred;
pub mod cycling;
pub mod effects;
pub mod enter;
pub mod faces;
pub mod flat;
mod layer_op;
pub mod legality;
mod picks;
pub use legality::{legalities, legality_of};
pub mod mana;
pub mod mech;
pub mod modal;
pub mod pay;
mod poc;
pub mod protection;
pub mod replace;
pub mod rows;
mod rows_of;
pub mod rule;
pub mod saga;
pub mod side;
pub mod statics;
pub mod tokens;
mod trig;
pub mod upto;
pub mod watches;
mod windows;

pub(crate) use rows::{colour_of, deck_facts};
pub use rows::{compile_lowered, compile_row};
pub use windows::{
    FAR, FAR_ABILITIES, NEAR, TRIGGERS, ability_routine, ability_split, trigger_routine,
    trigger_split,
};

use gx_compile::filter::Subtypes;
use gx_compile::layout::{Row, types};
use gx_front::{lower, ogram};
use gx_prog::spell::{Ability, MAX_ABILITIES, MAX_TRIGGERS, Spell, Trigger};
use gx_view::ce::part::features::Features;
use gx_view::ce::part::{Face, Part, Program, Static, level_src};

/// Nonland cards per deck, at most (the rest are basic lands).
pub const SPELLS: usize = 60;
/// Cards per deck.
pub const DECK: usize = 100;

/// The real-card program: one compiled row per card id (id = index + 1).
pub struct RealBook {
    pub(crate) rows: Vec<Row>,
    /// Compact contiguous tables for abilities, spells, triggers, subtypes, and card bitsets.
    flat: flat::FlatBook,
    /// Some row has a triggered ability (`Features::triggers`).
    triggers: bool,
    /// The static abilities (`Program::statics`, `Program::part`).
    statics: statics::Statics,
    /// The Class level gates (`Program::has_class_levels` and its readers).
    class: class::Levels,
    /// The Saga chapter facts (`Program::has_sagas` and its readers).
    sagas: saga::Sagas,
    /// The Attractions' lit numbers (`Program::lights`).
    lights: saga::Lights,
    /// The sticker sheets (`Program::sticker_sheet`).
    sheets: saga::Sheets,
    /// The Case gates (`Program::has_cases` and the solved gates).
    cases: case::Cases,
    copy: copyex::CopyExcepts,
    watches: watches::Watches,
    /// Token faces: rows past the cards ([`tokens`]).
    tokens: usize,
    /// The names each token row's faces print, in row order ([`RealBook::token_names`]).
    printed: Vec<Vec<String>>,
    /// Names no card of the program has, with their ids ([`RealBook::other_names`]).
    other_names: Vec<(String, u16)>,
    /// The rare counter names its cards use, in the order of their numbers (`Program::rare_counters`).
    rare_counters: Vec<u8>,
    /// Two-faced cards: their back-face rows, after the tokens ([`faces`]).
    dfc: faces::Faces,
    /// The names a player may choose ([`faces::choosable`]).
    choosable: Vec<u32>,
    /// Each row's layer-0 face, built once (`Program::face` is one copy).
    faces: Vec<Face>,
    /// Some row has two or more cost-free mana abilities (`Features::flex_mana`).
    flex: bool,
    /// Some row's cost has a hybrid or Phyrexian symbol (`Program::has_flex_pips`).
    flex_pips: bool,
    /// Some row has a "tapped for mana" trigger (`Program::has_mana_trigger`).
    mana_trigger: bool,
    /// The keyword mechanics' program facts (`Program::has_landwalk`).
    mech: mech::Facts,
    /// How faces enter (`Program::has_entries`, `Program::entry`).
    enter: enter::Entries,
    /// Commander colour identities (`Program::identity`).
    cmdr: cmdr::Identities,
    /// Spell cost modifiers (`Program::has_cost_mods`, `Program::cost_mods`).
    cost_mods: costred::CostMods,
    /// Modal spells' target offsets (`Program::mode_targets`).
    modes: modal::Modes,
    any_player: bool,
    /// Abilities worked from a hand (`Program::has_hand_abilities`).
    hand: cycling::HandAbilities,
    /// Characteristic-defining abilities (`Program::has_cda`).
    cda: cda::Cdas,
    /// Synthetic cost abilities (`Program::cost_ability`).
    pay: pay::CostAbilities,
    /// Ways to cast (`Program::has_casting`).
    casting: casting::Castings,
    /// Rows only a few cards have (`Program::side_flags`).
    side: side::Side,
    /// Restricted mana (`Program::has_restricted_mana`).
    mana: mana::RestrictedMana,
    /// Rule changes (`Program::has_rules`).
    rules: rule::Rules,
    /// Combat checks (`Program::has_combat_checks`, `Program::combat_checks`).
    combat: rule::Combat,
    /// Player rules and can't be countered (`Program::player_rules`).
    players: rule::Players,
    /// Replacement and prevention definitions (`Program::repl_defs`).
    replace: replace::Replaces,
    /// The loop fingerprint's tally caps (`Program::tally_clamp`).
    tally: gx_prog::spell::tally::Clamp,
    /// What only some programs count or read (`Program::has_crimes`, `has_turn_rules`).
    rare: rows::Rare,
    /// Some row has a target-total cap (`Program::has_target_totals`), found once.
    totals: bool,
    /// Some spell or ability has a run word (`Program::has_run_words`), found once.
    runs: bool,
    /// The dungeon faces' room graphs, by row (`Program::dungeons`; CR 309.2).
    dungeons: Vec<gx_prog::dungeon::Dungeon>,
}

/// The decks and the program they are built from.
pub struct Real {
    /// The program.
    pub book: RealBook,
    /// Four decks of card ids.
    pub decks: [Vec<u16>; 4],
    /// Names per card id (index = id - 1), for a gitignored deck list only.
    pub names: Vec<String>,
    /// Lowerable cards in the pool.
    pub lowerable: usize,
    /// The deck colours, WUBRG index.
    pub colours: [u8; 4],
    /// Nonland cards per deck.
    pub spells: [usize; 4],
    /// The deck check's facts by card id (index 0 unused): identity, the
    /// colours a card could produce and its basic land types from its faces
    /// (`gx_compile::layout::deck_facts`), its kinds from its row, its
    /// legality word from the release's statuses (15 "Legality word").
    pub facts: Vec<gx_prog::card::DeckFacts>,
}

impl RealBook {
    /// The compiled row of card id `card`.
    #[inline]
    pub fn row(&self, card: u16) -> Option<&Row> {
        self.rows.get(usize::from(card).checked_sub(1)?)
    }
}

impl Program for RealBook {
    fn subtypes(&self, card: u16, f: u8) -> gx_prog::filter::Subtypes {
        self.flat.subtypes(self.dfc.row_of(card, f))
    }
    fn face(&self, card: u16, f: u8) -> Face {
        let card = self.dfc.row_of(card, f);
        usize::from(card)
            .checked_sub(1)
            .and_then(|i| self.faces.get(i))
            .copied()
            .unwrap_or_default()
    }
    fn layout(&self, card: u16) -> u8 {
        self.dfc.layout(card)
    }
    fn features(&self) -> Features {
        Features {
            faces: self.dfc.any() || self.casting.any_morph(),
            triggers: self.triggers,
            flex_mana: self.flex,
        }
    }
    fn split_flags(&self, card: u16) -> u8 {
        self.dfc.split_flags(card)
    }
    #[rustfmt::skip]
    fn has_aftermath(&self) -> bool { self.dfc.has_aftermath() }
    rows::rare_methods!(self);
    #[rustfmt::skip]
    fn tally_clamp(&self) -> &gx_prog::spell::tally::Clamp { &self.tally }
    #[rustfmt::skip]
    fn siege_subtype(&self) -> u16 { self.dfc.siege }
    #[rustfmt::skip]
    fn role_subtype(&self) -> u16 { self.dfc.role }
    #[rustfmt::skip]
    fn subtype_types(&self, id: u16) -> u16 { self.mech.subtype_types(id) }
    #[rustfmt::skip]
    fn subtype_id_end(&self) -> u16 { self.mech.subtype_id_end() }
    #[rustfmt::skip]
    fn subtype_name(&self, id: u16) -> Option<&str> { self.mech.subtype_name(id) }
    fn statics(&self, card: u16, f: u8) -> &[Static] {
        self.statics.of_card(self.dfc.row_of(card, f))
    }
    #[rustfmt::skip]
    fn has_statics(&self) -> bool { self.statics.any() }
    #[rustfmt::skip]
    fn has_ascend(&self) -> bool { self.statics.gives() != 0 }
    #[rustfmt::skip]
    fn gives_designations(&self) -> u8 { self.statics.gives() }
    #[rustfmt::skip]
    fn statics_off_field(&self) -> Option<&[u64]> { self.statics.off_field() }
    #[rustfmt::skip]
    fn card_masks(&self) -> Option<gx_view::ce::part::CardMasks<'_>> { Some(self.flat.card_masks()) }
    fn part(&self, routine: u16, part: u8) -> Option<Part> {
        self.statics
            .part(routine, part)
            .or_else(|| effects::part(&self.rows, &self.statics, routine, part))
    }
    fn granted_static(&self, routine: u16) -> Option<gx_view::ce::part::GrantedStatic<'_>> {
        let own = self.statics.granted(routine)?;
        let repl = self.replace.of_static(routine);
        Some(gx_view::ce::part::GrantedStatic { repl, ..own })
    }
    fn gives_cast_ban(&self) -> bool {
        self.statics.any_given_ban()
    }
    fn gives_replacement(&self) -> bool {
        self.replace.gives()
    }
    fn gives_wide_rule(&self) -> bool {
        self.statics.any_given_wide_rule()
    }
    fn gives_spell_cost(&self) -> bool {
        self.statics.any_given_spell_cost() || self.side.permits.any_cost()
    }
    fn spell(&self, card: u16, f: u8) -> Option<Spell<'_>> {
        self.spell_row(self.dfc.row_of(card, f))
    }
    fn spell_by_routine(&self, routine: u16) -> Option<Spell<'_>> {
        (routine < statics::BASE)
            .then(|| self.spell_row(routine))
            .flatten()
    }
    fn ability(&self, card: u16, f: u8, i: u8) -> Option<Ability<'_>> {
        self.ability_printed(self.dfc.row_of(card, f), i)
    }
    fn printed_ability_masks(&self, card: u16, f: u8) -> Option<([u8; 3], u8)> {
        Some(self.flat.printed_ability_masks(self.dfc.row_of(card, f)))
    }
    fn ability_by_routine(&self, routine: u16) -> Option<Ability<'_>> {
        let (card, i) = ability_split(routine)?;
        self.ability_row(card, i)
    }
    #[rustfmt::skip]
    fn plain_mana_word(&self, c: u16, f: u8, i: u8) -> Option<Option<(u32, u8)>> { Some(self.flat.plain_mana_word(self.dfc.row_of(c, f), i)) }
    #[rustfmt::skip]
    fn plain_mana_multi(&self, c: u16, f: u8, w: u8, s: u8) -> Option<Option<(u32, u8)>> { Some(self.flat.plain_mana_multi(self.dfc.row_of(c, f), w, s)) }
    fn has_flex_pips(&self) -> bool {
        self.flex_pips
    }
    fn flex_pips(&self, card: u16, f: u8) -> &[gx_prog::spell::FlexPip] {
        self.flex_pips_of(self.dfc.row_of(card, f))
    }
    fn morph_flex(&self, card: u16) -> &[gx_prog::spell::Leg] {
        self.row(self.dfc.row_of(card, 0))
            .map_or(&[], |r| &r.morph_legs)
    }
    fn has_mana_trigger(&self) -> bool {
        self.mana_trigger
    }
    fn has_landwalk(&self) -> bool {
        self.mech.landwalk()
    }
    fn has_class_levels(&self) -> bool {
        self.class.any()
    }
    fn static_min_level(&self, card: u16, f: u8, i: u8) -> u8 {
        self.class.static_min(self.dfc.row_of(card, f), i)
    }
    fn trigger_min_level(&self, card: u16, f: u8, i: u8) -> u8 {
        self.class.trigger_min(self.dfc.row_of(card, f), i)
    }
    fn ability_level_req(&self, routine: u16) -> (u8, u8) {
        ability_split(routine).map_or((0, 0), |(c, i)| self.class.ability_req(c, i))
    }
    fn record_min_level(&self, card: u16, f: u8, source: u8, i: u8) -> u8 {
        let row = self.dfc.row_of(card, f);
        match source {
            level_src::PLAYER_RULE if self.cases.rule_solved(row, i) => level_src::SOLVED,
            level_src::PLAYER_RULE => self.class.rule_min(row, i),
            level_src::REPLACEMENT if self.cases.repl_solved(row, i) => level_src::SOLVED,
            level_src::REPLACEMENT => self.class.repl_min(row, i),
            level_src::COST_MOD => self.class.cost_min(row, i),
            // The compiler refuses every other list's level-gated record.
            _ => 0,
        }
    }
    #[rustfmt::skip]
    fn attraction_subtype(&self) -> u16 { self.lights.subtype }
    #[rustfmt::skip]
    fn lights(&self, card: u16, f: u8) -> u8 { self.lights.of_card(self.dfc.row_of(card, f)) }
    #[rustfmt::skip]
    fn has_stickers(&self) -> bool { self.sheets.any() }
    #[rustfmt::skip]
    fn counts_stickers(&self) -> bool { self.sheets.counted }
    #[rustfmt::skip]
    fn sticker_sheet(&self, card: u16) -> Option<&gx_prog::sticker::Sheet> { self.sheets.of_card(card) }
    #[rustfmt::skip]
    fn name_words(&self, name: u32) -> &[u16] { self.sheets.words(name) }
    #[rustfmt::skip]
    fn name_of(&self, words: &[u16]) -> u32 { self.sheets.name_of(words) }
    fn has_sagas(&self) -> bool {
        self.sagas.any()
    }
    fn saga_subtype(&self) -> u16 {
        self.sagas.subtype()
    }
    fn final_chapter(&self, card: u16, f: u8) -> u8 {
        self.sagas.final_chapter(self.dfc.row_of(card, f))
    }
    fn trigger_chapter(&self, card: u16, f: u8, i: u8) -> u8 {
        self.sagas.trigger_chapter(self.dfc.row_of(card, f), i)
    }
    fn has_cases(&self) -> bool {
        self.cases.any()
    }
    fn static_requires_solved(&self, card: u16, f: u8, i: u8) -> bool {
        self.cases.static_solved(self.dfc.row_of(card, f), i)
    }
    fn trigger_case_gate(&self, card: u16, f: u8, i: u8) -> u8 {
        self.cases.trigger_gate(self.dfc.row_of(card, f), i)
    }
    fn ability_requires_solved(&self, routine: u16) -> bool {
        ability_split(routine).is_some_and(|(c, i)| self.cases.ability_solved(c, i))
    }
    fn trigger_solves_by_routine(&self, routine: u16) -> bool {
        trigger_split(routine).is_some_and(|(c, i)| self.cases.solves(c, i))
    }
    fn basic_land_subtypes(&self) -> [u16; 5] {
        self.mech.basics()
    }
    fn face_down_subtype(&self, profile: u8) -> u16 {
        self.mech.face_down_subtype(profile)
    }
    fn ward_costs(&self) -> &[gx_prog::spell::Pips] {
        self.mech.ward_costs()
    }
    fn ward_cost(&self, card: u16, f: u8) -> gx_prog::spell::Pips {
        mech::ward_cost(&self.rows, self.dfc.row_of(card, f))
    }
    fn ward_life(&self, card: u16, f: u8) -> u8 {
        self.mech.ward_life(&self.rows, self.dfc.row_of(card, f))
    }
    fn ward_parts(&self, i: u8) -> Option<(gx_prog::spell::Pips, &[gx_prog::spell::Leg])> {
        self.mech.ward_parts(&self.rows, i)
    }
    fn hexproof_from(&self, card: u16, f: u8) -> (u8, u16) {
        mech::hexproof_from(&self.rows, self.dfc.row_of(card, f))
    }
    fn enchant_controller(&self, card: u16, f: u8) -> u8 {
        mech::enchant_controller(&self.rows, self.dfc.row_of(card, f))
    }
    fn enchant_filter(&self, card: u16, f: u8) -> Option<&gx_prog::filter::Filter> {
        mech::enchant_filter(&self.rows, self.dfc.row_of(card, f))
    }
    fn has_enchant_filters(&self) -> bool {
        self.mech.enchant_filters()
    }
    fn has_rebound(&self) -> bool {
        self.mech.rebound()
    }
    fn rebound(&self, card: u16, f: u8) -> bool {
        mech::rebound(&self.rows, self.dfc.row_of(card, f))
    }
    fn reads_cast_from(&self, card: u16, f: u8) -> bool {
        mech::reads_cast_from(&self.rows, self.dfc.row_of(card, f))
    }
    fn granted_protection_filter(&self, id: u8) -> Option<&gx_prog::filter::Filter> {
        self.mech.granted_protection_filter(id)
    }
    fn granted_protection_keeps(&self, id: u8) -> u8 {
        self.mech.granted_protection_keeps(id)
    }
    fn protection_filters(&self, card: u16, f: u8) -> &[gx_prog::filter::Filter] {
        protection::filters(&self.rows, self.dfc.row_of(card, f))
    }
    fn trigger(&self, card: u16, f: u8, i: u8) -> Option<Trigger<'_>> {
        self.trigger_printed(self.dfc.row_of(card, f), i)
    }
    fn trigger_by_routine(&self, routine: u16) -> Option<Trigger<'_>> {
        let (c, i) = trigger_split(routine)?;
        self.trigger_row(c, i)
    }
    /// The ids of the rows it has: the program of one game has few of them.
    fn some_routine(&self, is: &mut dyn FnMut(u16) -> bool) -> bool {
        (1..).take(self.rows.len()).any(|c| {
            let abilities = (0..MAX_ABILITIES).filter_map(|i| windows::ability_routine(c, i));
            let triggers = (0..MAX_TRIGGERS).filter_map(|i| windows::trigger_routine(c, i));
            is(c) || abilities.chain(triggers).any(&mut *is)
        })
    }
    fn has_entries(&self) -> bool {
        self.enter.any() || self.sagas.any_read_ahead()
    }
    fn read_ahead(&self, card: u16, f: u8) -> bool {
        self.sagas.read_ahead(self.dfc.row_of(card, f))
    }
    fn entry(&self, card: u16, f: u8) -> gx_prog::enter::Entry {
        self.enter.of_card(self.dfc.row_of(card, f))
    }
    fn has_turn_entries(&self) -> bool {
        self.enter.any_turned()
    }
    fn turn_entry(&self, card: u16, f: u8) -> gx_prog::enter::Entry {
        self.enter.turned_of_card(self.dfc.row_of(card, f))
    }
    fn entry_bound(&self, card: u16, f: u8) -> u8 {
        self.enter.bound_of_card(self.dfc.row_of(card, f))
    }
    fn has_entry_sizes(&self) -> bool {
        self.enter.any_sizes()
    }
    fn has_entry_grants(&self) -> bool {
        self.enter.any_grants()
    }
    fn has_yard_entry_grants(&self) -> bool {
        self.enter.any_yard_grants()
    }
    fn entry_grants(&self, card: u16, f: u8) -> &[gx_prog::enter::Grant] {
        self.enter.grants_of_card(self.dfc.row_of(card, f))
    }
    fn identity(&self, card: u16) -> u8 {
        self.cmdr.of_card(card)
    }
    fn has_cost_mods(&self) -> bool {
        self.cost_mods.any() || self.statics.any_given_costs()
    }
    fn cost_mods(&self, card: u16, f: u8) -> &[gx_prog::costmod::CostMod] {
        self.cost_mods.of_card(self.dfc.row_of(card, f))
    }
    fn side_flags(&self) -> u32 {
        self.side.flags()
    }
    fn side_filter(&self, table: u8, key: u32) -> Option<&gx_prog::filter::Filter> {
        self.side.filter(table, key)
    }
    fn cast_extra(&self, card: u16, f: u8, record: u8) -> Option<&gx_prog::side::CastExtra> {
        self.side.cast_extra(self.dfc.row_of(card, f), record)
    }
    fn words(&self, card: u16, f: u8) -> u16 {
        self.side.words(self.dfc.row_of(card, f))
    }
    fn pick_rules(&self, routine: u16) -> Option<&gx_prog::side::PickRules> {
        self.side.pick_rules(routine)
    }
    fn permit_printed(&self, card: u16, f: u8, record: u8) -> Option<u16> {
        self.side.permits.printed(self.dfc.row_of(card, f), record)
    }
    fn permit_made(&self, routine: u16, index: u8) -> Option<u16> {
        self.side.permits.made(routine, index)
    }
    fn permit(&self, at: u16) -> Option<&gx_prog::side::Permit> {
        self.side.permits.get(at)
    }
    fn has_static_conds(&self) -> bool {
        self.statics.any_conds()
    }
    fn static_cond(&self, card: u16, f: u8, i: u8) -> u8 {
        let card = self.dfc.row_of(card, f);
        self.statics.cond_of(card, i)
    }
    fn static_cond_arg(&self, card: u16, f: u8, i: u8) -> (u16, u8) {
        let card = self.dfc.row_of(card, f);
        self.statics.cond_arg_of(card, i)
    }
    fn static_cond_filter(&self, card: u16, f: u8, i: u8) -> Option<&gx_prog::filter::Filter> {
        self.statics.cond_filter_of(self.dfc.row_of(card, f), i)
    }
    fn static_cond_tree(
        &self,
        card: u16,
        f: u8,
        i: u8,
    ) -> Option<gx_prog::static_cond::Compound<'_>> {
        self.statics.cond_tree_of(self.dfc.row_of(card, f), i)
    }
    #[rustfmt::skip]
    fn has_dynamic_static_conds(&self) -> bool { self.statics.any_dynamic() }
    #[rustfmt::skip]
    fn has_hand_stack_reads(&self) -> bool { self.statics.any_hand_stack() }
    fn gives_split_second(&self) -> bool {
        self.statics.split_second()
    }
    #[rustfmt::skip]
    fn has_unless_rules(&self) -> bool { self.statics.any_unless() }
    fn has_count_status(&self) -> bool {
        self.statics.has_count_status()
    }
    fn mode_targets(&self, routine: u16) -> &[u8] {
        self.modes.of_routine(routine)
    }
    #[rustfmt::skip]
    fn mode_pick(&self, routine: u16) -> gx_prog::spell::ModePick { self.modes.pick_of_routine(routine) }
    modal::mode_methods!(self);
    upto::count_methods!(self);
    fn mode_history(&self, routine: u16) -> u8 {
        self.modes.history_of_routine(routine)
    }
    #[rustfmt::skip]
    fn trigger_cond(&self, routine: u16) -> gx_prog::spell::Cond { self.trigger_cond_of(routine) }
    #[rustfmt::skip]
    fn once_with_prev(&self, routine: u16) -> bool { self.once_with_prev_of(routine) }
    #[rustfmt::skip]
    fn once_ever(&self, routine: u16) -> bool { self.once_ever_of(routine) }
    #[rustfmt::skip]
    fn trigger_cond_members(&self, routine: u16) -> [gx_prog::spell::Cond; 2] { self.trigger_members_of(routine) }
    fn has_any_player_abilities(&self) -> bool {
        self.any_player
    }
    fn has_hand_abilities(&self) -> bool {
        self.hand.any()
    }
    fn hand_abilities(&self, card: u16, f: u8) -> u8 {
        self.hand.of_card(self.dfc.row_of(card, f))
    }
    fn printed_abilities(&self, card: u16, f: u8) -> u8 {
        self.hand.printed_of_card(self.dfc.row_of(card, f))
    }
    fn has_graveyard_abilities(&self) -> bool {
        self.hand.yard()
    }
    fn has_exile_abilities(&self) -> bool {
        self.hand.exile
    }
    fn gives_hand_abilities(&self) -> bool {
        self.hand.given()
    }
    fn has_graveyard_triggers(&self) -> bool {
        self.hand.yard_triggers()
    }
    fn has_command_triggers(&self) -> bool {
        self.hand.command_triggers()
    }
    fn trigger_zone(&self, card: u16, f: u8, i: u8) -> u8 {
        self.trigger_zone_of(self.dfc.row_of(card, f), i)
    }
    fn has_cda(&self) -> bool {
        self.cda.any()
    }
    fn cda(&self, card: u16, f: u8) -> &[gx_prog::cda::Cda] {
        self.cda.of_card(self.dfc.row_of(card, f))
    }
    fn cost_ability(&self, routine: u16) -> Option<Ability<'_>> {
        self.pay.of_routine(routine)
    }
    fn has_suspend(&self) -> bool {
        self.casting.any_suspend()
    }
    fn suspend(&self, card: u16) -> Option<(u8, gx_prog::spell::Pips)> {
        self.casting.suspend(self.dfc.row_of(card, 0))
    }
    fn has_foretell(&self) -> bool {
        self.casting.any_foretell()
    }
    fn foretell_cost(&self, card: u16) -> Option<gx_prog::spell::Pips> {
        self.casting.foretell(self.dfc.row_of(card, 0))
    }
    fn has_face_down_cast(&self, card: u16) -> bool {
        self.morph_cost(card).is_some()
    }
    fn morph_cost(&self, card: u16) -> Option<gx_prog::spell::Pips> {
        self.casting.morph(self.dfc.row_of(card, 0))
    }
    fn is_megamorph(&self, card: u16) -> bool {
        self.row(self.dfc.row_of(card, 0))
            .is_some_and(|r| r.mech.megamorph)
    }
    fn face_down_profile(&self, card: u16) -> u8 {
        self.casting.face_down_profile(self.dfc.row_of(card, 0))
    }
    fn plot_flex(&self, card: u16) -> &[gx_prog::spell::Leg] {
        self.casting.plot_flex(self.dfc.row_of(card, 0))
    }
    fn suspend_flex(&self, card: u16) -> &[gx_prog::spell::Leg] {
        self.casting.suspend_flex(self.dfc.row_of(card, 0))
    }
    fn has_plot(&self) -> bool {
        self.casting.any_plot()
    }
    fn plots_from_top(&self) -> bool {
        self.casting.plots_from_top()
    }
    fn plot_cost(&self, card: u16) -> Option<gx_prog::spell::Pips> {
        self.casting.plot(self.dfc.row_of(card, 0))
    }
    fn has_casting(&self) -> bool {
        self.casting.any() || self.statics.any_way() || self.side.permits.any_cost()
    }
    fn has_when_attacked(&self) -> bool {
        self.casting.any_when_attacked()
    }
    fn casting(&self, card: u16, f: u8) -> &[gx_prog::casting::Casting] {
        self.casting.of_card(self.dfc.row_of(card, f))
    }
    fn added_cost(&self, n: u8) -> Option<(u16, u8, u8)> {
        let permits = (0..u16::MAX).map_while(|i| self.permit(i));
        let cards = (1..=u16::MAX).take(self.rows.len());
        let given = self.statics.ways();
        gx_prog::casting::added_at(n, permits, cards, |c, f| self.casting(c, f), given)
    }
    fn has_alt_riders(&self) -> bool {
        self.casting.any_rider()
    }
    fn alt_rider(&self, card: u16, f: u8) -> u8 {
        self.casting.rider(self.dfc.row_of(card, f))
    }
    casting::madness_methods!(self);
    fn has_restricted_mana(&self) -> bool {
        self.mana.any()
    }
    fn mana_only(&self) -> &[gx_prog::mana_only::Row] {
        self.mana.only()
    }
    #[rustfmt::skip]
    fn mana_tells_copies_apart(&self) -> bool { self.mana.tells_copies_apart() }
    fn mana_riders(&self) -> &[gx_prog::mana_rider::Row] {
        self.mana.riders()
    }
    fn rare_counters(&self) -> &[u8] {
        &self.rare_counters
    }
    fn mana_sources(&self) -> &[gx_prog::filter::Filter] {
        self.mana.sources()
    }
    mana::typed_methods!(self);
    rule::again_methods!(self);
    fn has_rules(&self) -> bool {
        self.rules.any()
    }
    fn has_combat_checks(&self) -> bool {
        self.combat.any()
    }
    fn effects_bar_targets(&self) -> bool {
        self.combat.bars_targets()
    }
    fn has_as_unblocked(&self) -> bool {
        self.combat.as_unblocked()
    }
    fn has_repl_defs(&self) -> bool {
        self.replace.any()
    }
    fn has_cant_move(&self) -> bool {
        self.replace.cant_move()
    }
    fn has_cant_enter(&self) -> bool {
        self.replace.cant_enter()
    }
    fn has_chance_rows(&self) -> bool {
        self.replace.chance()
    }
    fn has_whole_draws(&self) -> bool {
        self.replace.whole_draws()
    }
    fn repl_token(&self, card: u16, rider: u16) -> u16 {
        self.replace.token(card, rider)
    }
    fn repl_body(&self, k: u8) -> Option<&gx_prog::repl::body::Body> {
        self.replace.body(k)
    }
    fn repl_defs(&self, card: u16, f: u8) -> &[gx_view::repl_index::ReplDef] {
        self.replace.of_card(self.dfc.row_of(card, f))
    }
    fn repl_filter(&self, card: u16, f: u8, k: u16) -> Option<&gx_prog::filter::Filter> {
        replace::filter(&self.rows, self.dfc.row_of(card, f), k)
    }
    fn repl_cond(&self, card: u16, f: u8, k: u16) -> Option<(&gx_prog::spell::Cond, u16)> {
        replace::cond(&self.rows, self.dfc.row_of(card, f), k)
    }
    fn has_repl_routines(&self) -> bool {
        self.replace.routines()
    }
    fn repl_routine(&self, routine: u16) -> Option<gx_view::repl_index::ReplDef> {
        self.replace.created(routine)
    }
    fn repl_routine_at(&self, routine: u16, index: u16) -> Option<gx_view::repl_index::ReplDef> {
        self.replace.created_at(routine, index)
    }
    fn effect_block(&self, routine: u16, part: u8) -> Option<&gx_prog::combat::Check> {
        effects::block(&self.rows, routine, part)
    }
    fn end_cost(&self, routine: u16, part: u8) -> Option<gx_prog::spell::Pips> {
        effects::end_cost(&self.rows, routine, part)
    }
    fn combat_checks(&self, card: u16, f: u8) -> &[gx_prog::combat::Check] {
        self.row(self.dfc.row_of(card, f))
            .map_or(&[], |r| &r.combat)
    }
    #[rustfmt::skip]
    fn has_player_rules(&self) -> bool { self.players.any() || self.rare.turn_rules }
    #[rustfmt::skip]
    fn has_search_top(&self) -> bool { self.players.search_top() }
    // CR 702.187c: a land with mayhem is a permission to play it too.
    #[rustfmt::skip]
    fn has_play_permits(&self) -> bool { self.players.permits() || self.casting.any_mayhem_land() }
    fn has_loyalty_grants(&self) -> bool {
        self.players.loyalty()
    }
    #[rustfmt::skip]
    fn has_retain_mana(&self) -> bool { self.players.retains() }
    #[rustfmt::skip]
    fn has_flash_for(&self) -> bool { self.players.flash() || self.rare.turn_rules }
    fn player_rules(&self, card: u16, f: u8) -> &[gx_prog::player_rule::PlayerRule] {
        self.player_rules_of(self.dfc.row_of(card, f))
    }
    fn cant_be_countered(&self, card: u16, f: u8) -> Option<&gx_prog::spell::Cond> {
        (self.row(self.dfc.row_of(card, f))?.cant_be_countered).as_ref()
    }
    fn cant_be_copied(&self, card: u16, f: u8) -> bool {
        (self.row(self.dfc.row_of(card, f))).is_some_and(|r| r.cant_be_copied)
    }
    #[rustfmt::skip]
    fn copy_except(&self, id: u16) -> gx_prog::copy::CopyExcept { self.copy.get(id) }
    fn has_copy_abilities(&self) -> bool {
        self.copy.any_given()
    }
    #[rustfmt::skip]
    fn history_watches(&self) -> &[gx_prog::spell::tally::Watch] { self.watches.all() }
    #[rustfmt::skip]
    fn history_kept(&self) -> &[gx_prog::spell::tally::Kept] { self.watches.kept() }
    #[rustfmt::skip]
    fn name_count(&self) -> u32 { self.len() as u32 }
    fn numbered_name(&self, number: u32) -> u32 {
        // A split card stands for its left half's name (CR 709.4a, `faces::name_cards`).
        let [name, _] = gx_prog::table::name::each(self.face(number as u16, 0).name);
        if name == 0 { number } else { name }
    }
    #[rustfmt::skip]
    fn choosable_names(&self) -> &[u32] { &self.choosable }
    /// The card of that name, before a face or half of it: a split card's id is its left half's.
    fn named_face(&self, id: u32) -> Option<Face> {
        let row = |i: u32| self.faces.get(usize::try_from(i.checked_sub(1)?).ok()?);
        let whole = row(id).filter(|f| f.name == id && id <= self.name_count());
        whole.or_else(|| row(self.dfc.named(id)?.into())).copied()
    }
    #[rustfmt::skip]
    fn dungeons(&self) -> &[gx_prog::dungeon::Dungeon] { &self.dungeons }
}

/// Why the real-card program is not available.
#[derive(Debug)]
pub enum Missing {
    /// No release in `.cards/oracle-grammar/` (the bench skips).
    Absent,
    /// The release did not check or a card did not compile.
    Broken(String),
}

/// The rows of a program's cards and tokens, those of the back faces, the Cases and the linked tokens.
type Compiled = (Vec<Row>, Vec<Row>, case::Cases, tokens::Linked);

impl RealBook {
    /// The rows of `cards` with the tables of `st`.
    fn compiled(cards: &[&lower::Lowered], st: &Subtypes) -> Result<Compiled, String> {
        faces::name_cards(cards.iter().copied(), st);
        let (mut rows, cases) = case::compile_all(cards, st)?;
        // The back faces of two-faced cards (CR 712.1) are rows after the tokens.
        let mut backs = faces::compile(cards, &mut rows, st)?;
        // Token faces become rows past the cards (card id = index + 1), then every row gets its copy templates.
        let linked = tokens::link_named(&mut rows, &mut backs, st)?;
        Ok((rows, backs, cases, linked))
    }

    /// The program of these lowered cards, card id = index + 1; a card that
    /// does not compile is an error.
    pub fn of(cards: &[&lower::Lowered]) -> Result<Self, String> {
        // One subtype table for the program: faces and filters agree.
        let mut st = Subtypes::default();
        let mut all = Self::compiled(cards, &st)?;
        // The numbers of rare counter names go by the names, which the first pass finds (CR 122.1).
        let rare = st.rare_counters();
        if !rare.is_sorted() {
            st = Subtypes::with_rare_counters(rare);
            all = Self::compiled(cards, &st)?;
        }
        let (mut rows, mut backs, cases, linked) = all;
        let mut copy_names = copyex::Names::new(
            cards.iter().map(|l| l.name.as_str()),
            rows.len() + backs.len(),
        );
        copy_names.seed(st.card_names());
        let copy = copyex::link(&mut rows, &mut backs, &mut copy_names)?;
        let watches = watches::link(&mut rows, &mut backs)?;
        let (token_names, riders) = (linked.names, linked.riders);
        let mut dfc = faces::Faces::of(cards, &rows, rows.len(), &linked.has_back);
        rows.extend(backs);
        dfc.siege = faces::siege(&rows, &st)?;
        dfc.role = st.lookup("Role");
        // A row's id is its spell routine (the card id): every row must stay
        // below the statics' window, which is where a routine id stops being a
        // spell (D-1459-29).
        if rows.len() >= usize::from(statics::BASE) {
            return Err(format!(
                "{} rows leave no room for spell routine ids below {:#06x}",
                rows.len(),
                statics::BASE
            ));
        }
        let statics = statics::Statics::of(&rows)?.with_off_field(|c, f| dfc.row_of(c, f));
        let side = side::Side::of(&rows, &statics)?;
        let class = class::Levels::of(&rows);
        let sagas = saga::Sagas::of(&rows, &st)?;
        let lights = saga::Lights::of(&rows, &st)?;
        let sheets = saga::Sheets::of(&rows, st.card_names());
        let enter = enter::Entries::of(&rows);
        let cmdr = cmdr::Identities::of(&rows);
        let cost_mods = costred::CostMods::of(&rows);
        let modes = modal::Modes::of(&rows);
        let (hand, cda) = (cycling::HandAbilities::of(&rows), cda::Cdas::of(&rows));
        let (pay, casting) = (pay::CostAbilities::of(&rows), casting::Castings::of(&rows));
        let flat = flat::FlatBook::of(&rows, &casting, &dfc, &class, &cases, &statics);
        let (mana, rules) = (
            mana::RestrictedMana::of(&rows, &st)?,
            rule::Rules::of(&rows),
        );
        let combat = rule::Combat::of(&rows);
        let players = rule::Players::of(&rows);
        let replace = replace::Replaces::of(&rows, riders, &statics)?;
        let names = faces::name_ids(cards, &token_names, &st);
        let choosable = faces::choosable(cards.len(), token_names.len(), &names);
        let faces = mech::faces(&rows, &names);
        dfc.name(&names, cards.len() + token_names.len());
        let mech = mech::Facts::of(&rows, &st)?;
        let flex = rows_of::flex(&rows);
        let flex_pips = rows.iter().any(|r| !r.flex.is_empty());
        let dungeons = rows_of::dungeons(&rows);
        Ok(Self {
            dungeons,
            mana: mana.typed(&rows, &mech)?,
            rare: rows::Rare::of(&rows),
            totals: upto::any_totals(&rows),
            runs: upto::any_run_word(&rows),
            mana_trigger: rows_of::mana_trigger(&rows),
            any_player: rows_of::any_player(&rows),
            triggers: rows.iter().any(|r| !r.triggers.is_empty()),
            tally: rows::tally(&rows),
            statics,
            class,
            sagas,
            lights,
            sheets,
            cases,
            copy,
            watches,
            tokens: token_names.len(),
            choosable,
            printed: linked.printed,
            other_names: faces::other_names(&st),
            rare_counters: st.rare_counters(),
            dfc,
            faces,
            rows,
            flat,
            flex,
            flex_pips,
            mech,
            enter,
            cmdr,
            cost_mods,
            modes,
            hand,
            cda,
            pay,
            casting,
            side,
            rules,
            combat,
            players,
            replace,
        }
        .sealed())
    }

    /// Cards in the program (token faces and back faces are rows past them, not cards).
    pub fn len(&self) -> usize {
        self.rows.len() - self.tokens - self.dfc.backs()
    }

    /// Each token row's id with the names its faces print, front first (CR 111.4); none for an
    /// emblem (CR 114.3).
    pub fn token_names(&self) -> impl Iterator<Item = (u16, &[String])> {
        let first = self.len() as u16 + 1;
        (first..).zip(self.printed.iter().map(Vec::as_slice))
    }

    /// The names of other faces and those an effect gives (CR 201.2, 613.1c), with their ids.
    pub fn other_names(&self) -> &[(String, u16)] {
        &self.other_names
    }

    /// Whether the program has no card.
    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }
}

/// Loads, lowers and compiles the release, then builds the four decks.
pub fn load() -> Result<Real, Missing> {
    use gx_prog::op::d02_ir_program_filters::signature_keywords as kw;
    let dir = ogram::default_dir().ok_or(Missing::Absent)?;
    let broken = |e: &dyn core::fmt::Debug| Missing::Broken(format!("{e:?}"));
    let rel = ogram::Release::open(&dir).map_err(|e| broken(&e))?;
    let all = lower::cached(&rel).map_err(|e| broken(&e))?;
    let legal = legalities(&rel).map_err(|e| broken(&e))?;
    let cards: Vec<&lower::Lowered> = all.iter().filter(|l| poc::keep(l, &legal)).collect();
    let lowerable = cards.len();
    let book = RealBook::of(&cards).map_err(|e| broken(&e))?;
    let names: Vec<String> = cards.iter().map(|l| l.name.clone()).collect();
    let rows = &book.rows;
    let basic = rows_of::basics(rows);
    // Nonland candidates per colour, (mana value, Oracle id) order.
    // The deck pool stays the proof of concept's (the cross-engine
    // comparison plays these exact decks): cards whose keywords were lowered
    // later (flash, hexproof, shroud) are left out of the decks.
    let later = kw::FLASH | kw::HEXPROOF | kw::SHROUD;
    let mut order: Vec<usize> = (0..rows.len())
        .filter(|&i| i < cards.len() && rows[i].types & types::LAND == 0)
        .filter(|&i| rows[i].keywords & later == 0)
        .collect();
    order.sort_by(|&a, &b| {
        (rows[a].mana_value, &cards[a].oracle_id).cmp(&(rows[b].mana_value, &cards[b].oracle_id))
    });
    let mut by_colour: [Vec<u16>; 5] = Default::default();
    let mut colourless = Vec::new();
    for &i in &order {
        let id = u16::try_from(i + 1).map_err(|e| broken(&e))?;
        match colour_of(&rows[i]) {
            Some(Some(c)) => by_colour[usize::from(c)].push(id),
            Some(None) => colourless.push(id),
            None => {}
        }
    }
    let mut pick: Vec<u8> = (0..5u8)
        .filter(|&c| basic[usize::from(c)].is_some())
        .collect();
    pick.sort_by_key(|&c| (core::cmp::Reverse(by_colour[usize::from(c)].len()), c));
    if pick.len() < 4 {
        return Err(Missing::Broken(
            "fewer than four colours have a basic land".into(),
        ));
    }
    let (mut decks, mut colours, mut spells) = (<[Vec<u16>; 4]>::default(), [0u8; 4], [0usize; 4]);
    for (k, &c) in pick.iter().take(4).enumerate() {
        let mut d: Vec<u16> = by_colour[usize::from(c)].clone();
        d.extend(colourless.iter().copied());
        d.truncate(SPELLS);
        spells[k] = d.len();
        let land = basic[usize::from(c)].unwrap_or(1);
        d.resize(DECK, land);
        decks[k] = d;
        colours[k] = c;
    }
    let facts = deck_facts(&cards, rows, &legal);
    Ok(Real {
        facts,
        book,
        decks,
        names,
        lowerable,
        colours,
        spells,
    })
}
