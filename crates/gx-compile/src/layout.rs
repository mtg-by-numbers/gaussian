//! `gx-compile::layout`: card definition layout, face tables.
//!
//! [`compile`] turns one lowered face into its program [`Row`]: the face's
//! signature fields (types, supertypes, colours, keyword bits, printed
//! power and toughness, mana value), its spell ability (cost, timing,
//! targets with their compiled filters, routine), its activated
//! abilities (mana cost, `{T}`, the 605.1a bit, routine) and its triggered
//! abilities (event, player and object tests, routine; [`trigger_row`]).
//!
//! Rows hold owned vectors; the caller (a `Program`) serves them by
//! reference, so the armed engine never allocates through them. A mana
//! word is left to the caller as (type, amount) (`gx-state::event::mana`
//! is outside this crate's graph edge).
//!
//! What the engine cannot run refuses the card with an `engine:` kind:
//! targets of activated abilities (`gx-core::control::activate` lists only
//! target-free abilities), cost parts other than mana and `{T}` (the
//! `Activate` frame pays only those: `{Q}`, sacrifice, discard, life and
//! counter removal refuse by part), `{X}` in an activated cost, and the
//! sorcery-speed and once-each-turn limits (CR 602.5b, 602.5d).
//!
//! Design: [11-copy-faces.md](../../../docs/hld/11-copy-faces.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

use gx_ir::ability::Ability;
use gx_ir::card::Card;
use gx_ir::cost::CostPart;
use gx_ir::effect::{Body, Target as IrTarget, TargetKind};
use gx_ir::filter::Filter;
use gx_ir::keyword::Keyword;
use gx_prog::op::d02_ir_program_filters::{Op, signature_keywords as kw};
use gx_prog::spell::{self, GENERIC, Pips, Timing};

use crate::filter::{self, Refusal, Site, zone_code};
use crate::routine;
use gx_ir::ability::{Step, TriggerEvent};
use gx_ir::filter::{ObjRef, PlayerRef, PlayerSet, Zone};
use gx_prog::spell::{On, seat, this};

/// Card type bits, 02-signature order.
pub mod types {
    /// Artifact.
    pub const ARTIFACT: u16 = 1;
    /// Battle.
    pub const BATTLE: u16 = 1 << 1;
    /// Creature.
    pub const CREATURE: u16 = 1 << 3;
    /// Enchantment.
    pub const ENCHANTMENT: u16 = 1 << 5;
    /// Instant.
    pub const INSTANT: u16 = 1 << 6;
    /// Land.
    pub const LAND: u16 = 1 << 8;
    /// Planeswalker.
    pub const PLANESWALKER: u16 = 1 << 11;
    /// Sorcery.
    pub const SORCERY: u16 = 1 << 13;
}

/// Activated abilities a face may have (`control::activate::MAX_ABILITIES`).
pub const MAX_ABILITIES: usize = 8;
/// Targets a spell may have (CR 601.2c; `Spell::targets`, at most 8).
pub const MAX_TARGETS: usize = 8;

/// One activated ability row.
#[derive(Clone, Debug)]
pub struct AbilityRow {
    /// The mana part of its cost.
    pub cost: Pips,
    /// `{T}` is part of its cost.
    pub tap: bool,
    /// The 605.1a mana-ability bit.
    pub mana: bool,
    /// Its routine.
    pub ops: Vec<Op>,
    /// One `ADD_MANA` constant per entry: (mana type WUBRG C as 0 to 5, amount).
    pub adds: Vec<(u8, u8)>,
}

/// One triggered ability row (CR 603.1; `gx_prog::spell::Trigger`).
#[derive(Clone, Debug)]
pub struct TriggerRow {
    /// The event.
    pub on: On,
    /// The event's player relation (`gx_prog::spell::seat`).
    pub seat: u8,
    /// The event's object relation to the source (`gx_prog::spell::this`).
    pub this: u8,
    /// The compiled filter on the event's object.
    pub filter: gx_prog::filter::Filter,
    /// Its routine.
    pub ops: Vec<Op>,
}

