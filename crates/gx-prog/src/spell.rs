//! `gx-prog::spell`: what casting and resolving read of a card's spell
//! ability: its mana cost, additional cost, target specification, timing
//! and effect routine (05 "Data"; 02 `AbilityRec` `cost`, `effect`,
//! `targets`, `timing`).
//!
//! This is the compiled program's view for `gx-core::control::cast` and
//! `::resolve`, handed out by `gx_view::derive::Program::spell`. Pip order is
//! the pip vector's (05-pip-vector.toml): W, U, B, R, G, C, S, generic.
//! Hybrid and Phyrexian pips ride a side-list ([`FlexPip`]).

use crate::filter::Filter;
use crate::op::d02_ir_program_filters::Op;

/// Pip counts in pip-vector order: W, U, B, R, G, C, `{S}`, generic.
pub type Pips = [u8; 8];

/// Index of the snow pip in [`Pips`].
pub const SNOW: usize = 6;
/// Index of the generic pip in [`Pips`].
pub const GENERIC: usize = 7;

/// The flag on an entry of `Program::mana_subtypes` (a subtype id, below
/// `0x8000`) whose class pays only a creature spell of that subtype, both
/// conditions (CR 106.6, 205.3: "a Dragon creature spell"; a Kindred Dragon
/// spell is not a creature spell). Without it the class pays any spell of
/// the subtype.
pub const MANA_SUB_CREATURE: u16 = 0x8000;

mod flex;

pub use flex::{FlexKind, FlexPip};

/// A target specification (CR 115.1): what one target may be.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Target {
    /// Zone codes the target may be in, bit per `exec::zone_code`
    /// (battlefield is bit 2); 0 for a player-only target.
    pub zones: u8,
    /// Card types, any of which the object must have (02-signature bit
    /// order); 0 for any object.
    pub types: u16,
    /// Players may be chosen (CR 115.1, "any target").
    pub players: bool,
    /// What an object target must also be (CR 115.1, 109.2, 109.5), tested
    /// after the zone and type tests; [`Filter::ANY`] for none.
    pub filter: Filter,
    /// Chosen only if the gift was promised (CR 702.174m).
    pub gift_only: bool,
    /// Chosen only if the spell was kicked (CR 702.33g, 601.2c).
    pub kicked_only: bool,
}

impl Target {
    /// A spec with no filter beyond its zones and types.
    pub const fn plain(zones: u8, types: u16, players: bool) -> Self {
        Self {
            zones,
            types,
            players,
            filter: Filter::ANY,
            gift_only: false,
            kicked_only: false,
        }
    }
}

impl Target {
    /// A `zones` bit no zone code uses (codes are 0 to 6): the object must
    /// be controlled by the spell's or ability's controller ("creature you
    /// control", CR 702.6a, 115.1). Kept in `zones` so the record's size
    /// and every literal of it stay as they are (02 "Target specs").
    pub const YOURS: u8 = 0x80;

    /// A `types` bit that is no card type any spec names (bit 15 of the
    /// signature's `types` is its spare bit): a player the spec takes must
    /// be an opponent of the controller ("target opponent", CR 102.2,
    /// 115.1c). Like [`Target::YOURS`] it keeps the record's size. The
    /// card-type test reads `types` whole: no `chars` entry has bit 15, so
    /// the flag never matches, and a spec with the flag and no card type
    /// names no zone (a player-only target).
    pub const OPPONENTS: u16 = 0x8000;

    /// The seats of `live` the spec may name for a controller `by`: all of
    /// them, or all but `by` for "target opponent" (CR 102.2, 115.1c).
    pub const fn seats(&self, live: u8, by: u8) -> u8 {
        if self.types & Self::OPPONENTS != 0 {
            but(live, by)
        } else {
            live
        }
    }
}

/// Who must control what an Aura enchants (CR 702.5a, 303.4a: "enchant
/// creature you control", "enchant artifact an opponent controls"), relative
/// to the Aura's controller (`Program::enchant_controller`).
pub mod enchant {
    /// Anyone.
    pub const ANY: u8 = 0;
    /// The Aura's controller.
    pub const YOU: u8 = 1;
    /// An opponent of the Aura's controller.
    pub const OPPONENT: u8 = 2;
}

/// `live` without seat `by`, out of line: only "target opponent" pays for it.
#[cold]
#[inline(never)]
const fn but(live: u8, by: u8) -> u8 {
    live & !(1u8 << (by & 7))
}

/// Timing of a spell (CR 304.5, 307.5): instant speed or sorcery speed.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Timing {
    /// Any time the caster has priority (CR 117.1a).
    #[default]
    Instant,
    /// Main phase, own turn, empty stack (CR 307.5).
    Sorcery,
}

