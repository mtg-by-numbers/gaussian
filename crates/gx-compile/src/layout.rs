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
use gx_ir::casting::{Casting, FlashCost};
use gx_ir::cost::CostPart;
use gx_ir::effect::{Body, Players, Target as IrTarget, TargetKind};
use gx_ir::filter::Filter;
use gx_ir::keyword::Keyword;
use gx_prog::op::d02_ir_program_filters::{Op, signature_keywords as kw};
use gx_prog::spell::{self, GENERIC, Pips, Timing};

use crate::filter::{self, Refusal, Site, Subtypes, zone_code};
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
    /// Constant words after the mana words (encoded filters).
    pub words: Vec<u32>,
    /// Target specifications (CR 602.2b, 601.2c).
    pub targets: Vec<spell::Target>,
    /// Scalar registers its routine uses.
    pub regs: u8,
    /// Activated only as a sorcery (CR 602.5d).
    pub sorcery: bool,
    /// Cost parts past mana and `{T}` (CR 602.2b, 118.3).
    pub legs: Vec<spell::Leg>,
    /// The colour bit, WUBRG, its controller's commander identity must
    /// have (CR 903.4f; [`routine::mana_choices`]); 0 for none.
    pub identity: u8,
    /// The zone it is activated from: 0, the battlefield, for every ability
    /// but a scoped one ([`crate::cycling`]).
    pub zone: u8,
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
    /// Its routine's constant words (encoded filters).
    pub words: Vec<u32>,
    /// Target specifications, chosen as it is put on the stack (CR 603.3d).
    pub targets: Vec<spell::Target>,
    /// Scalar registers its routine uses.
    pub regs: u8,
    /// Its intervening "if", tested when the event occurs (CR 603.4);
    /// [`spell::Cond::NONE`] for none.
    pub cond: spell::Cond,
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
    /// Subtype ids (CR 205.3), empty cells 0: the face's program cells
    /// (`Program::subtypes`).
    pub subtypes: gx_prog::filter::Subtypes,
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
    /// The spell routine's constant words after them (encoded filters).
    pub words: Vec<u32>,
    /// The spell routine's scalar registers (`regs` low nibble).
    pub regs: u8,
    /// Activated abilities, in order.
    pub abilities: Vec<AbilityRow>,
    /// Triggered abilities, in order.
    pub triggers: Vec<TriggerRow>,
    /// Static abilities, in order (CR 604; [`crate::statics`]).
    pub statics: crate::statics::Rows,
    /// Token faces its routines create (CR 111.3; [`crate::tokens`]).
    pub tokens: crate::tokens::Rows,
    /// Continuous effects its routines make (CR 611.2; [`crate::effects`]).
    pub effects: crate::effects::Rows,
    /// Face bytes of its parameterised keywords (`crate::mech`).
    pub mech: crate::mech::Mech,
    /// How it enters the battlefield (CR 614.1c; [`crate::enter`]).
    pub enter: crate::enter::Rows,
    /// Its changes to what spells cost (CR 601.2f; [`crate::costred`]).
    pub cost_mods: crate::costred::Rows,
    /// Its colour identity as a commander, WUBRG bits (CR 903.4;
    /// [`crate::cmdr::identity`]); 0 until the cmdr family fills it.
    pub identity: u8,
    /// Its ways to cast (CR 601.2b; [`crate::casting`]).
    pub casting: crate::casting::Rows,
    /// Its synthetic cost entries (CR 118.1; [`crate::pay`]).
    pub cost_rows: crate::pay::Rows,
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
        k => crate::mech::bit(k),
    }
}

