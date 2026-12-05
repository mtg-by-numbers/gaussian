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

use gx_ir::ability::{Ability, TriggerEvent};
use gx_ir::card::Card;
use gx_ir::cost::CostPart;
use gx_ir::effect::Body;
use gx_ir::filter::{Filter, Zone};
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{self, GENERIC, Pips, Timing};

use crate::filter::{self, Refusal, Site, Subtypes};
use crate::routine;
use gx_prog::spell::{On, seat, this};

mod chapter;
mod colours;
mod faces;
pub mod fused;
pub mod granted;
use colours::ability_colours;
pub use faces::compile_card;
mod identity;
use identity::cost_colours;
pub use identity::{deck_facts, identity, identity_of};
mod atkwith;
mod blocked;
pub(crate) mod copy;
mod keyword;
mod kicked;
mod manatrig;
mod nth;
mod pending;
pub mod upto;
pub use keyword::keyword_bit;
pub(crate) mod paid;
mod split;
mod targeting;
pub use split::mana_split;
pub(crate) mod parts;
use parts::{leg, seat_of, spell_routine, step_id, step_seat_of, this_of, zone_change};
pub mod counters;
/// Card type bits, 02-signature order.
pub mod types;

/// Activated abilities a face may have (`control::activate::MAX_ABILITIES`).
pub const MAX_ABILITIES: usize = 8;
/// Targets a spell may have (CR 601.2c; `Spell::targets`, at most 8).
pub const MAX_TARGETS: usize = 8;
/// Hybrid and Phyrexian symbols one activated cost may carry: the
/// `Activate` frame packs eight choices (`gx-core::control::activate::announce`).
pub const MAX_FLEX: usize = 8;

/// One activated ability row.
#[derive(Clone, Debug, Default)]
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
    /// Its up-to target mask (CR 601.2c, 602.2b; [`upto`]).
    pub up_to: u16,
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
    /// One `ADD_MANA` constant per entry: (mana type WUBRG C as 0 to 5, amount);
    /// the program puts their words before `words`, as for an activated ability.
    pub adds: Vec<(u8, u8)>,
    /// Its routine's constant words (encoded filters).
    pub words: Vec<u32>,
    /// Target specifications, chosen as it is put on the stack (CR 603.3d).
    pub targets: Vec<spell::Target>,
    /// Scalar registers its routine uses.
    pub regs: u8,
    /// Intervening "if" tested at trigger time (CR 603.4; `Cond::NONE` for none).
    pub cond: spell::Cond,
    /// "One or more" batch trigger (CR 603.2c); `this` also carries `BATCH`/`GROUP`.
    pub batch: bool,
    /// How many modes this trigger chooses one of (CR 603.3c, 700.2a); 0 when
    /// it is not modal.
    pub modes: u8,
    /// A modal trigger's first target index of each mode, then the total
    /// (CR 603.3c, 700.2c); empty when it is not modal.
    pub mode_targets: Vec<u8>,
    /// Its up-to target mask (CR 601.2c, 603.3d; [`upto`]).
    pub up_to: u16,
}

impl Default for TriggerRow {
    /// Inert trigger row (`On::Step(u8::MAX)` matches no step) for `..Default::default()`
    /// literals so a new field does not break cross-file initializers.
    fn default() -> Self {
        Self {
            on: On::Step(u8::MAX),
            seat: seat::ANY,
            this: this::ANY,
            filter: gx_prog::filter::Filter::ANY,
            ops: Vec::new(),
            adds: Vec::new(),
            words: Vec::new(),
            targets: Vec::new(),
            regs: 0,
            cond: spell::Cond::NONE,
            batch: false,
            modes: 0,
            mode_targets: Vec::new(),
            up_to: 0,
        }
    }
}

