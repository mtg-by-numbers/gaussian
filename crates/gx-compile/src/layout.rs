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
//! Design: [11-copy-faces.md](../../../docs/hld/11-copy-faces.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

use gx_ir::ability::Ability;
use gx_ir::card::Card;
use gx_ir::cost::CostPart;
use gx_ir::effect::Body;
use gx_prog::enter::counted;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{self, GENERIC, On, Pips, SNOW, Timing, seat, this};

use crate::filter::{self, Refusal, Subtypes};
use crate::routine;

mod abilities;
mod again;
mod chapter;
pub(crate) mod colours;
mod faces;
pub mod fused;
pub mod granted;
pub mod riders;
use abilities::abilities;
pub(crate) use abilities::ability_row;
use colours::ability_colours;
pub use faces::{compile_card, compile_lowered};
mod identity;
use identity::cost_colours;
pub use identity::{deck_facts, deck_facts_named, identity, identity_of, kinds_of};
mod alt_targets;
mod atkwith;
mod blocked;
pub(crate) mod copy;
mod keyword;
mod kicked;
mod library;
mod manatrig;
mod nth;
mod pending;
mod reads;
mod tested;
pub mod upto;
pub use keyword::{
    HEXPROOF_ARG, HEXPROOF_TYPE_ARG, LANDWALK_ARG, PROTECTION_ARG, TOXIC_ARG, ability_bit,
    granted_bits, keyword_bit,
};
pub(crate) mod paid;
pub(crate) mod quality;
pub(crate) mod split;
mod statetrig;
mod targeting;
pub(crate) use targeting::ability_sort;
mod trigger;
pub(crate) use again::row as again_row;
pub use split::{is_none as is_could_none, mana_split, several};
pub(crate) use trigger::heard;
pub use trigger::{trigger_row, trigger_row_at};
pub(crate) mod parts;
use parts::spell_routine;
pub mod counters;
/// Card type bits, 02-signature order.
pub mod types;