fn target(t: &IrTarget, site: Site, st: &Subtypes) -> Result<spell::Target, Refusal> {
    use types::{BATTLE, CREATURE, PLANESWALKER};
    let battlefield = 1u8 << zone_code(gx_ir::filter::Zone::Battlefield);
    // "Target opponent" (CR 102.2, 115.1c): the flag bit in `types`.
    let opp = match t.players {
        Players::All => 0,
        Players::Opponents => spell::Target::OPPONENTS,
    };
    Ok(match t.kind {
        TargetKind::Player if t.filter == Filter::Any => spell::Target::plain(0, opp, true),
        TargetKind::Any if t.filter == Filter::Any => {
            spell::Target::plain(battlefield, CREATURE | PLANESWALKER | BATTLE | opp, true)
        }
        // "Target player or planeswalker" and the like: a player, or an
        // any-target object that also passes the filter (CR 115.4, 115.1).
        TargetKind::Any => spell::Target {
            filter: filter::compile(&t.filter, site, st)?,
            ..spell::Target::plain(battlefield, CREATURE | PLANESWALKER | BATTLE | opp, true)
        },
        TargetKind::Player => return Err("compile:player target filter".into()),
        TargetKind::Object(z) => {
            let (types, rem) = filter::peel_types(&t.filter);
            spell::Target {
                filter: filter::compile(&rem, site, st)?,
                ..spell::Target::plain(1 << zone_code(z), types, false)
            }
        }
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

/// One cost part past mana and `{T}` as an engine leg (CR 118.3).
fn leg(part: &CostPart, st: &Subtypes) -> Result<spell::Leg, Refusal> {
    use gx_ir::filter::{ObjSet, PlayerRef, PlayerSet, Zone};
    use spell::leg;
    let other = Filter::Not(Box::new(Filter::SameObject(ObjRef::Source)));
    Ok(match part {
        CostPart::Sacrifice {
            set: ObjSet::One(ObjRef::Source),
            ..
        } => spell::Leg {
            kind: leg::SACRIFICE_SELF,
            n: 1,
            filter: gx_prog::filter::Filter::ANY,
        },
        CostPart::Sacrifice {
            set:
                ObjSet::Zone {
                    zone: Zone::Battlefield,
                    players: None | Some(PlayerSet::One(PlayerRef::You)),
                    filter: f,
                },
            count,
        } => {
            // "Another": the source is not a candidate.
            let (kind, rest) = match f {
                x if *x == other => (leg::SACRIFICE_OTHER, Filter::Any),
                Filter::AllOf(v) if v.contains(&other) => (
                    leg::SACRIFICE_OTHER,
                    Filter::AllOf(v.iter().filter(|x| **x != other).cloned().collect()),
                ),
                x => (leg::SACRIFICE, x.clone()),
            };
            spell::Leg {
                kind,
                n: u16::from(*count),
                filter: filter::compile(&rest, Site::Other, st)?,
            }
        }
        CostPart::Sacrifice { .. } => return Err("engine:cost sacrifice".into()),
        CostPart::Discard {
            count,
            filter: f,
            random: false,
        } => spell::Leg {
            kind: leg::DISCARD,
            n: u16::from(*count),
            filter: filter::compile(f, Site::Other, st)?,
        },
        CostPart::Discard { .. } => return Err("engine:cost discard at random".into()),
        CostPart::PayLife(gx_ir::value::Value::Fixed(n)) => spell::Leg {
            kind: leg::LIFE,
            n: u16::try_from(*n).map_err(|_| "compile:life".to_owned())?,
            filter: gx_prog::filter::Filter::ANY,
        },
        CostPart::PayLife(_) => return Err("engine:cost life".into()),
        _ => return Err("engine:cost part".into()),
    })
}

fn ability_row(
    cost: &gx_ir::cost::Cost,
    limits: gx_ir::ability::Limits,
    body: &Body,
    st: &Subtypes,
    identity: u8,
) -> Result<AbilityRow, Refusal> {
    if limits.once_each_turn {
        return Err("engine:activate once each turn".into());
    }
    let (mut p, mut tap): (Pips, bool) = ([0; 8], false);
    let mut legs = Vec::new();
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
            CostPart::RemoveCounters { .. } => return Err("engine:cost counters".into()),
            other => legs.push(leg(other, st)?),
        }
    }
    if body.targets.len() > MAX_TARGETS {
        return Err("compile:targets".into());
    }
    let targets = body
        .targets
        .iter()
        .map(|t| target(t, Site::Other, st))
        .collect::<Result<Vec<_>, _>>()?;
    let c = routine::compile(body, st)?;
    if usize::from(c.targets) > targets.len() {
        return Err("compile:target register".into());
    }
    if c.x {
        return Err("engine:activated X".into());
    }
    let library = c.library;
    let mana = spell::mana_bit(!targets.is_empty(), !c.adds.is_empty(), false, library);
    // A mana ability resolves in its activation, where no choice is posed
    // (`exec::choice::flow_activate`); anything else is not one (CR 605.1a).
    if mana
        && crate::walk::all(&body.effects)
            .iter()
            .any(|e| matches!(e, gx_ir::effect::Effect::May(_)))
    {
        return Err("engine:may in a mana ability".into());
    }
    // A mana ability runs in `Activate` with no set tail (CR 605.3a, 605.3b; D6).
    if mana && c.regs >> 4 != 0 {
        return Err("engine:set in a mana ability".into());
    }
    Ok(AbilityRow {
        cost: p,
        tap,
        mana,
        ops: c.ops,
        adds: c.adds,
        words: c.words,
        regs: c.regs.max(targets.len() as u8).max(1),
        targets,
        sorcery: limits.sorcery,
        legs,
        identity,
        zone: 0,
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
pub fn trigger_row(ev: &TriggerEvent, body: &Body, st: &Subtypes) -> Result<TriggerRow, Refusal> {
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
        T::Damage(x) => crate::dmgtrig::row(x)?,
        T::Discards(x) => crate::discard::row(x)?,
    };
    if body.targets.len() > MAX_TARGETS {
        return Err("compile:targets".into());
    }
    let targets = body
        .targets
        .iter()
        .map(|t| target(t, Site::Other, st))
        .collect::<Result<Vec<_>, _>>()?;
    let (this, rest) = this_of(objects);
    let filter = filter::compile(&rest, Site::Other, st)?;
    let c = routine::compile(body, st)?;
    if usize::from(c.targets) > targets.len() {
        return Err("compile:target register".into());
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
        words: c.words,
        regs: c.regs.max(targets.len() as u8).max(1),
        targets,
        cond: routine::trigger_cond(body, st)?,
    })
}

/// Fills `row`'s targets and spell routine from the spell ability `b`.
fn spell_routine(row: &mut Row, b: &Body, st: &Subtypes) -> Result<(), Refusal> {
    if b.targets.len() > MAX_TARGETS {
        return Err("compile:targets".into());
    }
    row.targets = b
        .targets
        .iter()
        .map(|t| target(t, Site::SpellTarget, st))
        .collect::<Result<_, _>>()?;
    let r = routine::compile(b, st)?;
    if usize::from(r.targets) > row.targets.len() {
        return Err("compile:target register".into());
    }
    if r.x && !row.x {
        return Err("compile:X without {X}".into());
    }
    row.ops = r.ops;
    row.adds = r.adds;
    row.words = r.words;
    row.regs = r.regs.max(row.targets.len() as u8).max(1);
    Ok(())
}

/// Compiles a face's keyword, activated, triggered and static abilities
/// into `row` and returns its spell body. The token and effect tables stay
/// row-aligned with `row.abilities`: a row a keyword adds (equip, fortify)
/// has empty tables, and each row of a split ability has the ability's own.
fn abilities<'a>(c: &'a Card, st: &Subtypes, row: &mut Row) -> Result<Option<&'a Body>, Refusal> {
    let mut tok = core::mem::take(&mut row.tokens.abilities).into_iter();
    let mut eff = core::mem::take(&mut row.effects.abilities).into_iter();
    let (mut ta, mut ea) = (Vec::new(), Vec::new());
    let mut spell_body = None;
    for a in &c.abilities {
        match a {
            Ability::Keyword(k) => {
                crate::mech::keyword(*k, c, row)?;
                ta.resize(row.abilities.len(), Vec::new());
                ea.resize(row.abilities.len(), Vec::new());
            }
            Ability::Spell(b) => spell_body = Some(b),
            Ability::Activated { cost, limits, body } => {
                // A choice of mana types is one ability per type (106.1),
                // but only a mana ability may be split: anywhere else the
                // choice is made at resolution (CR 605.1a, 608.2d).
                let split = routine::mana_choices(body)?;
                let (t, e) = (
                    tok.next().unwrap_or_default(),
                    eff.next().unwrap_or_default(),
                );
                let parts = split.iter().flatten().map(|(b, id)| (b, *id));
                for (b, id) in parts.chain(split.is_none().then_some((body, 0))) {
                    if row.abilities.len() == MAX_ABILITIES {
                        return Err("engine:ability count".into());
                    }
                    let r = ability_row(cost, *limits, b, st, id)?;
                    if split.is_some() && !r.mana {
                        return Err("engine:mana choice outside an ability".into());
                    }
                    row.abilities.push(r);
                    ta.push(t.clone());
                    ea.push(e.clone());
                }
            }
            Ability::Triggered { event, body } => {
                if row.triggers.len() == usize::from(spell::MAX_TRIGGERS) {
                    return Err("engine:triggers per face".into());
                }
                row.triggers.push(trigger_row(event, body, st)?);
            }
            Ability::Static(s) => {
                if row.statics.len() == crate::statics::MAX_STATICS {
                    return Err("engine:static count".into());
                }
                row.statics.push(crate::statics::row(s, st)?);
            }
            Ability::Enter(x) => crate::enter::row(x, st, &mut row.enter)?,
            Ability::CostMod(x) => crate::costred::row(x, st, &mut row.cost_mods)?,
            Ability::Casting(x) => crate::casting::row(x, st, &mut row.casting)?,
            Ability::Scoped(x) => {
                crate::cycling::row(x, st, row)?;
                ta.resize(row.abilities.len(), Vec::new());
                ea.resize(row.abilities.len(), Vec::new());
            }
        }
    }
    row.tokens.abilities = ta;
    row.effects.abilities = ea;
    Ok(spell_body)
}

