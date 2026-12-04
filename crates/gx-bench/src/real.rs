//! `gx-bench::real`: a program of real cards, compiled from the pinned
//! oracle-grammar release through the front-end proof of concept
//! (`gx-front::lower`, `gx-compile::poc`), and the four decks the
//! `real_game` bench and test play.
//!
//! Decks are picked deterministically from the lowerable pool: the four
//! colours with the most lowerable mono-coloured nonland cards (ties in
//! WUBRG order) each give one deck of that colour's basic land plus its
//! lowerable mono-coloured and colourless nonland cards, one copy each, in
//! (mana value, Oracle id) order, up to [`SPELLS`] cards; the rest of the
//! 100 are that basic land. Card names stay in memory (and in an optional
//! gitignored deck list); nothing here is card text.
//!
//! Design: [14-speed-alloc.md](../../../docs/hld/14-speed-alloc.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

pub mod case;
pub mod casting;
pub mod cda;
pub mod class;
pub mod cmdr;
pub mod costred;
pub mod cycling;
pub mod effects;
pub mod enter;
pub mod legality;
pub use legality::{legalities, legality_of};
pub mod mana;
pub mod mech;
pub mod modal;
pub mod pay;
mod poc;
pub mod protection;
pub mod replace;
pub mod rule;
pub mod statics;
pub mod tokens;
mod trig;

use gx_compile::filter::{Refusal, Subtypes};
use gx_compile::layout::{Row, compile, types};
use gx_core::trigger::keyword;
use gx_front::{lower, ogram};
use gx_prog::spell::{Ability, Spell, Timing, Trigger};
use gx_view::ce::part::{Face, Part, Program, Static};

/// Nonland cards per deck, at most (the rest are basic lands).
pub const SPELLS: usize = 60;
/// Cards per deck.
pub const DECK: usize = 100;
/// Routine ids of mana abilities: `ABILITIES + card * 8 + i`.
const ABILITIES: u16 = 0x2800;
/// Routine ids of triggered abilities: `TRIGGERS + card * 8 + i`, below
/// [`keyword::ENGINE_BASE`] for up to 1,023 cards.
pub const TRIGGERS: u16 = 0x4800;

// The program's four windows, in order and all below the engine's (D-1459-29):
// spells are card ids (`1..`), statics `0x0800`, abilities `0x2800`, triggers
// `0x4800`, each 8 per card over at most 1,023 cards. The engine's reserved
// `keyword::ENGINE_BASE..=0x7FFF` holds the built-in keyword codes, so the two
// id spaces never meet and a card's own `PAY_COST` trigger is never read as a
// keyword's (CR 118.12, 608.2c); `tests/keyword_routine_window.rs` holds it.
const _: () = assert!(keyword::ENGINE_BASE == 0x7C00);
const _: () = assert!(statics::BASE < statics::END);
const _: () = assert!(statics::END == ABILITIES);
const _: () = assert!(ABILITIES < TRIGGERS);
const _: () = assert!(TRIGGERS + 0x2000 <= keyword::ENGINE_BASE);
const _: () = assert!(keyword::WARD_LIFE_BASE >= keyword::ENGINE_BASE);
const _: () = assert!(keyword::WARD_BASE >= keyword::ENGINE_BASE);
const _: () = assert!(keyword::EXALTED_PUMP >= keyword::ENGINE_BASE);
const _: () = assert!(keyword::FLANKING_DEBUFF >= keyword::ENGINE_BASE);