/// One card's program rows.
#[derive(Clone, Debug, Default)]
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
    /// Subtype ids (CR 205.3), empty cells 0 (`Program::subtypes`).
    pub subtypes: gx_prog::filter::Subtypes,
    /// The spell's cost in pips (WUBRG C, snow, generic).
    pub cost: Pips,
    /// No mana cost (CR 118.6, 202.1b): unpayable, unlike `{0}`.
    pub no_cost: bool,
    /// Optional hybrid and Phyrexian pip side-list (CR 107.4e, 107.4f; empty for ordinary cards).
    pub flex: Vec<spell::FlexPip>,
    /// Its cost has `{X}` (CR 107.3).
    pub x: bool,
    /// Gift: the spell may promise a gift at 601.2b (CR 702.174a).
    pub gift: bool,
    /// Instant or sorcery speed.
    pub timing: Timing,
    /// Target specifications.
    pub targets: Vec<spell::Target>,
    /// The spell's routine; empty for a land.
    pub ops: Vec<Op>,
    /// The spell routine's `ADD_MANA` constants.
    pub adds: Vec<(u8, u8)>,
    /// Constant words after them (encoded filters).
    pub words: Vec<u32>,
    /// Scalar registers (`regs` low nibble).
    pub regs: u8,
    /// Activated abilities, in order.
    pub abilities: Vec<AbilityRow>,
    /// Triggered abilities, in order.
    pub triggers: Vec<TriggerRow>,
    /// How many of `triggers` the face prints: those from this index on were
    /// granted by its statics (CR 113.10) and are served by routine only.
    pub own_triggers: u8,
    /// Static abilities, in order (CR 604; [`crate::statics`]).
    pub statics: crate::statics::Rows,
    /// Token faces its routines create (CR 111.3; [`crate::tokens`]).
    pub tokens: crate::tokens::Rows,
    /// Continuous effects its routines make (CR 611.2; [`crate::effects`]).
    pub effects: crate::effects::Rows,
    /// Face bytes of its parameterised keywords (`crate::mech`).
    pub mech: crate::mech::Mech,
    /// The compiled filters of its "protection from a quality" keywords
    /// (CR 702.16a), served by `Program::protection_filters`; at most
    /// [`crate::mech::MAX_PROTECTION_FILTERS`].
    pub protection_filters: Vec<gx_prog::filter::Filter>,
    /// How it enters the battlefield (CR 614.1c; [`crate::enter`]).
    pub enter: crate::enter::Rows,
    /// Its changes to what spells cost (CR 601.2f; [`crate::costred`]).
    pub cost_mods: crate::costred::Rows,
    /// Its replacement and prevention definitions (CR 614.1, 615.1; [`crate::replace`]).
    pub repl: Vec<crate::replace::ReplDef>,
    /// The shields its spell's resolution creates (CR 615.1, 615.3;
    /// [`crate::replace::created`]), served by its spell routine's id
    /// (`Program::repl_routine`).
    pub created: Vec<crate::replace::ReplDef>,
    /// Colour identity as a commander, WUBRG bits (CR 903.4; `crate::cmdr`).
    pub identity: u8,
    /// Its ways to cast (CR 601.2b; [`crate::casting`]).
    pub casting: crate::casting::Rows,
    /// Its synthetic cost entries (CR 118.1; [`crate::pay`]).
    pub cost_rows: crate::pay::Rows,
    /// How many modes its spell chooses one of (CR 700.2a); 0 when it is not modal.
    pub modes: u8,
    /// A modal spell's first target index of each mode, then the total
    /// (CR 700.2c, 601.2c); empty when it is not modal.
    pub mode_targets: Vec<u8>,
    /// Its spell's up-to target mask (CR 601.2c; [`upto`]).
    pub up_to: u16,
    /// How many modes its spell chooses and its per-extra-mode surcharge
    /// (CR 700.2, 700.2d, 702.120a; `Program::mode_pick`).
    pub mode_pick: spell::ModePick,
    /// Prototype inset characteristics (CR 719.2, 719.5; [`crate::proto`]).
    pub proto: Option<crate::proto::Proto>,
    /// Class enchantment per-ability minimum levels and level-up bars (CR 717.2a, 717.3; [`crate::class`]).
    pub class: Option<crate::class::ClassRows>,
    /// Whether this face carries Ascend on a permanent (CR 702.131b).
    pub ascend: bool,
    /// Its combat requirement and cost checks (CR 508.1d, 508.1g-508.1j,
    /// 509.1c-509.1f; [`crate::combat`], `Program::combat_checks`).
    pub combat: Vec<gx_prog::combat::Check>,
    /// Its rules whose subject is a player (CR 402.2, 305.2, 601.3e, 702.11c;
    /// [`crate::player_rule`], `Program::player_rules`).
    pub player_rules: Vec<gx_prog::player_rule::PlayerRule>,
    /// The spell can't be countered (CR 101.2; `Program::cant_be_countered`).
    pub cant_be_countered: bool,
    /// Chapter number of each trigger, 0 for a trigger that is not a chapter
    /// ability (CR 715.2b); empty for a face with none.
    pub chapters: Vec<u8>,
    /// The final chapter number (CR 715.2d); 0 for a face with no chapter.
    pub final_chapter: u8,
    /// Whether this face has read ahead (CR 702.155a, 715.3b): it enters with
    /// the lore count its controller chose, not one.
    pub read_ahead: bool,
    /// A split card's face 0 only: `fused::FUSE` (1) when it has fuse and
    /// `fused::AFTERMATH` (2) when its right half has aftermath (CR 702.102a,
    /// 702.127a); `gx_view::ce::part::split::{FUSE, AFTERMATH}`.
    pub split: u8,
}