/// One card's program rows.
#[derive(Clone, Debug)]
pub struct Row {
    /// Card types (02-signature bits).
    pub types: u16,
    /// Supertypes: basic bit 0, legendary bit 1, ongoing, snow, world.
    pub supertypes: u8,
    /// Colours: W U B R G bits 0 to 4, multicoloured bit 6.
    pub colours: u8,
    /// The 48 keyword bits.
    pub keywords: u64,
    /// Printed power.
    pub power: i16,
    /// Printed toughness.
    pub toughness: i16,
    /// Mana value.
    pub mana_value: u8,
    /// The spell's cost in pips (WUBRG C, snow, generic).
    pub cost: Pips,
    /// Its cost has `{X}` (CR 107.3).
    pub x: bool,
    /// Instant or sorcery speed.
    pub timing: Timing,
    /// Target specifications.
    pub targets: Vec<spell::Target>,
    /// The spell's routine; empty for a land (no spell).
    pub ops: Vec<Op>,
    /// The spell routine's `ADD_MANA` constants.
    pub adds: Vec<(u8, u8)>,
    /// The spell routine's scalar registers (`regs` low nibble).
    pub regs: u8,
    /// Activated abilities, in order.
    pub abilities: Vec<AbilityRow>,
    /// Triggered abilities, in order.
    pub triggers: Vec<TriggerRow>,
}

/// The signature keyword mask of a keyword.
pub fn keyword_bit(k: Keyword) -> u64 {
    use Keyword as K;
    match k {
        K::Flying => kw::FLYING,
        K::Reach => kw::REACH,
        K::FirstStrike => kw::FIRST_STRIKE,
        K::DoubleStrike => kw::DOUBLE_STRIKE,
        K::Deathtouch => kw::DEATHTOUCH,
        K::Lifelink => kw::LIFELINK,
        K::Trample => kw::TRAMPLE,
        K::Vigilance => kw::VIGILANCE,
        K::Haste => kw::HASTE,
        K::Menace => kw::MENACE,
        K::Defender => kw::DEFENDER,
        K::Indestructible => kw::INDESTRUCTIBLE,
        K::Infect => kw::INFECT,
        K::Wither => kw::WITHER,
        K::Fear => kw::FEAR,
        K::Intimidate => kw::INTIMIDATE,
        K::Shadow => kw::SHADOW,
        K::Horsemanship => kw::HORSEMANSHIP,
        K::Skulk => kw::SKULK,
        K::Flash => kw::FLASH,
        K::Hexproof => kw::HEXPROOF,
        K::Shroud => kw::SHROUD,
    }
}

fn target(t: &IrTarget) -> Result<spell::Target, Refusal> {
    use types::{BATTLE, CREATURE, PLANESWALKER};
    let battlefield = 1u8 << zone_code(gx_ir::filter::Zone::Battlefield);
    Ok(match t.kind {
        TargetKind::Player if t.filter == Filter::Any => spell::Target::plain(0, 0, true),
        TargetKind::Any if t.filter == Filter::Any => {
            spell::Target::plain(battlefield, CREATURE | PLANESWALKER | BATTLE, true)
        }
        TargetKind::Player | TargetKind::Any => return Err("compile:player target filter".into()),
        TargetKind::Object(z) => spell::Target {
            filter: filter::compile(&t.filter, Site::SpellTarget)?,
            ..spell::Target::plain(1 << zone_code(z), 0, false)
        },
    })
}

fn pips(m: &gx_ir::cost::ManaCost) -> Pips {
    let mut p: Pips = [0; 8];
    for (d, s) in p.iter_mut().zip(m.pips) {
        *d = s;
    }
    if let Some(g) = p.get_mut(GENERIC) {
        *g = m.generic;
    }
    p
}