/// One card face's spell ability as casting reads it.
#[derive(Clone, Copy, Debug, Default)]
pub struct Spell<'a> {
    /// The mana cost (CR 118.1, 202.1).
    pub cost: Pips,
    /// A mandatory additional cost's mana part (CR 118.8, 601.2b).
    pub additional: Pips,
    /// Its targets, one spec for every target (CR 601.2c); at most 8.
    pub targets: &'a [Target],
    /// Its timing.
    pub timing: Timing,
    /// The effect routine's ops (02-routine `op_first`, `op_count`).
    pub ops: &'a [Op],
    /// The routine's constant pool.
    pub consts: &'a [u32],
    /// The routine's `regs` byte: low nibble scalar registers, high nibble
    /// set registers k (02 "Set registers").
    pub regs: u8,
    /// The routine id written into the stack object (`PushSpell` `b`).
    pub routine: u16,
    /// Modes to choose one from at 601.2b (CR 700.2a); 0 for a spell that
    /// is not modal.
    pub modes: u8,
    /// Its cost has `{X}`, announced at 601.2b (CR 107.3, 601.2f).
    pub x: bool,
    /// The amount divided among its targets at 601.2d (CR 601.2d); 0 for
    /// none.
    pub divide: u16,
    /// The spell has gift: 601.2b may promise a gift to an opponent (CR
    /// 702.174a).
    pub gift: bool,
}

impl Spell<'_> {
    /// A spell with no cost and no effect: what an ability with no routine
    /// resolves as.
    pub const EMPTY: Spell<'static> = Spell {
        cost: [0; 8],
        additional: [0; 8],
        targets: &[],
        timing: Timing::Instant,
        ops: &[],
        consts: &[],
        regs: 0,
        routine: 0,
        modes: 0,
        x: false,
        divide: 0,
        gift: false,
    };
}

/// How many of a modal spell's modes are chosen at 601.2b, and what each
/// one past the first adds to its total cost (CR 700.2, 700.2d, 702.120a;
/// `Program::mode_pick`). A program fact, so `Spell` carries no copy of it:
/// a "choose one" spell reads [`ModePick::ONE`].
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct ModePick {
    /// The fewest modes chosen (at least 1).
    pub min: u8,
    /// The most modes chosen; a mode is chosen at most once (CR 700.2d).
    pub max: u8,
    /// Added to the total once for each chosen mode past the first (CR
    /// 702.120a escalate, 601.2f); zero when there is none. Only with `min`
    /// 1: the cast listing's total holds no surcharge (one mode pays none).
    pub surcharge: Pips,
}

impl ModePick {
    /// "Choose one": exactly one mode, no surcharge (CR 700.2a).
    pub const ONE: ModePick = ModePick {
        min: 1,
        max: 1,
        surcharge: [0; 8],
    };
}

impl Default for ModePick {
    fn default() -> Self {
        Self::ONE
    }
}

/// How long a modal trigger remembers the modes chosen for its source, a mode
/// so remembered not being offered again: "choose one that hasn't been chosen
/// [this turn]" (CR 700.2b, 603.3c; `Program::mode_history`).
pub mod mode_history {
    /// Every mode is offered: no memory.
    pub const NONE: u8 = 0;
    /// The modes chosen this turn are not offered.
    pub const THIS_TURN: u8 = 1;
    /// The modes chosen this game (for this object, CR 400.7) are not offered.
    pub const THIS_GAME: u8 = 2;
}

/// Whether an activated ability is a mana ability (CR 605.1a): it has no
/// target, it could add mana, it is not a loyalty ability, and neither its
/// cost nor its effect moves a card to or from a library. The compiler sets
/// [`Ability::mana`] from this; until it exists, tests set the bit.
pub const fn mana_bit(targets: bool, adds_mana: bool, loyalty: bool, library: bool) -> bool {
    !targets && adds_mana && !loyalty && !library
}