pub(crate) fn pips(m: &gx_ir::cost::ManaCost) -> Pips {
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
    limits: &gx_ir::ability::Limits,
    body: &Body,
    st: &Subtypes,
    identity: u8,
) -> Result<AbilityRow, Refusal> {
    let (mut p, mut tap): (Pips, bool) = ([0; 8], false);
    let mut legs = Vec::new();
    for part in &cost.parts {
        match part {
            CostPart::Mana(m) => {
                for (d, s) in p.iter_mut().zip(pips(m)) {
                    *d = d.saturating_add(s);
                }
                parts::announced(m, &mut legs);
            }
            CostPart::Tap => tap = true,
            CostPart::Untap => legs.push(parts::untap_leg()),
            other => legs.push(leg(other, st)?),
        }
    }
    if let Some(cond) = &limits.cond {
        legs.push(parts::act_cond(cond, st)?);
    }
    if limits.once_each_turn {
        legs.push(spell::Leg {
            kind: spell::leg::ONCE_PER_TURN,
            n: 1,
            filter: gx_prog::filter::Filter::ANY,
        });
    }
    // CR 400.7j: "the sacrificed creature's power" is the leg's own X.
    let paid = paid::mark(cost, body, &mut legs)?;
    if body.targets.len() > MAX_TARGETS {
        return Err("compile:targets".into());
    }
    if parts::has_modal_pick(&body.effects) {
        return Err("engine:modes pick".into());
    }
    let targets = parts::ability_targets(&body.targets, &legs, st)?;
    let c = routine::compile(body, st)?;
    if usize::from(c.targets) > targets.len() {
        return Err("compile:target register".into());
    }
    if c.x && !paid && !legs.iter().any(|l| l.kind == spell::leg::X_MANA) {
        return Err("engine:activated X".into());
    }
    if c.reads_group {
        return Err("engine:event group outside batch trigger".into());
    }
    let library = c.library;
    let mana = spell::mana_bit(!targets.is_empty(), !c.adds.is_empty(), false, library);
    // A mana ability resolves in its activation, where no choice is posed
    // (`exec::choice::flow_activate`); anything else is not one (CR 605.1a).
    if mana
        && crate::walk::all(&body.effects).iter().any(|e| {
            matches!(
                e,
                gx_ir::effect::Effect::May(_) | gx_ir::effect::Effect::ChooseOne(_)
            )
        })
    {
        return Err("engine:may in a mana ability".into());
    }
    parts::check_announced(&legs, mana, paid)?;
    parts::check_untap(&legs, tap, mana)?;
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
        up_to: upto::mask(&body.targets),
        ..AbilityRow::default()
    })
}

