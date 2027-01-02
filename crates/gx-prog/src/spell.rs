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

/// The mana of `cost` that is not generic: every coloured, colourless and snow pip (CR 107.4, 601.2f).
#[must_use]
pub fn typed_mana(cost: &Pips) -> usize {
    cost.iter().take(GENERIC).map(|&p| usize::from(p)).sum()
}

/// How many `{X}` symbols the number `n` of a [`leg::X_MANA`] counts: its low four bits.
#[inline]
#[must_use]
pub const fn x_symbols(n: u16) -> u8 {
    (n & 0xF) as u8
}

/// The one colour of mana that may be spent on that X, as its place in [`Pips`]; `None` for any mana (CR 107.3a,
/// 106.6). Bits 4 to 7 of `n`, one more than the place; the high byte is the least X
/// ([`crate::spell_legs::least_x`]).
#[inline]
#[must_use]
pub const fn x_colour(n: u16) -> Option<u8> {
    match (n >> 4 & 0xF) as u8 {
        0 => None,
        c => Some(c - 1),
    }
}

/// The place in [`Pips`] that X of a [`leg::X_MANA`] with the number `n` is paid in: its colour's, else generic.
#[inline]
#[must_use]
pub const fn x_place(n: u16) -> usize {
    match x_colour(n) {
        Some(c) => c as usize,
        None => GENERIC,
    }
}

/// The number of a [`leg::X_MANA`] of `symbols` `{X}` that only mana in the place `colour` of [`Pips`] pays.
#[inline]
#[must_use]
pub const fn x_leg(symbols: u8, colour: u8) -> u16 {
    symbols as u16 | (colour as u16 + 1) << 4
}

mod flex;
mod idle;
mod total;

pub use flex::{FlexKind, FlexPip};
pub use total::{TargetTotal, TotalCap, TotalProp};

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
    /// Chosen only if the spell was not kicked (CR 702.33d, 601.2c).
    pub unkicked_only: bool,
}

impl Target {
    /// The atom that sets this target against an earlier one as a pair rule (CR 601.2c, 608.2b):
    /// a shared type or different controllers ([`Filter::pair_rule`]), or the same controller
    /// when this target is a permanent. A card in a graveyard is its owner's, not its
    /// controller's (CR 108.4a), so the one-graveyard relation of a graveyard target is not a
    /// pair rule.
    pub fn pair_rule(&self) -> Option<&crate::filter::Atom> {
        self.filter
            .pair_rule(self.zones & crate::static_cond::zone_bit::BATTLEFIELD != 0)
    }