/// The event a triggered ability waits for (CR 603.1, 603.2): the program's
/// own words, which `gx-view::trig_index` maps to 03's bucket keys (event
/// kind and zone-move classes), so this crate names no event ordinal.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum On {
    /// An object moves onto the battlefield from anywhere (CR 603.6a).
    Enter,
    /// A permanent moves from the battlefield to a graveyard (CR 700.4).
    Die,
    /// A permanent leaves the battlefield, any destination (CR 603.6c).
    Leave,
    /// A permanent moves from the battlefield to exile.
    LeaveToExile,
    /// A permanent moves from the battlefield to its owner's hand.
    LeaveToHand,
    /// An object moves to a graveyard from anywhere.
    ToGraveyard,
    /// A step or main phase begins (CR 500.1): the step id, 16's `STEP`
    /// words (`gx-core::control::step::id`).
    Step(u8),
    /// A creature is declared as an attacker (CR 508.1).
    Attacks,
    /// A creature is declared as a blocker (CR 509.1).
    Blocks,
    /// A permanent becomes tapped (CR 701.26a).
    Tapped,
    /// A spell is cast (CR 601.2).
    Cast,
    /// A player draws a card (CR 121.1).
    Draw,
    /// A player gains life (CR 119.3).
    GainLife,
    /// A player loses life (CR 119.3).
    LoseLife,
    /// Damage is dealt (CR 603.2, 120.1). Appended, unused: no program has
    /// a trigger row with it yet (the dmgtrig family's).
    Damage,
    /// A player discards a card (CR 701.9, 603.2). Appended, unused (the
    /// discard family's).
    Discard,
    /// A permanent transforms or converts (CR 701.27f, 701.28a): a
    /// `SetFace` of change `TRANSFORM` or `CONVERT`. Appended.
    Transforms,
    /// A permanent is turned face up (CR 701.40g, 701.58g, 708.8): `TurnFaceUp`. Appended.
    TurnedFaceUp,
    /// A player manifests dread (CR 701.62b): an `Act` of action `MANIFEST_DREAD`. Appended.
    ManifestDread,
    /// The Ring tempts a player (CR 701.54d): an `Act` of action `RING_TEMPTS`. Appended.
    RingTempts,
    /// An attached permanent becomes unattached (CR 603.10c; covers the
    /// attached object leaving the battlefield). Appended.
    Unattached,
    /// This Class's level becomes the row's minimum level (CR 717.2a): a
    /// `SetFace` of change `CLASS_LEVEL` on the source. Appended.
    ClassLevel,
    /// A creature attacks and isn't blocked (CR 508.3f, 509.3g): an `Act`
    /// event of action `BLOCKERS_DECLARED` whose `c` is 0 and whose flags bit
    /// 0 is clear, at the declaration of blockers. Appended.
    Unblocked,
    /// A creature becomes blocked by a number of creatures (CR 509.3e): an
    /// `Act` event of action `BLOCKERS_DECLARED`, the count in its `c` (see
    /// [`cond::EVENT_N`]). Appended.
    BlockersDeclared,
    /// Chapter N of this Saga (CR 715.2b): lore counters on the source (`Program::trigger_chapter`). Appended.
    Chapter,
    /// A spell is countered (CR 701.6a): a `ZoneMove` with `Cause::Counter`
    /// of a spell off the stack, whatever zone it goes to; it looks back
    /// (CR 603.10e). Appended.
    Countered,
    /// A player loses the game, or leaves it (CR 603.9, 104.3): a `SeatLeaves`
    /// row; it looks back (CR 603.10f). Appended.
    PlayerLoses,
    /// A permanent phases out (CR 702.26): a `PhaseOut` row; it looks back
    /// (CR 603.10b). Appended.
    PhasesOut,
    /// A prevention effect prevents damage from one source (CR 615.13): a
    /// `ShieldUse` row with an amount over 0, one trigger per row. Appended.
    DamagePrevented,
    /// A permanent is sacrificed (CR 701.21a): a `ZoneMove` off the battlefield
    /// whose cause is a sacrifice; it looks back (CR 603.10a). Appended.
    Sacrifice,
}

impl On {
    /// The event leaves the battlefield or unattaches by leaving, so the
    /// ability looks back in time (CR 603.10a, 603.10c): it is matched against
    /// the state before the event.
    pub const fn looks_back(self) -> bool {
        matches!(
            self,
            Self::Die
                | Self::Leave
                | Self::LeaveToExile
                | Self::LeaveToHand
                | Self::ToGraveyard
                | Self::Unattached
                | Self::Countered
                | Self::PlayerLoses
                | Self::PhasesOut
                | Self::Sacrifice
        )
    }

    /// A look-back whose event is a zone move of its subject (CR 603.10a).
    pub const fn moves_subject(self) -> bool {
        self.looks_back() && !matches!(self, Self::Unattached | Self::PlayerLoses | Self::PhasesOut)
    }
}

pub mod seat;

