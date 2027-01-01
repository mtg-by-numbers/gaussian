//! `gx-scenario::run::engine::program`: the scenario card table served as
//! the engine's `Program` (docs/hld/16-scenarios.md, Data: "Card table").
//!
//! Each `def` line becomes a layer-0 [`Face`] and, for an instant or
//! sorcery, a [`Spell`] row: its cost in pips, its target specs and its
//! effect routine assembled from `gx-prog::op` text. A card id is bound to
//! its def when the setup creates the card; a card with no def reads as a
//! blank face, as under `NoProgram`. Lookups are `BTreeMap` reads, so the
//! armed engine never allocates through the program.

mod ability;
mod again;
mod attach;
mod build;
mod counter_limit;
mod cr2_choose;
mod cr2_combat;
mod cr2_costs;
mod cr2_delayed;
mod cr2_game;
mod cr2_keywords;
mod cr2_layers;
mod cr2_layouts;
mod cr2_objects;
mod cr2_pwbattle;
mod cr2_queries;
mod cr2_status;
mod cr2_tokens;
mod cr2_turns;
mod dungeon;
mod effects;
mod either;
pub(super) mod face;
mod faces;
mod facts;
mod flow;
mod keyword_counters;
mod mana;
mod manatrig;
mod names;
mod pips;
mod player_rule;
mod printed;
mod repl;
mod routine;
mod row;
mod saga;
mod serve;
mod serve_spell;
mod statics;
mod tokens;
mod ward;
mod words;

use super::mutant::{self, Mutation};
use crate::dsl::Def;
use ability::{ABILITIES, ABILITY_ROUTINES, BAND_ROWS, TRIGGER_ROUTINES};
use facts::Has;
use gx_prog::casting::Casting;
use gx_prog::combat::Check as CombatCheck;
use gx_prog::costmod::CostMod;
use gx_prog::enter::{Entry, Grant};
use gx_prog::player_rule::PlayerRule;
use gx_prog::side;
use gx_prog::spell::{Ability, Pips, Spell, Target, Timing, Trigger};
use gx_view::ce::part::features::Features;
use gx_view::ce::part::{Face, Part, Program, Static};
use gx_view::repl_index::ReplDef;
pub use keyword_counters::keyword_counters;
pub use pips::pips;
use routine::{regs_of, routine};
use row::{Row, TriggerWord, row_ops};
use statics::STATIC_ROUTINES;
use std::collections::BTreeMap;
use words::Ids;

/// Ops per scenario spell routine, the terminator included.
const OPS: usize = 32;

const INSTANT: u16 = 1 << 6;
const SORCERY: u16 = 1 << 13;
const PLANESWALKER: u16 = 1 << 11;
const CREATURE: u16 = 1 << 3;
const LEGENDARY: u8 = 1 << 1;

/// The wave-2 lanes' card-table compilers, listed once (cr2-seams): each
/// lane file's `row` runs after the base row, its `link` after the base
/// links, and its `TRIGGERS` extend the `triggered` event words.
macro_rules! ext_program {
    ($($file:ident),* $(,)?) => {
        /// Every lane's part of def `i`'s row.
        fn ext_row(d: &Def, i: usize, ids: &mut Ids, m: Mutation, row: &mut Row) -> Result<(), String> {
            $($file::row(d, i, ids, m, row)?;)*
            Ok(())
        }

        /// Every lane's links.
        fn ext_link(p: &mut ScenarioProgram, defs: &[&Def], ids: &mut Ids, m: Mutation) -> Result<(), (usize, String)> {
            $($file::link(p, defs, ids, m)?;)*
            Ok(())
        }

        /// The event and seat of a lane's `triggered` word.
        fn ext_trigger(word: &str, m: Mutation) -> Option<(gx_prog::spell::On, u8)> {
            None$(.or_else(|| $file::TRIGGERS.iter().find(|t| t.name == word).map(|t| (t.on)(m))))*
        }
    };
}

ext_program! {
    cr2_game,
    cr2_turns,
    cr2_combat,
    cr2_pwbattle,
    cr2_status,
    cr2_choose,
    cr2_objects,
    cr2_delayed,
    cr2_layers,
    cr2_costs,
    cr2_queries,
    cr2_tokens,
    cr2_keywords,
    cr2_layouts,
    saga,
    counter_limit,
    player_rule,
    again,
}