    /// A spec with no filter beyond its zones and types.
    pub const fn plain(zones: u8, types: u16, players: bool) -> Self {
        Self {
            zones,
            types,
            players,
            filter: Filter::ANY,
            gift_only: false,
            kicked_only: false,
            unkicked_only: false,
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

    /// Whether a player must have some quality to be this target (CR 115.1): a spec of players
    /// alone whose filter asks something ([`crate::filter::atom::SEAT_QUALITY`], or "another
    /// target player", [`crate::filter::atom::TARGET_REF`]).
    pub const fn asks_seat(&self) -> bool {
        self.zones == 0 && self.filter.atoms_n != 0
    }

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

pub mod enchant;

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
    /// How many `{X}` its cost has (CR 107.3, 601.2f); 0 for none. X is
    /// announced once at 601.2b and each `{X}` is paid, so the cost and the
    /// stack mana value count X this many times (CR 107.3a, 202.3e).
    pub x: u8,
    /// The amount divided among its targets at 601.2d (CR 601.2d); 0 for
    /// none, [`DIVIDE_WORD`] for an amount read as the spell is cast.
    pub divide: u16,
    /// The spell has gift: 601.2b may promise a gift to an opponent (CR
    /// 702.174a).
    pub gift: bool,
}

/// A [`Spell::divide`] with this bit set is not an amount: the amount divided
/// is read as the spell is cast, and its other bits name what is read (CR 601.2d).
pub const DIVIDE_READ: u16 = 0x8000;
/// The amount divided is the most targets the spell's own run word allows as it is cast (CR
/// 601.2c, 601.2d): the announced X, or the number the word reads from the game. "X damage
/// divided as you choose among any number of targets" takes no more targets than X.
pub const DIVIDE_WORD: u16 = DIVIDE_READ | 2;
/// With [`DIVIDE_READ`]: the run word is also capped at `divide & 0xFF` targets (e.g. "up to two
/// target creatures" dividing an announced X-dependent total, CR 601.2d).
pub const DIVIDE_CAP: u16 = 0x0100;
/// With [`DIVIDE_READ`]: the shares need not sum to all of the total ("distribute up to that
/// many", CR 601.2d, 603.3d).
pub const DIVIDE_AT_MOST: u16 = 0x0200;

/// Whether the text `ops` of an ability names the object that gave it (CR 113.10, 201.5a): only
/// for such an ability is the giver kept as it goes on the stack.
#[must_use]
pub fn names_giver(ops: &[Op]) -> bool {
    gets(ops, crate::filter::prop::GIVEN_BY)
}

/// Whether a part of the cost `costs` takes the object that gave the ability (CR 113.10, 201.5a), which
/// its filter names as the event's object: an activation has no event.
#[must_use]
pub fn takes_giver(costs: &[Leg]) -> bool {
    costs.iter().any(|l| names_the_giver(&l.filter))
}

/// Whether the filter `f` of a cost part names the object that gave the ability.
#[inline]
#[must_use]
pub fn names_the_giver(f: &crate::filter::Filter) -> bool {
    f.needs & crate::filter::needs::EVENT_PLAYER != 0 && f.reads_event_object()
}

/// Whether the text `ops` of a triggered ability names the other object of its event (CR 603.2):
/// only for such an ability is that object kept as it triggers.
#[must_use]
pub fn names_other(ops: &[Op]) -> bool {
    gets(ops, crate::filter::prop::EVENT_OTHER)
}

/// Whether the text `ops` of an activated ability asks how often it was activated this turn (CR
/// 602.2): only such an ability is counted, by its cost part `spell_legs::COUNT_ONLY`.
#[must_use]
pub fn names_activations(ops: &[Op]) -> bool {
    gets(ops, crate::filter::prop::ACTIVATED_THIS_TURN)
}

/// Whether the routine `ops` counts what crewed a permanent this turn (CR 702.122b): a program that has
/// one notes it as a crew cost is paid ([`crate::rare::CREWED`]).
#[must_use]
pub fn names_crew(ops: &[Op]) -> bool {
    gets(ops, crate::filter::prop::CREWED_BY)
}

/// Whether `ops` hold a `GET` of property `prop`.
fn gets(ops: &[Op], prop: u8) -> bool {
    ops.iter().any(|w| {
        w.opcode == crate::op::Opcode::Get as u8
            && crate::op::Instr::decode(*w)
                .is_ok_and(|i| i.args[2] == crate::op::Arg::Imm(u16::from(prop)))
    })
}

/// The link id of the tag of the card an ability comes from, when its source has it as one of "all
/// activated abilities of" a set of cards (CR 607.5): on the ability on the stack, and on each card it
/// exiles. No row for an ability of the source's own.
pub const LINK_ORIGIN: u16 = 0x7FBD;

/// The link id that says an ability was made, or a card exiled by one, while a copy effect gave its source
/// its abilities (CR 607.5, 607.5a): the value is the number of that effect. A card link and a choice of the
/// source's own are none of its.
pub const MADE_UNLINKED: u16 = 0x7F4E;

/// Whether the text `ops` of an ability reads or writes what another ability of its card is linked
/// to: the cards exiled with it, what was chosen for it, or how often it was used (CR 607.1, 607.2).
/// An object that is given the ability keeps what is linked to it apart from its own (CR 607.5,
/// [`LINK_ORIGIN`]).
#[must_use]
pub fn linked(ops: &[Op]) -> bool {
    use crate::op::{Arg, Ctx, Instr, Opcode as O};
    // A permission to play the cards exiled with the source marks the source.
    let permit = |w: &Op| {
        let to = Instr::decode(*w).map(|i| i.args[0]);
        w.is(O::Permit) && to == Ok(Arg::Ctx(Ctx::Source))
    };
    crate::op::links_cards(ops)
        || gets(ops, crate::filter::prop::CHOSEN)
        || counts_uses(ops)
        || (ops.iter()).any(|w| w.is(O::Hidden) || w.is(O::Resolved) || permit(w))
}

/// Whether `ops` take or test the once of a triggered ability's action (CR 603.2h).
#[must_use]
pub fn counts_uses(ops: &[Op]) -> bool {
    use crate::op::Opcode as O;
    (ops.iter()).any(|w| w.is(O::OnceTaken) || w.is(O::OnceMark))
}

impl Spell<'_> {
    /// Whether anything of this ability is linked to another ability of its card (CR 607.1): its ops
    /// ([`linked`]), or a filter of a target or in the constants of its routine.
    #[must_use]
    pub fn is_linked(&self) -> bool {
        linked(self.ops)
            || self.targets_linked()
            || (0..self.consts.len()).any(|k| {
                let f = self.consts.get(k..).and_then(Filter::decode);
                f.is_some_and(|f| f.reads_linked())
            })
    }

    /// Whether a target is asked for a card exiled with its source or for what was chosen for it.
    #[must_use]
    pub fn targets_linked(&self) -> bool {
        (self.targets.iter()).any(|t| t.filter.reads_linked())
    }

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
        x: 0,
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
    /// The fewest modes chosen (0 with a `budget`, CR 700.2i, and for "up to" a number; a
    /// triggered ability that chooses none leaves the stack, CR 603.3c).
    pub min: u8,
    /// The most modes chosen; a mode is chosen at most once (CR 700.2d).
    pub max: u8,
    /// Added to the total once for each chosen mode past the first (CR
    /// 702.120a escalate, 601.2f); zero when there is none. Only with `min`
    /// 1: the cast listing's total holds no surcharge (one mode pays none).
    pub surcharge: Pips,
    /// The most the chosen modes' weights (`Program::mode_weights`) may sum
    /// to (CR 107.18, 700.2i); 0 when the spell has no budget.
    pub budget: u8,
    /// How a triggered ability's modes are decided; a spell's are named by its chooser.
    pub by: PickBy,
}

/// How the modes of a triggered ability are decided (CR 603.3c, 700.2b).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum PickBy {
    /// Its controller names them.
    #[default]
    Choice,
    /// Its controller names `min` to `max` of them, or none: "you may choose two".
    MayDecline,
    /// Chance names one of those that can be chosen: "choose one at random".
    Random,
}

impl ModePick {
    /// The fewest modes the stage must have before `DONE` (CR 700.2a): none for a
    /// pawprint spell (CR 700.2i) or one that chooses "up to" a number.
    pub const fn least(&self) -> u8 {
        self.min
    }

    /// "Choose one": exactly one mode, no surcharge (CR 700.2a).
    pub const ONE: ModePick = ModePick {
        min: 1,
        max: 1,
        surcharge: [0; 8],
        budget: 0,
        by: PickBy::Choice,
    };
}

/// A count of modes that a condition decides as they are chosen (CR 700.2, 601.2b, 603.3c;
/// `Program::mode_when`); `Program::mode_pick` is then the least and the most of both.
/// The cast listing tests a spell's legal modes against that least, of a condition on a paid cost against
/// the count without it, and against none if that is a count with it; whether the cost may be paid is then
/// asked for the count with it. A spell that must
/// choose more modes while another condition holds needs the condition asked there too (no card does).
/// A spell without modes keeps the answer instead: asked as it becomes cast (CR 601.2i), it is
/// bit 0 of the spell's mode word if it holds, else bit 1.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct ModeWhen {
    /// Asked with the controller as "you" and the spell, or the ability's source, as the source.
    pub cond: Cond,
    /// The pick while it holds.
    pub then: ModePick,
    /// The pick while it does not.
    pub otherwise: ModePick,
}

impl Default for ModePick {
    fn default() -> Self {
        Self::ONE
    }
}

pub mod mode_history;