/// Which object a trigger's event must name, relative to its source
/// (CR 109.2, 603.6a).
pub mod this {
    /// Any object the filter accepts.
    pub const ANY: u8 = 0;
    /// The source itself ("when this creature enters").
    pub const SOURCE: u8 = 1;
    /// Any object but the source ("another").
    pub const OTHER: u8 = 2;
    /// Mask of the object relation (`ANY`, `SOURCE`, `OTHER`).
    pub const RELATION_MASK: u8 = 0x07;
    /// "This ability triggers only once each turn" (CR 603.2h) on a row that
    /// is not a counters-put row (that row carries its own mark): once it
    /// has triggered in a turn, its later events that turn are spent, and
    /// several events of one batch trigger it once.
    pub const ONCE_EACH_TURN: u8 = 0x08;
    /// A damage row (`On::Damage`) triggers once per recipient of a batch,
    /// for every source that passes its test (CR 603.2, 510.2, 120.3), not
    /// once per source and recipient; its event amount is the sum.
    pub const PER_RECIPIENT: u8 = 0x20;
    /// A "tapped for mana" row (CR 106.12a) carried on `On::Tapped`: the
    /// trigger hears a mana ability with `{T}` in its cost being activated
    /// (605.1b) and resolves at once, with no stack (605.4a), so
    /// `gx-core::control::activate::mana_trigger` runs it and the ordinary
    /// tap-trigger path never matches it. `gx-view::trig_index` keys it in
    /// the `Tap` bucket with the mana type it needs produced (a trigger's
    /// qualifier), which only `{C}` lowers today.
    ///
    /// It reuses [`PER_RECIPIENT`], the damage row's bit, on a `Tap` row —
    /// which no damage row is — as `gx-compile::layout::counters` reuses it
    /// for a `-1/-1` counters row: every test of this bit also tests
    /// `On::Tapped`.
    pub const FOR_MANA: u8 = PER_RECIPIENT;
    /// A discard row (`On::Discard`) that hears only a card discarded to pay
    /// a cycling cost, "when you cycle this card" (CR 702.29c). Without it
    /// the row is "cycles or discards", which a cycled card triggers once
    /// (CR 702.29d). It shares a bit with a counters-put row's mark, which no
    /// discard row is.
    pub const CYCLE: u8 = 0x10;
    /// "One or more" batch trigger (CR 603.2c): fires once per event batch.
    pub const BATCH: u8 = 0x40;
    /// Batch trigger whose routine reads `ObjSet::EventGroup` (CR 603.2c):
    /// collect matching members in the batch and carry the group to `Resolve`.
    pub const GROUP: u8 = 0x80;
}

/// An intervening "if" a trigger tests when its event occurs (CR 603.4).
/// Not a field of [`Trigger`] (it holds a whole [`Filter`], and every
/// trigger read copies its record): the program answers it by routine
/// (`gx_view::ce::part::Program::trigger_cond`).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Cond {
    /// A [`cond`] kind.
    pub kind: u8,
    /// What a counted or tested object must be ([`Filter::ANY`] for none).
    pub filter: Filter,
    /// The comparison of a count with `value` (`crate::filter::cmp`).
    pub cmp: u8,
    /// The number a count is compared with.
    pub value: i16,
}

impl Cond {
    /// No condition: the trigger tests nothing more.
    pub const NONE: Cond = Cond {
        kind: cond::NONE,
        filter: Filter::ANY,
        cmp: 0,
        value: 0,
    };

    /// The tally id a [`cond::TALLY_NTH`] or [`cond::TURN_HISTORY`] row
    /// carries in its filter slot;
    /// `None` for any other condition or a filter that carries no id.
    pub const fn tally_id(&self) -> Option<u16> {
        let c = &self.filter.clauses[0];
        if self.filter.n == 1 && c.mask == 0 && c.want <= u16::MAX as u128 {
            Some(c.want as u16)
        } else {
            None
        }
    }
}

/// "The Nth time this turn" (CR 603.2): tally `id` of [`tally`], counted after
/// the event, compared equal with `n`. The tally id sits in the filter slot
/// (a [`Cond`] has no number field to spare) and `n` in
/// [`value`](Cond::value); nothing tests that filter.
pub const fn tally_nth(id: u16, n: i16) -> Cond {
    tally_row(cond::TALLY_NTH, id, crate::filter::cmp::EQ, n)
}

/// "If a creature died this turn" (CR 603.4, 500.4): tally `id` (a
/// [`tally`] id, with [`tally::EVERY_SEAT`] for every seat's sum) compared by
/// `cmp` (a `crate::filter::cmp` code) with `n` when the event occurs.
pub const fn turn_history(id: u16, cmp: u8, n: i16) -> Cond {
    tally_row(cond::TURN_HISTORY, id, cmp, n)
}

/// A row of kind `kind` carrying tally `id` in its filter slot.
const fn tally_row(kind: u8, id: u16, cmp: u8, n: i16) -> Cond {
    let none = crate::filter::Clause {
        mask: 0,
        want: 0,
        patch: crate::filter::patch::NONE,
    };
    Cond {
        kind,
        filter: Filter {
            clauses: [
                crate::filter::Clause {
                    want: id as u128,
                    ..none
                },
                none,
                none,
                none,
            ],
            n: 1,
            ..Filter::ANY
        },
        cmp,
        value: n,
    }
}