/// The card table of one scenario.
#[derive(Default)]
pub struct ScenarioProgram {
    rows: Vec<Row>,
    dungeons: Vec<gx_prog::dungeon::Dungeon>,
    /// Layer-4 parts of `static` words, by routine.
    parts: BTreeMap<u16, Part>,
    /// Program filters of `static ... where ...` parts, by key (side table `PART`).
    part_filters: BTreeMap<u32, gx_prog::filter::Filter>,
    /// What stands beside a def's casting records, by row and record ([`side::key`]; CR 601.3).
    cast_extra: BTreeMap<u32, side::CastExtra>,
    /// Parts of `effect` words, by (routine, part).
    effects: BTreeMap<(u16, u8), Part>,
    /// Subtype ids by name (`program::words::Ids`).
    ids: Ids,
    names: BTreeMap<String, usize>,
    /// Card id to row.
    bound: BTreeMap<u16, usize>,
    /// Whether any row has a layout other than normal (`Features::faces`),
    /// set once when the table is built.
    faced: bool,
    /// Whether any row has an aftermath half (`Program::has_aftermath`).
    aftermath: bool,
    /// Whether a card in the game has a coin or die stub (`Program::has_chance_rows`).
    chance: bool,
    /// Whether any row has two or more cost-free mana abilities
    /// (`Features::flex_mana`), set once when the table is built.
    flex: bool,
    /// Whether any row adds restricted mana (`Program::has_restricted_mana`).
    restricted: bool,
    /// What the restricted mana of class `64 + k` may be spent on, row `k` (`Program::mana_only`).
    mana_only: Vec<gx_prog::mana_only::Row>,
    typed: mana::Typed, // `Program::chosen_type_mana`
    /// Whether any row has a triggered ability (`Features::triggers`).
    triggers: bool,
    /// Whether any row has landwalk (`Program::has_landwalk`).
    landwalk: bool,
    /// Subtype ids of the basic land types (`Program::basic_land_subtypes`).
    basic_lands: [u16; 5],
    /// Trigger-time conditions of `intervening` words, by trigger routine
    /// (`Program::trigger_cond`, `program::flow`).
    conds: BTreeMap<u16, gx_prog::spell::Cond>,
    /// The program facts a lane's rows fill, set once when the table is built.
    has: Has,
    /// Under `CloakNoWard`, face-down profile 1 reads as the plain 2/2 without ward.
    no_cloak_ward: bool,
    no_hand_abilities: bool, // `CyclingHandIgnored` (CR 702.29a)
    no_ward_life: bool,      // `WardLifeFree` (CR 702.21a, 119.4)
    ward_costs: Vec<Pips>,   // `program::ward`
    choosable: Vec<u32>,     // `program::names`
    name_universe: u32,      // `program::names`
    mutation: Mutation,
    /// `protection-from` filters by row (`Program::protection_filters`).
    protection_filters: BTreeMap<usize, Vec<gx_prog::filter::Filter>>,
    repl_defs: bool,                            // `program::repl`
    routine_repls: BTreeMap<u16, Vec<ReplDef>>, // `program::repl`
    sagas: bool,                                // `program::saga`
    tally: gx_prog::spell::tally::Clamp,        // `Program::tally_clamp`
    /// Copy-exception templates (`Program::copy_except`, 1-based; CR 707.9b).
    copy_excepts: Vec<gx_prog::copy::CopyExcept>,
}