/// The real-card program: one compiled row per card id (id = index + 1).
pub struct RealBook {
    pub(crate) rows: Vec<Row>,
    /// The `ADD_MANA` constants per (row, ability), as `kI`.
    words: Vec<Vec<Vec<u32>>>,
    /// The triggered abilities' `ADD_MANA` constants per (row, trigger), as
    /// `kI`.
    trigger_words: Vec<Vec<Vec<u32>>>,
    /// The spell routine's `ADD_MANA` constants per row.
    spell_words: Vec<Vec<u32>>,
    /// Some row has a triggered ability (`Program::has_triggers`).
    triggers: bool,
    /// The static abilities (`Program::statics`, `Program::part`).
    statics: statics::Statics,
    /// The Class level gates (`Program::has_class_levels`,
    /// `Program::static_min_level`, `Program::trigger_min_level`,
    /// `Program::ability_level_req`).
    class: class::Levels,
    /// The Case gates (`Program::has_cases` and the solved gates).
    cases: case::Cases,
    /// Token faces: rows past the cards ([`tokens`]).
    tokens: usize,
    /// Each row's layer-0 face, built once (a card's name id is its card
    /// id, a token's by its name, [`tokens`]): `Program::face` is one copy.
    faces: Vec<Face>,
    /// Some row has two or more cost-free mana abilities
    /// (`Program::has_flex_mana`).
    flex: bool,
    /// Some row has a "tapped for mana" trigger (`Program::has_mana_trigger`,
    /// CR 106.12a).
    mana_trigger: bool,
    /// The keyword mechanics' program facts (`Program::has_landwalk`,
    /// `Program::basic_land_subtypes`).
    mech: mech::Facts,
    /// How faces enter (`Program::has_entries`, `Program::entry`).
    enter: enter::Entries,
    /// Commander colour identities (`Program::identity`).
    cmdr: cmdr::Identities,
    /// Spell cost modifiers (`Program::has_cost_mods`, `Program::cost_mods`).
    cost_mods: costred::CostMods,
    /// Modal spells' target offsets (`Program::mode_targets`).
    modes: modal::Modes,
    /// Abilities worked from a hand (`Program::has_hand_abilities`).
    hand: cycling::HandAbilities,
    /// Characteristic-defining abilities (`Program::has_cda`).
    cda: cda::Cdas,
    /// Synthetic cost abilities (`Program::cost_ability`).
    pay: pay::CostAbilities,
    /// Ways to cast (`Program::has_casting`).
    casting: casting::Castings,
    /// Restricted mana (`Program::has_restricted_mana`).
    mana: mana::RestrictedMana,
    /// Rule changes (`Program::has_rules`).
    rules: rule::Rules,
    /// Combat checks (`Program::has_combat_checks`, `Program::combat_checks`).
    combat: rule::Combat,
    /// Player rules (`Program::has_player_rules`, `Program::player_rules`).
    players: rule::Players,
    /// Replacement and prevention definitions (`Program::has_repl_defs`,
    /// `Program::repl_defs`).
    replace: replace::Replaces,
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
    pub fn row(&self, card: u16) -> Option<&Row> {
        self.rows.get(usize::from(card).checked_sub(1)?)
    }

    fn spell_row(&self, card: u16) -> Option<Spell<'_>> {
        let r = self.row(card).filter(|r| r.types & types::LAND == 0)?;
        let consts = self.spell_words.get(usize::from(card).checked_sub(1)?)?;
        Some(Spell {
            cost: r.cost,
            additional: self.casting.additional(card),
            targets: &r.targets,
            timing: r.timing,
            ops: &r.ops,
            consts,
            regs: r.regs,
            routine: card,
            modes: r.modes,
            x: r.x,
            divide: 0,
            gift: r.gift,
        })
    }

    fn ability_row(&self, card: u16, i: u8) -> Option<Ability<'_>> {
        let k = usize::from(card).checked_sub(1)?;
        let a = self.rows.get(k)?.abilities.get(usize::from(i))?;
        let w = self.words.get(k)?.get(usize::from(i))?;
        Some(Ability {
            cost: a.cost,
            tap: a.tap,
            mana: a.mana,
            effect: Spell {
                ops: &a.ops,
                consts: w,
                regs: a.regs,
                targets: &a.targets,
                timing: if a.sorcery {
                    Timing::Sorcery
                } else {
                    Timing::Instant
                },
                routine: ABILITIES + card * 8 + u16::from(i),
                ..Spell::EMPTY
            },
            costs: &a.legs,
            identity: a.identity,
            zone: a.zone,
        })
    }
}