/// Compiles one lowered card, numbering its subtypes in `st` (one table
/// per program, so every face and filter agrees).
pub fn compile(c: &Card, st: &Subtypes) -> Result<Row, Refusal> {
    let mut subtypes = [0u16; gx_prog::filter::SUBTYPE_CELLS];
    if c.subtypes.len() > subtypes.len() {
        return Err("engine:subtypes past four".into());
    }
    for (d, s) in subtypes.iter_mut().zip(&c.subtypes) {
        *d = st.id(s)?;
    }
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
        subtypes,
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
        words: Vec::new(),
        regs: 1,
        abilities: Vec::new(),
        triggers: Vec::new(),
        statics: Vec::new(),
        tokens: crate::tokens::rows(c, st)?,
        effects: crate::effects::rows(c)?,
        mech: crate::mech::Mech::default(),
        enter: crate::enter::Rows::default(),
        cost_mods: crate::costred::Rows::default(),
        identity: crate::cmdr::identity(c),
        casting: crate::casting::Rows::default(),
        cost_rows: crate::pay::Rows::default(),
    };
    let spell_body = abilities(c, st, &mut row)?;
    crate::pay::row(c, st, &mut row.cost_rows)?;
    if let Some(b) = spell_body {
        spell_routine(&mut row, b, st)?;
    } else if t & types::LAND == 0 {
        // A permanent spell has no effect of its own: the `Resolve` frame
        // puts it onto the battlefield (CR 608.3).
        row.ops = routine::assemble_text("RET")?;
    }
    Ok(row)
}

