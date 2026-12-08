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
use gx_ir::filter::Filter;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{self, GENERIC, Pips, Timing};

use crate::filter::{self, Refusal, Site, Subtypes};
use crate::routine;
use gx_prog::spell::{On, seat, this};

mod abilities;
mod chapter;
mod colours;
mod faces;
pub mod fused;
pub mod granted;
use abilities::{abilities, ability_row};
use colours::ability_colours;
pub use faces::{compile_card, compile_lowered};
mod identity;
use identity::cost_colours;
pub use identity::{deck_facts, identity, identity_of};
mod atkwith;
mod blocked;
pub(crate) mod copy;
mod keyword;
mod kicked;
mod library;
mod manatrig;
mod nth;
mod pending;
pub mod upto;
pub use keyword::{PROTECTION_ARG, granted_bits, keyword_bit};
pub(crate) mod paid;
mod split;
mod statetrig;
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
    /// Any player may activate it (CR 602.2; `Limits::any_player`).
    pub any_player: bool,
    /// The tallies its routine compares with a constant (`Compiled::tally`).
    pub tally: Box<gx_prog::spell::tally::Clamp>,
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
    /// The two members of a compound `cond` (`cond::ANY_OF`, `cond::ALL_OF`,
    /// CR 603.4); [`spell::Cond::NONE`] twice for any other row.
    pub members: [spell::Cond; 2],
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
    /// How long its chosen modes are not offered again
    /// (`gx_prog::spell::mode_history`; CR 700.2b, 603.3c).
    pub mode_history: u8,
    /// The zone it works from: 0, the battlefield, for every trigger but a
    /// graveyard-scoped one, [`crate::cycling::GRAVEYARD`] (CR 113.6b).
    pub zone: u8,
    /// The tallies its routine and its intervening "if" compare with a
    /// constant (`Compiled::tally`, `Clamp::row`).
    pub tally: Box<gx_prog::spell::tally::Clamp>,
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
            members: [spell::Cond::NONE; 2],
            batch: false,
            modes: 0,
            mode_targets: Vec::new(),
            up_to: 0,
            mode_history: 0,
            zone: 0,
            tally: Box::default(),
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
    /// The morph or disguise cost's hybrid and Phyrexian symbols as `FLEX_PIP`
    /// legs, printed order (CR 107.4e, 602.2b; `Program::morph_flex`).
    pub morph_legs: Vec<spell::Leg>,
    /// The plot cost's hybrid and Phyrexian symbols as `FLEX_PIP` legs
    /// (CR 107.4e, 602.2b; `Program::plot_flex`).
    pub plot_legs: Vec<spell::Leg>,
    /// The suspend cost's hybrid and Phyrexian symbols as `FLEX_PIP` legs
    /// (CR 107.4e, 602.2b; `Program::suspend_flex`).
    pub suspend_legs: Vec<spell::Leg>,
    /// Its cost has `{X}` (CR 107.3).
    pub x: bool,
    /// Gift: the spell may promise a gift at 601.2b (CR 702.174a).
    pub gift: bool,
    /// The amount divided among the targets at 601.2d (CR 601.2d); 0 for none.
    pub divide: u16,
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
    /// How many of `abilities`, at its end, its statics and effects grant
    /// (CR 113.10, 113.10a): served by routine only, never as the face's own.
    pub granted_abilities: u8,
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
    /// The compiled filter of an Aura's `Keyword::EnchantWhere` (CR 702.5a),
    /// served by `Program::enchant_filter`: its spell's target and what it may enchant.
    pub enchant_filter: Option<gx_prog::filter::Filter>,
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
    /// Its madness cost (CR 702.35a; [`crate::cycling::madness`],
    /// `Program::madness_cost`); `None` without madness.
    pub madness: Option<Pips>,
    /// Its bestow cost (CR 702.103a; [`crate::bestow`]).
    pub bestow: Option<crate::bestow::Bestow>,
    /// The tallies its spell routine compares with a constant (`Compiled::tally`).
    pub tally: gx_prog::spell::tally::Clamp,
}

