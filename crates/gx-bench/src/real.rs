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

pub mod casting;
pub mod cda;
pub mod cmdr;
pub mod costred;
pub mod cycling;
pub mod effects;
pub mod enter;
pub mod mana;
pub mod mech;
pub mod modal;
pub mod pay;
pub mod rule;
pub mod statics;
pub mod tokens;

use gx_compile::layout::{Row, compile, types};
use gx_front::ir::ability::Ability as IrAbility;
use gx_front::ir::card::Card;
use gx_front::ir::cost::CostPart;
use gx_front::ir::effect::{Effect, Recipient, TargetKind};
use gx_front::ir::filter::{CardType, Filter, Zone};
use gx_front::{lower, ogram};
use gx_prog::spell::{Ability, Spell, Timing, Trigger};
use gx_view::ce::part::{Face, Part, Program, Static};

/// Nonland cards per deck, at most (the rest are basic lands).
pub const SPELLS: usize = 60;
/// Cards per deck.
pub const DECK: usize = 100;
/// Routine ids of mana abilities: `ABILITIES + card * 8 + i`.
const ABILITIES: u16 = 0x4000;
/// Routine ids of triggered abilities: `TRIGGERS + card * 8 + i`, below
/// `0x8000` (the delayed-record bit) for up to 1,023 cards.
pub(crate) const TRIGGERS: u16 = 0x6000;

/// The real-card program: one compiled row per card id (id = index + 1).
pub struct RealBook {
    pub(crate) rows: Vec<Row>,
    /// The `ADD_MANA` constants per (row, ability), as `kI`.
    words: Vec<Vec<Vec<u32>>>,
    /// The spell routine's `ADD_MANA` constants per row.
    spell_words: Vec<Vec<u32>>,
    /// Some row has a triggered ability (`Program::has_triggers`).
    triggers: bool,
    /// The static abilities (`Program::statics`, `Program::part`).
    statics: statics::Statics,
    /// Token faces: rows past the cards ([`tokens`]).
    tokens: usize,
    /// Each row's layer-0 face, built once (a card's name id is its card
    /// id, a token's by its name, [`tokens`]): `Program::face` is one copy.
    faces: Vec<Face>,
    /// Some row has two or more cost-free mana abilities
    /// (`Program::has_flex_mana`).
    flex: bool,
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

impl RealBook {
    fn trigger_row(&self, card: u16, i: u8) -> Option<Trigger<'_>> {
        let t = self.row(card)?.triggers.get(usize::from(i))?;
        let routine = card
            .checked_mul(8)
            .and_then(|k| k.checked_add(TRIGGERS + u16::from(i)))
            .filter(|&r| r < 0x8000)?;
        Some(Trigger {
            on: t.on,
            seat: t.seat,
            this: t.this,
            filter: t.filter,
            effect: Spell {
                ops: &t.ops,
                consts: &t.words,
                regs: t.regs,
                targets: &t.targets,
                routine,
                ..Spell::EMPTY
            },
        })
    }