/// The basic land types among a face's subtypes, WUBRG bits (CR 205.3i,
/// 305.6).
fn land_types(c: &Card) -> u8 {
    ["Plains", "Island", "Swamp", "Mountain", "Forest"]
        .iter()
        .enumerate()
        .filter(|(_, t)| c.subtypes.iter().any(|s| s == *t))
        .fold(0, |m, (i, _)| m | 1 << i)
}

/// The WUBRG bits of a mana cost's coloured symbols.
fn cost_colours(m: &gx_ir::cost::ManaCost) -> u8 {
    m.pips
        .iter()
        .take(5)
        .enumerate()
        .filter(|(_, p)| **p > 0)
        .fold(0, |b, (i, _)| b | 1 << i)
}

/// Whether ability `a` is the intrinsic mana ability of one of the basic
/// land types in `lands` (CR 305.6): `{T}` for one mana of that type's
/// colour, which is reminder text and gives no identity (CR 903.4c).
fn intrinsic(a: &Ability, lands: u8) -> bool {
    use gx_ir::effect::Effect;
    let Ability::Activated { cost, body, .. } = a else {
        return false;
    };
    match body.effects.as_slice() {
        [Effect::AddMana(v)] if cost.parts == [CostPart::Tap] => match v.as_slice() {
            [(m, 1)] => (*m as u8) < 5 && lands & 1 << (*m as u8) != 0,
            _ => false,
        },
        _ => false,
    }
}