/// Who chooses a modal spell's modes (`Program::mode_chooser`, CR 700.2e).
pub mod mode_chooser {
    /// The spell's controller, as 700.2a says.
    pub const CONTROLLER: u8 = 0;
    /// A player other than the controller; the controller decides which one
    /// when there are several (CR 700.2e).
    pub const ANOTHER: u8 = 1;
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
    /// An object is put into exile from one of these zones ([`zone_bit`](crate::static_cond::zone_bit)):
    /// the battlefield alone is "exiled from the battlefield", `ALL` "put into exile" from anywhere. The
    /// row looks back when it names the battlefield or a graveyard (CR 603.10a), so the zones are the
    /// row's and no part of its filter.
    ToExile(u8),
    /// A permanent moves from the battlefield to its owner's hand.
    LeaveToHand,
    /// A permanent moves from the battlefield to the command zone (CR 903.9b, 603.10a).
    LeaveToCommand,
    /// An object moves into a hand from one of these zones ([`zone_bit`](crate::static_cond::zone_bit)):
    /// looks back when it names the battlefield or a graveyard (CR 603.10a).
    ToHand(u8),
    /// An object moves into a library from one of these zones ([`zone_bit`](crate::static_cond::zone_bit)):
    /// `ALL` is "from anywhere" (not look-back, CR 603.6c).
    ToLibrary(u8),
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
    /// Damage is prevented (CR 615.13): an `Act` event of action `DAMAGE_PREVENTED`
    /// for each prevention and source, one trigger per prevention of a batch. Appended.
    DamagePrevented,
    /// A permanent is sacrificed (CR 701.21a): a `ZoneMove` off the battlefield
    /// whose cause is a sacrifice; it looks back (CR 603.10a). Appended.
    Sacrifice,
    /// A state trigger (CR 603.8): no event; its [`Cond`] is tested whenever
    /// state-based actions are checked. Appended.
    State,
    /// A permanent becomes the target of a spell or ability (CR 115.1,
    /// 601.2c, 602.2b, 603.3d): an `Act` event of action `BECOMES_TARGET`, one
    /// per targeted object, `a` the object and `seat` the controller of the
    /// targeting spell or ability. Appended.
    BecomesTarget,
    /// A card leaves a graveyard (CR 603.10a): a `ZoneMove` whose source zone is
    /// a graveyard, to any other zone; it looks back. Appended.
    LeaveGraveyard,
    /// A player commits a crime (CR 700.13): an `Act` of action `CRIME`, `seat`
    /// the criminal. Appended.
    CommitsCrime,
    /// A dungeon room's ability (CR 309.4): never heard from the event stream; the
    /// engine pends it as the venture marker moves into the room
    /// (`gx-core::trigger::room`). Appended.
    Room,
    /// A copy of a spell is put on the stack (CR 707.10): a `CopyStack` row of
    /// a spell, never of an ability; `seat` is the copy's controller. Appended.
    CopiesSpell,
    /// A door of this Room is unlocked (CR 709.5h), also as the Room enters
    /// with a cast half: never heard from the event stream; the engine pends
    /// it from the unlock (`gx-core::trigger::door`). Appended.
    Unlock,
    /// This Room becomes fully unlocked (CR 709.5i): pended like [`On::Unlock`]
    /// when the last locked door opens, or both open together. Appended.
    FullyUnlock,
    /// A player gets energy (CR 107.14, 122.1): an `AddCounters` row of the
    /// energy seat counter with a positive amount, `seat` the player. Appended.
    GetsEnergy,
    /// Day becomes night or night becomes day (CR 732.1, 603.2): a `SetFace` of change
    /// `DAY_NIGHT` from one of the two, never from neither. Appended.
    DayNightChanges,
    /// Control of a permanent changes (CR 603.10d): a `ControlChange` row;
    /// looks back when matching control loss. Appended.
    ControlChange,
    /// A permanent becomes monstrous (CR 701.37a, 603.2): a `Designate` row of
    /// `MONSTROUS` on an object (`seat == SEAT_NONE`). Appended.
    BecomesMonstrous,
    /// A permanent completes a connive (CR 701.50f, 603.2): an `Act` row of
    /// action `CONNIVED`, `a` the permanent and `seat` its controller. Appended.
    Connives,
    /// A player creates a token on the battlefield (CR 111.2, 603.2): a
    /// `ZoneMove` with `Cause::Create` and `CREATE_TOKEN`, matched post-batch
    /// for the creator seat, never on a resolved spell copy (CR 608.3f,
    /// 707.10f). Appended.
    CreatesToken,
    /// Linked trigger for a creature's own optional attack exert cost
    /// (CR 701.43d, 607.2h): never heard from the event stream; pended directly
    /// when that optional cost is paid. Appended.
    ExertAttack,
    /// A player exerts a permanent (CR 701.43, 603.2): an `Act` row of action
    /// `EXERTED`, `a` the permanent and `seat` the exerting player. Appended.
    Exerts,
    /// A creature fights (CR 701.14a, 603.2): an `Act` row of action `FOUGHT`,
    /// `a` the creature and `seat` its controller. Appended.
    Fights,
    /// A Vehicle becomes crewed (CR 702.122e, 603.2): an `Act` row of action
    /// `CREWED`, `a` the Vehicle and `seat` its controller. Appended.
    Crewed,
    /// A player's mana spent to cast spells this turn reaches `n` (CR 700.14):
    /// an `Act` of action `EXPEND` whose total passes from below `n` to at
    /// least `n`; `seat` the spender. Appended.
    Expend(u8),
    /// A player faces a dilemma (CR 700.17, 603.2): they choose one or more
    /// modes for a spell or ability, as an `Act` row of action `DILEMMA`;
    /// `seat` the chooser, who is not always the controller (CR 700.2e).
    /// Appended.
    Dilemma,
    /// A permanent phases in (CR 702.26a, 702.26c, 603.10): a `PhaseIn` row;
    /// does not look back in time. Appended.
    PhasesIn,
    /// A player scries (CR 701.22d, 603.2): an `Act` row of action `SCRIED`,
    /// `seat` the player. Appended.
    Scries,
    /// A player surveils (CR 701.25d, 603.2): an `Act` row of action
    /// `SURVEILED`, `seat` the player. Appended.
    Surveils,
    /// A permanent explores (CR 701.44b, 603.2): an `Act` row of action
    /// `EXPLORED`, `a` the permanent and `seat` its controller. Appended.
    Explores,
    /// A player amasses (CR 701.47b, 603.2): an `Act` row of action `AMASSED`,
    /// `seat` the player. Appended.
    Amasses,
    /// A creature exploits a creature (CR 702.110b, 603.2): an `Act` row of
    /// action `EXPLOITED`, `a` the creature with exploit, `b` the creature
    /// sacrificed and `seat` the controller of the exploit ability. It looks
    /// back: a creature that exploits itself has exploited a creature. Appended.
    Exploits,
    /// A player plays a land (CR 305.1, 603.2): the land's `ZoneMove` whose cause is
    /// `Play`, `seat` the player. Appended.
    PlaysLand,
    /// A permanent becomes untapped (CR 701.26b): an `Untap` row, which a stun
    /// counter removed instead (CR 122.1d) never makes. Appended.
    Untapped,
    /// One or more counters of the kind with this counter-pool id are put on a permanent
    /// (CR 122.6, 603.2): an `AddCounters` row of an object, `seat` the player who puts them.
    /// [`On::ANY_COUNTER`] hears every kind. Most +1/+1 and -1/-1 rows ride on [`On::Enter`] (`gx-compile::layout::counters`). Appended.
    Counter(u8),
    /// A permanent leaves the battlefield for any zone but a graveyard, "without dying" (CR 603.6c,
    /// 700.4). Appended.
    LeaveAlive,
    /// A card in exile becomes plotted (CR 702.170a, 702.170d): the `LinkSet` row that writes its plot
    /// mark, for the special action and for an effect alike. Appended.
    Plotted,
    /// A creature enters attacking (CR 508.4): the `DeclareAttacker` row, marked entered, that follows
    /// its entry. A declared attacker is no such event, and an entered one never "attacks". Appended.
    EntersAttacking,
    /// An action a player may take with this card in their opening hand (CR 103.6): never heard from
    /// the event stream; the engine offers it once the mulligans are over
    /// (`gx-core::control::game::opening`). `0` begins the game with the card on the battlefield,
    /// `1` reveals it, and the row's routine runs at once, off the stack. Appended.
    OpeningHand(u8),
    /// A player mills a card (CR 701.17a): a `ZoneMove` whose cause is a mill, one for each card, to
    /// whatever zone a replacement sends it (CR 701.17c); the player is the card's owner. Appended.
    Mills,
    /// A player becomes the target of a spell or ability (CR 115.1, 601.2c, 603.3d): an `Act` of action
    /// `PLAYER_TARGETED`, one per targeted player; the row's seat relation is the targeted player's, and
    /// "that spell or ability" the one member of its group. Appended.
    PlayerBecomesTarget,
    /// A player activates an ability (CR 602.2): an `Act` of action `ACTIVATED`; which abilities it hears is
    /// [`ability_sort`]'s word. The seat relation is the player's, the filter reads
    /// the ability's source (CR 113.7a), and "that ability" is the one member of its group. Appended.
    Activated(u8),
    /// A player proliferates (CR 701.34a): an `Act` of action `PROLIFERATED`. Appended.
    Proliferates,
    /// A player completes a dungeon (CR 309.7): the `Designate` that counts it. Appended.
    CompletesDungeon,
    /// A player shuffles their library (CR 701.24a): the `Shuffle` of it, whatever is in it. Appended.
    Shuffles,
    /// A player wins a coin flip (CR 705.2): the `Chance` of a coin that was called and came up as called. Appended.
    WinsFlip,
    /// An object becomes attached to a permanent (CR 701.3a): its `Attach`. The subject is what is attached, the
    /// other object of the event what it is attached to. Appended.
    Attached,
    /// An object does the act of this `act_kind`, one of [`acts_on`] (CR 702.122b, 702.154c, 702.171c): an `Act`
    /// whose subject is that object, and whose other object is the one it does it to, if any. Appended.
    ObjectActs(u8),
    /// A player or an object gets this designation, which it did not have (CR 726.1, 702.112b): the `Designate` of it,
    /// by the seat relation for a player's. Appended.
    Designated(u8),
    /// A player plays a land from a zone of this mask (`static_cond::zone_bit`), as [`On::PlaysLand`]; the
    /// bit of the hand is another player's hand, never their own (CR 305.1, 400.1). Appended.
    PlaysLandFrom(u8),
    /// A player does the act of this `act_kind`, one from 23 on (CR 603.2): the `Act` row that
    /// [`crate::enter::DESIGNATE_ACT`] records, `seat` the player and `b` its amount. Appended.
    Acts(u8),
    /// A player rolls a die (CR 706.1): its `Chance`, one for each die, with the result as the amount (CR 706.2).
    /// Appended.
    RollsDie,
    /// A creature mutates (CR 702.140d): a `SetFace` of change `MERGE`, on the permanent. Appended.
    Mutates,
}