pub mod tally;

/// [`Cond`] kinds.
pub mod cond {
    /// No condition.
    pub const NONE: u8 = 0;
    /// The number of battlefield objects passing the filter, compared with the value.
    pub const COUNT: u8 = 1;
    /// The source passes the filter.
    pub const SOURCE: u8 = 2;
    /// The source is on the battlefield under the controller's control and has
    /// the Ring-bearer designation (CR 701.54e).
    pub const RING_BEARER: u8 = 3;
    /// The object the source is attached to now passes the filter (CR 301.5, 303.4).
    pub const ATTACHED: u8 = 4;
    /// The source is on the battlefield under the controller's control and its
    /// echo is due for that controller (CR 702.30a, 603.4).
    pub const ECHO: u8 = 5;
    /// The source is a live object whose spell was kicked at least once (CR
    /// 702.33d); with a non-zero [`super::Cond::value`], kicked with a kicker
    /// cost whose kick bit (`casting::kick::bit`) is in that mask (CR 702.33f).
    /// A non-zero [`super::Cond::cmp`] negates the test ("if it wasn't
    /// kicked", CR 603.4).
    pub const KICKED: u8 = 6;
    /// The source's spell had its gift promised (CR 702.174b, 603.4).
    pub const GIFT_PROMISED: u8 = 7;
    /// Some opponent of the controller still in the game has more life than
    /// the controller (CR 603.4, 119.1).
    pub const OPP_MORE_LIFE: u8 = 8;
    /// Some opponent still in the game has more objects passing the filter
    /// than the controller, each count read with that seat as the filter's
    /// "you" (CR 603.4).
    pub const OPP_MORE_COUNT: u8 = 9;
    /// The controller controls an object passing the filter whose property
    /// (`value`, a `filter::prop` code: power, toughness or mana value) is the
    /// greatest among all objects passing it, ties included (CR 603.4, 202.3).
    pub const HIGHEST_OF: u8 = 10;
    /// The total power of the battlefield objects passing the filter compares
    /// by `cmp` with `value` (CR 603.4, 208.1): "creatures you control have
    /// total power 8 or greater".
    pub const SUM_POWER_AT_LEAST: u8 = 11;
    /// The controller's this-turn tally (the filter slot's id) equals `value`
    /// after the event (first and nth each turn, CR 603.2); see [`tally_nth`].
    pub const TALLY_NTH: u8 = 12;
    /// The object the event names had a counter as it last existed (CR 603.10a,
    /// 603.4): tested when the event occurs, on a look-back event ([`On::moves_subject`]).
    pub const SUBJECT_HAD_COUNTERS: u8 = 13;
    /// The number of counters of one kind on the object the event names, as
    /// it last existed, compares by `cmp` with a threshold (CR 603.10a,
    /// 603.4, 122.1): `value` packs the counter-pool id in its high byte and
    /// the threshold in its low byte. Tested when the event occurs, on a
    /// look-back event ([`On::moves_subject`]); last-known information never
    /// changes, so it is not tested again on resolution.
    pub const SUBJECT_COUNTERS: u8 = 26;
    /// The controller's life total compares by `cmp` with `value` (CR 119.1, 603.4).
    pub const LIFE: u8 = 14;
    /// The life total of the seat the event names ("that player") compares by
    /// `cmp` with `value` (CR 119.1, 603.4).
    pub const EVENT_LIFE: u8 = 15;
    /// The number of the controller's opponents still in the game (CR 102.2,
    /// 102.3, 800.4a), compared with the value: "unless you have two or more
    /// opponents".
    pub const OPPONENTS: u8 = 16;
    /// Like [`COUNT`], with the seat the event names ("that player"; a step
    /// names the active seat) as the filter's "you" (CR 603.4): "if that
    /// player has two or fewer cards in hand".
    pub const EVENT_COUNT: u8 = 17;
    /// The source's word choice as it entered is `value` (CR 607.2m, 614.12b,
    /// 607.2f), tested when the event occurs and never at resolution (CR 603.4).
    pub const CHOSEN_WORD: u8 = 18;
    /// The event's own count (`c`) compares by `cmp` with `value` (CR 509.3e: the
    /// number of creatures blocking the attacker), tested when the event occurs;
    /// at resolution the count rides in `ctx.event_n`.
    pub const EVENT_N: u8 = 19;
    /// The current step is `value` (a `gx-core::control::step::id`, CR
    /// 500.1), tested when the event occurs and never at resolution (CR
    /// 603.4): "when this enters during the declare attackers step". Unused
    /// until M1Z-8; the trigger path reads it as false until then.
    pub const STEP: u8 = 20;
    /// The controller holds the monarch designation (CR 726.2, 603.4): "if
    /// you're the monarch", tested when the event occurs; the routine tests
    /// it again on resolution with a `GET` of `filter::prop::MONARCH`.
    pub const MONARCH: u8 = 21;
    /// A this-turn tally (the id in the filter slot, as [`TALLY_NTH`] carries
    /// it; with [`super::tally::EVERY_SEAT`] summed over every seat, else the
    /// controller's) compares by `cmp` with `value` (CR 603.4, 500.4): "if a
    /// creature died this turn"; build it with [`super::turn_history`].
    pub const TURN_HISTORY: u8 = 22;
    /// The controller declared an attacker this turn (CR 508.1, 508.4, 603.4:
    /// "if you attacked this turn"), tested when the event occurs; with a
    /// `value` of 0 the test is inverted ("if you didn't attack this turn").
    /// The routine tests it again on resolution with a `GET` of
    /// `filter::prop::ATTACKED_THIS_TURN`.
    pub const ATTACKED_THIS_TURN: u8 = 23;
    /// Whose turn it is when the event occurs (CR 102.1, 603.4): `value` bit 0
    /// is "is / is not"; bit 1 clear compares the controller (1 / 0), and bit 1
    /// set compares the event's seat ("that player", CR 603.2: 3 / 2).
    pub const ACTIVE: u8 = 24;
    /// The stack object the event names (a cast spell, CR 601.2i) has at
    /// least one target object passing the filter (CR 115.9b, 603.2): "a
    /// spell that targets this creature", tested when the event occurs and
    /// never at resolution. A player target never passes.
    pub const SPELL_TARGETS: u8 = 25;
    /// The source's spell, or the permanent it became, was cast for its
    /// alternative cost: the `facts` word's `ALT` is not 0 (CR 118.9,
    /// 702.74a, 603.4).
    pub const ALT_PAID: u8 = 27;
    /// Some one of the two member conditions of the row holds (CR 603.4):
    /// "if A or B". The members sit beside the row
    /// (`gx_view::ce::part::Program::trigger_cond_members`); a member of kind
    /// [`NONE`] is no member and never holds.
    pub const ANY_OF: u8 = 28;
    /// Both member conditions of the row hold (CR 603.4): "if A and B"; a
    /// member of kind [`NONE`] is no member and holds.
    pub const ALL_OF: u8 = 29;
    /// The source's renowned designation (0 or 1) compares by `cmp` with
    /// `value` (CR 702.112a, 603.4): "if it isn't renowned" is `EQ 0`.
    pub const RENOWNED: u8 = 30;
    /// The seat the event names ("that player") has `cmp` of the controller's
    /// own count of objects passing the filter (CR 603.4, 603.2): "if that
    /// player controls more creatures than you". The filter carries "you";
    /// it is read once with the event's seat as "you" and once with the
    /// controller, and the two counts compare (the event's count `cmp` the
    /// controller's).
    pub const COUNT_VS_EVENT: u8 = 31;
}