/// Compiles one triggered ability (CR 603.1): event, relations, filter and
/// routine. A trigger on a permanent being tapped for mana is a triggered
/// mana ability (CR 605.1b) that the engine runs at once, with no stack
/// (605.4a), so it is refused when it could not be one: with a target, with
/// an intervening "if", or with a routine that adds no mana; any other
/// trigger whose routine adds mana is an ordinary triggered ability (CR
/// 605.5). Stray event-group reads are refused.
pub fn trigger_row(ev: &TriggerEvent, body: &Body, st: &Subtypes) -> Result<TriggerRow, Refusal> {
    use TriggerEvent as T;
    let batch = matches!(ev, T::Batch(_));
    let ev = if let T::Batch(inner) = ev {
        inner.as_ref()
    } else {
        ev
    };
    // CR 603.2: "the Nth time this turn" is the inner event's row plus a
    // trigger-time count of the seat's this-turn tally; CR 603.2h: "only
    // once each turn" is the inner row with the once-each-turn mark.
    let (ev, nth, once) = match ev {
        T::NthEachTurn(inner, n) => (inner.as_ref(), Some(*n), false),
        T::OnceEachTurn(inner) => (inner.as_ref(), Some(1), true),
        other => (other, None, false),
    };
    let counters = counters::marks(ev, batch, nth)?;
    // CR 106.12a, 605.1b: a "tapped for mana" row is a triggered mana ability.
    let for_mana = manatrig::marks(ev, batch, nth)?;
    let (on, seat, objects) = event_parts(ev)?;
    if body.targets.len() > MAX_TARGETS {
        return Err("compile:targets".into());
    }
    if parts::has_modal_pick(&body.effects) {
        return Err("engine:modes pick".into());
    }
    let targets = parts::trigger_targets(&body.targets, st)?;
    let (mut this, rest) = this_of(objects);
    let rest = from_library(ev, rest);
    let filter = filter::compile_with(&rest, Site::TriggerSubject, st, filter::fills::TRIGGER)?;
    let (modes, mode_targets) = parts::trigger_modes(body, targets.len())?;
    let c = routine::compile_trigger(body, st, routine::became_in(ev))?;
    if usize::from(c.targets) > targets.len() {
        return Err("compile:target register".into());
    }
    manatrig::row_shape(&c, targets.len(), for_mana)?;
    if c.reads_group && !routine::carries_group(&on) {
        return Err("engine:event group without a batch of objects".into());
    }
    // Every event kind a trigger row listens for names a player (its seat, or
    // the controller of the object it is about, CR 603.2, 603.10a); a batch
    // row does not: one row fires once for the whole batch (CR 603.2c).
    if c.reads_event_subject && batch {
        return Err("engine:event subject on a batch trigger".into());
    }
    this |= (u8::from(batch) * this::BATCH) | (u8::from(c.reads_group) * this::GROUP);
    if let T::Damage(x) = ev {
        this |= crate::dmgtrig::this_bits(x);
    }
    if let T::CountersPut { counter, .. } = ev {
        this |= counters::this_bits(*counter, nth);
    }
    let got = atkwith::cond(ev, nth::cond(on, nth, once, counters, body, st)?, this, st)?;
    let (cond, once) = targeting::cond(ev, blocked::cond(ev, got)?, st)?;
    let this = manatrig::finish(this | once, cond, for_mana)?;
    Ok(TriggerRow {
        on,
        seat,
        this,
        filter,
        ops: c.ops,
        adds: c.adds,
        words: c.words,
        regs: c.regs.max(targets.len() as u8).max(1),
        targets,
        cond,
        batch,
        modes,
        mode_targets,
        up_to: upto::mask(&body.targets),
    })
}

/// The subject filter of a zone-change row: a move out of a library is heard
/// in the graveyard bucket, so the subject must also have been in a library
/// before the move (CR 603.10a: the row looks back at the state before it).
fn from_library(ev: &gx_ir::ability::TriggerEvent, rest: Filter) -> Filter {
    use gx_ir::ability::TriggerEvent as T;
    match ev {
        T::ZoneChange {
            from: Some(Zone::Library),
            ..
        } if rest == Filter::Any => Filter::Zone(Zone::Library),
        T::ZoneChange {
            from: Some(Zone::Library),
            ..
        } => Filter::AllOf(vec![Filter::Zone(Zone::Library), rest]),
        _ => rest,
    }
}