fn ability_row(
    cost: &gx_ir::cost::Cost,
    limits: gx_ir::ability::Limits,
    body: &Body,
) -> Result<AbilityRow, Refusal> {
    if !body.targets.is_empty() {
        return Err("engine:activated targets".into());
    }
    if limits.sorcery {
        return Err("engine:activate as a sorcery".into());
    }
    if limits.once_each_turn {
        return Err("engine:activate once each turn".into());
    }
    let (mut p, mut tap): (Pips, bool) = ([0; 8], false);
    for part in &cost.parts {
        match part {
            CostPart::Mana(m) if m.x > 0 => return Err("engine:activated X".into()),
            CostPart::Mana(m) => {
                for (d, s) in p.iter_mut().zip(pips(m)) {
                    *d = d.saturating_add(s);
                }
            }
            CostPart::Tap => tap = true,
            CostPart::Untap => return Err("engine:cost untap".into()),
            CostPart::Sacrifice { .. } => return Err("engine:cost sacrifice".into()),
            CostPart::Discard { .. } => return Err("engine:cost discard".into()),
            CostPart::PayLife(_) => return Err("engine:cost life".into()),
            CostPart::RemoveCounters { .. } => return Err("engine:cost counters".into()),
        }
    }
    let c = routine::compile(body)?;
    if c.targets > 0 {
        return Err("engine:activated targets".into());
    }
    if c.x {
        return Err("engine:activated X".into());
    }
    let mana = spell::mana_bit(false, !c.adds.is_empty(), false, c.library);
    Ok(AbilityRow {
        cost: p,
        tap,
        mana,
        ops: c.ops,
        adds: c.adds,
    })
}

/// The step id of a step (16's `STEP` words; `gx-core::control::step::id`).
const fn step_id(s: Step) -> u8 {
    match s {
        Step::Upkeep => 1,
        Step::Draw => 2,
        Step::PrecombatMain => 3,
        Step::BeginCombat => 4,
        Step::PostcombatMain => 9,
        Step::End => 10,
    }
}

/// A trigger's player relation ("you", "an opponent", "a player").
fn seat_of(p: &PlayerSet) -> Result<u8, Refusal> {
    Ok(match p {
        PlayerSet::One(PlayerRef::You) => seat::YOU,
        PlayerSet::All => seat::ANY,
        PlayerSet::Opponents(PlayerRef::You) => seat::OPPONENT,
        _ => return Err("engine:trigger player".into()),
    })
}

/// Splits "this" (`SameObject(Source)`) or "another" (its negation) off
/// the top of a trigger's object filter (CR 109.2, 603.6a): the relation
/// and the rest.
fn this_of(f: &Filter) -> (u8, Filter) {
    let me = |x: &Filter| *x == Filter::SameObject(ObjRef::Source);
    let not_me = |x: &Filter| matches!(x, Filter::Not(b) if me(b));
    match f {
        x if me(x) => (this::SOURCE, Filter::Any),
        x if not_me(x) => (this::OTHER, Filter::Any),
        Filter::AllOf(v) => {
            let rel = if v.iter().any(me) {
                this::SOURCE
            } else if v.iter().any(not_me) {
                this::OTHER
            } else {
                this::ANY
            };
            let mut rest: Vec<Filter> =
                v.iter().filter(|x| !me(x) && !not_me(x)).cloned().collect();
            let rest = match rest.len() {
                0 => Filter::Any,
                1 => rest.pop().unwrap_or(Filter::Any),
                _ => Filter::AllOf(rest),
            };
            (rel, rest)
        }
        x => (this::ANY, x.clone()),
    }
}

/// The event of a zone change (from, to), if the engine buckets it (03
/// "Bucket keys").
fn zone_change(from: Option<Zone>, to: Zone) -> Result<On, Refusal> {
    use Zone::{Battlefield, Exile, Graveyard, Hand};
    Ok(match (from, to) {
        (None, Battlefield) => On::Enter,
        (Some(Battlefield), Graveyard) => On::Die,
        (Some(Battlefield), Exile) => On::LeaveToExile,
        (Some(Battlefield), Hand) => On::LeaveToHand,
        (None, Graveyard) => On::ToGraveyard,
        _ => return Err("engine:zone change trigger".into()),
    })
}