/// The designations of [`On::Designated`], with the ids of `gx-state` (held equal by `gx-scenario`).
pub mod designated {
    /// The monarch (CR 726.1).
    pub const MONARCH: u8 = 0;
    /// Renowned (CR 702.112b).
    pub const RENOWNED: u8 = 13;
    /// Saddled (CR 702.171b): heard as the permanent becomes so, not while it is.
    pub const SADDLED: u8 = 54;
}

/// The action ids of [`On::ObjectActs`], those of `gx_state::event::emit::act_kind` (held equal by `gx-core`).
pub mod acts_on {
    /// It crews a Vehicle (CR 702.122b).
    pub const CREWS: u8 = 32;
    /// It saddles a permanent (CR 702.171c).
    pub const SADDLES: u8 = 33;
    /// It enlists a creature (CR 702.154c).
    pub const ENLISTS: u8 = 34;
    /// It has its controller reveal the first card they drew in a turn (CR 607.2d).
    pub const REVEALS_DRAWN: u8 = 38;
    /// Its controller uses its permission to play a card (CR 603.12).
    pub const PERMISSION_USED: u8 = 47;
    /// It evolves (CR 702.100b): an act on no other object.
    pub const EVOLVED: u8 = 25;
    /// It, an Attraction, is visited (CR 701.52a, 702.159a): an act on no other object.
    pub const VISITED: u8 = 40;
    /// Its owner puts a sticker on it (CR 123.3): an act on no other object, as the next three.
    pub const STICKERED: u8 = 43;
    /// A name sticker.
    pub const NAME_STICKERED: u8 = 44;
    /// An art sticker.
    pub const ART_STICKERED: u8 = 45;
    /// An ability sticker.
    pub const ABILITY_STICKERED: u8 = 46;
}

