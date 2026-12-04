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
mod attach;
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
mod effects;
mod face;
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
use gx_prog::spell::{Ability, Pips, Spell, Target, Timing, Trigger};
use gx_view::ce::part::{Face, Part, Program, Static};
use gx_view::repl_index::ReplDef;
use row::{Row, TriggerWord};
use statics::STATIC_ROUTINES;
use std::collections::BTreeMap;
use words::Ids;

pub use keyword_counters::keyword_counters;
pub use pips::pips;
use routine::{regs_of, routine};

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
    player_rule,
}

/// The card table of one scenario.
#[derive(Default)]
pub struct ScenarioProgram {
    rows: Vec<Row>,
    /// Layer-4 parts of `static` words, by routine.
    parts: BTreeMap<u16, Part>,
    /// Program filters of `static ... where ...` parts, by routine (`Program::part_filter`).
    part_filters: BTreeMap<u16, gx_prog::filter::Filter>,
    /// Parts of `effect` words, by (routine, part).
    effects: BTreeMap<(u16, u8), Part>,
    /// Subtype ids by name (`program::words::Ids`).
    ids: Ids,
    names: BTreeMap<String, usize>,
    /// Card id to row.
    bound: BTreeMap<u16, usize>,
    /// Whether any row has a layout other than normal (`Program::has_faces`),
    /// set once when the table is built.
    faced: bool,
    /// Whether any row has an aftermath half (`Program::has_aftermath`).
    aftermath: bool,
    /// Whether any row has two or more cost-free mana abilities
    /// (`Program::has_flex_mana`), set once when the table is built.
    flex: bool,
    /// Whether any row adds restricted mana (`Program::has_restricted_mana`).
    restricted: bool,
    /// The program's restricted-mana spell subtypes in class order
    /// (`Program::mana_subtypes`): class `64 + k` is `mana_subtypes[k]`.
    mana_subtypes: Vec<u16>,
    /// Whether any row has a triggered ability (`Program::has_triggers`),
    /// set once when the table is built.
    triggers: bool,
    /// Whether any row has landwalk (`Program::has_landwalk`), set once when
    /// the table is built.
    landwalk: bool,
    /// Subtype ids for Plains, Island, Swamp, Mountain, Forest
    /// (`Program::basic_land_subtypes`), set once when the table is built.
    basic_lands: [u16; 5],
    /// Trigger-time conditions of `intervening` words, by trigger routine
    /// (`Program::trigger_cond`, `program::flow`).
    conds: BTreeMap<u16, gx_prog::spell::Cond>,
    /// The program facts a lane's rows fill, set once when the table is built.
    has: Has,
    /// Under `CloakNoWard`, face-down profile 1 reads as the plain 2/2 without ward.
    no_cloak_ward: bool,
    /// Under `SiegeNotSiege`, the Siege subtype id reads as 0 (CR 310.12a).
    no_siege: bool,
    no_subtype_kinds: bool,  // `SubtypeKindsUnread` (CR 205.3d)
    no_hand_abilities: bool, // `CyclingHandIgnored` (CR 702.29a)
    no_ward_life: bool,      // `WardLifeFree` (CR 702.21a, 119.4)
    ward_costs: Vec<Pips>,   // `program::ward`
    choosable: Vec<u32>,     // `program::names`
    name_universe: u32,      // `program::names`
    mutation: Mutation,
    /// `protection-from` filters by row (`Program::protection_filters`).
    protection_filters: BTreeMap<usize, Vec<gx_prog::filter::Filter>>,
    repl_defs: bool,                       // `program::repl`
    routine_repls: BTreeMap<u16, ReplDef>, // `program::repl`
}