/// One triggered ability of a card face as the trigger path reads it (CR
/// 603; 02 `AbilityRec` `trig_kind`, `trig_qual`, `trig_filter`, `effect`):
/// what it waits for, the test on the event's object and player, and the
/// effect it resolves with.
#[derive(Clone, Copy, Debug)]
pub struct Trigger<'a> {
    /// The event.
    pub on: On,
    /// The [`seat`] relation the event's player must have.
    pub seat: u8,
    /// The [`this`] relation the event's object must have.
    pub this: u8,
    /// What the event's object must also be (CR 109.2), tested on its
    /// `chars` (as it last existed for a look-back event, CR 603.10a);
    /// [`Filter::ANY`] for none.
    pub filter: Filter,
    /// Its effect: targets, ops, constants, registers and routine id (the
    /// pending row's and the stack object's `ability`; below `0x8000`,
    /// whose bit names a delayed or reflexive record).
    pub effect: Spell<'a>,
}

/// The most triggered abilities a face lists (`gx-view::trig_index` asks
/// for abilities 0 to this minus 1).
pub const MAX_TRIGGERS: u8 = 8;

/// One activated ability of a card face as activating reads it (CR 602.1;
/// 02 `AbilityRec`).
#[derive(Clone, Copy, Debug, Default)]
pub struct Ability<'a> {
    /// The mana part of its cost (CR 602.1a).
    pub cost: Pips,
    /// `{T}` is part of its cost (CR 107.5, 602.5a).
    pub tap: bool,
    /// The compile-time mana-ability bit (CR 605.1a, [`mana_bit`]): only
    /// abilities with it skip the stack (605.3b) and may be activated while
    /// paying a cost (605.3a, 601.2g).
    pub mana: bool,
    /// Its effect: targets, ops, constants, registers and routine id; the
    /// spell fields `cost` and `additional` are unused, and `timing` is
    /// `Sorcery` for an ability activated only as a sorcery (CR 602.5d).
    pub effect: Spell<'a>,
    /// Its cost parts past mana and `{T}`, paid in the `Activate` frame's
    /// cost stage under its undo mark (CR 602.2b, 601.2h); empty for most.
    pub costs: &'a [Leg],
    /// The colour bit, WUBRG, this mana ability needs in its controller's
    /// commander identity (CR 903.4f); 0 for none.
    pub identity: u8,
    /// The zone it is activated from; 0, the battlefield, for every ability
    /// but a scoped one such as cycling (CR 702.29), which a hand lists.
    pub zone: u8,
    /// Any player may activate it, not only its controller; the activator
    /// pays and controls it (CR 602.2, 602.2a, 113.8).
    pub any_player: bool,
}