impl Program for RealBook {
    fn subtypes(&self, card: u16, _: u8) -> gx_prog::filter::Subtypes {
        self.row(card).map_or([0; 4], |r| r.subtypes)
    }
    fn face(&self, card: u16, _: u8) -> Face {
        usize::from(card)
            .checked_sub(1)
            .and_then(|i| self.faces.get(i))
            .copied()
            .unwrap_or_default()
    }
    fn subtype_types(&self, id: u16) -> u16 {
        self.mech.subtype_types(id)
    }
    fn subtype_id_end(&self) -> u16 {
        self.mech.subtype_id_end()
    }
    fn statics(&self, card: u16, _: u8) -> &[Static] {
        self.statics.of_card(card)
    }
    fn has_statics(&self) -> bool {
        self.statics.any()
    }
    fn part(&self, routine: u16, part: u8) -> Option<Part> {
        self.statics
            .part(routine, part)
            .or_else(|| effects::part(&self.rows, routine, part))
    }
    fn spell(&self, card: u16, _: u8) -> Option<Spell<'_>> {
        self.spell_row(card)
    }
    fn spell_by_routine(&self, routine: u16) -> Option<Spell<'_>> {
        (routine < statics::BASE)
            .then(|| self.spell_row(routine))
            .flatten()
    }
    fn ability(&self, card: u16, _: u8, i: u8) -> Option<Ability<'_>> {
        self.ability_row(card, i)
    }
    fn ability_by_routine(&self, routine: u16) -> Option<Ability<'_>> {
        let k = (routine < TRIGGERS)
            .then(|| routine.checked_sub(ABILITIES))
            .flatten()?;
        self.ability_row(k / 8, (k % 8) as u8)
    }
    fn has_triggers(&self) -> bool {
        self.triggers
    }
    fn has_flex_mana(&self) -> bool {
        self.flex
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
    fn static_min_level(&self, card: u16, _: u8, i: u8) -> u8 {
        self.class.static_min(card, i)
    }
    fn trigger_min_level(&self, card: u16, _: u8, i: u8) -> u8 {
        self.class.trigger_min(card, i)
    }
    fn ability_level_req(&self, routine: u16) -> (u8, u8) {
        let Some(k) = (routine < TRIGGERS)
            .then(|| routine.checked_sub(ABILITIES))
            .flatten()
        else {
            return (0, 0);
        };
        self.class.ability_req(k / 8, (k % 8) as u8)
    }
    fn has_cases(&self) -> bool {
        self.cases.any()
    }
    fn static_requires_solved(&self, card: u16, _: u8, i: u8) -> bool {
        self.cases.static_solved(card, i)
    }
    fn trigger_case_gate(&self, card: u16, _: u8, i: u8) -> u8 {
        self.cases.trigger_gate(card, i)
    }
    fn ability_requires_solved(&self, routine: u16) -> bool {
        let Some(k) = (routine < TRIGGERS)
            .then(|| routine.checked_sub(ABILITIES))
            .flatten()
        else {
            return false;
        };
        self.cases.ability_solved(k / 8, (k % 8) as u8)
    }
    fn trigger_solves_by_routine(&self, routine: u16) -> bool {
        let Some(k) = routine.checked_sub(TRIGGERS) else {
            return false;
        };
        self.cases.solves(k / 8, (k % 8) as u8)
    }
    fn basic_land_subtypes(&self) -> [u16; 5] {
        self.mech.basics()
    }
    fn ward_costs(&self) -> &[gx_prog::spell::Pips] {
        self.mech.ward_costs()
    }
    fn ward_cost(&self, card: u16, _: u8) -> gx_prog::spell::Pips {
        mech::ward_cost(&self.rows, card)
    }
    fn ward_life(&self, card: u16, _: u8) -> u8 {
        mech::ward_life(&self.rows, card)
    }
    fn enchant_controller(&self, card: u16, _: u8) -> u8 {
        mech::enchant_controller(&self.rows, card)
    }
    fn protection_filters(&self, card: u16, _: u8) -> &[gx_prog::filter::Filter] {
        protection::filters(&self.rows, card)
    }
    fn trigger(&self, card: u16, _: u8, i: u8) -> Option<Trigger<'_>> {
        self.trigger_row(card, i)
    }
    fn trigger_by_routine(&self, routine: u16) -> Option<Trigger<'_>> {
        let k = routine.checked_sub(TRIGGERS)?;
        self.trigger_row(k / 8, (k % 8) as u8)
    }
    fn has_entries(&self) -> bool {
        self.enter.any()
    }
    fn entry(&self, card: u16, _: u8) -> gx_prog::enter::Entry {
        self.enter.of_card(card)
    }
    fn has_entry_grants(&self) -> bool {
        self.enter.any_grants()
    }
    fn entry_grants(&self, card: u16, _: u8) -> &[gx_prog::enter::Grant] {
        self.enter.grants_of_card(card)
    }
    fn identity(&self, card: u16) -> u8 {
        self.cmdr.of_card(card)
    }
    fn has_cost_mods(&self) -> bool {
        self.cost_mods.any()
    }
    fn cost_mods(&self, card: u16, _: u8) -> &[gx_prog::costmod::CostMod] {
        self.cost_mods.of_card(card)
    }
    fn has_part_filters(&self) -> bool {
        self.statics.has_part_filters()
    }
    fn has_static_conds(&self) -> bool {
        self.statics.any_conds()
    }
    fn static_cond(&self, card: u16, _: u8, i: u8) -> u8 {
        self.statics.cond_of(card, i)
    }
    fn static_cond_arg(&self, card: u16, _: u8, i: u8) -> (u16, u8) {
        self.statics.cond_arg_of(card, i)
    }
    fn has_dynamic_static_conds(&self) -> bool {
        self.statics.any_dynamic()
    }
    fn has_unless_rules(&self) -> bool {
        self.statics.any_unless()
    }
    fn part_filter(&self, routine: u16, part: u8) -> Option<&gx_prog::filter::Filter> {
        self.statics.part_filter(routine, part)
    }
    fn mode_targets(&self, routine: u16) -> &[u8] {
        self.modes.of_routine(routine)
    }
    fn mode_pick(&self, routine: u16) -> gx_prog::spell::ModePick {
        self.modes.pick_of_routine(routine)
    }
    fn trigger_cond(&self, routine: u16) -> gx_prog::spell::Cond {
        self.trigger_cond_of(routine)
    }
    fn has_hand_abilities(&self) -> bool {
        self.hand.any()
    }
    fn hand_abilities(&self, card: u16, _: u8) -> u8 {
        self.hand.of_card(card)
    }
    fn has_cda(&self) -> bool {
        self.cda.any()
    }
    fn cda(&self, card: u16, _: u8) -> &[gx_prog::cda::Cda] {
        self.cda.of_card(card)
    }
    fn cost_ability(&self, routine: u16) -> Option<Ability<'_>> {
        self.pay.of_routine(routine)
    }
    fn has_casting(&self) -> bool {
        self.casting.any()
    }
    fn casting(&self, card: u16, _: u8) -> &[gx_prog::casting::Casting] {
        self.casting.of_card(card)
    }
    fn has_restricted_mana(&self) -> bool {
        self.mana.any()
    }
    fn mana_subtypes(&self) -> &[u16] {
        self.mana.subtypes()
    }
    fn has_rules(&self) -> bool {
        self.rules.any()
    }
    fn has_combat_checks(&self) -> bool {
        self.combat.any()
    }
    fn has_repl_defs(&self) -> bool {
        self.replace.any()
    }
    fn repl_token(&self, card: u16, rider: u16) -> u16 {
        self.replace.token(card, rider)
    }
    fn repl_defs(&self, card: u16, _: u8) -> &[gx_view::repl_index::ReplDef] {
        self.replace.of_card(card)
    }
    fn has_repl_routines(&self) -> bool {
        self.replace.routines()
    }
    fn repl_routine(&self, routine: u16) -> Option<gx_view::repl_index::ReplDef> {
        self.replace.created(routine)
    }
    fn combat_checks(&self, card: u16, _: u8) -> &[gx_prog::combat::Check] {
        self.row(card).map_or(&[], |r| &r.combat)
    }
    fn has_player_rules(&self) -> bool {
        self.players.any()
    }
    fn player_rules(&self, card: u16, _: u8) -> &[gx_prog::player_rule::PlayerRule] {
        self.row(card).map_or(&[], |r| &r.player_rules)
    }
    fn name_count(&self) -> u32 {
        self.len() as u32
    }
}