impl ScenarioProgram {
    /// The table of a scenario's `def` lines, as `mutation` reads it: each
    /// group of words compiled by its own file (`program::<group>`).
    pub fn new(defs: &[&Def], mutation: Mutation) -> Result<Self, (usize, String)> {
        let mut p = Self {
            no_cloak_ward: mutation == Mutation::Cr2Tokens(mutant::cr2_tokens::M::CloakNoWard),
            no_siege: mutation == Mutation::Cr2Pwbattle(mutant::cr2_pwbattle::M::SiegeNotSiege),
            no_subtype_kinds: mutation == Mutation::SubtypeKindsUnread,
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
            // Each routine band holds BAND_ROWS rows (REVIEW-328 F8).
            if i >= BAND_ROWS {
                return Err((i, format!("a scenario has at most {BAND_ROWS} defs")));
            }
            let made = effects::with_does(d, mutation);
            let d: &Def = &made;
            let mut row = Self::row(d, i, &mut ids, &mana_subs, mutation).map_err(|e| (i, e))?;
            ext_row(d, i, &mut ids, mutation, &mut row).map_err(|e| (i, e))?;
            row.subtypes = statics::face_subtypes(&d.statics, &mut ids, mutation);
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
            p.part_filters.extend(filters);
            if let Some((st, part)) = face::landwalk_always(&d.face, i, row.statics.len(), mutation)
                .map_err(|e| (i, e))?
            {
                p.parts.insert(st.routine, part);
                row.statics.push(st);
            }
            p.effects.extend(effects::parts(d, i, mutation));
            if p.names.insert(d.name.clone(), i).is_some() {
                return Err((i, format!("a second def of {:?}", d.name)));
            }
            // CR 603.2: an "Nth time this turn" trigger's tally condition.
            ability::nth_conds(&mut p, d, i, mutation);
            p.rows.push(row);
            // A def's created replacement is served by the routine its
            // resolution runs (`Program::repl_routine`), the same `row + 1`
            // `spell_row` hands out (D-M1S-3; program::repl).
            if let Some(mut def) = d.repl.routine
                && let Ok(routine) = u16::try_from(i + 1)
            {
                repl::source(d, &mut def, &mut ids).map_err(|e| (i, e))?;
                p.routine_repls.insert(routine, def);
            }
        }
        faces::link(&mut p, defs, mutation)?;
        tokens::link(&mut p, defs, mutation)?;
        flow::link(&mut p, defs, &mut ids, mutation)?;
        ext_link(&mut p, defs, &mut ids, mutation)?;
        p.init_name_universe();
        p.flex = mana::flex(&p, mutation);
        p.restricted = mana::restricted(&p, mutation);
        p.mana_subtypes = mana_subs.iter().map(|n| ids.id(n)).collect();
        p.ward_costs = ward::intern(&p.rows).map_err(|e| (0, e))?;
        p.ids = ids;
        p.facts();
        // After `facts`, which rebuilds the set. CR 106.12a.
        p.has.mana_trigger = manatrig::flag(defs, mutation);
        Ok(p)
    }