/// Activated abilities a face may have.
pub const MAX_ABILITIES: usize = gx_prog::spell::MAX_ABILITIES as usize;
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
    /// How many modes it chooses one of as it is activated (CR 602.2b,
    /// 700.2a); 0 when it is not modal.
    pub modes: u8,
    /// A modal ability's first target index of each mode, then the total (CR 700.2c); empty if not modal.
    pub mode_targets: Vec<u8>,
    /// How long it remembers the modes chosen for its source
    /// (`gx_prog::spell::mode_history`; CR 700.2a, 602.2b).
    pub mode_history: u8,
    /// Its target-count mask: words an announced X bounds (CR 601.2c, 107.3a; [`upto::counts`]).
    pub counts: u16,
    /// Who chooses its targets, where that is not its controller ([`upto::picks`]).
    pub picks: Option<gx_prog::side::PickRules>,
    /// Its run word (`Program::run_word`, CR 601.2c, 107.3): 0 for none, else 1 + the entry of its targets run where the picks start.
    pub run_word: u8,
    /// Its target-total caps (CR 601.2c; [`upto::totals`], `Program::target_totals`).
    pub totals: Vec<spell::TargetTotal>,
    /// Its target count read from the game (`Program::trigger_count`).
    pub count_read: Option<gx_prog::spell::CountRead>,
    /// The amount divided among its targets at 601.2d (CR 601.2d, 602.2b); 0 for none.
    pub divide: u16,
    /// Any player may activate it (CR 602.2; `Limits::any_player`).
    pub any_player: bool,
    /// Its cost prints a mana part that is `{0}` (CR 118.5, 602.1a; `Program::prints_zero_mana`).
    pub zero_mana: bool,
    /// The sort of ability it is (`gx_prog::spell::ability_sort`; `Program::ability_sort`), 0 for none.
    pub sort: u8,
    /// It is one printed ability with the ability before it: a choice of mana
    /// types split into one ability per type (CR 106.1, 605.3c; `Program::mana_with_prev`).
    pub mana_with_prev: bool,
    /// The tallies its routine compares with a constant (`Compiled::tally`).
    pub tally: Box<gx_prog::spell::tally::Clamp>,
    /// The shields this ability's resolution creates (CR 615.1, 615.3;
    /// [`crate::replace::created`]), served by its routine id
    /// (`Program::repl_routine`).
    pub created: Vec<crate::replace::ReplDef>,
    /// The filter rows `created` names (side table `SHIELD_ROW`).
    pub created_filters: Vec<gx_prog::filter::Filter>,
    /// The body rows `created` names; no token step is among them.
    pub created_bodies: Vec<gx_prog::repl::body::Body>,
    /// The permissions to play cards its routine gives (side table `PERMIT`).
    pub permits: Vec<gx_prog::side::Permit>,
    /// Copy-exception templates this ability's `CREATE_TOKEN_COPY_EXCEPT` ops
    /// reference (CR 707.9b), 1-based by template id.
    pub copy_excepts: Vec<gx_prog::copy::CopyExcept>,
    /// The name each template gives its copy (CR 707.9b), `""` for none, by
    /// template index; the program's link turns it into a name id.
    pub copy_names: Vec<String>,
    /// The watched filters its routine's tally reads name (`Expr::Watched`,
    /// #4400), by index: a local id is `tally::watch_local(index)`. The
    /// program's link rewrites the ids and empties the list.
    pub watches: Vec<gx_prog::spell::tally::Watch>,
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
    /// How many of its modes a modal trigger chooses (CR 603.3c, 700.2d; `Program::mode_pick`).
    pub mode_pick: spell::ModePick,
    /// The counts it takes by a condition instead (`Program::mode_when`).
    pub mode_when: Option<spell::ModeWhen>,
    /// Its up-to target mask (CR 601.2c, 603.3d; [`upto`]).
    pub up_to: u16,
    /// How long its chosen modes are not offered again
    /// (`gx_prog::spell::mode_history`; CR 700.2b, 603.3c).
    pub mode_history: u8,
    /// The zone it works from: 0, the battlefield, for every trigger but a
    /// scoped one, [`crate::cycling::GRAVEYARD`] or [`crate::cycling::COMMAND_OR_BATTLEFIELD`] (CR 113.6b).
    pub zone: u8,
    /// The tallies its routine and its intervening "if" compare with a
    /// constant (`Compiled::tally`, `Clamp::row`).
    pub tally: Box<gx_prog::spell::tally::Clamp>,
    /// The shields this trigger's resolution creates (CR 615.1, 615.3;
    /// [`crate::replace::created`]), served by its routine id
    /// (`Program::repl_routine`).
    pub created: Vec<crate::replace::ReplDef>,
    /// The filter rows `created` names (side table `SHIELD_ROW`).
    pub created_filters: Vec<gx_prog::filter::Filter>,
    /// The body rows `created` names; no token step is among them.
    pub created_bodies: Vec<gx_prog::repl::body::Body>,
    /// The filter over the other object of its event (side table `TRIGGER_OTHER`; CR 603.2).
    pub other: Option<gx_prog::filter::Filter>,
    /// The permissions to play cards its routine gives (side table `PERMIT`).
    pub permits: Vec<gx_prog::side::Permit>,
    /// Copy-exception templates this trigger's `CREATE_TOKEN_COPY_EXCEPT` ops
    /// reference (CR 707.9b), 1-based by template id.
    pub copy_excepts: Vec<gx_prog::copy::CopyExcept>,
    /// The name each template gives its copy (CR 707.9b), `""` for none, by
    /// template index; the program's link turns it into a name id.
    pub copy_names: Vec<String>,
    /// The watched filters its routine's tally reads name (`Expr::Watched`,
    /// #4400), by index: a local id is `tally::watch_local(index)`. The
    /// program's link rewrites the ids and empties the list.
    pub watches: Vec<gx_prog::spell::tally::Watch>,
    /// Its "this ability triggers only once each turn" limit (CR 603.2h) is
    /// the previous row's: the two are events of one printed ability
    /// (`Program::once_with_prev`).
    pub once_with_prev: bool,
    /// It "triggers only once" for as long as its source is that object (CR 603.2h, `Program::once_ever`).
    pub once_ever: bool,
    /// Its target count read from the game (`Program::trigger_count`).
    pub count_read: Option<gx_prog::spell::CountRead>,
    /// The amount divided among its targets at 601.2d (CR 603.3d, 601.2d); 0 for none.
    pub divide: u16,
    /// Its target-total caps (CR 601.2c; [`upto::totals`], `Program::target_totals`).
    pub totals: Vec<spell::TargetTotal>,
    /// The rules over its targets together, `None` for none (side table `PICK_RULES`).
    pub picks: Option<gx_prog::side::PickRules>,
    /// The ability can't be countered (CR 603.1a, 101.2; `Program::trigger_cant_be_countered`).
    pub cant_be_countered: bool,
    /// Its run word (`Program::run_word`, CR 601.2c, 603.3d): 0 for none, else 1 + the entry of its targets run where the picks start.
    pub run_word: u8,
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
            mode_pick: spell::ModePick::ONE,
            mode_when: None,
            modes: 0,
            mode_targets: Vec::new(),
            up_to: 0,
            mode_history: 0,
            zone: 0,
            tally: Box::default(),
            created: Vec::new(),
            created_filters: Vec::new(),
            created_bodies: Vec::new(),
            other: None,
            permits: Vec::new(),
            copy_excepts: Vec::new(),
            copy_names: Vec::new(),
            watches: Vec::new(),
            once_with_prev: false,
            once_ever: false,
            count_read: None,
            divide: 0,
            totals: Vec::new(),
            picks: None,
            cant_be_countered: false,
            run_word: 0,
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
    /// What a [`gx_ir::keyword::Keyword::WardCost`] asks for beside mana, printed
    /// order (CR 702.21a; `Program::ward_parts`); its mana is `Mech::ward`.
    pub ward_legs: Vec<spell::Leg>,
    /// The plot cost's hybrid and Phyrexian symbols as `FLEX_PIP` legs
    /// (CR 107.4e, 602.2b; `Program::plot_flex`).
    pub plot_legs: Vec<spell::Leg>,
    /// The suspend cost's hybrid and Phyrexian symbols as `FLEX_PIP` legs
    /// (CR 107.4e, 602.2b; `Program::suspend_flex`).
    pub suspend_legs: Vec<spell::Leg>,
    /// How many `{X}` its cost has (CR 107.3); 0 for none.
    pub x: u8,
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
    /// Whether the face has any ability (CR 113.1a), one no other field shows too; an instant or a
    /// sorcery always has (113.3a), though a lane may lower its body apart.
    pub has_ability: bool,
    /// How many of `triggers` the face prints: those from this index on were
    /// granted by its statics (CR 113.10) and are served by routine only.
    pub own_triggers: u8,
    /// A dungeon face's room graph: per room, the mask of the rooms its arrows lead
    /// to (CR 309.2a); its trigger `i` is room `i`'s ability. Empty for any other face.
    pub dungeon: Vec<u16>,
    /// A dungeon face only a venture that names it may begin (CR 701.49d;
    /// `Ability::VentureOnlyByName`): `Program::dungeons` takes it as `named`.
    pub dungeon_named: bool,
    /// How many of `abilities`, at its end, its statics and effects grant
    /// (CR 113.10, 113.10a): served by routine only, never as the face's own.
    pub granted_abilities: u8,
    /// Static abilities, in order (CR 604; [`crate::statics`]).
    pub statics: crate::statics::Rows,
    /// How many of `statics`, at its end, its statics and effects grant
    /// (CR 113.10, 613.1f): served via `Program::granted_static`, never as the face's own.
    pub granted_statics: u8,
    /// Token faces its routines create (CR 111.3; [`crate::tokens`]).
    pub tokens: crate::tokens::Rows,
    /// Continuous effects its routines make (CR 611.2; [`crate::effects`]).
    pub effects: crate::effects::Rows,
    /// Face bytes of its parameterised keywords (`crate::mech`).
    pub mech: crate::mech::Mech,
    /// The mana riders its routines add (CR 106.6, 603.7a; [`riders`]).
    pub riders: Vec<riders::Rider>,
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
    /// Its abilities that make another ability trigger an additional time
    /// (CR 603.2d; `Program::trigger_again`), in printed order.
    pub again: Vec<gx_prog::again::Again>,
    /// Its replacement and prevention definitions (CR 614.1, 615.1; [`crate::replace`]).
    pub repl: Vec<crate::replace::ReplDef>,
    /// Compiled filter rows named by `PROGRAM` codes (`Program::repl_filter`).
    pub repl_filters: Vec<gx_prog::filter::Filter>,
    /// Condition and inner affected filter rows (`Program::repl_cond`).
    pub repl_conds: Vec<(spell::Cond, u16)>,
    /// What its replacements do in place of damage (`Program::repl_body`); a token step names a
    /// rider index until the program is built.
    pub repl_bodies: Vec<gx_prog::repl::body::Body>,
    /// Spell-resolution shields (`crate::replace::created`; `Program::repl_routine`).
    pub created: Vec<crate::replace::ReplDef>,
    /// The filter rows `created` names (side table `SHIELD_ROW`).
    pub created_filters: Vec<gx_prog::filter::Filter>,
    /// The body rows `created` names; no token step is among them.
    pub created_bodies: Vec<gx_prog::repl::body::Body>,
    /// The permissions to play cards its routine gives (side table `PERMIT`).
    pub permits: Vec<gx_prog::side::Permit>,
    /// Colour identity as a commander, WUBRG bits (CR 903.4; `crate::cmdr`).
    pub identity: u8,
    /// Its ways to cast (CR 601.2b; [`crate::casting`]).
    pub casting: crate::casting::Rows,
    /// Its synthetic cost entries (CR 118.1; [`crate::pay`]).
    pub cost_rows: crate::pay::Rows,
    /// How many modes its spell chooses one of (CR 700.2a); 0 when it is not modal.
    pub modes: u8,
    /// Modal spell's first target index per mode, then total (CR 700.2c, 601.2c).
    pub mode_targets: Vec<u8>,
    /// Its spell's up-to target mask (CR 601.2c; [`upto`]).
    pub up_to: u16,
    /// Its spell's target-count mask: words an announced X bounds (CR 601.2c, 107.3a; [`upto::counts`]).
    pub counts: u16,
    /// Who chooses its spell's targets, where that is not its controller ([`upto::picks`]).
    pub picks: Option<gx_prog::side::PickRules>,
    /// Its spell's run word (`Program::run_word`, CR 601.2c, 107.3): 0 for none, else 1 + the entry of its targets run where the picks start.
    pub run_word: u8,
    /// Its spell's target-total caps (CR 601.2c; [`upto::totals`], `Program::target_totals`).
    pub totals: Vec<spell::TargetTotal>,
    /// Its spell's target count read from the game (`Program::trigger_count`).
    pub count_read: Option<gx_prog::spell::CountRead>,
    /// How many modes its spell chooses and its per-extra-mode surcharge
    /// (CR 700.2, 700.2d, 702.120a; `Program::mode_pick`).
    pub mode_pick: spell::ModePick,
    /// The counts its spell takes by a condition asked as the modes are chosen
    /// (CR 601.2b, 700.2; `Program::mode_when`).
    pub mode_when: Option<spell::ModeWhen>,
    /// Who chooses its spell's modes (CR 700.2e; `Program::mode_chooser`,
    /// `gx_prog::spell::mode_chooser`).
    pub mode_chooser: u8,
    /// Its spell's mode weights, own costs and repeat marks (CR 107.18,
    /// 700.2d, 700.2h; `Program::mode_weights`, `mode_costs`, `mode_same`).
    pub mode_extra: (Vec<u8>, Vec<spell::Pips>, u32),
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
    /// The condition while which the spell can't be countered (CR 101.2, 611.3a), `Cond::NONE` for always
    /// (`Program::cant_be_countered`).
    pub cant_be_countered: Option<spell::Cond>,
    /// Whether the spell can't be copied (CR 101.2, 707.10; `Program::cant_be_copied`).
    pub cant_be_copied: bool,
    /// Chapter number of each trigger, 0 for a trigger that is not a chapter
    /// ability (CR 715.2b); empty for a face with none.
    pub chapters: Vec<u8>,
    /// The final chapter number (CR 715.2d); 0 for a face with no chapter.
    pub final_chapter: u8,
    /// Whether this face has read ahead (CR 702.155a, 715.3b): it enters with
    /// the lore count its controller chose, not one.
    pub read_ahead: bool,
    /// The keywords the face names that no signature bit holds (`gx_prog::side::WORDS`).
    pub keyword_words: u16,
    /// The lit numbers of an Attraction's column, number `n` at bit `n - 1` (CR 718.1;
    /// `Program::lights`); 0 for any other card.
    pub lights: u8,
    /// The stickers of a sticker sheet (CR 123.2; `Program::sticker_sheet`); `None` for a card.
    pub stickers: Option<gx_ir::card::Stickers>,
    /// A split card's face 0 only: `fused::FUSE` (1) when it has fuse and
    /// `fused::AFTERMATH` (2) when its right half has aftermath (CR 702.102a,
    /// 702.127a); `gx_view::ce::part::split::{FUSE, AFTERMATH}`.
    pub split: u8,
    /// Its madness cost (CR 702.35a; [`crate::cycling::madness`], `Program::madness_cost`); `None` without.
    pub madness: Option<Pips>,
    /// Its madness cost's `{X}` count (CR 702.35a, 107.3a; `Program::madness_x`); 0 without.
    pub madness_x: u8,
    /// It has miracle (CR 702.94a; `Program::miracle`), whose cost is in the two cells above.
    pub miracle: bool,
    /// Its bestow cost (CR 702.103a; [`crate::bestow`]).
    pub bestow: Option<crate::bestow::Bestow>,
    /// Its mutate cost (CR 702.140a).
    pub mutate: Option<crate::bestow::Bestow>,
    /// The tallies its spell routine compares with a constant (`Compiled::tally`).
    pub tally: gx_prog::spell::tally::Clamp,
    /// Copy-exception templates its spell routine's `CREATE_TOKEN_COPY_EXCEPT`
    /// ops reference (CR 707.9b), 1-based by template id.
    pub copy_excepts: Vec<gx_prog::copy::CopyExcept>,
    /// The name each template gives its copy (CR 707.9b), `""` for none, by
    /// template index; the program's link turns it into a name id.
    pub copy_names: Vec<String>,
    /// The watched filters its routine's tally reads name (`Expr::Watched`,
    /// #4400), by index: a local id is `tally::watch_local(index)`. The
    /// program's link rewrites the ids and empties the list.
    pub watches: Vec<gx_prog::spell::tally::Watch>,
}