/// Sorts of activated abilities (`Program::ability_sort`), 0 for one nothing names, and the word of
/// [`On::Activated`] and of a cost change ([`crate::costmod::CostMod::which`]): the sort it hears, 0 for any, with
/// [`ability_sort::MANA`] when it hears mana abilities.
pub mod ability_sort {
    /// A loyalty ability (CR 606.1): read from its cost, never what `Program::ability_sort` gives.
    pub const LOYALTY: u8 = 1;
    /// Boast (CR 702.142a).
    pub const BOAST: u8 = 2;
    /// Exhaust (CR 702.177a).
    pub const EXHAUST: u8 = 3;
    /// Power-up (CR 702.193a).
    pub const POWER_UP: u8 = 4;
    /// Outlast (CR 702.107a).
    pub const OUTLAST: u8 = 5;
    /// Equip (CR 702.6a).
    pub const EQUIP: u8 = 6;
    /// Gaining a level of a Class (CR 717.2a): an ability no trigger names.
    pub const CLASS_LEVEL: u8 = 8;
    /// A mana ability with `{T}` in its cost that made mana (CR 106.12a): seen as it resolves, never what
    /// `Program::ability_sort` gives.
    pub const TAPPED_FOR_MANA: u8 = 7;
    /// Ninjutsu, commander ninjutsu among it (CR 702.49a, 702.49d).
    pub const NINJUTSU: u8 = 9;
    /// Plotting a card from a hand (CR 116.2k, 702.170a): a special action, so only a cost change that names it hears it.
    pub const PLOT: u8 = 10;
    /// Unlocking a door (CR 116.2m, 709.5e): a special action too.
    pub const UNLOCK: u8 = 11;
    /// An ability that says it can't be copied (CR 101.2, 707.10): no trigger and no cost change names it.
    pub const UNCOPIABLE: u8 = 12;
    /// On a row, the ability is a mana ability (CR 605.1a); on a trigger, it hears those too.
    pub const MANA: u8 = 0x80;

    /// Whether a trigger or a cost change with the word `want` hears an ability with the word `is`. A tap for mana that made
    /// some is a row of its own beside the activation, so only a trigger that names it hears it.
    #[must_use]
    pub const fn hears(want: u8, is: u8) -> bool {
        let any = want & !MANA == 0 && !matches!(is & !MANA, TAPPED_FOR_MANA | PLOT | UNLOCK);
        (is & MANA == 0 || want & MANA != 0) && (any || want & !MANA == is & !MANA)
    }
}

impl On {
    /// The kind of an [`On::Counter`] row that hears counters of every kind (no kind has the id 0).
    pub const ANY_COUNTER: u8 = 0;

    /// The event leaves the battlefield or unattaches by leaving, so the
    /// ability looks back in time (CR 603.10a, 603.10c): it is matched against
    /// the state before the event. [`On::ToGraveyard`] is not listed: a card put
    /// into a graveyard from anywhere is not a leaves-the-battlefield ability
    /// (CR 603.6c), so it is matched against the state after the event.
    pub const fn looks_back(self) -> bool {
        use crate::static_cond::zone_bit::{ALL, BATTLEFIELD, GRAVEYARD};
        // CR 603.6c, 603.10a: "put into exile from anywhere" is no leaves-the-battlefield ability;
        // exile from graveyards and/or the battlefield looks back, and moves into a hand or
        // library look back when the moved object was in a public zone (checked per-event in
        // `gx-core::trigger::observe`).
        if let Self::ToExile(from) = self {
            return from != ALL && from & (BATTLEFIELD | GRAVEYARD) != 0;
        }
        matches!(
            self,
            Self::Die
                | Self::Leave
                | Self::LeaveAlive
                | Self::LeaveToHand
                | Self::LeaveToCommand
                | Self::ToHand(_)
                | Self::ToLibrary(_)
                | Self::Unattached
                | Self::Countered
                | Self::PlayerLoses
                | Self::PhasesOut
                | Self::Sacrifice
                | Self::LeaveGraveyard
                // CR 732.1: it reads the designation the batch changes, as it was.
                | Self::DayNightChanges
                // CR 603.10d: control-loss triggers look back to the prior controller.
                | Self::ControlChange
                // CR 702.110b: the exploiter may be the creature sacrificed.
                | Self::Exploits
        )
    }

    /// Whether this is the row for the day and night designation changing.
    pub const fn hears_day_night(self) -> bool {
        matches!(self, Self::DayNightChanges)
    }

    /// A look-back whose event is a zone move of its subject (CR 603.10a).
    pub const fn moves_subject(self) -> bool {
        self.looks_back()
            && !matches!(
                self,
                Self::Unattached
                    | Self::PlayerLoses
                    | Self::PhasesOut
                    | Self::DayNightChanges
                    | Self::ControlChange
                    | Self::Exploits
            )
    }
}

pub mod seat;

/// Which object a trigger's event must name, relative to its source
/// (CR 109.2, 603.6a).
pub mod this;

mod cond_row;
pub use cond_row::{
    ATTACKS_TURN, BECAME_TAPPED, BLOCKED, Cond, DONE_THIS_TURN, GOT_CHARGE, GOT_COUNTER,
    GOT_PLUS_ONE, TARGETED_TURN, WAS_BLOCKED, WAS_VISITED, first_tapped, first_targeted,
    first_time, mana_spent, obj_turn_nth, tally_nth, turn_history,
};

pub mod tally;

/// Where the fields of an exile-and-play permission sit in its packed words.
pub mod impulse_bits;

/// [`Cond`] kinds.
pub mod cond;
/// The ops of a condition the trigger row runs itself ([`cond::TESTED`]).
pub mod tested;

pub use idle::only_acts;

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