/// Why the real-card program is not available.
#[derive(Debug)]
pub enum Missing {
    /// No release in `.cards/oracle-grammar/` (the bench skips).
    Absent,
    /// The release did not check or a card did not compile.
    Broken(String),
}

/// The colour a nonland card's cost needs (WUBRG index), `Some(None)` for
/// colourless, `None` for two or more colours.
pub(crate) fn colour_of(r: &Row) -> Option<Option<u8>> {
    let mut c = None;
    for (i, &p) in r.cost.iter().take(5).enumerate() {
        if p > 0 {
            if c.is_some() {
                return None;
            }
            c = Some(i as u8);
        }
    }
    Some(c)
}

/// The row of one lowered card: a face carrying Class level bars through
/// [`gx_compile::class::compile_class`] (CR 717.2a), every other card through
/// [`compile`]. The bars are the levels the lowering recorded beside the card
/// ([`lower::Lowered::levels`]).
pub fn compile_row(l: &lower::Lowered, st: &Subtypes) -> Result<Row, Refusal> {
    if l.case.is_some() {
        return case::compile_with_gates(l, st).map(|(row, _)| row);
    }
    if l.levels.is_empty() {
        return compile(&l.card, st);
    }
    let bars: Vec<gx_compile::class::ClassBar> = l
        .levels
        .iter()
        .map(|lv| gx_compile::class::ClassBar {
            cost: lv.cost,
            first: lv.first,
        })
        .collect();
    gx_compile::class::compile_class(&l.card, &bars, st)
}