impl Row {
    /// Whether some replacement of this face says that an object can't move out of the zone it is in, or that counters
    /// can't be put or removed
    /// (`Program::has_cant_move`, CR 614.17): a printed one, or one its spell, an activated or a triggered ability
    /// creates as it resolves.
    pub fn cant_move(&self) -> bool {
        self.some_replacement(crate::replace::ReplDef::cant_move)
    }

    /// Whether some replacement of this face says that an object can't enter the battlefield
    /// (`Program::has_cant_enter`, CR 614.17d), counted like [`Self::cant_move`].
    pub fn cant_enter(&self) -> bool {
        self.some_replacement(crate::replace::ReplDef::cant_enter)
    }

    /// Whether a spell may have rebound by this face (`Program::has_rebound`, CR 702.88a): its own, or one an
    /// effect of the face gives. Wrong compile (scenario mutant): only its own.
    pub fn has_rebound(&self) -> bool {
        self.mech.rebound
            || !crate::toggle::on("given-rebound-has-no-upkeep")
                && self.some_replacement(crate::replace::ReplDef::gives_rebound)
    }

    /// Whether some replacement of this face is of all the cards of one instruction to draw
    /// (`Program::has_whole_draws`, CR 121.2a), counted like [`Self::cant_move`].
    pub fn whole_draws(&self) -> bool {
        self.some_replacement(|d| d.qualifier == gx_prog::repl::qual::DRAWS)
    }