/// "Any object", the filter of a row about no object.
static ANY: Filter = Filter::Any;
/// "This object" (CR 109.2), the filter of a row about its own source.
static ME: Filter = Filter::SameObject(gx_ir::filter::ObjRef::Source);

/// The row's event, seat relation and object filter for one trigger event
/// (CR 603.2), batch and per-turn wrappers already taken off.
fn event_parts(ev: &TriggerEvent) -> Result<(On, u8, &Filter), Refusal> {
    use TriggerEvent as T;
    Ok(match ev {
        T::ZoneChange { from, to, objects } => (zone_change(*from, *to)?, seat::ANY, objects),
        T::Leaves(f) => (On::Leave, seat::ANY, f),
        T::Step { step, players } => (On::Step(step_id(*step)), step_seat_of(players)?, &ANY),
        T::Attacks(f) => (On::Attacks, seat::ANY, f),
        // CR 508.3a: the row's defender bits say whom the creature must
        // attack; `gx-core::trigger::attack` tests them against the event's
        // target.
        T::AttacksDefender { attackers, walkers } => (
            On::Attacks,
            seat::DEFENDER | if *walkers { seat::WALKERS } else { 0 },
            attackers,
        ),
        T::Blocks(f) => (On::Blocks, seat::ANY, f),
        // CR 509.3c: the declaration's `Act` per attacker; `blocked::cond`.
        T::BecomesBlocked(f) => (On::BlockersDeclared, seat::ANY, f),
        T::CastTargeting { .. } | T::TurnedFaceUp(_) => targeting::parts(ev)?,
        T::BecomesTapped(f) => (On::Tapped, seat::ANY, f),
        T::Cast { players, spells } => (On::Cast, seat_of(players)?, spells),
        // CR 701.6a, 603.10e: the spell's caster, tested as it was on the stack.
        T::Countered { players, spells } => (On::Countered, seat_of(players)?, spells),
        T::Draws(p) => (On::Draw, seat_of(p)?, &ANY),
        T::GainsLife(p) => (On::GainLife, seat_of(p)?, &ANY),
        T::LosesLife(p) => (On::LoseLife, seat_of(p)?, &ANY),
        T::Damage(x) => crate::dmgtrig::row(x)?,
        T::Discards(x) => crate::discard::row(x)?,
        // CR 603.2, 122.1a: an inert `On::Enter` row carried by the
        // `counters` marker bits; `gx-view::trig_index` reads them as the
        // `K::AddCounters` event and the counter id.
        T::CountersPut { objects, by, .. } => (
            On::Enter,
            match by {
                Some(p) => seat_of(p)?,
                None => seat::ANY,
            },
            objects,
        ),
        // CR 717.2a: the level itself is the row's `trigger_min` (see
        // `class::compile_class`, which checks it).
        T::ClassLevel { objects, .. } => (On::ClassLevel, seat::ANY, objects),
        // Seam M1-IR2 (CHUNK-m1state): built by that lane.
        T::State(_) => return Err("engine:trigger event not built".into()),
        // CR 106.12a, 605.1b: an `On::Tapped` carrier read as a mana
        // ability's tap by `this::FOR_MANA`; the seat is who must tap it.
        T::TappedForMana { by, objects, .. } => (On::Tapped, seat_of(by)?, objects),
        T::Batch(_) => return Err("engine:nested batch trigger".into()),
        T::NthEachTurn(..) => return Err("engine:nested nth each turn".into()),
        // CR 715.2b: a chapter ability is about its own Saga.
        T::Chapter(_) => (On::Chapter, seat::ANY, &ME),
        // CR 701.27f: "whenever this transforms" is about the transformed object.
        T::Transforms(f) => (On::Transforms, seat::ANY, f),
        // Seam 12-04 (SEAM-LAY-1): built by the layout lanes.
        T::UnlocksThisDoor | T::FullyUnlocks(_) | T::Mutates(_) => {
            return Err(pending::trigger(ev));
        }
        T::OnceEachTurn(..) => return Err("engine:nested once each turn".into()),
        // CR 508.1a, 508.3a: the attacker's controller is the attacking
        // player; `atkwith::cond` counts the declaration.
        T::AttacksWith {
            players, attackers, ..
        } => (
            On::Attacks,
            if crate::toggle::on("attacks-with-ignores-player") {
                seat::ANY
            } else {
                seat_of(players)?
            },
            attackers,
        ),
    })
}