impl RealBook {
    /// The program of these lowered cards, card id = index + 1; a card that
    /// does not compile is an error.
    pub fn of(cards: &[&lower::Lowered]) -> Result<Self, String> {
        let mut rows = Vec::new();
        let mut words = Vec::new();
        let mut trigger_words = Vec::new();
        let mut spell_words = Vec::new();
        let word = |&(t, n): &(u8, u8)| {
            use gx_state::event::mana as m;
            m::word(m::key(0, t, m::GENERIC), n)
        };
        // One subtype table for the program: faces and filters agree.
        let st = Subtypes::default();
        let (mut compiled, cases) = case::compile_all(cards, &st)?;
        // Token faces become rows past the cards (card id = index + 1).
        let linked = tokens::link(&mut compiled)?;
        let (token_names, riders) = (linked.names, linked.riders);
        // A row's id is its spell routine (the card id): every row must stay
        // below the statics' window, which is where a routine id stops being a
        // spell (D-1459-29).
        if compiled.len() >= usize::from(statics::BASE) {
            return Err(format!(
                "{} rows leave no room for spell routine ids below {:#06x}",
                compiled.len(),
                statics::BASE
            ));
        }
        for r in compiled {
            let pool = |adds: &[(u8, u8)], raw: &[u32]| -> Vec<u32> {
                adds.iter().map(word).chain(raw.iter().copied()).collect()
            };
            words.push(
                r.abilities
                    .iter()
                    .map(|a| pool(&a.adds, &a.words))
                    .collect(),
            );
            trigger_words.push(r.triggers.iter().map(|t| pool(&t.adds, &t.words)).collect());
            spell_words.push(pool(&r.adds, &r.words));
            rows.push(r);
        }
        let triggers = rows.iter().any(|r| !r.triggers.is_empty());
        let statics = statics::Statics::of(&rows)?;
        let class = class::Levels::of(&rows);
        let enter = enter::Entries::of(&rows);
        let cmdr = cmdr::Identities::of(&rows);
        let cost_mods = costred::CostMods::of(&rows);
        let modes = modal::Modes::of(&rows);
        let (hand, cda) = (cycling::HandAbilities::of(&rows), cda::Cdas::of(&rows));
        let (pay, casting) = (pay::CostAbilities::of(&rows), casting::Castings::of(&rows));
        let (mana, rules) = (
            mana::RestrictedMana::of(&rows, st.mana_subtypes()?),
            rule::Rules::of(&rows),
        );
        let combat = rule::Combat::of(&rows);
        let players = rule::Players::of(&rows);
        let replace = replace::Replaces::of(&rows, riders)?;
        let faces = faces(&rows, &token_names);
        let mech = mech::Facts::of(&rows, &st)?;
        let flex = rows.iter().any(|r| {
            r.abilities
                .iter()
                .filter(|a| {
                    a.mana
                        && a.cost == [0; 8]
                        && a.legs
                            .iter()
                            .all(|l| l.kind == gx_prog::spell::leg::REQUIRES_CONTROL)
                })
                .count()
                >= 2
        });
        let mana_trigger = rows.iter().any(|r| {
            r.triggers.iter().any(|t| {
                t.on == gx_prog::spell::On::Tapped && t.this & gx_prog::spell::this::FOR_MANA != 0
            })
        });
        Ok(Self {
            statics,
            class,
            cases,
            tokens: token_names.len(),
            faces,
            rows,
            words,
            trigger_words,
            spell_words,
            triggers,
            flex,
            mana_trigger,
            mech,
            enter,
            cmdr,
            cost_mods,
            modes,
            hand,
            cda,
            pay,
            casting,
            mana,
            rules,
            combat,
            players,
            replace,
        })
    }