    fn some_replacement(&self, is: fn(&crate::replace::ReplDef) -> bool) -> bool {
        let abilities = self.abilities.iter().map(|a| &a.created);
        [&self.repl, &self.created]
            .into_iter()
            .chain(abilities)
            .chain(self.triggers.iter().map(|t| &t.created))
            .chain(self.statics.iter().map(|s| &s.repl))
            .flatten()
            .any(is)
    }

    /// What the loop fingerprint keeps of each this-turn tally for this card:
    /// the caps of its spell, abilities and triggers together
    /// (`Program::tally_clamp`; CR 104.4b, 733.4).
    pub fn tally_clamp(&self) -> gx_prog::spell::tally::Clamp {
        let mut all = self.tally;
        self.abilities.iter().for_each(|a| all.merge(&a.tally));
        self.triggers.iter().for_each(|t| all.merge(&t.tally));
        for c in self.casting.records.iter().filter(|c| c.tally()) {
            all.unbounded(c.subtype);
        }
        // CR 601.2c, 603.3d: so does a number that a target is compared with.
        let targets = (self.abilities.iter().flat_map(|a| &a.targets))
            .chain(self.triggers.iter().flat_map(|t| &t.targets))
            .chain(&self.targets);
        for id in targets.flat_map(|t| t.filter.tallies()) {
            all.unbounded(id);
        }
        // CR 700.10: a target that must have been activated this turn needs the
        // permanent marked as an ability goes on the stack.
        let marks = |ts: &[spell::Target]| {
            ts.iter().any(|t| {
                let f = &t.filter;
                f.atoms
                    .iter()
                    .take(f.atoms_n.into())
                    .any(|a| a.kind == gx_prog::filter::atom::ACTIVATED_THIS_TURN)
            })
        };
        if !crate::toggle::on("activated-mark-forgotten")
            && (marks(&self.targets)
                || self.abilities.iter().any(|a| marks(&a.targets))
                || self.triggers.iter().any(|t| marks(&t.targets)))
        {
            all.compares(gx_prog::spell::tally::ACTIVATIONS, 0);
        }
        // CR 611.3a, 500.4: "as long as ... this turn" statics compare a tally.
        for s in &self.statics {
            let leaves = s.cond_tree.iter().flat_map(|t| &t.leaves);
            let conds = leaves.map(|l| (l.code, l.arg)).chain([(s.cond, s.arg)]);
            for (_, arg) in conds.filter(|c| c.0 == crate::statics::cond::TURN_HISTORY) {
                all.compares(arg.0, i32::from(arg.1));
            }
        }
        self.repl_conds.iter().for_each(|(c, _)| all.row(c));
        if (self.repl.iter()).any(|d| d.qualifier == gx_prog::repl::qual::CREATED_FIRST) {
            all.compares(gx_prog::spell::tally::TOKENS_CREATED, 0);
        }
        // CR 601.2f: a cost modifier of the nth spell of a turn compares a tally.
        for m in self.cost_mods.mods.iter().filter(|m| m.nth != 0) {
            all.compares(m.tally, i32::from(m.nth));
        }
        self.mode_conds().for_each(|c| all.row(c));
        all
    }