/// One cost part of an activated ability past mana and `{T}` (CR 118.3,
/// 602.2b): a [`leg`] kind, a count and, for a chosen object, a filter.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Leg {
    /// A [`leg`] kind.
    pub kind: u8,
    /// How many objects, or the life paid.
    pub n: u16,
    /// What each chosen object must be (the chooser's own permanents for a
    /// sacrifice, cards in the chooser's hand for a discard).
    pub filter: Filter,
}

/// [`Leg`] kinds.
pub mod leg {
    /// Sacrifice the source (CR 701.21a).
    pub const SACRIFICE_SELF: u8 = 1;
    /// Sacrifice `n` permanents the activator controls that pass the
    /// filter, each a `Choose` decision (CR 701.21a).
    pub const SACRIFICE: u8 = 2;
    /// Discard `n` cards that pass the filter, each a `Choose` decision
    /// (CR 701.9a).
    pub const DISCARD: u8 = 3;
    /// Pay `n` life (CR 119.4).
    pub const LIFE: u8 = 4;
    /// [`SACRIFICE`] of permanents other than the source (CR 109.2).
    pub const SACRIFICE_OTHER: u8 = 5;
    /// Put `n` loyalty counters on the source (CR 606.2, 606.4; `+N`, or `0`
    /// when `n == 0`), enforcing CR 606.3 timing and once-per-turn-per-permanent
    /// activation.
    pub const LOYALTY_ADD: u8 = 6;
    /// Remove `n` loyalty counters from the source (CR 606.2, 606.4, 606.6;
    /// `-N`), requiring at least `n` loyalty counters and enforcing CR 606.3.
    pub const LOYALTY_REMOVE: u8 = 7;
    /// Activate only once each turn per permanent (CR 602.5b): tracked per
    /// object and ability, persisting across controller changes.
    pub const ONCE_PER_TURN: u8 = 8;
    /// Activate only as an instant (CR 602.5e): only when the controller has
    /// priority, so never offered while paying a cost (CR 605.3a).
    pub const INSTANT_ONLY: u8 = 9;
    /// Activate only if the activator controls at least `n` permanents that
    /// pass `filter` (CR 602.1b, 602.5; `n == 0` means 1): never paid,
    /// checked when the ability is offered; the cost stage passes it by,
    /// as the restriction applies to beginning the activation only.
    pub const REQUIRES_CONTROL: u8 = 10;
    /// Set in the `n` of a [`REQUIRES_CONTROL`] leg that tests the activator's
    /// life instead of their permanents: activate only if their life total is
    /// at least `n & 0x7FFF` greater than their starting life total (CR
    /// 602.5b, 903.7, 119.1). The filter is unused.
    pub const LIFE_ABOVE_START: u16 = 0x8000;
    /// Set in the `n` of a [`REQUIRES_CONTROL`] leg that tests the turn:
    /// activate only during the activator's turn, while they are the active
    /// player (CR 602.5b, 102.1). The rest of `n` and the filter are unused.
    pub const YOUR_TURN: u16 = 0x4000;
    /// Set in the `n` of a [`REQUIRES_CONTROL`] leg that counts every card in
    /// the activator's graveyard, or their hand with [`IN_HAND`]: at least
    /// `n & 0xFF` cards, or exactly that many with [`EXACT`] (CR 602.5b,
    /// 404.1, 402.1). The filter is unused.
    pub const CARDS_IN: u16 = 0x2000;
    /// With [`CARDS_IN`]: the hand is counted, not the graveyard.
    pub const IN_HAND: u16 = 0x1000;
    /// With [`CARDS_IN`]: the count must equal `n & 0xFF`.
    pub const EXACT: u16 = 0x0800;
    /// Set in the `n` of a [`REQUIRES_CONTROL`] leg that tests the ability's
    /// own source instead of counting permanents: activate only if the source
    /// passes the leg's filter (CR 602.5b), as it is offered.
    pub const SOURCE_MATCHES: u16 = 0x0400;
    /// Pay life equal to the number of colours in the activator's commanders'
    /// colour identity (CR 903.4, 119.4); unpayable when the activator has no
    /// commander (CR 903.4f). `n` unused.
    pub const LIFE_IDENTITY: u8 = 11;
    /// [`SACRIFICE_OTHER`] of exactly one permanent; its power as it is
    /// sacrificed (layer 7, its last-known power, CR 608.2h) becomes the
    /// ability's X (CR 400.7j: the effect finds what the cost moved); a
    /// negative power is 0 (CR 107.1b). `n` must be 1.
    pub const SACRIFICE_OTHER_POWER: u8 = 12;
    /// Tap `n` untapped permanents the activator controls that pass
    /// `filter`, each a `Choose` decision (CR 602.2b): the source counts
    /// when it passes the filter, unless the filter itself excludes it (an
    /// "another" leg, CR 109.2). The tap is a cost, so no summoning
    /// sickness test applies even to a creature (CR 302.6, 602.5a).
    pub const TAP_UNTAPPED: u8 = 13;
    /// Tap any number of untapped creatures other than the source, controlled
    /// by the activator and passing `filter`, whose total power is at least
    /// `n` (CR 702.122a crew, 702.171a saddle): each pick is a `Choose`
    /// decision, and the activator may stop once the total is reached. No
    /// summoning sickness test (CR 302.6).
    pub const TAP_POWER: u8 = 14;
    /// Not paid: reduces the mana cost's generic part by `n` for each permanent
    /// the activator controls that passes the filter (CR 601.2f); `n` is
    /// the per-object amount. Counted when the total is locked
    /// (`gx-core::control::activate::costs::reduce`).
    pub const REDUCE_EACH: u8 = 15;
    /// Put `n & 0xFF` counters of the kind `n >> 8` on the source as a cost (CR
    /// 118.3, 602.2b), in the cost stage under the activation's undo mark
    /// (`gx-core::control::activate::costs::counters`).
    pub const ADD_COUNTERS_SELF: u8 = 16;
    /// Remove `n & 0xFF` counters of the kind `n >> 8` from the source as a
    /// cost (CR 118.3, 602.2b, 122.6); unpayable while it has fewer.
    pub const REMOVE_COUNTERS_SELF: u8 = 17;
    /// Return `n` permanents the activator controls that pass the filter to
    /// their owners' hands as a cost, each a `Choose` decision (CR 118.3,
    /// 602.2b), `n` of them (`gx-core::control::activate::costs::moved`).
    pub const MOVE: u8 = 18;
    /// [`MOVE`], to exile (CR 118.3, 406.2).
    pub const MOVE_EXILE: u8 = 19;
    /// Never paid: activate only if the activator controls at least `n`
    /// permanents that pass the filter and share one name (CR 602.5b,
    /// 201.2).
    pub const REQUIRES_SAME_NAME: u8 = 20;
    /// One hybrid or Phyrexian symbol of the mana cost (CR 107.4e, 107.4f),
    /// `n` its [`super::FlexPip::pack`]: the activator announces how it pays
    /// it before the total is locked (CR 602.2b, 601.2b, 601.2f, 118.13);
    /// a mana option joins the total, the life option is paid in the cost
    /// stage (CR 119.4). The legs keep the symbols' printed order.
    pub const FLEX_PIP: u8 = 21;
    /// The mana cost's `{X}`, `n` the number of `{X}` symbols (CR 107.3a,
    /// 107.3k): announced before the total is locked (CR 602.2b, 601.2b),
    /// added `n` times to the generic part; never paid in the cost stage.
    pub const X_MANA: u8 = 22;
    /// Discard `n` cards at random (CR 701.9b): each a random pick over the
    /// activator's hand, no decision; unpayable with fewer cards in hand.
    pub const DISCARD_RANDOM: u8 = 23;
    /// Not paid: reduces the mana cost's generic part by `n & 0xFF` while some
    /// one opponent of the activator controls at least `n >> 8` permanents that
    /// pass the filter, each opponent counted alone (CR 601.2f, 118.7); tested
    /// when the total is locked (`gx-core::control::activate::costs::reduce`).
    pub const REDUCE_IF: u8 = 39;
}
