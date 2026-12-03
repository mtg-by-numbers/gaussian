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
mod flow;
mod keyword_counters;
mod mana;
mod names;
mod pips;
mod routine;
mod statics;
mod tokens;
mod ward;
mod words;

use super::mutant::{self, Mutation};
use crate::dsl::Def;
use ability::{ABILITIES, ABILITY_ROUTINES, AbilityRow, BAND_ROWS, TRIGGER_ROUTINES, TriggerRow};
use gx_prog::casting::Casting;
use gx_prog::combat::Check as CombatCheck;
use gx_prog::costmod::CostMod;
use gx_prog::enter::{Entry, Grant};
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Ability, Pips, Spell, Target, Timing, Trigger};
use gx_view::ce::part::static_cond::DYNAMIC;
use gx_view::ce::part::{Face, Part, Program, Static, layer};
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

#[derive(Default)]
struct Row {
    face: Face,
    timing: Timing,
    cost: Pips,
    targets: Vec<Target>,
    ops: Vec<Op>,
    spell: bool,
    x: bool,
    modes: u8,
    divide: u16,
    abilities: Vec<AbilityRow>,
    /// The routine's `regs` byte (02 "Set registers").
    regs: u8,
    /// Its other faces' rows, face 1 first (`back`, `half`).
    faces: Vec<usize>,
    /// Its layout (gx-view `ce::part::layout`).
    layout: u8,
    /// Triggered abilities (CR 603.1).
    triggers: Vec<TriggerRow>,
    /// The spell routine's constant pool (`filter` words).
    consts: Vec<u32>,
    /// Face subtype ids (CR 205.3a).
    subtypes: gx_prog::filter::Subtypes,
    /// Static abilities (CR 604): `control-enchanted`'s first (layer 2),
    /// then the layer-4 subtype statics (CR 613.1d).
    statics: Vec<Static>,
    /// Its additional mana cost (CR 118.8; `Spell::additional`). The base
    /// row has none; a lane's `row` fills it (cr2-seams2).
    additional: Pips,
    /// Its cost modifiers (CR 601.2f; `Program::cost_mods`). A lane's `row` fills them.
    cost_mods: Vec<CostMod>,
    /// Its ways to be cast besides the printed one (CR 601.2b, 118.9;
    /// `Program::casting`). A lane's `row` fills them.
    casting: Vec<Casting>,
    /// How it enters (CR 614.1c; `Program::entry`): loyalty or defense
    /// counters (CR 306.5b, 310.4b). A lane's `row` fills it.
    entry: Entry,
    /// Entering-counter grants for other permanents its controller puts onto
    /// the battlefield (CR 614.1c, 614.12; `Program::entry_grants`).
    grants: Vec<Grant>,
    /// Whether its abilities change a rule of the game (CR 613.11;
    /// `Program::has_rules`). A lane's `row` sets it beside its rule parts.
    rules: bool,
    /// Its combat requirement and cost checks (`Program::combat_checks`).
    combat_checks: Vec<CombatCheck>,
    /// Printed ward mana cost (CR 702.21a).
    ward: Pips,
    /// Printed "hexproof from" `(colours, types)` masks (CR 702.11d).
    hexproof_from: (u8, u16),
    /// Class level gates on statics, triggers and abilities (CR 717.2a).
    class_levels: cr2_layouts::ClassLevels,
    /// Static condition codes (`gx_view::ce::part::static_cond`, CR 726.5).
    static_conds: Vec<u8>,
    /// Static condition arguments `(type_mask, n)` (`Program::static_cond_arg`, CR 611.3a).
    static_args: Vec<(u16, u8)>,
    /// May be cast face down for {3} (CR 708.4; `morph`).
    face_down_cast: bool,
    /// Def carries `ascend` (CR 702.131b; kept even when a mutant suppresses
    /// `TEN_PERMANENTS` so mutation fixtures can identify Ascend permanents).
    ascend: bool,
    /// Hand-zone activated abilities mask (bit per index; CR 702.29a).
    hand_abilities: u8,
    /// How many modes it chooses (`Program::mode_pick`); `cr2_costs` fills it.
    mode_pick: gx_prog::spell::ModePick,
}

/// One `triggered` event word a lane adds: its name and what it maps onto.
pub(super) struct TriggerWord {
    pub(super) name: &'static str,
    pub(super) on: fn(Mutation) -> (gx_prog::spell::On, u8),
}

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
}