    /// Whether any routine or trigger condition of this face reads the zone its
    /// spell was cast from (`Program::reads_cast_from`, CR 601.2a, 603.4).
    pub fn reads_cast_from(&self) -> bool {
        let has_get = |ops: &[Op]| {
            ops.iter().any(|op| {
                op.opcode == gx_prog::op::Opcode::Get as u8
                    && (op.c as u8) == gx_prog::filter::prop::CAST_FROM
            })
        };
        let cond_cf = |c: &spell::Cond| c.kind == spell::cond::CAST_FROM;
        has_get(&self.ops)
            || self.triggers.iter().any(|t| t.filter.reads_cast_from())
            || self.abilities.iter().any(|a| has_get(&a.ops))
            || self
                .triggers
                .iter()
                .any(|t| has_get(&t.ops) || cond_cf(&t.cond) || t.members.iter().any(cond_cf))
            || self.enter.pair1_if.as_ref().is_some_and(cond_cf)
            || self
                .enter
                .tapped_if
                .as_ref()
                .is_some_and(|pair| pair.iter().any(cond_cf))
    }

    /// Whether any routine of this face copies a stack object
    /// (`Program::has_spell_copy`, CR 707.10).
    pub fn copies_spell(&self) -> bool {
        let has = gx_prog::op::copies_spell;
        has(&self.ops)
            || self.abilities.iter().any(|a| has(&a.ops))
            || self.triggers.iter().any(|t| has(&t.ops))
    }