impl ScenarioProgram {
    /// The table of a scenario's `def` lines, as `mutation` reads it: each
    /// group of words compiled by its own file (`program::<group>`).
    pub fn new(defs: &[&Def], mutation: Mutation) -> Result<Self, (usize, String)> {
        let mut p = Self {
            no_cloak_ward: mutation == Mutation::Cr2Tokens(mutant::cr2_tokens::M::CloakNoWard),
            no_hand_abilities: mutation
                == Mutation::Cr2Keywords(mutant::cr2_keywords::M::CyclingHandIgnored),
            no_ward_life: mutation == Mutation::Cr2Keywords(mutant::cr2_keywords::M::WardLifeFree),
            mutation,
            ..Self::default()
        };
        // The program's restricted-mana subtypes, in def order (CR 106.6):
        // class `64 + k` for the `k`th distinct `spend-only-subtype`.
        let mana_subs = mana::def_subtypes(defs).map_err(|e| (0, e))?;
        let mut ids = Ids::default();
        for (i, d) in defs.iter().enumerate() {
            // Each routine band holds BAND_ROWS rows.
            if i >= BAND_ROWS {
                return Err((i, format!("a scenario has at most {BAND_ROWS} defs")));
            }
            let made = effects::with_does(d, mutation);
            let d: &Def = &made;
            let mut row = Self::row(d, i, &mut ids, &mana_subs, mutation).map_err(|e| (i, e))?;
            ext_row(d, i, &mut ids, mutation, &mut row).map_err(|e| (i, e))?;
            row.subtypes = statics::face_subtypes(&d.statics, d.types, &mut ids, mutation);
            if let Some(c) = row.statics.first() {
                p.parts.insert(c.routine, attach::control_part(mutation));
            }
            let (st, parts, filters) = statics::statics(
                &d.statics,
                i,
                row.statics.len(),
                (d.triggered.len(), d.granted_triggers.len()),
                &mut ids,
                mutation,
            )
            .map_err(|e| (i, e))?;
            row.statics.extend(st);
            p.parts.extend(parts);
            let keyed = filters.into_iter().map(|(r, f)| (side::key(r, 0, 0), f));
            p.part_filters.extend(keyed);
            p.effects.extend(effects::parts(d, i, mutation));
            if p.names.insert(d.name.clone(), i).is_some() {
                return Err((i, format!("a second def of {:?}", d.name)));
            }
            // CR 603.2: an "Nth time this turn" trigger's tally condition.
            ability::nth_conds(&mut p, d, i, mutation);
            p.rows.push(row);
            // A def's created replacements are served by the routine each
            // resolution runs (`Program::repl_routine`): `row + 1` for the
            // spell, `ABILITY_ROUTINES + row * 8 + k` for an activated
            // ability, and `TRIGGER_ROUTINES + row * 8 + k` for a trigger
            // (D-M1S-3; CR 602.2, 603.3; program::repl).
            for r in &d.repl.routines {
                let routine = match r.owner {
                    crate::dsl::Owner::Spell => u16::try_from(i + 1).ok(),
                    crate::dsl::Owner::Activated(k) => u16::try_from(i * ABILITIES + k)
                        .ok()
                        .and_then(|o| ABILITY_ROUTINES.checked_add(o)),
                    crate::dsl::Owner::Triggered(k) => u16::try_from(i * ABILITIES + k)
                        .ok()
                        .and_then(|o| TRIGGER_ROUTINES.checked_add(o)),
                };
                if let Some(routine) = routine {
                    let mut def = r.def;
                    repl::source(r.excludes.as_deref(), &mut def, &mut ids).map_err(|e| (i, e))?;
                    p.routine_repls.entry(routine).or_default().push(def);
                }
            }
        }
        faces::link(&mut p, defs, mutation)?;
        tokens::link(&mut p, defs, mutation)?;
        flow::link(&mut p, defs, &mut ids, mutation)?;
        ext_link(&mut p, defs, &mut ids, mutation)?;
        dungeon::link(&mut p, defs)?;
        p.init_name_universe();
        p.flex = mana::flex(&p, mutation);
        p.restricted = mana::restricted(&p, mutation);
        p.mana_only = mana_subs
            .iter()
            .map(|(n, a)| mana::only_row(n, *a, &mut ids))
            .collect();
        p.ward_costs = ward::intern(&p.rows).map_err(|e| (0, e))?;
        p.ids = ids;
        p.typed = mana::Typed::build(&p).map_err(|e| (0, e))?;
        p.facts();
        // After `facts`, which rebuilds the set. CR 106.12a.
        p.has.mana_trigger = manatrig::flag(defs, mutation);
        p.tally = ability::tally_of(&p.conds, &p.rows);
        ability::activations(&mut p.tally, defs);
        // CR 700.13: a def that only reads the crime tally needs it counted too.
        p.has.crime_reads = p.tally.of(usize::from(gx_prog::spell::tally::CRIMES)) > 0;
        Ok(p)
    }
}

/// The permissions to play a card that a scenario's own ops name, the same for every routine: this
/// turn (the predefined Junk token's too, CR 111.10t), until the end of the player's next turn, until
/// their next end step; and while the card stays: at its own cost, with mana of any type, with mana
/// of any colour, cast only.
static PERMITS: [side::Permit; 7] = {
    use side::{Permit, price, until};
    const fn row(until: u8, price: u8, cast_only: bool) -> Permit {
        Permit {
            until,
            price,
            cast_only,
            ..Permit::PLAIN
        }
    }
    [
        Permit::PLAIN,
        row(until::END_OF_YOUR_NEXT_TURN, price::OWN, false),
        row(until::YOUR_NEXT_END_STEP, price::OWN, false),
        row(until::WHILE_THERE, price::OWN, false),
        row(until::WHILE_THERE, price::ANY_TYPE, false),
        row(until::WHILE_THERE, price::ANY_COLOUR, false),
        row(until::WHILE_THERE, price::OWN, true),
    ]
};