/// A triggered ability's target count read from the game (CR 603.3d, 601.2c):
/// the word's first target, the routine's ops `from..to` that compute the
/// count into register `reg`. The word's places at or past it are not asked.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CountRead {
    /// The first target of the word, [`CountRead::MODES`] for the number of modes.
    pub start: u8,
    /// The first op that computes the count.
    pub from: u16,
    /// One past the last.
    pub to: u16,
    /// The register they leave it in.
    pub reg: u8,
    /// Whether the word takes no fewer: a triggered ability with too few to choose is removed (CR 603.3d).
    pub exact: bool,
}

impl CountRead {
    /// The `start` of a count that is the most modes a trigger chooses (CR 603.3c, 700.2).
    pub const MODES: u8 = u8::MAX;
}

/// The most triggered abilities a face lists (`gx-view::trig_index` asks
/// for abilities 0 to this minus 1). A program serving more than eight to a
/// card packs the rest of its routine ids apart (`gx-bench::real::windows`;
/// owner decision 12-15, #3495).
pub const MAX_TRIGGERS: u8 = 12;

/// The most activated abilities a face prints: a mana ability of any colour is five (CR 106.1b, 602.1). One card
/// lists more than eight only with more than two of those. `gx-compile::layout`, `gx-view::act_sets` and
/// `gx-bench::real::windows` read this number.
pub const MAX_ABILITIES: u8 = 12;

/// [`Ability::identity`] of the ability that adds no mana: offered only to a
/// seat whose commander identity has no colour or is undefined, beside the
/// per-colour abilities (CR 106.5, 903.4f). No colour bit.
pub const IDENTITY_NONE: u8 = 0x80;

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
    /// spell field `cost` is unused, `additional` holds no mana but [`Self::priced`], [`Self::cut_left`] and
    /// [`Self::place`],
    /// and `timing` is `Sorcery` for an ability activated only as a sorcery (CR 602.5d).
    pub effect: Spell<'a>,
    /// Its cost parts past mana and `{T}`, paid in the `Activate` frame's
    /// cost stage under its undo mark (CR 602.2b, 601.2h); empty for most.
    pub costs: &'a [Leg],
    /// The colour bit, WUBRG, this mana ability needs in its controller's
    /// commander identity (CR 903.4f); 0 for none, [`IDENTITY_NONE`] for
    /// the ability that stands for an identity with no colour.
    pub identity: u8,
    /// The zone it is activated from; 0, the battlefield, for every ability
    /// but a scoped one such as cycling (CR 702.29), which a hand lists.
    pub zone: u8,
    /// Any player may activate it, not only its controller; the activator
    /// pays and controls it (CR 602.2, 602.2a, 113.8).
    pub any_player: bool,
}

/// What is known of the changes that other objects make in the cost of an [`Ability`] (CR 601.2f, 602.2b;
/// [`crate::costmod::flag::ABILITIES`]), in [`Ability::priced`].
pub mod priced {
    /// The program has such changes, and none has been counted in [`super::Ability::cost`] yet.
    pub const OPEN: u8 = 1;
    /// Counted, and one of them asks about the target: it comes off once that is known.
    pub const BY_TARGET: u8 = 2;
    /// Counted, and the cost had mana in it before: a payment of `{0}` is left of it (CR 118.5).
    pub const HAD_MANA: u8 = 4;
}

impl Ability<'_> {
    /// Whether it is a cycling ability (CR 702.29a): bit 7 of [`zone`](Self::zone).
    #[must_use]
    pub const fn cycles(&self) -> bool {
        self.zone & 1 << 7 != 0
    }

    /// The bits of [`priced`]; 0 in a program where nothing changes the cost of an ability.
    #[inline]
    #[must_use]
    pub const fn priced(&self) -> u8 {
        self.effect.additional[0]
    }

    /// The same ability with other bits of [`priced`].
    #[inline]
    #[must_use]
    pub const fn with_priced(mut self, bits: u8) -> Self {
        self.effect.additional[0] = bits;
        self.effect.additional[1] = 0;
        self.effect.additional[3] = 0;
        self.effect.additional[4] = 0;
        self
    }

    /// Its place on its source, counted from 1, where an effect gave it: two equal ones that one permanent was given
    /// are told apart by it (CR 113.2c, 602.5c). 0 for a printed one.
    #[inline]
    #[must_use]
    pub const fn place(&self) -> u8 {
        self.effect.additional[2]
    }

    /// The same ability at another [`Self::place`].
    #[inline]
    #[must_use]
    pub const fn at_place(mut self, n: u8) -> Self {
        self.effect.additional[2] = n;
        self
    }

    /// The generic mana that such changes take off beyond what [`Self::cost`] had of it: it comes off the mana
    /// that X adds (CR 107.3a, 601.2f).
    #[inline]
    #[must_use]
    pub const fn cut_left(&self) -> u8 {
        self.effect.additional[1]
    }

    /// The same ability with another [`Self::cut_left`].
    #[inline]
    #[must_use]
    pub const fn with_cut_left(mut self, n: u8) -> Self {
        self.effect.additional[1] = n;
        self
    }

    /// The floor of a reduction with one (CR 601.2f): 0 for none.
    #[inline]
    #[must_use]
    pub const fn floor(&self) -> u8 {
        self.effect.additional[3]
    }

    /// The same ability at another [`Self::floor`].
    #[inline]
    #[must_use]
    pub const fn with_floor(mut self, n: u8) -> Self {
        self.effect.additional[3] = n;
        self
    }

    /// The reduction with a floor that did not come off [`Self::cost`] and is left to the mana that is added
    /// later, by X or by the ability's own text (CR 107.3a, 601.2f).
    #[inline]
    #[must_use]
    pub const fn floor_cut(&self) -> u8 {
        self.effect.additional[4]
    }

    /// The same ability at another [`Self::floor_cut`].
    #[inline]
    #[must_use]
    pub const fn with_floor_cut(mut self, n: u8) -> Self {
        self.effect.additional[4] = n;
        self
    }

    /// How many symbols of its cost are hybrid ones, which take mana however they are paid (CR 107.4e, 601.2f);
    /// a Phyrexian one may be paid with life and is not counted (CR 107.4f).
    #[must_use]
    pub fn hybrids(&self) -> usize {
        self.costs
            .iter()
            .filter(|l| {
                l.kind == leg::FLEX_PIP
                    && matches!(
                        FlexPip::unpack(l.n).kind,
                        FlexKind::Hybrid | FlexKind::TwoGeneric
                    )
            })
            .count()
    }

    /// The generic mana `added` more to [`Self::cost`] after its carried reductions, the floor met by the
    /// whole mana cost and never above what the cost has (CR 107.3a, 601.2f).
    fn carried(&self, added: usize) -> usize {
        let base = usize::from(self.cost[GENERIC]);
        let typed = typed_mana(&self.cost) + self.hybrids();
        let mut total = base.saturating_add(added);
        let floored = usize::from(self.floor_cut());
        if floored != 0 {
            let after = total.saturating_sub(floored);
            let mut kept = after;
            if self.floor() > 0 {
                let need = usize::from(self.floor()).saturating_sub(typed);
                kept = kept.max(need.min(total));
            }
            total = kept;
        }
        total.saturating_sub(usize::from(self.cut_left()))
    }

    /// What is left of `n` generic mana that is added to [`Self::cost`], by X or by the ability's own text, once
    /// [`Self::cut_left`] and [`Self::floor_cut`] are off it (CR 107.3a, 601.2f).
    #[inline]
    #[must_use]
    pub fn after_cut(&self, n: u8) -> u8 {
        let base = usize::from(self.cost[GENERIC]);
        let total = self.carried(usize::from(n));
        u8::try_from(total.saturating_sub(base)).unwrap_or(u8::MAX)
    }

    /// The word that an ability's `effect.additional` is for the bits `bits` of [`priced`].
    #[inline]
    #[must_use]
    pub const fn priced_word(bits: u8) -> Pips {
        [bits, 0, 0, 0, 0, 0, 0, 0]
    }

    /// Whether anything of it is linked to another ability of its card ([`Spell::is_linked`]).
    #[must_use]
    pub fn is_linked(&self) -> bool {
        self.effect.is_linked()
    }

    /// Whether a target is asked for a card exiled with its source or for what was chosen for it.
    #[must_use]
    pub fn targets_linked(&self) -> bool {
        self.effect.targets_linked()
    }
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