/// Compiles one triggered ability (CR 603.1): its event to the program's
/// [`On`], its player relation, its object relation and filter, and its
/// effect routine. Targets refuse (`control::trigger` puts a triggered
/// ability on the stack with no target choice yet, CR 603.3d), and so does
/// a triggered mana ability (CR 605.1b, no mana-ability path for it).
pub fn trigger_row(ev: &TriggerEvent, body: &Body) -> Result<TriggerRow, Refusal> {
    use TriggerEvent as T;
    let any = Filter::Any;
    let (on, seat, objects) = match ev {
        T::ZoneChange { from, to, objects } => (zone_change(*from, *to)?, seat::ANY, objects),
        T::Leaves(f) => (On::Leave, seat::ANY, f),
        T::Step { step, players } => (On::Step(step_id(*step)), seat_of(players)?, &any),
        T::Attacks(f) => (On::Attacks, seat::ANY, f),
        T::Blocks(f) => (On::Blocks, seat::ANY, f),
        T::BecomesTapped(f) => (On::Tapped, seat::ANY, f),
        T::Cast { players, spells } => (On::Cast, seat_of(players)?, spells),
        T::Draws(p) => (On::Draw, seat_of(p)?, &any),
        T::GainsLife(p) => (On::GainLife, seat_of(p)?, &any),
        T::LosesLife(p) => (On::LoseLife, seat_of(p)?, &any),
    };
    if !body.targets.is_empty() {
        return Err("engine:trigger targets".into());
    }
    let (this, rest) = this_of(objects);
    let filter = filter::compile(&rest, Site::Other)?;
    let c = routine::compile(body)?;
    if c.targets > 0 {
        return Err("engine:trigger targets".into());
    }
    if c.x {
        return Err("compile:X in a trigger".into());
    }
    if !c.adds.is_empty() {
        return Err("engine:triggered mana ability".into());
    }
    Ok(TriggerRow {
        on,
        seat,
        this,
        filter,
        ops: c.ops,
    })
}

/// Compiles one lowered card.
pub fn compile(c: &Card) -> Result<Row, Refusal> {
    let t = c
        .types
        .iter()
        .fold(0u16, |m, &ty| m | 1 << filter::type_bit(ty));
    let supertypes = c
        .supertypes
        .iter()
        .fold(0u8, |m, &s| m | 1 << (s as u32).min(7));
    let cost = c.cost.as_ref().map_or([0; 8], pips);
    let mut colours = 0u8;
    for (i, &p) in cost.iter().take(5).enumerate() {
        if p > 0 {
            colours |= 1 << i;
        }
    }
    if colours.count_ones() > 1 {
        colours |= 1 << 6;
    }
    let mut row = Row {
        types: t,
        supertypes,
        colours,
        keywords: 0,
        power: c.pt.map_or(0, |p| p.0),
        toughness: c.pt.map_or(0, |p| p.1),
        mana_value: c.cost.map_or(0, |m| m.value()),
        cost,
        x: c.cost.is_some_and(|m| m.x > 0),
        timing: if t & types::INSTANT != 0 {
            Timing::Instant
        } else {
            Timing::Sorcery
        },
        targets: Vec::new(),
        ops: Vec::new(),
        adds: Vec::new(),
        regs: 1,
        abilities: Vec::new(),
        triggers: Vec::new(),
    };
    let mut spell_body = None;
    for a in &c.abilities {
        match a {
            Ability::Keyword(k) => row.keywords |= keyword_bit(*k),
            Ability::Spell(b) => spell_body = Some(b),
            Ability::Activated { cost, limits, body } => {
                if row.abilities.len() == MAX_ABILITIES {
                    return Err("engine:abilities per face".into());
                }
                row.abilities.push(ability_row(cost, *limits, body)?);
            }
            Ability::Triggered { event, body } => {
                if row.triggers.len() == usize::from(spell::MAX_TRIGGERS) {
                    return Err("engine:triggers per face".into());
                }
                row.triggers.push(trigger_row(event, body)?);
            }
        }
    }
    if let Some(b) = spell_body {
        if b.targets.len() > MAX_TARGETS {
            return Err("compile:targets".into());
        }
        row.targets = b.targets.iter().map(target).collect::<Result<_, _>>()?;
        let r = routine::compile(b)?;
        if usize::from(r.targets) > row.targets.len() {
            return Err("compile:target register".into());
        }
        if r.x && !row.x {
            return Err("compile:X without {X}".into());
        }
        row.ops = r.ops;
        row.adds = r.adds;
        row.regs = row.targets.len().max(1) as u8;
    } else if t & types::LAND == 0 {
        // A permanent spell has no effect of its own: the `Resolve` frame
        // puts it onto the battlefield (CR 608.3).
        row.ops = routine::assemble_text("RET")?;
    }
    Ok(row)
}