impl Program for ScenarioProgram {
    fn face(&self, card: u16, face: u8) -> Face {
        self.face_row(card, face)
            .and_then(|r| self.rows.get(r))
            .map_or_else(Face::default, |r| r.face)
    }
    fn face_down(&self, profile: u8) -> Face {
        if profile == gx_view::ce::part::face_down::CLOAK && self.no_cloak_ward {
            Face::FACE_DOWN
        } else {
            Face::of_profile(profile)
        }
    }
    #[rustfmt::skip]
    fn layout(&self, card: u16) -> u8 { self.at(card).map_or(0, |r| r.layout) }
    #[rustfmt::skip]
    fn split_flags(&self, card: u16) -> u8 { self.at(card).map_or(0, |r| r.split) }
    #[rustfmt::skip]
    fn meld_pair(&self, card: u16) -> Option<(u16, u16)> { faces::meld_pair(self, card) }
    fn has_suspend(&self) -> bool {
        self.rows.iter().any(|r| r.suspend.is_some())
    }
    fn suspend(&self, card: u16) -> Option<(u8, Pips)> {
        self.at(card).and_then(|r| r.suspend)
    }
    #[rustfmt::skip]    fn has_aftermath(&self) -> bool { self.aftermath }
    #[rustfmt::skip]    fn has_chance_rows(&self) -> bool { self.chance }
    #[rustfmt::skip]    fn dungeons(&self) -> &[gx_prog::dungeon::Dungeon] { &self.dungeons }
    #[rustfmt::skip]
    fn tally_clamp(&self) -> &gx_prog::spell::tally::Clamp { &self.tally }
    /// CR 122.6, 122.6a: the entry's counter rows name the controller it
    /// enters under. The wrong engine names the card's owner instead.
    fn entry_counter_seat(&self, ctl: u8, owner: u8) -> u8 {
        if self.mutation == Mutation::Pb13b(mutant::pb13b::M::EntryCountersByOwner) {
            owner
        } else {
            ctl
        }
    }
    #[rustfmt::skip]
    fn features(&self) -> Features { Features { faces: self.faced, triggers: self.triggers, flex_mana: self.flex } }
    #[rustfmt::skip]
    fn has_rooms(&self) -> bool { faces::has_room(self) }
    #[rustfmt::skip]
    fn trigger_door(&self, card: u16, face: u8, i: u8) -> u8 { faces::trigger_door(self, card, face, i) }
    fn subtypes(&self, card: u16, face: u8) -> gx_prog::filter::Subtypes {
        self.face_row(card, face)
            .and_then(|r| self.rows.get(r))
            .map_or([0; gx_prog::filter::SUBTYPE_CELLS], |r| r.subtypes)
    }
    fn subtype_types(&self, id: u16) -> u16 {
        self.ids
            .name_of(id)
            .map_or(0, gx_prog::subtype_kinds::kind_of)
    }
    fn subtype_id_end(&self) -> u16 {
        self.ids.end()
    }
    fn statics(&self, card: u16, face: u8) -> &[Static] {
        self.face_row(card, face)
            .and_then(|r| self.rows.get(r))
            .map_or(&[], |r| r.statics.as_slice())
    }
    fn part(&self, routine: u16, i: u8) -> Option<Part> {
        (i == 0)
            .then(|| self.parts.get(&routine).copied())
            .flatten()
            .or_else(|| self.effects.get(&(routine, i)).copied())
    }
    fn side_flags(&self) -> u32 {
        let part = match self.part_filters.is_empty() {
            true => 0,
            false => side::flag(side::PART),
        };
        let extra = match self.cast_extra.is_empty() {
            true => 0,
            false => side::flag(side::CAST_EXTRA),
        };
        // A def's Aura, its permission to be cast from exile, a zone its scope names, its tests of what is
        // worn and the ways to pay it gives aren't looked at: the flags only save the question.
        part | extra
            | side::flag(side::PLAYER_AURA)
            | side::flag(side::EXILE_OWN)
            | side::flag(side::ZONE_SCOPE)
            | side::flag(side::WORN_KEPT)
            | side::flag(side::ACTS_ON)
            | side::flag(side::PAY_GRANT)
    }
    fn cast_extra(&self, card: u16, face: u8, record: u8) -> Option<&side::CastExtra> {
        let row = u16::try_from(self.face_row(card, face)?).ok()?;
        self.cast_extra.get(&side::key(row, 0, record))
    }
    fn permit_made(&self, _: u16, index: u8) -> Option<u16> {
        Some(index.into())
    }
    fn permit(&self, at: u16) -> Option<&side::Permit> {
        PERMITS.get(usize::from(at))
    }
    fn has_count_status(&self) -> bool {
        self.parts
            .values()
            .any(|p| p.op.is_pt_count() && p.arg & gx_view::ce::part::COUNT_UNTAPPED != 0)
    }
    fn side_filter(&self, table: u8, key: u32) -> Option<&gx_prog::filter::Filter> {
        (table == side::PART)
            .then(|| self.part_filters.get(&key))
            .flatten()
    }
    fn spell(&self, card: u16, face: u8) -> Option<Spell<'_>> {
        faces::spell(self, card, face)
    }
    fn spell_by_routine(&self, routine: u16) -> Option<Spell<'_>> {
        self.spell_row(usize::from(routine).checked_sub(1)?)
    }
    serve_spell::target_words!();
    fn ability(&self, card: u16, face: u8, i: u8) -> Option<Ability<'_>> {
        self.ability_row(self.face_row(card, face)?, usize::from(i))
    }
    fn ability_by_routine(&self, routine: u16) -> Option<Ability<'_>> {
        let k = usize::from(routine.checked_sub(ABILITY_ROUTINES)?);
        (routine < TRIGGER_ROUTINES)
            .then(|| self.ability_row(k / ABILITIES, k % ABILITIES))
            .flatten()
    }
    #[rustfmt::skip]
    fn mode_pick(&self, routine: u16) -> gx_prog::spell::ModePick { cr2_costs::mode_pick(self, routine) }
    #[rustfmt::skip]
    fn mode_chooser(&self, routine: u16) -> u8 { cr2_costs::mode_chooser(self, routine) }
    #[rustfmt::skip]
    fn mode_weights(&self, routine: u16) -> &[u8] { cr2_costs::mode_extra(self, routine).map_or(&[], |e| &e.0) }
    #[rustfmt::skip]
    fn mode_costs(&self, routine: u16) -> &[Pips] { cr2_costs::mode_extra(self, routine).map_or(&[], |e| &e.1) }
    #[rustfmt::skip]
    fn mode_same(&self, routine: u16) -> u32 { cr2_costs::mode_extra(self, routine).map_or(0, |e| e.2) }
    #[rustfmt::skip]
    fn has_mode_costs(&self) -> bool { self.rows.iter().any(|r| !r.mode_extra.1.is_empty()) }
    #[rustfmt::skip]
    fn has_flex_pips(&self) -> bool { self.has.flex_pips }
    fn flex_pips(&self, card: u16, face: u8) -> &[gx_prog::spell::FlexPip] {
        faces::flex(self, card, face)
    }
    fn has_mana_trigger(&self) -> bool {
        self.has.mana_trigger
    }
    #[rustfmt::skip]
    fn has_restricted_mana(&self) -> bool { self.restricted }
    fn mana_only(&self) -> &[gx_prog::mana_only::Row] {
        &self.mana_only
    }
    fn mana_riders(&self) -> &[gx_prog::mana_rider::Row] {
        mana::riders()
    }
    fn creature_rank(&self, id: u16) -> u8 {
        self.typed.rank(id)
    }
    fn chosen_type_mana(&self) -> bool {
        self.typed.on()
    }
    fn has_landwalk(&self) -> bool {
        self.landwalk
    }
    fn basic_land_subtypes(&self) -> [u16; 5] {
        self.basic_lands
    }
    fn siege_subtype(&self) -> u16 {
        self.ids.get("Siege").unwrap_or(0)
    }
    fn role_subtype(&self) -> u16 {
        self.ids.get("Role").unwrap_or(0)
    }
    fn face_down_subtype(&self, profile: u8) -> u16 {
        match profile {
            gx_view::ce::part::face_down::CYBERMAN => self.ids.get("Cyberman").unwrap_or(0),
            gx_view::ce::part::face_down::FOREST => self.basic_lands[4],
            _ => 0,
        }
    }
    fn attachment_subtypes(&self) -> [u16; 2] {
        [
            self.ids.get("Equipment").unwrap_or(0),
            self.ids.get("Aura").unwrap_or(0),
        ]
    }
    fn subtype_name(&self, id: u16) -> Option<&str> {
        self.ids.name_of(id)
    }
    fn is_creature_subtype(&self, id: u16) -> bool {
        self.ids.is_creature_subtype(id)
    }
    fn ward_costs(&self) -> &[Pips] {
        &self.ward_costs
    }
    fn ward_cost(&self, card: u16, face: u8) -> Pips {
        self.face_row(card, face)
            .and_then(|r| self.rows.get(r))
            .map_or([0; 8], |r| r.ward)
    }
    fn ward_life(&self, card: u16, face: u8) -> u8 {
        // `LifeFree` drops every life payment the card table holds, a ward's
        // included (CR 119.4); `WardLifeFree` drops only the ward's.
        if self.no_ward_life || self.mutation == Mutation::LifeFree {
            return 0;
        }
        self.face_row(card, face)
            .and_then(|r| self.rows.get(r))
            .map_or(0, |r| r.ward_life)
    }
    fn enchant_controller(&self, card: u16, face: u8) -> u8 {
        let r = self.face_row(card, face).and_then(|r| self.rows.get(r));
        attach::enchant_controller(r.and_then(|r| r.targets.first()), self.mutation)
    }
    fn has_enchant_filters(&self) -> bool {
        true
    }
    fn enchant_filter(&self, card: u16, face: u8) -> Option<&gx_prog::filter::Filter> {
        let r = self.face_row(card, face).and_then(|r| self.rows.get(r));
        attach::enchant_filter(r.and_then(|r| r.targets.first()), self.mutation)
    }
    fn hexproof_from(&self, card: u16, face: u8) -> (u8, u16) {
        self.face_row(card, face)
            .and_then(|r| self.rows.get(r))
            .map_or((0, 0), |r| r.hexproof_from)
    }
    fn granted_protection_filter(&self, id: u8) -> Option<&gx_prog::filter::Filter> {
        self.ids.granted_filter(id)
    }
    fn protection_filters(&self, card: u16, face: u8) -> &[gx_prog::filter::Filter] {
        self.face_row(card, face)
            .and_then(|r| self.protection_filters.get(&r))
            .map_or(&[], Vec::as_slice)
    }
    fn trigger(&self, card: u16, face: u8, i: u8) -> Option<Trigger<'_>> {
        self.trigger_row(self.face_row(card, face)?, usize::from(i))
    }
    fn has_crimes(&self) -> bool {
        gx_view::ce::part::counts_crimes(self.has.crimes, self.has.crime_reads)
    }
    #[rustfmt::skip]
    fn has_prevented_trigger(&self) -> bool { self.has.prevented }
    #[rustfmt::skip]
    fn has_activated_trigger(&self) -> bool { self.has.activated }
    #[rustfmt::skip]
    fn has_graveyard_triggers(&self) -> bool { self.has.yard_triggers }
    fn trigger_zone(&self, card: u16, face: u8, i: u8) -> u8 {
        let t = self.face_row(card, face).and_then(|r| self.rows.get(r));
        t.and_then(|r| r.triggers.get(usize::from(i)))
            .map_or(0, |t| if serve::from_yard(t) { 2 } else { 0 })
    }
    fn trigger_by_routine(&self, routine: u16) -> Option<Trigger<'_>> {
        self.trigger_of(routine)
    }
    fn trigger_batch(&self, routine: u16) -> bool {
        let Some(k) = routine.checked_sub(TRIGGER_ROUTINES).map(usize::from) else {
            return false;
        };
        if routine >= STATIC_ROUTINES {
            return false;
        }
        let (row, i) = (k / ABILITIES, k % ABILITIES);
        self.rows.get(row).is_some_and(|r| {
            if i < r.triggers.len() {
                r.triggers.get(i).is_some_and(|t| t.batch)
            } else {
                r.granted.get(i - r.triggers.len()).is_some_and(|t| t.batch)
            }
        })
    }
    fn trigger_cond(&self, routine: u16) -> gx_prog::spell::Cond {
        self.conds
            .get(&routine)
            .copied()
            .unwrap_or(gx_prog::spell::Cond::NONE)
    }
    fn has_rules(&self) -> bool {
        self.has.rules
    }
    fn has_unless_rules(&self) -> bool {
        self.has.unless_rules
            && self.mutation != Mutation::Cr2Combat(mutant::cr2_combat::M::UnlessFlagOff)
    }
    #[rustfmt::skip]
    fn has_combat_checks(&self) -> bool { self.has.combat_checks }
    fn combat_checks(&self, card: u16, face: u8) -> &[CombatCheck] {
        self.face_at(card, face)
            .map_or(&[], |r| r.combat_checks.as_slice())
    }
    fn has_player_rules(&self) -> bool {
        self.has.player_rules
            && self.mutation
                != Mutation::Cr402Players(mutant::cr_402_players::M::PlayerRulesIgnored)
    }
    #[rustfmt::skip]
    fn has_turn_rules(&self) -> bool { self.has.turn_rules }
    fn has_play_permits(&self) -> bool {
        self.has.play_permits && self.has_player_rules()
    }
    fn has_loyalty_grants(&self) -> bool {
        self.has.loyalty_grants && self.has_player_rules()
    }
    fn has_retain_mana(&self) -> bool {
        self.has.retain_mana && self.has_player_rules()
    }
    #[rustfmt::skip]
    fn has_mana_spent(&self) -> bool { self.has.mana_spent }
    #[rustfmt::skip]
    fn has_spell_copy(&self) -> bool { self.has.spell_copy }
    #[rustfmt::skip]
    fn links_cards(&self) -> bool { self.has.links_cards }
    fn has_source_pick(&self) -> bool {
        self.has.source_pick
    }
    fn player_rules(&self, card: u16, face: u8) -> &[PlayerRule] {
        self.face_at(card, face)
            .map_or(&[], |r| r.player_rules.as_slice())
    }
    fn cant_be_countered(&self, card: u16, face: u8) -> Option<&gx_prog::spell::Cond> {
        player_rule::cant_be_countered(self, card, face)
    }
    #[rustfmt::skip]
    fn trigger_cant_be_countered(&self, r: u16) -> bool { player_rule::trigger_cant_be_countered(self, r) }
    fn has_cost_mods(&self) -> bool {
        self.has.cost_mods
    }
    fn cost_mods(&self, card: u16, face: u8) -> &[CostMod] {
        self.face_at(card, face)
            .map_or(&[], |r| r.cost_mods.as_slice())
    }
    fn has_casting(&self) -> bool {
        self.has.casting
    }
    fn has_face_down_cast(&self, card: u16) -> bool {
        self.at(card).is_some_and(|r| r.face_down_cast)
    }
    fn morph_cost(&self, card: u16) -> Option<Pips> {
        self.at(card).and_then(|r| r.morph_cost)
    }
    fn is_megamorph(&self, card: u16) -> bool {
        self.at(card).is_some_and(|r| r.megamorph)
    }
    fn face_down_profile(&self, card: u16) -> u8 {
        if self.at(card).is_some_and(|r| r.disguise) {
            gx_view::ce::part::face_down::DISGUISE
        } else {
            gx_view::ce::part::face_down::PLAIN
        }
    }
    fn morph_flex(&self, card: u16) -> &[gx_prog::spell::Leg] {
        self.at(card).map_or(&[], |r| &r.morph_legs)
    }
    fn casting(&self, card: u16, face: u8) -> &[Casting] {
        self.face_at(card, face)
            .map_or(&[], |r| r.casting.as_slice())
    }
    fn added_cost(&self, n: u8) -> Option<(u16, u8, u8)> {
        let permits = (0..u16::MAX).map_while(|i| self.permit(i));
        let cards = self.bound.keys().copied();
        let given = core::iter::empty();
        gx_prog::casting::added_at(n, permits, cards, |c, f| self.casting(c, f), given)
    }
    #[rustfmt::skip]
    fn has_entries(&self) -> bool { self.has.entries }
    #[rustfmt::skip]
    fn has_turn_entries(&self) -> bool { self.has.turn_entries }
    /// Printed `loyalty N` (CR 306.5b); 0 under `PrintedLoyaltyZero` (CR 306.5a broken).
    fn printed_loyalty(&self, card: u16, face: u8) -> i16 {
        if self.mutation == Mutation::Pb12(mutant::pb12::M::PrintedLoyaltyZero) {
            0
        } else {
            printed::loyalty(self, card, face)
        }
    }
    /// Printed `defense N` (CR 310.4b); 0 under `PrintedDefenseZero` (CR 310.4a broken).
    fn printed_defense(&self, card: u16, face: u8) -> i16 {
        if self.mutation == Mutation::Pb12(mutant::pb12::M::PrintedDefenseZero) {
            0
        } else {
            printed::defense(self, card, face)
        }
    }
    #[rustfmt::skip]
    fn printed_abilities(&self, card: u16, face: u8) -> u8 { printed::kinds(self, card, face) }
    #[rustfmt::skip]
    fn entry(&self, card: u16, face: u8) -> Entry { self.face_at(card, face).map_or(Entry::NONE, |r| r.entry) }
    #[rustfmt::skip]
    fn turn_entry(&self, card: u16, face: u8) -> Entry { self.face_at(card, face).map_or(Entry::NONE, |r| r.turn_entry) }
    #[rustfmt::skip]
    fn has_entry_grants(&self) -> bool { self.has.entry_grants }
    fn has_yard_entry_grants(&self) -> bool {
        self.has.yard_entry_grants
    }
    fn entry_grants(&self, card: u16, face: u8) -> &[Grant] {
        self.face_at(card, face)
            .map_or(&[], |r| r.grants.as_slice())
    }
    #[rustfmt::skip]
    fn has_class_levels(&self) -> bool { self.has.class_levels }
    fn static_min_level(&self, card: u16, face: u8, i: u8) -> u8 {
        self.face_at(card, face)
            .map_or(0, |r| r.class_levels.static_min(i))
    }
    fn trigger_min_level(&self, card: u16, face: u8, i: u8) -> u8 {
        self.face_at(card, face)
            .map_or(0, |r| r.class_levels.trigger_min(i))
    }
    fn record_min_level(&self, card: u16, face: u8, source: u8, i: u8) -> u8 {
        self.face_at(card, face)
            .map_or(0, |r| r.class_levels.record_min(source, i))
    }
    fn ability_level_req(&self, routine: u16) -> (u8, u8) {
        cr2_layouts::ability_level_req(self, routine)
    }
    fn has_static_conds(&self) -> bool {
        self.has.static_conds
    }
    fn static_cond(&self, card: u16, face: u8, i: u8) -> u8 {
        self.face_at(card, face)
            .and_then(|r| r.static_conds.get(usize::from(i)).copied())
            .unwrap_or(0)
    }
    #[rustfmt::skip]
    fn has_dynamic_static_conds(&self) -> bool { self.has.dynamic_static_conds }
    #[rustfmt::skip]
    fn has_hand_stack_reads(&self) -> bool { self.has.hand_stack }
    fn static_cond_arg(&self, card: u16, face: u8, i: u8) -> (u16, u8) {
        self.face_at(card, face)
            .and_then(|r| r.static_args.get(usize::from(i)).copied())
            .unwrap_or((0, 0))
    }
    fn static_cond_filter(&self, card: u16, face: u8, i: u8) -> Option<&gx_prog::filter::Filter> {
        self.face_at(card, face)
            .and_then(|r| r.static_filters.get(usize::from(i)))
            .and_then(Option::as_ref)
    }
    fn has_ascend(&self) -> bool {
        self.has.ascend
    }
    fn has_trigger_again(&self) -> bool {
        self.has.again
    }
    fn has_made_trigger_rule(&self) -> bool {
        self.has.made_again
    }
    fn trigger_again(&self, card: u16, face: u8, k: u8) -> Option<gx_prog::again::Again> {
        self.face_at(card, face)
            .and_then(|r| r.again.get(usize::from(k)).copied())
    }
    fn has_any_player_abilities(&self) -> bool {
        self.has.any_player
    }
    fn has_hand_abilities(&self) -> bool {
        self.has.hand_abilities
    }
    fn hand_abilities(&self, card: u16, face: u8) -> u8 {
        self.face_at(card, face)
            .filter(|_| !self.no_hand_abilities)
            .map_or(0, |r| r.hand_abilities)
    }
    fn choosable_names(&self) -> &[u32] {
        &self.choosable
    }
    fn name_count(&self) -> u32 {
        self.name_universe
    }
    fn named_face(&self, id: u32) -> Option<Face> {
        self.rows.iter().map(|r| r.face).find(|f| f.name == id)
    }
    fn has_repl_defs(&self) -> bool {
        self.repl_defs
    }
    fn repl_defs(&self, card: u16, face: u8) -> &[ReplDef] {
        repl::serve(self, card, face)
    }
    fn repl_token(&self, card: u16, rider: u16) -> u16 {
        repl::token(self, card, rider)
    }
    fn has_repl_routines(&self) -> bool {
        !self.routine_repls.is_empty()
    }
    fn repl_routine(&self, routine: u16) -> Option<ReplDef> {
        repl::routine(self, routine)
    }
    fn repl_routine_at(&self, routine: u16, index: u16) -> Option<ReplDef> {
        repl::routine_at(self, routine, index)
    }
    #[rustfmt::skip]
    fn has_sagas(&self) -> bool { self.sagas }
    #[rustfmt::skip]
    fn has_counter_limits(&self) -> bool { counter_limit::any(self) }
    #[rustfmt::skip]
    fn counter_limit(&self, card: u16, face: u8) -> Option<(u8, u16)> { counter_limit::of(self, card, face) }
    #[rustfmt::skip]
    fn saga_subtype(&self) -> u16 { saga::subtype(self) }
    #[rustfmt::skip]
    fn final_chapter(&self, card: u16, face: u8) -> u8 { saga::final_chapter(self, card, face) }
    #[rustfmt::skip]
    fn trigger_chapter(&self, card: u16, face: u8, i: u8) -> u8 { saga::trigger_chapter(self, card, face, i) }
    #[rustfmt::skip]
    fn read_ahead(&self, card: u16, face: u8) -> bool { saga::read_ahead(self, card, face) }
    fn copy_except(&self, id: u16) -> gx_prog::copy::CopyExcept {
        usize::from(id)
            .checked_sub(1)
            .and_then(|i| self.copy_excepts.get(i).copied())
            .unwrap_or(gx_prog::copy::CopyExcept::NONE)
    }
}

#[cfg(test)]
mod seams;