    /// Whether any routine of this face counts stickers (`Program::counts_stickers`, CR 123.4).
    pub fn counts_stickers(&self) -> bool {
        let has = gx_prog::op::counts_stickers;
        has(&self.ops)
            || self.abilities.iter().any(|a| has(&a.ops))
            || self.triggers.iter().any(|t| has(&t.ops))
    }

    /// Whether any routine of this face gives a card in exile suspend (`Program::has_suspend`,
    /// CR 702.62a): `MAY_PLAY` with that flag.
    pub fn gives_suspend(&self) -> bool {
        let has = |ops: &[Op]| {
            ops.iter().any(|op| {
                op.opcode == gx_prog::op::Opcode::MayPlay as u8
                    && op.b & gx_prog::casting::exiled_gains::SUSPEND != 0
            })
        };
        has(&self.ops)
            || self.abilities.iter().any(|a| has(&a.ops))
            || self.triggers.iter().any(|t| has(&t.ops))
    }

    /// Whether a static ability of this face gives miracle to other cards (`Program::gives_miracle`, CR
    /// 702.94a, 113.10).
    pub fn gives_miracle(&self) -> bool {
        let miracle = gx_prog::casting::Casting::miracle;
        self.statics
            .iter()
            .any(|s| s.casting.as_ref().is_some_and(miracle))
    }

    /// Whether any filter of this face reads per-turn (source, recipient)
    /// damage pairs (`Program::has_damage_pairs`, CR 120.3).
    pub fn reads_damage_pairs(&self) -> bool {
        self.any_filter(|f| f.reads_damage_pair() || f.reads_damage_seats_any())
    }

    /// Whether any routine of this face reads the excess damage dealt, or a trigger of it is on
    /// being dealt some (`gx_prog::rare::EXCESS`, CR 120.10).
    pub fn reads_excess(&self) -> bool {
        let has = |ops: &[Op]| gets(ops, gx_prog::filter::prop::EXCESS);
        has(&self.ops)
            || self.abilities.iter().any(|a| has(&a.ops))
            || self.triggers.iter().any(|t| {
                let on = t.on == spell::On::Damage && t.this & spell::this::EXCESS != 0;
                on || has(&t.ops)
            })
    }

    /// Whether any routine, trigger condition or entry modifier of this face
    /// reads mana spent to cast a spell (`Program::has_mana_spent`, CR 601.2h).
    pub fn reads_mana_spent(&self) -> bool {
        let has_get = |ops: &[Op]| gets(ops, gx_prog::filter::prop::MANA_SPENT);
        let cond_ms =
            |c: &spell::Cond| c.kind == spell::cond::MANA_SPENT || c.filter.asks_mana_spent();
        // CR 601.2h: a target filter whose operand is the mana spent.
        let ts = |v: &[spell::Target]| v.iter().any(|t| t.filter.reads_mana_spent());
        has_get(&self.ops)
            || ts(&self.targets)
            || self
                .abilities
                .iter()
                .any(|a| has_get(&a.ops) || ts(&a.targets))
            || self.triggers.iter().any(|t| {
                has_get(&t.ops)
                    || cond_ms(&t.cond)
                    || t.members.iter().any(cond_ms)
                    || ts(&t.targets)
            })
            // CR 614.12: a grant counts the mana spent on what enters.
            || (self.enter.counted.iter())
                .chain(self.enter.grants.iter().filter_map(|g| g.counted()))
                .any(|c| counted::parts(c.cmp).0 == counted::MANA_SPENT)
            // CR 601.2h, 707.5: a permanent may enter as a copy of what costs no more.
            || (self.enter.copy.as_ref()).is_some_and(|c| c.filter.reads_mana_spent())
            || self.enter.pair1_if.as_ref().is_some_and(cond_ms)
            || self
                .enter
                .tapped_if
                .as_ref()
                .is_some_and(|pair| pair.iter().any(cond_ms))
    }
}