/// Compiles a face's keyword, activated, triggered and static abilities
/// into `row` and returns its spell body. The token and effect tables stay
/// row-aligned with `row.abilities`: a row a keyword adds (equip, fortify)
/// has empty tables, and each row of a split ability has the ability's own.
fn abilities<'a>(
    c: &'a Card,
    st: &Subtypes,
    row: &mut Row,
    granted: &mut Vec<granted::Granted>,
    on_ability: &mut impl FnMut(usize, usize, usize, usize, &Row),
) -> Result<Option<&'a Body>, Refusal> {
    let mut tok = core::mem::take(&mut row.tokens.abilities).into_iter();
    let mut eff = core::mem::take(&mut row.effects.abilities).into_iter();
    let (mut ta, mut ea) = (Vec::new(), Vec::new());
    let mut spell_body = None;
    for (idx, a) in c.abilities.iter().enumerate() {
        let (s0, t0, a0) = (row.statics.len(), row.triggers.len(), row.abilities.len());
        match a {
            Ability::Keyword(k) => {
                crate::mech::keyword(k.clone(), c, row, st)?;
                ta.resize(row.abilities.len(), Vec::new());
                ea.resize(row.abilities.len(), Vec::new());
            }
            Ability::Spell(b) => {
                paid::none(b)?;
                spell_body = Some(b);
            }
            Ability::Activated { cost, limits, body } => {
                // A created shield's definition is served by a spell routine
                // id (`Program::repl_routine`); an ability's is not one.
                crate::replace::no_created(body, st)?;
                // A choice of mana types is one ability per type (106.1),
                // but only a mana ability may be split: anywhere else the
                // choice is made at resolution (CR 605.1a, 608.2d).
                let split = mana_split(cost, limits, body, st)?;
                let (t, e) = (
                    tok.next().unwrap_or_default(),
                    eff.next().unwrap_or_default(),
                );
                let parts = split.iter().flatten().map(|(b, id)| (b, *id));
                for (b, id) in parts.chain(split.is_none().then_some((body, 0))) {
                    if row.abilities.len() == MAX_ABILITIES {
                        return Err("engine:ability count".into());
                    }
                    let r = ability_row(cost, limits, b, st, id)?;
                    if split.is_some() && !r.mana {
                        return Err("engine:mana choice outside an ability".into());
                    }
                    row.abilities.push(r);
                    ta.push(t.clone());
                    ea.push(e.clone());
                }
            }
            Ability::Triggered { event, body } => {
                crate::replace::no_created(body, st)?;
                paid::none(body)?;
                if row.triggers.len() == usize::from(spell::MAX_TRIGGERS) {
                    return Err("engine:triggers per face".into());
                }
                row.triggers.push(trigger_row(event, body, st)?);
                chapter::note(event, row);
            }
            Ability::Static(s) if matches!(s.scope, gx_ir::statics::Scope::Players(_)) => {
                crate::player_rule::seat_static(s, st, row)?;
            }
            Ability::Static(s) => {
                if row.statics.len() == crate::statics::MAX_STATICS {
                    return Err("engine:static count".into());
                }
                let r = crate::statics::row_with(s, st, &mut row.combat, granted)?;
                row.ascend |= r.ascend;
                row.statics.push(r);
            }
            Ability::Enter(x) => crate::enter::row(x, st, &mut row.enter)?,
            // CR 607.2m: an ability anchored to a word is its trigger with the
            // word's own trigger-time condition (`crate::anchor`).
            Ability::Anchored { word, ability } => crate::anchor::row(*word, ability, st, row)?,
            Ability::CostMod(x) => crate::costred::row(x, st, &mut row.cost_mods)?,
            Ability::Casting(x) => crate::casting::row(x, st, &mut row.casting)?,
            Ability::Scoped(x) => {
                let (t, e) = crate::cycling::row(x, st, row)?;
                ta.push(t);
                ea.push(e);
            }
            // CR 204.2: read for the face's colours above; no row of its own.
            Ability::Prototype { .. } | Ability::ColourIndicator(_) => {}
            // CR 903.3a: read by the deck check (`identity::deck_facts`) only.
            Ability::CanBeCommander => {}
            Ability::Replacement(r) => crate::replace::row(r, &mut row.repl)?,
            Ability::CantBeCountered => row.cant_be_countered = true, // CR 101.2
            a @ (Ability::CounterBand(_) | Ability::EntersPrepared) => {
                return Err(pending::ability(a));
            }
        }
        on_ability(idx, s0, t0, a0, row);
    }
    row.tokens.abilities = ta;
    row.effects.abilities = ea;
    Ok(spell_body)
}