impl Row {
    /// What the loop fingerprint keeps of each this-turn tally for this card:
    /// the caps of its spell, abilities and triggers together
    /// (`Program::tally_clamp`; CR 104.4b, 733.4).
    pub fn tally_clamp(&self) -> gx_prog::spell::tally::Clamp {
        let mut all = self.tally;
        self.abilities.iter().for_each(|a| all.merge(&a.tally));
        self.triggers.iter().for_each(|t| all.merge(&t.tally));
        all
    }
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
    let rest = library::from_library(ev, rest);
    let filter = filter::compile_with(&rest, Site::TriggerSubject, st, filter::fills::TRIGGER)?;
    let (modes, mode_targets) = parts::trigger_modes(body, targets.len())?;
    let mode_history = routine::m1p::fight::mode_history(body)?;
    let c = routine::compile_trigger(body, st, routine::became_in(ev))?;
    if usize::from(c.targets) > targets.len() {
        return Err("compile:target register".into());
    }
    manatrig::row_shape(&c, targets.len(), for_mana)?;
    routine::counters_lki(ev, batch || nth.is_some(), &c)?;
    routine::source_counters(ev, &c)?;
    // A damage row reads a group of one object; a batch of damage or damage
    // grouped by its sources has none built.
    let damage_groups = match ev {
        T::Damage(x) => !batch && crate::dmgtrig::groups(x),
        _ => true,
    };
    // CR 303.4, 603.2: a step row about the enchanted object's controller names
    // that object, "that creature" (`gx-core::trigger::subject::step_host`).
    let host_step = seat == seat::HOST_CONTROLLER && !batch;
    if c.reads_group && !((routine::carries_group(&on) && damage_groups) || host_step) {
        return Err("engine:event group without a batch of objects".into());
    }
    // Every event kind a trigger row listens for names a player (its seat, or
    // the controller of the object it is about, CR 603.2, 603.10a); a batch
    // row does not: one row fires once for the whole batch (CR 603.2c).
    if c.reads_event_subject && batch {
        return Err("engine:event subject on a batch trigger".into());
    }
    this |= (u8::from(batch) * this::BATCH) | (u8::from(c.reads_group) * this::GROUP);
    if let T::ZoneChange {
        from: Some(gx_ir::filter::Zone::Graveyard),
        to: gx_ir::filter::Zone::Battlefield,
        ..
    } = ev
    {
        this |= this::FROM_GRAVEYARD;
    }
    if let T::Damage(x) = ev {
        this |= crate::dmgtrig::this_bits(x);
    }
    if let T::CountersPut { counter, .. } = ev {
        this |= counters::this_bits(*counter, nth);
    }
    let got = atkwith::cond(ev, nth::cond(on, nth, once, counters, body, st)?, this, st)?;
    let got = statetrig::cond(ev, blocked::cond(ev, got)?, st)?;
    let (cond, once) = targeting::cond(ev, got, st)?;
    let this = manatrig::finish(this | once, cond, for_mana)?;
    let mut tally = Box::new(c.tally);
    tally.row(&cond);
    Ok(TriggerRow {
        tally,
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
        members: routine::trigger_members(body, on, cond, st)?,
        batch,
        modes,
        mode_targets,
        up_to: upto::mask(&body.targets),
        mode_history,
        zone: 0,
    })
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
        // CR 603.9, 603.10f: the loser's seat is the row's seat relation.
        T::PlayerLoses(p) => (On::PlayerLoses, seat_of(p)?, &ANY),
        // CR 603.10b: the phasing permanent is the event's subject.
        T::PhasesOut(f) => (On::PhasesOut, seat::ANY, f),
        // CR 701.21a, 603.10a: the sacrificer is the object's controller, as it
        // last existed.
        T::Sacrifices { players, objects } => (On::Sacrifice, seat_of(players)?, objects),
        // CR 603.2, 115.1: the targeted permanent is the event's subject and
        // `by` is the targeting spell or ability's controller, the row's seat.
        T::BecomesTarget { objects, by } => (On::BecomesTarget, seat_of(by)?, objects),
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
        // CR 603.8: no event; `statetrig::cond` makes the row's condition.
        T::State(_) => (On::State, seat::ANY, &ANY),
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
    // CR 113.6b: a graveyard trigger compiles as its plain trigger,
    // and its rows are then marked with the zone they work from.
    if let Some((plain, yard)) = crate::cycling::yard_triggers(c) {
        let mut at = Vec::new();
        let mut row = compile_rows(&plain, st, &mut |idx, s0, t0, a0, r: &Row| {
            if yard.get(idx).copied().unwrap_or(false) {
                at.extend(t0..r.triggers.len());
            }
            on_ability(idx, s0, t0, a0, r);
        })?;
        for i in at {
            if let Some(t) = row.triggers.get_mut(i) {
                t.zone = crate::cycling::GRAVEYARD;
            }
        }
        return Ok(row);
    }
    compile_rows(c, st, on_ability)
}

/// [`compile_with`] of a card with no graveyard-scoped trigger.
fn compile_rows(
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
    // Wrong compiles for the rule-wide colour mutants (CR 105.2, 105.2c, 202.2).
    if crate::toggle::on("face-colours-dropped") {
        colours = 0;
    } else if colours == 0 && crate::toggle::on("colourless-is-white") {
        colours = 1;
    }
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
    // CR 607.2a: the exiles of a face that reads a link write it.
    let _link = routine::linked::face(c);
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
    routine::m1p::costred::one_target(&row)?;
    granted::finish(&mut row, granted)?;
    Ok(row)
}