/// "Mana spent to activate this ability" (CR 602.2b): what is kept is the mana spent to cast an object, so an
/// activated ability that asks it of its source refuses, and so does a trigger that hears an ability activated.
fn mana_to_activate(row: &Row) -> Result<(), Refusal> {
    use gx_prog::op::{Arg, Ctx, Instr, Opcode};
    let own = |op: &Op| {
        op.opcode == Opcode::Get as u8
            && op.c as u8 == gx_prog::filter::prop::MANA_SPENT
            && Instr::decode(*op).is_ok_and(|i| i.args.get(1) == Some(&Arg::Ctx(Ctx::Source)))
    };
    let heard = |t: &TriggerRow| {
        let asks = |c: &spell::Cond| c.kind == spell::cond::MANA_SPENT;
        matches!(t.on, spell::On::Activated(_))
            && (gets(&t.ops, gx_prog::filter::prop::MANA_SPENT)
                || asks(&t.cond)
                || t.members.iter().any(asks))
    };
    if row.abilities.iter().any(|a| a.ops.iter().any(own)) || row.triggers.iter().any(heard) {
        return Err("engine:mana spent to activate".into());
    }
    Ok(())
}

/// Whether `ops` read property `p` (`GET`).
fn gets(ops: &[Op], p: u8) -> bool {
    let get = gx_prog::op::Opcode::Get as u8;
    ops.iter().any(|op| op.opcode == get && op.c as u8 == p)
}