/// Compiles one lowered card, numbering its subtypes in `st` (one table
/// per program, so every face and filter agrees).
pub fn compile(c: &Card, st: &Subtypes) -> Result<Row, Refusal> {
    // CR 717.2a: a level trigger belongs to a Class level list.
    if c.abilities.iter().any(crate::class::level_trigger) {
        return Err("engine:class level trigger".into());
    }
    compile_with(c, st, &mut |_, _, _, _, _| {})
}

/// Compiles one lowered card and invokes `on_ability(idx, s0, t0, a0, row)`
/// after each `c.abilities[idx]` expands, where `s0`, `t0`, `a0` are the
/// lengths of `row.statics`, `row.triggers`, `row.abilities` before that
/// ability ran.
pub(crate) fn compile_with(
    c: &Card,
    st: &Subtypes,
    on_ability: &mut impl FnMut(usize, usize, usize, usize, &Row),
) -> Result<Row, Refusal> {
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
    let flex = c
        .cost
        .as_ref()
        .map_or_else(Vec::new, crate::mech::flex_pips);
    // CR 204.2, 202.2: a colour indicator's colours are the face's colours;
    // without one they are its cost's.
    let indicator = c.abilities.iter().find_map(|a| match a {
        Ability::ColourIndicator(b) => Some(*b & 0x1F),
        _ => None,
    });
    let mut colours = indicator.unwrap_or_else(|| c.cost.as_ref().map_or(0, cost_colours));
    if colours.count_ones() > 1 {
        colours |= 1 << 6;
    }
    let mut granted = Vec::new();
    let mut row = Row {
        types: t,
        supertypes,
        colours,
        power: c.pt.map_or(0, |p| p.0),
        toughness: c.pt.map_or(0, |p| p.1),
        mana_value: c.cost.map_or(0, colours::mana_value),
        subtypes,
        cost,
        no_cost: c.cost.is_none(),
        flex,
        x: c.cost.is_some_and(|m| m.x > 0),
        timing: if t & types::INSTANT != 0 {
            Timing::Instant
        } else {
            Timing::Sorcery
        },
        regs: 1,
        tokens: crate::tokens::rows(c, st)?,
        effects: crate::effects::rows_with(c, st, &mut granted)?,
        identity: crate::cmdr::identity(c),
        proto: crate::proto::from_card(c)?,
        ..Row::default()
    };
    let spell_body = abilities(c, st, &mut row, &mut granted, on_ability)?;
    // Routine ids leave room for four checks; a face holds no more
    // (CR 508.1g, `gx_prog::combat::MAX_PER_FACE`).
    if row.combat.len() > gx_prog::combat::MAX_PER_FACE {
        return Err("engine:combat checks".into());
    }
    crate::pay::row(c, st, &mut row.cost_rows)?;
    chapter::finish(c, &mut row)?;
    if let Some(b) = spell_body {
        spell_routine(&mut row, b, st)?;
    } else if t & types::LAND == 0 {
        // A permanent spell has no effect of its own: the `Resolve` frame
        // puts it onto the battlefield (CR 608.3).
        row.ops = routine::assemble_text("RET")?;
    }
    granted::finish(&mut row, granted)?;
    Ok(row)
}