/// The card table of one scenario.
#[derive(Default)]
pub struct ScenarioProgram {
    rows: Vec<Row>,
    /// Layer-4 parts of `static` words, by routine.
    parts: BTreeMap<u16, Part>,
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
    /// Whether any row has two or more cost-free mana abilities
    /// (`Program::has_flex_mana`), set once when the table is built.
    flex: bool,
    /// Whether any row adds restricted mana (`Program::has_restricted_mana`).
    restricted: bool,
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
    ward_costs: Vec<Pips>,   // `program::ward`
    choosable: Vec<u32>,     // `program::names`
    mutation: Mutation,
}

/// The `Program::has_*` facts of the rows' lane-filled fields
/// ([`ScenarioProgram::facts`]): with none set the engine reads nothing.
#[derive(Clone, Copy, Default)]
struct Has {
    rules: bool,
    combat_checks: bool,
    cost_mods: bool,
    casting: bool,
    entries: bool,
    entry_grants: bool,
    class_levels: bool,
    static_conds: bool,
    dynamic_static_conds: bool,
    ascend: bool,
    hand_abilities: bool,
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
            mutation,
            ..Self::default()
        };
        let mut ids = Ids::default();
        for (i, d) in defs.iter().enumerate() {
            // Each routine band holds BAND_ROWS rows (REVIEW-328 F8).
            if i >= BAND_ROWS {
                return Err((i, format!("a scenario has at most {BAND_ROWS} defs")));
            }
            let made = effects::with_does(d, mutation);
            let d: &Def = &made;
            let mut row = Self::row(d, i, &mut ids, mutation).map_err(|e| (i, e))?;
            ext_row(d, i, &mut ids, mutation, &mut row).map_err(|e| (i, e))?;
            row.subtypes = statics::face_subtypes(&d.statics, &mut ids, mutation);
            if let Some(c) = row.statics.first() {
                p.parts.insert(c.routine, attach::control_part(mutation));
            }
            let (st, parts) =
                statics::statics(&d.statics, i, row.statics.len(), &mut ids, mutation)
                    .map_err(|e| (i, e))?;
            row.statics.extend(st);
            p.parts.extend(parts);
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
            p.rows.push(row);
        }
        faces::link(&mut p, defs, mutation)?;
        tokens::link(&mut p, defs, mutation)?;
        flow::link(&mut p, defs, &mut ids, mutation)?;
        ext_link(&mut p, defs, &mut ids, mutation)?;
        p.flex = mana::flex(&p, mutation);
        p.restricted = mana::restricted(&p, mutation);
        p.ward_costs = ward::intern(&p.rows).map_err(|e| (0, e))?;
        p.ids = ids;
        p.facts();
        Ok(p)
    }

    /// Sets the `Program::has_*` facts from the rows, once the rows and
    /// every lane's links are built: a rule part on any static or effect
    /// (layer [`layer::RULES`]) also sets `has_rules`.
    fn facts(&mut self) {
        let rows = &self.rows;
        let any = |f: fn(&Row) -> bool| rows.iter().any(f);
        let rule_part = self
            .parts
            .values()
            .chain(self.effects.values())
            .any(|p| p.layer == layer::RULES);
        self.has = Has {
            rules: rule_part || any(|r| r.rules),
            combat_checks: any(|r| !r.combat_checks.is_empty()),
            cost_mods: any(|r| !r.cost_mods.is_empty()),
            casting: any(|r| !r.casting.is_empty()),
            entries: any(|r| r.entry != Entry::NONE),
            entry_grants: any(|r| !r.grants.is_empty()),
            class_levels: any(|r| r.layout == gx_view::ce::part::layout::CLASS),
            static_conds: any(|r| r.static_conds.iter().any(|&c| c != 0)),
            dynamic_static_conds: any(|r| r.static_conds.iter().any(|&c| c >= DYNAMIC)),
            ascend: any(|r| {
                r.static_conds
                    .contains(&gx_view::ce::part::static_cond::TEN_PERMANENTS)
            }),
            hand_abilities: any(|r| r.hand_abilities != 0),
        };
        self.faced |= any(|r| r.face_down_cast);
        self.triggers = any(|r| !r.triggers.is_empty());
        self.landwalk = any(|r| r.face.landwalk != 0);
        self.basic_lands = ["Plains", "Island", "Swamp", "Mountain", "Forest"]
            .map(|n| self.ids.get(n).unwrap_or(0));
    }

    fn row(d: &Def, i: usize, ids: &mut Ids, mutation: Mutation) -> Result<Row, String> {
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
        mana::abilities(&d.mana, mutation, &mut abilities)?;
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
            ops: match (mutation, d.does.as_deref()) {
                // CR 707.2 broken: the copy is a blank token of no card.
                (Mutation::CopyValuesLost, Some(t)) => routine(Some(
                    &t.replace("CREATE_TOKEN_COPY r1, r0,", "CREATE_TOKEN r1, #0,"),
                ))?,
                // CR 707.10 broken: the copy op does nothing.
                (Mutation::SpellCopyLost, Some(t)) => routine(Some(
                    &t.replace("COPY_STACK_OBJECT r1, r0, ctx.controller", "RET"),
                ))?,
                (_, text) => routine(text.map(|t| words::text(t, mutation)).as_deref())?,
            },
            consts: words::pool(Vec::new(), &d.filters, ids, mutation)?,
            spell: d.types & (INSTANT | 1 << 13) != 0 || d.attach.kind == 1 || d.cost.is_some(),
            x: d.x,
            modes: d.modes,
            divide: d.divide,
            abilities,
            regs: regs_of(d.does.as_deref()),
            layout: faces::layout(&d.faces, mutation),
            ward: pips(d.face.ward.as_deref().unwrap_or(""), false)?,
            hexproof_from: (d.face.hexproof_from_colours, d.face.hexproof_from_types),
            ..Row::default()
        })
    }

    /// The id of a subtype the scenario names, if any `def` names it.
    pub fn subtype_id(&self, name: &str) -> Option<u16> {
        self.ids.get(name)
    }

    /// The row a card name names, if the table defines it.
    pub fn def_of(&self, name: &str) -> Option<usize> {
        self.names.get(name).copied()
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

    fn spell_row(&self, row: usize) -> Option<Spell<'_>> {
        let r = self.rows.get(row).filter(|r| r.spell)?;
        Some(Spell {
            cost: r.cost,
            additional: r.additional,
            targets: &r.targets,
            timing: r.timing,
            ops: &r.ops,
            consts: &r.consts,
            regs: r.regs,
            routine: u16::try_from(row + 1).unwrap_or(u16::MAX),
            modes: r.modes,
            x: r.x,
            divide: r.divide,
        })
    }

    fn trigger_row(&self, row: usize, i: usize) -> Option<Trigger<'_>> {
        let t = self.rows.get(row)?.triggers.get(i)?;
        let routine = TRIGGER_ROUTINES + u16::try_from(row * ABILITIES + i).ok()?;
        Some(Trigger {
            on: t.on,
            seat: t.seat,
            this: t.this,
            filter: t.filter,
            effect: Spell {
                ops: &t.ops,
                targets: &t.targets,
                consts: &t.consts,
                regs: t.regs,
                routine,
                ..Spell::EMPTY
            },
        })
    }

    fn ability_row(&self, row: usize, i: usize) -> Option<Ability<'_>> {
        let a = self.rows.get(row)?.abilities.get(i)?;
        let routine = ABILITY_ROUTINES + u16::try_from(row * ABILITIES + i).ok()?;
        Some(Ability {
            cost: a.cost,
            tap: a.tap,
            mana: a.mana,
            effect: Spell {
                targets: &a.targets,
                timing: a.timing,
                ops: &a.ops,
                consts: &a.consts,
                regs: a.regs,
                routine,
                ..Spell::EMPTY
            },
            costs: &a.legs,
            zone: a.zone,
            ..Ability::default()
        })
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
    fn spell(&self, card: u16, face: u8) -> Option<Spell<'_>> {
        self.spell_row(self.face_row(card, face)?)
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
    fn has_restricted_mana(&self) -> bool {
        self.restricted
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
    fn hexproof_from(&self, card: u16, face: u8) -> (u8, u16) {
        self.face_row(card, face)
            .and_then(|r| self.rows.get(r))
            .map_or((0, 0), |r| r.hexproof_from)
    }
    fn trigger(&self, card: u16, face: u8, i: u8) -> Option<Trigger<'_>> {
        self.trigger_row(self.face_row(card, face)?, usize::from(i))
    }
    fn trigger_by_routine(&self, routine: u16) -> Option<Trigger<'_>> {
        let k = usize::from(routine.checked_sub(TRIGGER_ROUTINES)?);
        (routine < STATIC_ROUTINES)
            .then(|| self.trigger_row(k / ABILITIES, k % ABILITIES))
            .flatten()
    }
    fn trigger_batch(&self, routine: u16) -> bool {
        let Some(k) = routine.checked_sub(TRIGGER_ROUTINES).map(usize::from) else {
            return false;
        };
        routine < STATIC_ROUTINES
            && self
                .rows
                .get(k / ABILITIES)
                .and_then(|r| r.triggers.get(k % ABILITIES))
                .is_some_and(|t| t.batch)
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
    fn has_combat_checks(&self) -> bool {
        self.has.combat_checks
    }
    fn combat_checks(&self, card: u16, face: u8) -> &[CombatCheck] {
        self.face_at(card, face)
            .map_or(&[], |r| r.combat_checks.as_slice())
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
}

#[cfg(test)]
mod seams;