pub(crate) fn pips(m: &gx_ir::cost::ManaCost) -> Pips {
    let mut p: Pips = [0; 8];
    for (d, s) in p.iter_mut().zip(m.pips) {
        *d = s;
    }
    if let Some(s) = p.get_mut(SNOW) {
        *s = m.snow;
    }
    if let Some(g) = p.get_mut(GENERIC) {
        *g = m.generic;
    }
    p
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

/// The activated-ability rows each of `c.abilities` compiles to: entry
/// `idx` is the range of `row.abilities` that `c.abilities[idx]` added
/// (empty for an ability that adds none: a static, a trigger, a keyword
/// with no activation). A harness that names an ability by its printed
/// position reads it here (CR 113.1, 602.1).
pub fn ability_rows(c: &Card, st: &Subtypes) -> Result<Vec<core::ops::Range<usize>>, Refusal> {
    let mut out = Vec::with_capacity(c.abilities.len());
    compile_with(c, st, &mut |idx, _, _, a0, r: &Row| {
        out.resize(idx, a0..a0);
        out.push(a0..r.abilities.len());
    })?;
    out.resize(c.abilities.len(), out.last().map_or(0..0, |r| r.end..r.end));
    Ok(out)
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
    // CR 113.6b: a graveyard or command-zone trigger compiles as its plain trigger,
    // and its rows are then marked with the zone they work from.
    if let Some((plain, yard)) = crate::cycling::yard_triggers(c) {
        crate::cycling::plotted_ok(c)?;
        let mut at = Vec::new();
        let mut row = compile_rows(&plain, st, &mut |idx, s0, t0, a0, r: &Row| {
            let z = yard.get(idx).copied().unwrap_or(0);
            if z != 0 {
                at.extend((t0..r.triggers.len()).map(|i| (i, z)));
            }
            on_ability(idx, s0, t0, a0, r);
        })?;
        for (i, z) in at {
            if let Some(t) = row.triggers.get_mut(i) {
                t.zone = z;
            }
        }
        return Ok(row);
    }
    compile_rows(c, st, on_ability)
}

/// The ids of the subtypes of a face (CR 205.3), including creature types added
/// by the card's own characteristic-defining ability (CR 604.3, 205.3m).
fn face_subtypes(c: &Card, st: &Subtypes) -> Result<gx_prog::filter::Subtypes, Refusal> {
    let mut subtypes = [0; gx_prog::filter::SUBTYPE_CELLS];
    if c.subtypes.len() > subtypes.len() {
        return Err("engine:subtype count".into());
    }
    // Scoped wrong compile (CR 205.3): a face has its first four only.
    let read = if crate::toggle::on("subtypes-past-four-lost") {
        4
    } else {
        subtypes.len()
    };
    let mut n = 0;
    for s in c.subtypes.iter().take(read) {
        subtypes[n] = st.id(s)?;
        n += 1;
    }
    if !crate::toggle::on("card-own-creature-types-dropped") {
        for a in &c.abilities {
            let Ability::Static(s) = a else { continue };
            let Some(crate::cda::OwnCreatureTypes::Added(names)) =
                crate::cda::own_creature_types(s)
            else {
                continue;
            };
            for name in names {
                let id = st.id(name)?;
                if subtypes[..n].contains(&id) {
                    continue;
                }
                if n >= read {
                    return Err("engine:subtype count".into());
                }
                subtypes[n] = id;
                n += 1;
            }
        }
    }
    Ok(subtypes)
}

/// [`compile_with`] of a card with no graveyard-scoped trigger.
fn compile_rows(
    c: &Card,
    st: &Subtypes,
    on_ability: &mut impl FnMut(usize, usize, usize, usize, &Row),
) -> Result<Row, Refusal> {
    let subtypes = face_subtypes(c, st)?;
    if identity::prints_type_mana(c) {
        return Err("engine:own mana ability like its land type's (#7867)".into());
    }
    let t = c
        .types
        .iter()
        .fold(0u16, |m, &ty| m | 1 << filter::type_bit(ty));
    let supertypes = c
        .supertypes
        .iter()
        .fold(0u8, |m, &s| m | 1 << (s as u32).min(7));
    let flex = c
        .cost
        .as_ref()
        .map_or_else(Vec::new, crate::mech::flex_pips);
    let mut granted = Vec::new();
    drop(st.rider_take());
    let mut row = Row {
        types: t,
        supertypes,
        has_ability: !c.abilities.is_empty() || t & (types::INSTANT | types::SORCERY) != 0,
        colours: colours::of_face(c),
        power: c.pt.map_or(0, |p| p.0),
        toughness: c.pt.map_or(0, |p| p.1),
        mana_value: c.cost.map_or(0, colours::mana_value),
        subtypes,
        cost: c.cost.as_ref().map_or([0; 8], pips),
        no_cost: c.cost.is_none(),
        flex,
        x: c.cost.map_or(0, |m| m.x),
        timing: if t & types::INSTANT != 0 {
            Timing::Instant
        } else {
            Timing::Sorcery
        },
        regs: 1,
        tokens: crate::tokens::rows(c, st)?,
        effects: crate::effects::rows_with(c, st, &mut granted)?,
        keyword_words: filter::family::words(&c.abilities),
        identity: crate::cmdr::identity(c),
        proto: crate::proto::from_card(c)?,
        mech: crate::mech::Mech {
            attach: crate::mech::attach_kind(c),
            // CR 303.4: an Aura only once an effect has made it one.
            enchant: if crate::effects::self_aura(c) {
                types::CREATURE
            } else {
                0
            },
            ..Default::default()
        },
        ..Row::default()
    };
    // CR 607.2a: the exiles of a face that reads a link write it.
    let _link = routine::linked::face(c, st)?;
    let spell_body = abilities(c, st, &mut row, &mut granted, on_ability)?;
    (row.dungeon, row.dungeon_named) = crate::dungeon::face(c)?;
    // Routine ids leave room for four checks; a face holds no more
    // (CR 508.1g, `gx_prog::combat::MAX_PER_FACE`).
    if row.combat.len() > gx_prog::combat::MAX_PER_FACE {
        return Err("engine:combat checks".into());
    }
    crate::pay::row(c, st, &mut row.cost_rows)?;
    chapter::finish(c, &mut row)?;
    row.lights = c.lights;
    row.stickers.clone_from(&c.stickers);
    if let Some(b) = spell_body {
        spell_routine(&mut row, b, st)?;
    } else if t & types::LAND == 0 {
        // A permanent spell has no effect of its own: the `Resolve` frame
        // puts it onto the battlefield (CR 608.3).
        parts::own_routine(&mut row, &Body::default(), st)?;
    }
    routine::m1p::costred::has_targets(&row)?;
    crate::casting::finish(&row)?;
    granted::finish(&mut row, granted)?;
    riders::finish(st, &mut row)?;
    riders::chosen_type(&row)?;
    mana_to_activate(&row)?;
    let worn = row.mech.attach != crate::mech::attach::NONE;
    crate::player_rule::one_named(c, worn, &row.player_rules)?;
    row.mech.cast_from = row.reads_cast_from();
    routine::validate::finish_row(row.links_what_it_reads(routine::linked::is_crafted())?)
}