    /// Cards in the program (token faces are rows past them, not cards).
    pub fn len(&self) -> usize {
        self.rows.len() - self.tokens
    }

    /// Whether the program has no card.
    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }
}

/// Each row's layer-0 face, with its keyword mechanics' bytes
/// ([`mech::face`]); the rows past the cards are token faces named by
/// `tokens` (in order), a card's name id is its card id.
fn faces(rows: &[Row], tokens: &[u32]) -> Vec<Face> {
    let first = rows.len() - tokens.len();
    rows.iter()
        .enumerate()
        .map(|(i, r)| {
            mech::face(
                r,
                Face {
                    types: r.types,
                    supertypes: r.supertypes,
                    colours: r.colours,
                    keywords: r.keywords,
                    power: r.power,
                    toughness: r.toughness,
                    name: i
                        .checked_sub(first)
                        .and_then(|k| tokens.get(k).copied())
                        .unwrap_or(i as u32 + 1),
                    mana_value: r.mana_value,
                    no_cost: r.no_cost,
                    ..Face::default()
                },
            )
        })
        .collect()
}

/// The deck check's facts per card id (see [`Real::facts`]); a name's
/// first id is its name id, so copies of one name count together; the
/// legality word from `legal` by Oracle id ([`legality_of`]).
pub(crate) fn deck_facts(
    cards: &[&lower::Lowered],
    rows: &[Row],
    legal: &std::collections::BTreeMap<String, [u8; 7]>,
) -> Vec<gx_prog::card::DeckFacts> {
    use gx_prog::card::{DeckFacts, Kinds};
    use gx_prog::table::NameId;
    let mut first = std::collections::BTreeMap::new();
    let mut v = vec![DeckFacts::new(NameId(0))];
    for (i, (l, r)) in cards.iter().zip(rows).enumerate() {
        let name = *first.entry(l.name.as_str()).or_insert(i as u32 + 1);
        let mut f = gx_compile::layout::deck_facts(NameId(name), &[&l.card]);
        f.legality = legality_of(legal.get(&l.oracle_id));
        let mut k = 0;
        if r.supertypes & 2 != 0 {
            k |= Kinds::LEGENDARY.0;
        }
        if r.supertypes & 1 != 0 {
            k |= Kinds::BASIC.0;
        }
        if r.types & types::CREATURE != 0 {
            k |= Kinds::CREATURE.0;
        }
        f.kinds = Kinds(k);
        v.push(f);
    }
    v
}

/// Loads, lowers and compiles the release, then builds the four decks.
pub fn load() -> Result<Real, Missing> {
    use gx_prog::op::d02_ir_program_filters::signature_keywords as kw;
    let dir = ogram::default_dir().ok_or(Missing::Absent)?;
    let broken = |e: &dyn core::fmt::Debug| Missing::Broken(format!("{e:?}"));
    let rel = ogram::Release::open(&dir).map_err(|e| broken(&e))?;
    let all = lower::cached(&rel).map_err(|e| broken(&e))?;
    let cards: Vec<&lower::Lowered> = all
        .iter()
        .filter(|l| l.kinds.iter().all(|k| poc::poc_kind(k)) && poc::poc_shape(&l.card))
        .collect();
    let lowerable = cards.len();
    let book = RealBook::of(&cards).map_err(|e| broken(&e))?;
    let names: Vec<String> = cards.iter().map(|l| l.name.clone()).collect();
    let rows = &book.rows;
    // Basic land per colour: a basic land whose only mana is that colour.
    let mut basic = [None::<u16>; 5];
    for (i, r) in rows.iter().enumerate() {
        if r.types & types::LAND != 0 && r.supertypes & 1 != 0 && r.abilities.len() == 1 {
            let c = usize::from(r.abilities[0].adds.first().map_or(u8::MAX, |a| a.0));
            if c < 5 && basic[c].is_none() {
                basic[c] = u16::try_from(i + 1).ok();
            }
        }
    }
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
    let mut decks: [Vec<u16>; 4] = Default::default();
    let mut colours = [0u8; 4];
    let mut spells = [0usize; 4];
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
    let legal = legalities(&rel).map_err(|e| broken(&e))?;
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