impl Leg {
    /// What its kind is ([`crate::part`]).
    #[inline]
    #[must_use]
    pub fn part(&self) -> crate::part::Part {
        crate::part::of(self.kind)
    }

    /// How many objects it takes by pick, whatever else its number says.
    #[inline]
    #[must_use]
    pub fn picks(&self) -> u16 {
        self.part().picks(self.n)
    }
}

/// [`Leg`] kinds.
pub mod leg {
    /// Discard `n` cards that pass the filter, each a `Choose` decision
    /// (CR 701.9a).
    pub use crate::part::DISCARD;
    /// Activate only as an instant (CR 602.5e): only when the controller has
    /// priority, so never offered while paying a cost (CR 605.3a).
    pub use crate::part::INSTANT_ONLY;
    /// Pay `n` life (CR 119.4).
    pub use crate::part::LIFE;
    /// Put `n` loyalty counters on the source (CR 606.2, 606.4; `+N`, or `0`
    /// when `n == 0`), enforcing CR 606.3 timing and once-per-turn-per-permanent
    /// activation.
    pub use crate::part::LOYALTY_ADD;
    /// Remove `n` loyalty counters from the source (CR 606.2, 606.4, 606.6;
    /// `-N`), requiring at least `n` loyalty counters and enforcing CR 606.3.
    pub use crate::part::LOYALTY_REMOVE;
    /// Activate only once each turn per permanent (CR 602.5b): tracked per
    /// object and ability, persisting across controller changes.
    pub use crate::part::ONCE_PER_TURN;
    /// Activate only if the activator controls at least `n` permanents that
    /// pass `filter` (CR 602.1b, 602.5; `n == 0` means 1): never paid,
    /// checked when the ability is offered; the cost stage passes it by,
    /// as the restriction applies to beginning the activation only.
    pub use crate::part::REQUIRES_CONTROL;
    /// Sacrifice `n` permanents the activator controls that pass the
    /// filter, each a `Choose` decision (CR 701.21a).
    pub use crate::part::SACRIFICE;
    /// [`SACRIFICE`] of permanents other than the source (CR 109.2).
    pub use crate::part::SACRIFICE_OTHER;
    /// Sacrifice the source (CR 701.21a).
    pub use crate::part::SACRIFICE_SELF;
    /// Set in the `n` of a [`REQUIRES_CONTROL`] leg that tests the activator's
    /// life instead of their permanents: activate only if their life total is
    /// at least `n & 0x7FFF` greater than their starting life total (CR
    /// 602.5b, 903.7, 119.1). The filter is unused.
    pub const LIFE_ABOVE_START: u16 = 0x8000;
    /// Set in the `n` of a [`REQUIRES_CONTROL`] leg that tests the turn:
    /// activate only during the activator's turn, while they are the active
    /// player (CR 602.5b, 102.1). With [`YOUR_UPKEEP`] in `n` the step must
    /// also be the upkeep. The rest of `n` and the filter are unused.
    pub const YOUR_TURN: u16 = 0x4000;
    /// With [`YOUR_TURN`]: the step cursor must be the upkeep too, "activate
    /// only during your upkeep" (CR 602.5b, 503.1).
    pub const YOUR_UPKEEP: u16 = 0x0001;
    /// With [`YOUR_TURN`]: test the timing window in `n & 0x007F`
    /// (`crate::casting::combat_window`; CR 506.8, 506.8g).
    pub const COMBAT_WINDOW: u16 = 0x0080;
    /// With [`YOUR_TURN`]: only while the activator is not the active player, "activate only if
    /// it's not your turn" (CR 602.5b), which holds too while there is none (CR 800.4j).
    pub const NOT_YOURS: u16 = 0x0002;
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
    /// Set in the `n` of a [`REQUIRES_CONTROL`] leg alongside
    /// [`SOURCE_MATCHES`] for a boast ability (CR 702.142a): activates only if
    /// the source attacked this turn (tested by the leg's filter), and tagged
    /// so keyword cost reductions scope to boast abilities.
    pub const BOAST: u16 = 0x0001;
    /// Set in the `n` of a [`REQUIRES_CONTROL`] leg alongside
    /// [`SOURCE_MATCHES`]: the permanent the source is attached to, not the
    /// source, must be untapped (CR 602.5, 303.4b, 701.26a). The filter is
    /// unused.
    pub const HOST_UNTAPPED: u16 = 0x0002;
    /// Set in the `n` of a [`REQUIRES_CONTROL`] leg that tests max speed:
    /// activate only if the activator has max speed (`speed >= 4`, CR 702.178a,
    /// 702.179e, 602.5). The rest of `n`, but the bits of [`BLESSING`] and [`DUNGEON`], and the filter are unused.
    pub const MAX_SPEED: u16 = 0x0100;
    /// With [`MAX_SPEED`]: activate only if the activator has the city's blessing instead (CR
    /// 702.131c, 602.5b).
    pub const BLESSING: u16 = 0x0001;
    /// With [`MAX_SPEED`]: activate only if the activator has completed a dungeon instead (CR 309.7,
    /// 602.5).
    pub const DUNGEON: u16 = 0x0002;
    /// Put `n & 0xFF` counters of the kind `n >> 8` on the source as a cost (CR
    /// 118.3, 602.2b), in the cost stage under the activation's undo mark
    /// (`gx-core::control::activate::costs::counters`).
    pub use crate::part::ADD_COUNTERS_SELF;
    /// Discard `n` cards at random (CR 701.9b): each a random pick over the
    /// activator's hand, no decision; unpayable with fewer cards in hand.
    pub use crate::part::DISCARD_RANDOM;
    /// One hybrid or Phyrexian symbol of the mana cost (CR 107.4e, 107.4f),
    /// `n` its [`super::FlexPip::pack`]: the activator announces how it pays
    /// it before the total is locked (CR 602.2b, 601.2b, 601.2f, 118.13);
    /// a mana option joins the total, the life option is paid in the cost
    /// stage (CR 119.4). The legs keep the symbols' printed order.
    pub use crate::part::FLEX_PIP;
    /// Pay life equal to the number of colours in the activator's commanders'
    /// colour identity (CR 903.4, 119.4); unpayable when the activator has no
    /// commander (CR 903.4f). `n` unused.
    pub use crate::part::LIFE_IDENTITY;
    /// Not paid: the ability costs less mana, or more with [`MORE`], by the number its own routine
    /// counts (CR 601.2f, 118.7): the ops from op `n & CHANGE_AT`, behind the routine's end, to the
    /// last leave it in register 0. The mana is generic, or of the type [`CHANGE_TYPE`] names. Counted once, when the total is determined
    /// (`gx-core::control::activate::costs::reduce`).
    pub use crate::part::MANA_CHANGE;
    /// Return `n` permanents the activator controls that pass the filter to
    /// their owners' hands as a cost, each a `Choose` decision (CR 118.3,
    /// 602.2b), `n` of them (`gx-core::control::activate::costs::moved`).
    pub use crate::part::MOVE;
    /// [`MOVE`], to exile (CR 118.3, 406.2).
    pub use crate::part::MOVE_EXILE;
    /// The bit of a [`MANA_CHANGE`]'s `n` that says that the ability costs more.
    pub const MORE: u16 = 1 << 15;
    /// The bits of a [`MANA_CHANGE`]'s `n` for the type of the mana: 0 is generic mana, else one more than
    /// its place in [`Pips`](super::Pips).
    pub const CHANGE_TYPE: u16 = 7 << 12;
    /// The bit of a [`MANA_CHANGE`]'s `n` for a number that asks about the ability's first target, which it
    /// finds in register 0 (CR 601.2c, 601.2f).
    pub const CHANGE_BY_TARGET: u16 = 1 << 11;
    /// The bits of a [`MANA_CHANGE`]'s `n` that say where its number is counted.
    pub const CHANGE_AT: u16 = CHANGE_BY_TARGET - 1;
    /// Not paid: a power-up ability costs less by its source's own mana cost, type by type, while
    /// the source entered this turn (CR 702.193a, 702.193b). `n` and the filter are unused.
    pub use crate::part::LESS_BY_OWN_COST;
    /// Remove `n & 0xFF` counters of the kind `n >> 8` from the source as a
    /// cost (CR 118.3, 602.2b, 122.6); unpayable while it has fewer.
    pub use crate::part::REMOVE_COUNTERS_SELF;
    /// Never paid: activate only if the activator controls at least `n`
    /// permanents that pass the filter and share one name (CR 602.5b,
    /// 201.2).
    pub use crate::part::REQUIRES_SAME_NAME;
    /// [`SACRIFICE_OTHER`] of exactly one permanent; its power as it is
    /// sacrificed (layer 7, its last-known power, CR 608.2h) becomes the
    /// ability's X (CR 400.7j: the effect finds what the cost moved); a
    /// negative power is 0 (CR 107.1b). `n` must be 1.
    pub use crate::part::SACRIFICE_OTHER_POWER;
    /// Tap any number of untapped creatures other than the source, controlled
    /// by the activator and passing `filter`, whose total power is at least
    /// `n` (CR 702.122a crew, 702.171a saddle): each pick is a `Choose`
    /// decision, and the activator may stop once the total is reached. No
    /// summoning sickness test (CR 302.6).
    pub use crate::part::TAP_POWER;
    /// Tap `n` untapped permanents the activator controls that pass
    /// `filter`, each a `Choose` decision (CR 602.2b): the source counts
    /// when it passes the filter, unless the filter itself excludes it (an
    /// "another" leg, CR 109.2). The tap is a cost, so no summoning
    /// sickness test applies even to a creature (CR 302.6, 602.5a).
    pub use crate::part::TAP_UNTAPPED;
    /// The mana cost's `{X}`, `n` the number of `{X}` symbols (CR 107.3a,
    /// 107.3k): announced before the total is locked (CR 602.2b, 601.2b),
    /// added `n` times to the generic part; never paid in the cost stage. Bits 8 to 15 of an activated
    /// ability's leg are the least X ([`crate::spell_legs::least_x`]).
    pub use crate::part::X_MANA;
}