    fn row(
        d: &Def,
        i: usize,
        ids: &mut Ids,
        mana_subs: &[String],
        mutation: Mutation,
    ) -> Result<Row, String> {
        let (power, toughness) = d.pt.unwrap_or((0, 0));
        let mut cost = pips(d.cost.as_deref().unwrap_or(""), false)?;
        let mut face = Face {
            types: d.types,
            supertypes: d.supertypes,
            power,
            toughness,
            name: u32::try_from(i + 1).unwrap_or(u32::MAX),
            no_cost: d.cost.is_none(),
            ..Face::default()
        };
        face::build(&mut face, &d.face, &cost, mutation);
        match mutation {
            Mutation::NoLegendRule => face.supertypes &= !LEGENDARY,
            Mutation::NoLoyaltyCheck => face.types &= !PLANESWALKER,
            Mutation::ToughnessFloor => face.toughness = face.toughness.max(1),
            Mutation::NoncreaturesAttack => face.types |= CREATURE,
            _ => {}
        }
        if matches!(
            mutation,
            Mutation::ManaCostFree | Mutation::SpellCostDropped
        ) {
            cost = [0; 8];
        }
        face.mana_value = cost.iter().sum();
        let choices = d.mana.choice.count_ones() as usize;
        if d.activated.len() + d.attach.ability_count() + choices > ABILITIES {
            return Err(format!("at most {ABILITIES} activated abilities"));
        }
        let mut abilities = ability::activated(&d.activated, ids, mutation)?;
        attach::abilities(&d.attach, mutation, &mut abilities)?;
        mana::abilities(
            &d.mana,
            mutation,
            mana::def_subtype(d, mana_subs),
            &mut abilities,
        )?;
        let targets: Vec<Target> = (0..d.targets.len())
            .map(|i| words::filtered(d, i, ids, mutation))
            .collect::<Result<_, _>>()?;
        attach::face(&mut face, &d.attach, &targets, mutation);
        mutant::cr_2_3::face(&mut face, mutation);
        let mut timing = mutant::cr_2_3::timing(
            if d.types & INSTANT != 0
                || matches!(
                    mutation,
                    Mutation::SorceryAnyTime
                        | Mutation::NonInstantAnyTime
                        | Mutation::CastRestrictionDropped
                )
            {
                Timing::Instant
            } else {
                Timing::Sorcery
            },
            d.types,
            mutation,
        );
        mutation.ext_row(d, &mut face, &mut timing);
        Ok(Row {
            statics: attach::statics(&d.attach, i)?,
            triggers: ability::triggered(&d.triggered, ids, mutation)?,
            granted: ability::granted(&d.granted_triggers, d.triggered.len(), ids, mutation)?,
            face,
            timing,
            cost,
            targets: if mutation == Mutation::SpellTargetsDropped
                || (mutation == Mutation::AuraUntargeted && d.attach.kind == 1)
            {
                Vec::new()
            } else {
                targets
            },
            ops: row_ops(d, mutation)?,
            consts: words::pool(Vec::new(), &d.filters, ids, mutation)?,
            spell: d.types & (INSTANT | 1 << 13) != 0 || d.attach.kind == 1 || d.cost.is_some(),
            x: d.x,
            modes: d.modes,
            divide: d.divide,
            abilities,
            regs: regs_of(d.does.as_deref()),
            layout: faces::layout(&d.faces, mutation),
            split: faces::split_flags(&d.faces, faces::layout(&d.faces, mutation)),
            ward: pips(d.face.ward.as_deref().unwrap_or(""), false)?,
            ward_life: d.face.ward_life,
            hexproof_from: (d.face.hexproof_from_colours, d.face.hexproof_from_types),
            repl_defs: repl::defs(d, mutation),
            ..Row::default()
        })
    }

    /// Binds card id `card` to row `row`; a second binding to another row
    /// is refused (two defs sharing one stub ability's id).
    pub fn bind(&mut self, card: u16, row: usize) -> Result<(), String> {
        match self.bound.insert(card, row) {
            Some(old) if old != row => Err(format!(
                "card id {card:#x} is two defs: one stub ability per def"
            )),
            _ => Ok(()),
        }
    }

    fn at(&self, card: u16) -> Option<&Row> {
        self.rows.get(*self.bound.get(&card)?)
    }

    /// The row of face `face` of `card`, if it has one.
    fn face_at(&self, card: u16, face: u8) -> Option<&Row> {
        self.rows.get(self.face_row(card, face)?)
    }

    /// The row of face `face` of `card`: its own for face 0, else the def
    /// its `back` or `half` names; none for a face it does not have.
    fn face_row(&self, card: u16, face: u8) -> Option<usize> {
        let row = *self.bound.get(&card)?;
        match face {
            0 => Some(row),
            f => self.rows.get(row)?.faces.get(usize::from(f) - 1).copied(),
        }
    }

    /// Whether `card` was defined with `ascend` (CR 702.131b).
    pub(crate) fn is_ascend_card(&self, card: u16) -> bool {
        self.at(card).is_some_and(|r| r.ascend)
    }
}