    /// The intervening "if" of the triggered ability whose routine is
    /// `routine`: its row's `cond` (`Program::trigger_cond`).
    fn trigger_cond_of(&self, routine: u16) -> gx_prog::spell::Cond {
        routine
            .checked_sub(TRIGGERS)
            .and_then(|k| self.row(k / 8)?.triggers.get(usize::from(k % 8)))
            .map_or(gx_prog::spell::Cond::NONE, |t| t.cond)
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
    fn statics(&self, card: u16, _: u8) -> &[Static] {
        self.statics.of_card(card)
    }
    fn part(&self, routine: u16, part: u8) -> Option<Part> {
        self.statics
            .part(&self.rows, routine, part)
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
    fn has_landwalk(&self) -> bool {
        self.mech.landwalk()
    }
    fn basic_land_subtypes(&self) -> [u16; 5] {
        self.mech.basics()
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
    fn part_filter(&self, routine: u16, part: u8) -> Option<&gx_prog::filter::Filter> {
        self.statics.part_filter(routine, part)
    }
    fn mode_targets(&self, routine: u16) -> &[u8] {
        self.modes.of_routine(routine)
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
    fn has_rules(&self) -> bool {
        self.rules.any()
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

/// The parser kinds the proof of concept's lowering took (its `LOWERED`
/// list): the decks keep exactly the cards it lowered, so the bench and
/// the cross-engine comparison play the same games.
const POC_KINDS: [&str; 53] = [
    "Ability::Keyword",
    "Keyword::WithReminder",
    "Keyword::Flying",
    "Keyword::Reach",
    "Keyword::FirstStrike",
    "Keyword::DoubleStrike",
    "Keyword::Deathtouch",
    "Keyword::Lifelink",
    "Keyword::Trample",
    "Keyword::Vigilance",
    "Keyword::Haste",
    "Keyword::Menace",
    "Keyword::Defender",
    "Keyword::Indestructible",
    "Keyword::Infect",
    "Keyword::Wither",
    "Keyword::Fear",
    "Keyword::Intimidate",
    "Keyword::Shadow",
    "Keyword::Horsemanship",
    "Keyword::Skulk",
    "Keyword::Flash",
    "Keyword::Hexproof",
    "Keyword::Shroud",
    "Ability::Activated",
    "ActivationOrigin::Ordinary",
    "CostPart::TapSymbol",
    "Operation::AddMana",
    "ManaProduction::Amount",
    "Ability::Spell",
    "Instruction::Effect",
    "Expr::Constant",
    "PlayerRef::AbilityController",
    "PlayerRef::Target",
    "PlayerSet::One",
    "PlayerSet::All",
    "Count::Exactly",
    "TargetKind::Player",
    "TargetKind::DamageRecipient",
    "TargetKind::Object",
    "ObjectFilter::Any",
    "ObjectFilter::CardType",
    "ObjectRef::Source",
    "ObjectRef::Target",
    "ObjectSet::One",
    "Recipients::Targets",
    "Operation::DealDamage",
    "Operation::Draw",
    "Operation::GainLife",
    "Operation::LoseLife",
    "Operation::Destroy",
    "EventZone::Battlefield",
    "ObjectKind::Permanent",
];

fn poc_kind(k: &str) -> bool {
    POC_KINDS.contains(&k) || k.starts_with("ManaColor::") || k.starts_with("CardType::")
}

/// The proof of concept's one-effect spells: damage to the target; draw,
/// gain or lose life for you or the target player; destroy the target. A
/// target must be used, and only these use it.
fn poc_effect(e: &Effect, t: Option<TargetKind>) -> bool {
    use gx_front::ir::filter::{ObjRef, ObjSet, PlayerRef, PlayerSet};
    let who = |p: &PlayerSet| match p {
        PlayerSet::One(PlayerRef::You) => t.is_none(),
        PlayerSet::One(PlayerRef::Target(0)) => t == Some(TargetKind::Player),
        _ => false,
    };
    let fixed =
        |v: &gx_front::ir::value::Value| matches!(v, gx_front::ir::value::Value::Fixed(0..=255));
    match e {
        Effect::Damage { to, amount } => {
            *to == Recipient::Target(0) && t.is_some() && fixed(amount)
        }
        Effect::Draw(p, n) | Effect::GainLife(p, n) | Effect::LoseLife(p, n) => who(p) && fixed(n),
        Effect::Destroy(ObjSet::One(ObjRef::Target(0))) => {
            matches!(t, Some(TargetKind::Object(Zone::Battlefield)))
        }
        _ => false,
    }
}

/// Whether a lowered card is in the proof of concept's subset (its shape
/// rules: one effect and at most one plain target per spell, mana
/// abilities `{T}: add one mana`, at most one printed).
fn poc_shape(c: &Card) -> bool {
    let land = c.is(CardType::Land);
    let one_shot = c.is(CardType::Instant) || c.is(CardType::Sorcery);
    if c.cost.is_some_and(|m| m.x > 0) || (one_shot && c.types.len() > 1) {
        return false;
    }
    // Its characteristics: six card types, basic and legendary only.
    use gx_front::ir::filter::Supertype;
    let types_ok = c.types.iter().all(|t| {
        matches!(
            t,
            CardType::Artifact
                | CardType::Creature
                | CardType::Enchantment
                | CardType::Instant
                | CardType::Land
                | CardType::Sorcery
        )
    });
    if !types_ok
        || !c
            .supertypes
            .iter()
            .all(|s| matches!(s, Supertype::Basic | Supertype::Legendary))
    {
        return false;
    }
    let intrinsic = if land {
        c.subtypes
            .iter()
            .filter(|s| {
                matches!(
                    s.as_str(),
                    "Plains" | "Island" | "Swamp" | "Mountain" | "Forest"
                )
            })
            .count()
    } else {
        0
    };
    let mut activated = 0;
    for a in &c.abilities {
        match a {
            IrAbility::Keyword(_) => {
                if !c.is(CardType::Creature) {
                    return false;
                }
            }
            IrAbility::Activated { cost, limits, body } => {
                activated += 1;
                let one_mana = matches!(body.effects.as_slice(), [Effect::AddMana(v)] if v.len() == 1 && v[0].1 == 1);
                if cost.parts != [CostPart::Tap]
                    || *limits != Default::default()
                    || !body.targets.is_empty()
                    || !one_mana
                {
                    return false;
                }
            }
            IrAbility::Spell(b) => {
                let [e] = b.effects.as_slice() else {
                    return false;
                };
                let plain = b.targets.iter().all(|t| {
                    matches!(t.filter, Filter::Any | Filter::Type(CardType::Creature))
                        && matches!(
                            t.kind,
                            TargetKind::Player
                                | TargetKind::Any
                                | TargetKind::Object(Zone::Battlefield)
                        )
                });
                if b.targets.len() > 1 || !plain {
                    return false;
                }
                if !poc_effect(e, b.targets.first().map(|t| t.kind)) {
                    return false;
                }
            }
            // Not a proof-of-concept shape: the decks stay as they were.
            IrAbility::Triggered { .. }
            | IrAbility::Static(_)
            | IrAbility::Enter(_)
            | IrAbility::CostMod(_)
            | IrAbility::Scoped(_)
            | IrAbility::Casting(_) => return false,
        }
    }
    if activated - intrinsic > 1 {
        return false;
    }
    let creature = c.is(CardType::Creature);
    !(!creature && !land && !one_shot && (activated == 0 || c.is(CardType::Enchantment)))
}

impl RealBook {
    /// The program of these lowered cards, card id = index + 1; a card that
    /// does not compile is an error.
    pub fn of(cards: &[&lower::Lowered]) -> Result<Self, String> {
        let mut rows = Vec::new();
        let mut words = Vec::new();
        let mut spell_words = Vec::new();
        let word = |&(t, n): &(u8, u8)| {
            use gx_state::event::mana as m;
            m::word(m::key(0, t, m::GENERIC), n)
        };
        // One subtype table for the program: faces and filters agree.
        let st = gx_compile::filter::Subtypes::default();
        let mut compiled = cards
            .iter()
            .map(|l| compile(&l.card, &st))
            .collect::<Result<Vec<_>, _>>()?;
        // Token faces become rows past the cards (card id = index + 1).
        let token_names = tokens::link(&mut compiled)?;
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
            spell_words.push(pool(&r.adds, &r.words));
            rows.push(r);
        }
        let triggers = rows.iter().any(|r| !r.triggers.is_empty());
        let statics = statics::Statics::of(&rows)?;
        let enter = enter::Entries::of(&rows);
        let cmdr = cmdr::Identities::of(&rows);
        let cost_mods = costred::CostMods::of(&rows);
        let modes = modal::Modes::of(&rows);
        let (hand, cda) = (cycling::HandAbilities::of(&rows), cda::Cdas::of(&rows));
        let (pay, casting) = (pay::CostAbilities::of(&rows), casting::Castings::of(&rows));
        let (mana, rules) = (mana::RestrictedMana::of(&rows), rule::Rules::of(&rows));
        let faces = faces(&rows, &token_names);
        let mech = mech::Facts::of(&rows, &st)?;
        let flex = rows.iter().any(|r| {
            r.abilities
                .iter()
                .filter(|a| a.mana && a.cost == [0; 8] && a.legs.is_empty())
                .count()
                >= 2
        });
        Ok(Self {
            statics,
            tokens: token_names.len(),
            faces,
            rows,
            words,
            spell_words,
            triggers,
            flex,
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
                    ..Face::default()
                },
            )
        })
        .collect()
}

/// A card's legality word from the release's status codes
/// ([`ogram::Release::legalities`], field order), [`Legality::NONE`] for a
/// card the release does not list (15 "Legality word").
///
/// [`Legality::NONE`]: gx_prog::format::Legality::NONE
pub fn legality_of(codes: Option<&[u8; 7]>) -> gx_prog::format::Legality {
    use gx_prog::format::{FIELDS, Legality, Status};
    let mut w = Legality::NONE;
    for ((field, _), &c) in FIELDS.iter().zip(codes.into_iter().flatten()) {
        w = w.with(*field, Status::from_bits(u16::from(c)));
    }
    w
}

/// The release's legality status codes by Oracle id
/// ([`ogram::Release::legalities`]), read and parsed once per process per
/// release directory: the snapshot is large, and a game's load runs many
/// times in one process (C6). Same codes as the direct read.
///
/// # Errors
/// The release's own read error, never cached.
pub fn legalities(
    rel: &ogram::Release,
) -> Result<std::sync::Arc<std::collections::BTreeMap<String, [u8; 7]>>, ogram::Error> {
    use std::sync::{Arc, Mutex};
    type Memo = Vec<(
        std::path::PathBuf,
        Arc<std::collections::BTreeMap<String, [u8; 7]>>,
    )>;
    static MEMO: Mutex<Memo> = Mutex::new(Vec::new());
    let mut m = MEMO.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((_, v)) = m.iter().find(|(d, _)| d == rel.dir()) {
        return Ok(Arc::clone(v));
    }
    let v = Arc::new(rel.legalities()?);
    m.push((rel.dir().to_path_buf(), Arc::clone(&v)));
    Ok(v)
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
        .filter(|l| l.kinds.iter().all(|k| poc_kind(k)) && poc_shape(&l.card))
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