/// The mana colours a face's abilities and spell effect could add, WUBRG bits, past its
/// basic land types' intrinsic abilities (the deck check's `produces`, CR
/// 903.5d). `choices` also counts a choice of every colour ("one mana of
/// any color"), which prints no symbol (CR 903.4), so identity leaves it
/// out; a choice among fewer colours ("{W} or {U}") prints its symbols and
/// always counts.
fn produced(c: &Card, choices: bool) -> u8 {
    use gx_ir::effect::{Effect, Mana};
    let lands = land_types(c);
    let mut out = 0u8;
    for a in c.abilities.iter().filter(|a| !intrinsic(a, lands)) {
        if let Ability::Activated { body, .. }
        | Ability::Triggered { body, .. }
        | Ability::Spell(body) = a
        {
            for e in crate::walk::all(&body.effects) {
                let types: Vec<Mana> = match e {
                    Effect::AddMana(v) => v.iter().map(|(m, _)| *m).collect(),
                    Effect::AddManaChoice { colours, .. } if choices || colours.len() < 5 => {
                        colours.clone()
                    }
                    _ => continue,
                };
                out |= types
                    .iter()
                    .filter(|m| (**m as u8) < 5)
                    .fold(0, |b, m| b | 1 << (*m as u8));
            }
        }
    }
    out
}

/// One face's colour identity, WUBRG bits (CR 903.4): the colours of its
/// mana cost and of every mana symbol its rules text prints, which in the
/// IR are its abilities' mana costs (equip and fortify included) and the
/// mana they or a spell's own effect add by name or as a choice among fewer than five colours (a
/// choice of any colour prints no symbol), never a basic
/// land type's intrinsic ability (903.4c). A colour indicator would add
/// its colours (903.4); the lowering refuses faces with one, so a lowered
/// face has none.
pub fn identity(c: &Card) -> u8 {
    let mut id = c.cost.as_ref().map_or(0, cost_colours);
    for a in &c.abilities {
        id |= ability_colours(a);
    }
    id | produced(c, false)
}

/// The colours of the mana symbols in an ability's cost (CR 903.4): an
/// activated one's, an equip or fortify cost, and a scoped ability's own
/// (cycling from a hand).
fn ability_colours(a: &Ability) -> u8 {
    match a {
        Ability::Activated { cost, .. } => cost.parts.iter().fold(0, |id, p| match p {
            CostPart::Mana(m) => id | cost_colours(m),
            _ => id,
        }),
        Ability::Keyword(Keyword::Equip(m) | Keyword::Fortify(m)) => cost_colours(m),
        Ability::Scoped(x) => ability_colours(&x.ability),
        // CR 903.4: a flashback cost, an additional cost or a reduction of
        // mana prints its symbols too.
        Ability::Casting(x) => match &**x {
            Casting::Flashback(FlashCost::Mana(m))
            | Casting::ReduceSelf(m)
            | Casting::AdditionalMana(m) => m
                .iter()
                .filter_map(|(c, _)| c.filter(|m| (*m as u8) < 5))
                .fold(0, |b, m| b | 1 << (m as u8)),
            Casting::Flashback(FlashCost::Printed) => 0,
        },
        _ => 0,
    }
}

/// A card's colour identity over its faces (CR 903.4d): their union.
pub fn identity_of(faces: &[&Card]) -> u8 {
    faces.iter().fold(0, |m, c| m | identity(c))
}

/// The deck check's facts of a card from its faces (CR 903.4, 903.5d):
/// identity, the colours it could produce and its basic land types; the
/// rest is left as [`gx_prog::card::DeckFacts::new`] sets it.
pub fn deck_facts(name: gx_prog::table::NameId, faces: &[&Card]) -> gx_prog::card::DeckFacts {
    use gx_prog::card::{DeckFacts, Identity, LandTypes};
    let mut f = DeckFacts::new(name);
    f.identity = Identity::from_bits(identity_of(faces));
    f.produces = Identity::from_bits(faces.iter().fold(0, |m, c| m | produced(c, true)));
    f.land_types = LandTypes::from_bits(faces.iter().fold(0, |m, c| m | land_types(c)));
    f
}