impl Program for ScenarioProgram {
    fn face(&self, card: u16, face: u8) -> Face {
        self.face_row(card, face)
            .and_then(|r| self.rows.get(r))
            .map_or_else(Face::default, |r| r.face)
    }
    fn face_down(&self, profile: u8) -> Face {
        if profile == gx_view::ce::part::face_down::CLOAK && !self.no_cloak_ward {
            Face::FACE_DOWN_CLOAK
        } else {
            Face::FACE_DOWN
        }
    }
    fn layout(&self, card: u16) -> u8 {
        self.at(card).map_or(0, |r| r.layout)
    }
    fn split_flags(&self, card: u16) -> u8 {
        self.at(card).map_or(0, |r| r.split)
    }
    fn has_aftermath(&self) -> bool {
        self.aftermath
    }
    /// CR 122.6, 122.6a: the entry's counter rows name the controller it
    /// enters under. The wrong engine names the card's owner instead.
    fn entry_counter_seat(&self, ctl: u8, owner: u8) -> u8 {
        if self.mutation == Mutation::Pb13b(mutant::pb13b::M::EntryCountersByOwner) {
            owner
        } else {
            ctl
        }
    }
    fn has_faces(&self) -> bool {
        self.faced
    }
    fn subtypes(&self, card: u16, face: u8) -> gx_prog::filter::Subtypes {
        self.face_row(card, face)
            .and_then(|r| self.rows.get(r))
            .map_or([0; gx_prog::filter::SUBTYPE_CELLS], |r| r.subtypes)
    }
    fn subtype_types(&self, id: u16) -> u16 {
        self.ids
            .name_of(id)
            .filter(|_| !self.no_subtype_kinds)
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
    fn has_part_filters(&self) -> bool {
        !self.part_filters.is_empty()
    }
    fn has_count_status(&self) -> bool {
        self.parts
            .values()
            .any(|p| p.op.is_pt_count() && p.arg & gx_view::ce::part::COUNT_UNTAPPED != 0)
    }
    fn part_filter(&self, routine: u16, part: u8) -> Option<&gx_prog::filter::Filter> {
        (part == 0)
            .then(|| self.part_filters.get(&routine))
            .flatten()
    }
    fn spell(&self, card: u16, face: u8) -> Option<Spell<'_>> {
        faces::spell(self, card, face)
    }
    fn spell_by_routine(&self, routine: u16) -> Option<Spell<'_>> {
        self.spell_row(usize::from(routine).checked_sub(1)?)
    }
    fn ability(&self, card: u16, face: u8, i: u8) -> Option<Ability<'_>> {
        self.ability_row(self.face_row(card, face)?, usize::from(i))
    }
    fn ability_by_routine(&self, routine: u16) -> Option<Ability<'_>> {
        let k = usize::from(routine.checked_sub(ABILITY_ROUTINES)?);
        (routine < TRIGGER_ROUTINES)
            .then(|| self.ability_row(k / ABILITIES, k % ABILITIES))
            .flatten()
    }
    fn has_triggers(&self) -> bool {
        self.triggers
    }
    fn mode_pick(&self, routine: u16) -> gx_prog::spell::ModePick {
        cr2_costs::mode_pick(self, routine)
    }
    fn has_flex_mana(&self) -> bool {
        self.flex
    }
    fn has_mana_trigger(&self) -> bool {
        self.has.mana_trigger
    }
    fn has_restricted_mana(&self) -> bool {
        self.restricted
    }
    fn mana_subtypes(&self) -> &[u16] {
        &self.mana_subtypes
    }
    fn has_landwalk(&self) -> bool {
        self.landwalk
    }
    fn basic_land_subtypes(&self) -> [u16; 5] {
        self.basic_lands
    }
    fn siege_subtype(&self) -> u16 {
        if self.no_siege {
            0
        } else {
            self.ids.get("Siege").unwrap_or(0)
        }
    }
    fn role_subtype(&self) -> u16 {
        self.ids.get("Role").unwrap_or(0)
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
    fn hexproof_from(&self, card: u16, face: u8) -> (u8, u16) {
        self.face_row(card, face)
            .and_then(|r| self.rows.get(r))
            .map_or((0, 0), |r| r.hexproof_from)
    }
    fn protection_filters(&self, card: u16, face: u8) -> &[gx_prog::filter::Filter] {
        self.face_row(card, face)
            .and_then(|r| self.protection_filters.get(&r))
            .map_or(&[], Vec::as_slice)
    }
    fn trigger(&self, card: u16, face: u8, i: u8) -> Option<Trigger<'_>> {
        self.trigger_row(self.face_row(card, face)?, usize::from(i))
    }
    fn trigger_by_routine(&self, routine: u16) -> Option<Trigger<'_>> {
        let k = usize::from(routine.checked_sub(TRIGGER_ROUTINES)?);
        (routine < STATIC_ROUTINES)
            .then(|| {
                let (row, i) = (k / ABILITIES, k % ABILITIES);
                let own = self.rows.get(row)?.triggers.len();
                if i < own {
                    self.trigger_row(row, i)
                } else {
                    self.granted_row(row, i)
                }
            })
            .flatten()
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
    fn has_combat_checks(&self) -> bool {
        self.has.combat_checks
    }
    fn combat_checks(&self, card: u16, face: u8) -> &[CombatCheck] {
        self.face_at(card, face)
            .map_or(&[], |r| r.combat_checks.as_slice())
    }
    fn has_player_rules(&self) -> bool {
        self.has.player_rules
            && self.mutation
                != Mutation::Cr402Players(mutant::cr_402_players::M::PlayerRulesIgnored)
    }
    fn player_rules(&self, card: u16, face: u8) -> &[PlayerRule] {
        self.face_at(card, face)
            .map_or(&[], |r| r.player_rules.as_slice())
    }
    fn cant_be_countered(&self, card: u16, face: u8) -> bool {
        self.mutation != Mutation::Cr402Players(mutant::cr_402_players::M::CounterIgnoresCantBe)
            && self
                .face_at(card, face)
                .is_some_and(|r| r.cant_be_countered)
    }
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
    fn casting(&self, card: u16, face: u8) -> &[Casting] {
        self.face_at(card, face)
            .map_or(&[], |r| r.casting.as_slice())
    }
    fn has_entries(&self) -> bool {
        self.has.entries
    }
    /// The `loyalty N` a planeswalker def prints (CR 306.5b), or 0 under
    /// `PrintedLoyaltyZero` (CR 306.5a broken).
    fn printed_loyalty(&self, card: u16, face: u8) -> i16 {
        if self.mutation == Mutation::Pb12(mutant::pb12::M::PrintedLoyaltyZero) {
            return 0;
        }
        printed::loyalty(self, card, face)
    }
    /// The `defense N` a battle def prints (CR 310.4b), or 0 under
    /// `PrintedDefenseZero` (CR 310.4a broken).
    fn printed_defense(&self, card: u16, face: u8) -> i16 {
        if self.mutation == Mutation::Pb12(mutant::pb12::M::PrintedDefenseZero) {
            return 0;
        }
        printed::defense(self, card, face)
    }
    fn entry(&self, card: u16, face: u8) -> Entry {
        self.face_at(card, face).map_or(Entry::NONE, |r| r.entry)
    }
    fn has_entry_grants(&self) -> bool {
        self.has.entry_grants
    }
    fn entry_grants(&self, card: u16, face: u8) -> &[Grant] {
        self.face_at(card, face)
            .map_or(&[], |r| r.grants.as_slice())
    }
    fn has_class_levels(&self) -> bool {
        self.has.class_levels
    }
    fn static_min_level(&self, card: u16, face: u8, i: u8) -> u8 {
        self.face_at(card, face)
            .map_or(0, |r| r.class_levels.static_min(i))
    }
    fn trigger_min_level(&self, card: u16, face: u8, i: u8) -> u8 {
        self.face_at(card, face)
            .map_or(0, |r| r.class_levels.trigger_min(i))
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
    fn has_dynamic_static_conds(&self) -> bool {
        self.has.dynamic_static_conds
    }
    fn static_cond_arg(&self, card: u16, face: u8, i: u8) -> (u16, u8) {
        self.face_at(card, face)
            .and_then(|r| r.static_args.get(usize::from(i)).copied())
            .unwrap_or((0, 0))
    }
    fn has_ascend(&self) -> bool {
        self.has.ascend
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
}

#[cfg(test)]
mod seams;

/// A def's routine, with the routine-text mutations applied.
fn row_ops(
    d: &Def,
    mutation: Mutation,
) -> Result<Vec<gx_prog::op::d02_ir_program_filters::Op>, String> {
    Ok(match (mutation, d.does.as_deref()) {
        // CR 707.2 broken: the copy is a blank token of no card.
        (Mutation::CopyValuesLost, Some(t)) => routine(Some(
            &t.replace("CREATE_TOKEN_COPY r1, r0,", "CREATE_TOKEN r1, #0,"),
        ))?,
        // CR 707.10 broken: the copy op does nothing.
        (Mutation::SpellCopyLost, Some(t)) => routine(Some(
            &t.replace("COPY_STACK_OBJECT r1, r0, ctx.controller", "RET"),
        ))?,
        (Mutation::ChooseOneAlwaysFirst, Some(t)) => {
            routine(Some(&mutant::rules::choose_first(t)))?
        }
        (_, text) => routine(text.map(|t| words::text(t, mutation)).as_deref())?,
    })
}
