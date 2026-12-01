//! The program input `ce` and `chars` read: base faces, static abilities and
//! layer parts (06 "Algorithms"; 02 owns the full `Face`, routine and filter
//! records, which gx-prog does not hold yet).
//!
//! [`Program`] is the narrow read the layer walk needs. A card definition
//! table implements it; tests implement it over hand-built arrays. A layer
//! part is one layer's effect of one routine part: its layer code, what it
//! does ([`Op`]) and whom it affects ([`Filter`]).

/// Layer and sublayer codes (06 "Layers and sublayers", CR 613.1, 613.4),
/// the `layer` byte of `CeRecord` and `CeEntry`, in walk order.
pub mod layer {
    /// 1a: copy effects (CR 613.2a; 11 "Sublayers 1a and 1b").
    pub const L1A: u8 = 1;
    /// 1b: face-down profiles (CR 613.2b). Not built.
    pub const L1B: u8 = 2;
    /// 2: control (CR 613.1b).
    pub const L2: u8 = 3;
    /// 3: text (CR 613.1c). Not built.
    pub const L3: u8 = 4;
    /// 4: types (CR 613.1d).
    pub const L4: u8 = 5;
    /// 5: colours (CR 613.1e).
    pub const L5: u8 = 6;
    /// 6: abilities (CR 613.1f).
    pub const L6: u8 = 7;
    /// 7a: characteristic-defining P/T (CR 613.4a).
    pub const L7A: u8 = 8;
    /// 7b: set P/T (CR 613.4b).
    pub const L7B: u8 = 9;
    /// 7c: modify P/T (CR 613.4c).
    pub const L7C: u8 = 10;
    /// 7d: switch P/T (CR 613.4d).
    pub const L7D: u8 = 11;
    /// Player effects (CR 613.10). Not built.
    pub const PLAYER: u8 = 12;
    /// Rules effects (CR 613.11): the walk's last sweep, run when the
    /// program has a rule (`Program::has_rules`).
    pub const RULES: u8 = 13;
    /// Every layer the walk runs, in order.
    /// Player effects join it when they are built (F18).
    pub const WALK: [u8; 8] = [L2, L4, L5, L6, L7A, L7B, L7C, L7D];
    /// Whether the walk applies parts of this layer (1b and 3 are not
    /// built as entries: 1b is the store's face-down profile, 11).
    /// 1a runs before [`WALK`], over the leading entries only (they sort
    /// first), so a game with no copy effect pays one entry read.
    pub const fn built(l: u8) -> bool {
        matches!(l, L1A | L2 | L4 | L5 | L6 | L7A | L7B | L7C | L7D | RULES)
    }
}

/// What a layer part does to an object's working characteristics.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Op {
    /// Layer 2: the controller becomes `arg` (a seat), or the effect's
    /// controller when `arg` is [`Part::EFFECT_CONTROLLER`].
    Control,
    /// Layer 4: add the card types in `arg`'s low 16 bits.
    AddTypes,
    /// Layer 4: the card types become `arg`'s low 16 bits.
    SetTypes,
    /// Layer 4: remove the card types in `arg`.
    RemoveTypes,
    /// Layer 4: add the subtype ids packed in `arg`, 16 bits each, 0 an
    /// empty cell (CR 613.1d, 205.3).
    AddSubtypes,
    /// Layer 4: remove the subtype ids packed in `arg`.
    RemoveSubtypes,
    /// Layer 4: the subtypes become the ids packed in `arg` (CR 205.1a).
    SetSubtypes,
    /// Layer 5: add the colours in `arg`.
    AddColors,
    /// Layer 5: the colours become `arg`.
    SetColors,
    /// Layer 6: gain the keywords in `arg` (48 bits).
    AddKeywords,
    /// Layer 6: lose the keywords in `arg`.
    RemoveKeywords,
    /// Layer 6: lose all abilities (statics too, CR 613.6).
    RemoveAll,
    /// Layers 7a, 7b: power and toughness become `p`, `t`.
    SetPt,
    /// Layer 7c: power and toughness change by `p`, `t`.
    ModPt,
    /// Layer 7d: switch power and toughness.
    Switch,
    /// Rules effects (CR 613.11): the rule bits in `arg`'s low three bits
    /// (`ch_flag::CANT_ATTACK` and the others, shifted down by four).
    Rule,
    /// Layer 1a: the copiable values become the `CopyVal` in the record's
    /// `regs` (`regs[0]` the card, `regs[1]` face | patch << 8; CR 707.2,
    /// 613.2a). A face-down member keeps its profile (708.10).
    Copy,
}

/// Whom a part affects (02's filter, cut down to what the walk tests).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Filter {
    /// Only the source itself (an aura's or a CDA's object is its own scope).
    pub self_only: bool,
    /// Card types the object must have one of (0: any).
    pub types_any: u16,
    /// Controller relation to the effect's controller.
    pub ctl: Rel,
    /// Excludes the source ("other creatures").
    pub other: bool,
    /// The object the source is attached to ("enchanted", "equipped";
    /// CR 301.5f, 303.4m): the scope is the source's attached-to link.
    pub attached: bool,
}

impl Filter {
    /// The source only.
    pub const SELF: Self = Self {
        self_only: true,
        types_any: 0,
        ctl: Rel::Any,
        other: false,
        attached: false,
    };
    /// The object the source is attached to.
    pub const ATTACHED: Self = Self {
        self_only: false,
        types_any: 0,
        ctl: Rel::Any,
        other: false,
        attached: true,
    };
}

/// A controller relation.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Rel {
    /// Anyone's.
    Any,
    /// The effect's controller's.
    You,
    /// An opponent's.
    Opponent,
}

/// One layer part (06: one `CeEntry` per part).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Part {
    /// Its layer code ([`layer`]).
    pub layer: u8,
    /// What it does.
    pub op: Op,
    /// Types, colours, keywords or a seat.
    pub arg: u64,
    /// Power operand.
    pub p: i16,
    /// Toughness operand.
    pub t: i16,
    /// Read `p`, `t` (or a seat) from the record's `regs` (CR 611.2d).
    pub from_regs: bool,
    /// A characteristic-defining ability (CR 604.3, 613.3): first in its layer.
    pub cda: bool,
    /// Whom it affects.
    pub filter: Filter,
}

impl Part {
    /// [`Op::Control`]'s `arg` for "the effect's controller".
    pub const EFFECT_CONTROLLER: u64 = u64::MAX;
}

/// A static ability of a face (CR 604): a routine whose parts are layer parts.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Static {
    /// Its routine.
    pub routine: u16,
    /// How many layer parts it has (parts `0..parts`).
    pub parts: u8,
    /// Zones it functions in, a bit per [`zone_bit`] (CR 604.5, 604.6);
    /// 0 means the battlefield only.
    pub zones: u8,
}

/// Zone bits of a static's zone mask and of the signature's zone byte (02).
pub mod zone_bit {
    /// Library.
    pub const LIBRARY: u8 = 1;
    /// Hand.
    pub const HAND: u8 = 2;
    /// Battlefield.
    pub const BATTLEFIELD: u8 = 4;
    /// Graveyard.
    pub const GRAVEYARD: u8 = 8;
    /// Stack.
    pub const STACK: u8 = 16;
    /// Exile.
    pub const EXILE: u8 = 32;
    /// Command.
    pub const COMMAND: u8 = 64;
    /// Every zone (a CDA, CR 604.3).
    pub const ALL: u8 = 0x7f;
}

/// A face's characteristics before any effect: layer 0 of the walk (02 `Face`).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Face {
    /// Card types (02-signature bit order).
    pub types: u16,
    /// Supertypes.
    pub supertypes: u8,
    /// Colours.
    pub colours: u8,
    /// Printed keywords (48 bits).
    pub keywords: u64,
    /// Printed power.
    pub power: i16,
    /// Printed toughness.
    pub toughness: i16,
    /// Name id.
    pub name: u32,
    /// Mana value.
    pub mana_value: u8,
    /// What kind of attachment the face is ([`attach`], CR 301.5, 301.6, 303.4).
    pub attach: u8,
    /// The card types a host must have one of: an Aura's enchant
    /// restriction (CR 702.5a, 303.4a); 0 is any permanent. Equipment and
    /// Fortifications read their own rule (301.5, 301.6).
    pub enchant: u16,
    /// The colours the face has protection from (CR 702.16a), read with
    /// its protection keyword.
    pub protection: u8,
    /// The basic land types the face has landwalk for (CR 702.14a,
    /// 702.14c): Plains, Island, Swamp, Mountain, Forest at bits 0 to 4
    /// ([`Program::basic_land_subtypes`] order), read with its landwalk
    /// keyword.
    pub landwalk: u8,
}

/// A card definition's layout byte (02-card-def.toml `layout`): which
/// faces a card may be cast or played as (11 "Choosing a face").
pub mod layout {
    /// One face.
    pub const NORMAL: u8 = 0;
    /// Two halves, faces 1 and 2; face 0 is their combination (CR 709.4).
    pub const SPLIT: u8 = 1;
    /// A flip card (CR 710).
    pub const FLIP: u8 = 2;
    /// A transforming double-faced card (CR 712.2): cast front face up.
    pub const TRANSFORMING: u8 = 3;
    /// A modal double-faced card (CR 712.3): either face, chosen as cast
    /// or played (712.8b, 712.9).
    pub const MODAL: u8 = 4;
    /// A meld card (CR 713.1).
    pub const MELD: u8 = 5;
    /// An Adventurer card (CR 716.1): face 0 the creature, face 1 the inset.
    pub const ADVENTURE: u8 = 6;
    /// A Prototype card (CR 719.1): face 0 normal, face 1 prototyped inset.
    pub const PROTOTYPE: u8 = 7;
    /// A Class enchantment (CR 717.1).
    pub const CLASS: u8 = 8;
    /// A Case enchantment (CR 720.1).
    pub const CASE: u8 = 9;
    /// An Omen card (CR 721.1).
    pub const OMEN: u8 = 10;
    /// A Station card (CR 722.1).
    pub const STATION: u8 = 11;
    /// A Prepare card (CR 723.1).
    pub const PREPARE: u8 = 12;
    /// A Room split enchantment (CR 709.5).
    pub const ROOM: u8 = 13;
}

/// [`Face::attach`] codes.
pub mod attach {
    /// Not an attachment: attached to anything, it becomes unattached (704.5p).
    pub const NONE: u8 = 0;
    /// An Aura (CR 303.4): attached illegally, it goes to the graveyard (704.5m).
    pub const AURA: u8 = 1;
    /// Equipment (CR 301.5): attaches to a creature; otherwise unattached (704.5n).
    pub const EQUIPMENT: u8 = 2;
    /// A Fortification (CR 301.6): attaches to a land; otherwise unattached (704.5n).
    pub const FORTIFICATION: u8 = 3;
}

impl Face {
    /// The plain face-down profile (CR 708.2a): a 2/2 creature with no
    /// name, mana cost, colour, subtype or ability.
    pub const FACE_DOWN: Face = Face {
        types: crate::sba_cand::ty::CREATURE,
        supertypes: 0,
        colours: 0,
        keywords: 0,
        power: 2,
        toughness: 2,
        name: 0,
        mana_value: 0,
        attach: 0,
        enchant: 0,
        protection: 0,
        landwalk: 0,
    };
}

/// `CopyVal` (11-copy-value.toml): copiable values by reference, 4 bytes.
pub mod copy_val {
    /// The face byte's bit that names a face-down profile, not a face.
    pub const PROFILE: u8 = 0x80;
    /// Packs card, face (or profile) and patch.
    pub const fn pack(card: u16, face: u8, patch: u8) -> u32 {
        card as u32 | (face as u32) << 16 | (patch as u32) << 24
    }
    /// The card.
    pub const fn card(v: u32) -> u16 {
        v as u16
    }
    /// The face byte.
    pub const fn face(v: u32) -> u8 {
        (v >> 16) as u8
    }
    /// The patch id (707.9b; 0 none).
    pub const fn patch(v: u32) -> u8 {
        (v >> 24) as u8
    }
    /// The `regs` of a copy effect's `CeRecord` holding `v` (06-ce-record).
    pub const fn to_regs(v: u32) -> [i16; 3] {
        [v as u16 as i16, (v >> 16) as u16 as i16, 0]
    }
    /// The `CopyVal` a copy effect's `regs` hold.
    pub const fn from_regs(r: [i16; 3]) -> u32 {
        r[0] as u16 as u32 | (r[1] as u16 as u32) << 16
    }
}

/// The program reads of `ce` and `chars` (F6): the one input besides the
/// store, `derived` and `Scratch`.
pub trait Program {
    /// Face `face` of card `card`, layer 0.
    fn face(&self, card: u16, face: u8) -> Face;
    /// Face-down profile `profile` (11: a program row of kind face-down
    /// profile; CR 708.2). Profile 0 is the plain 2/2 of 708.2a, the
    /// default for every program.
    fn face_down(&self, profile: u8) -> Face {
        let _ = profile;
        Face::FACE_DOWN
    }
    /// The subtype ids of that face (CR 205.3), empty cells 0: the
    /// program's own cells, never copied into the store (02 "Subtypes in
    /// faces and filters"). None by default.
    fn subtypes(&self, card: u16, face: u8) -> gx_prog::filter::Subtypes {
        let _ = (card, face);
        [0; gx_prog::filter::SUBTYPE_CELLS]
    }
    /// The static abilities of that face, in printed order.
    fn statics(&self, card: u16, face: u8) -> &[Static];
    /// The card's [`layout`] (02-card-def `layout`); a program without
    /// one has only normal cards.
    fn layout(&self, card: u16) -> u8 {
        let _ = card;
        layout::NORMAL
    }
    /// Whether any card of the program has a layout other than normal
    /// (split, flip, double-faced, meld, Adventurer): a fact of the program,
    /// computed when it is built, never by a scan at play. False lets the
    /// cast and land listings skip all face work (11 "Built decisions,
    /// third build"); the default suits a program with no [`layout`] method.
    fn has_faces(&self) -> bool {
        false
    }
    /// Part `part` of routine `routine`, if it is a layer part.
    fn part(&self, routine: u16, part: u8) -> Option<Part>;
    /// The spell ability of face `face` of card `card` (05; `gx-core`'s
    /// `Cast` and `Resolve` frames). None by default: a program with no
    /// spells.
    fn spell(&self, card: u16, face: u8) -> Option<gx_prog::spell::Spell<'_>> {
        let _ = (card, face);
        None
    }
    /// The spell whose effect routine is `routine` (the `Resolve` frame
    /// reads the stack object's routine id). None by default.
    fn spell_by_routine(&self, routine: u16) -> Option<gx_prog::spell::Spell<'_>> {
        let _ = routine;
        None
    }
    /// Activated ability `i` of face `face` of card `card`, in printed order
    /// (05; `gx-core`'s `Activate` frame). None by default.
    fn ability(&self, card: u16, face: u8, i: u8) -> Option<gx_prog::spell::Ability<'_>> {
        let _ = (card, face, i);
        None
    }
    /// The activated ability whose effect routine is `routine` (the
    /// `Resolve` frame of an activated ability). None by default.
    fn ability_by_routine(&self, routine: u16) -> Option<gx_prog::spell::Ability<'_>> {
        let _ = routine;
        None
    }
    /// Whether any card of the program has a triggered ability: a flag the
    /// program keeps, so a game with none never asks [`trigger`](Self::trigger)
    /// per slot (`trig_index`'s rebuild and quiet test). False by default.
    fn has_triggers(&self) -> bool {
        false
    }
    /// Whether any card of the program has two or more mana abilities with
    /// no cost but `{T}` (a choice of colours compiles to one ability per
    /// colour): a fact computed when the program is built, so a game with
    /// none counts each source's first ability only and pays nothing more
    /// (05 "Mana potential"). False by default.
    fn has_flex_mana(&self) -> bool {
        false
    }
    /// Whether some face has landwalk ([`Face::landwalk`]): the block check
    /// reads faces for it only when this is true (10 "Landwalk"). False by
    /// default.
    fn has_landwalk(&self) -> bool {
        false
    }
    /// The program's subtype ids (02 "Subtypes in faces and filters") of
    /// the basic land types Plains, Island, Swamp, Mountain, Forest; 0 for
    /// one the program never names. Read only with [`has_landwalk`](Self::has_landwalk).
    fn basic_land_subtypes(&self) -> [u16; 5] {
        [0; 5]
    }
    /// Triggered ability `i` of face `face` of card `card`, in printed
    /// order (08; `trig_index` and the observe step). None by default.
    fn trigger(&self, card: u16, face: u8, i: u8) -> Option<gx_prog::spell::Trigger<'_>> {
        let _ = (card, face, i);
        None
    }
    /// The triggered ability whose effect routine is `routine` (the pending
    /// row's and stack object's `ability`). None by default.
    fn trigger_by_routine(&self, routine: u16) -> Option<gx_prog::spell::Trigger<'_>> {
        let _ = routine;
        None
    }
    /// Whether some face has an entry ([`entry`](Self::entry)): a fact of
    /// the program, so entering reads no entry when false (the w10-enter
    /// brief fills it; CR 614.1c). False by default.
    fn has_entries(&self) -> bool {
        false
    }
    /// How face `face` of card `card` enters the battlefield (CR 614.1c;
    /// the w10-enter brief fills it). [`Entry::NONE`] by default.
    ///
    /// [`Entry::NONE`]: gx_prog::enter::Entry::NONE
    fn entry(&self, card: u16, face: u8) -> gx_prog::enter::Entry {
        let _ = (card, face);
        gx_prog::enter::Entry::NONE
    }
    /// Card `card`'s colour identity, WUBRG bits, as a commander (CR
    /// 903.4; the w10-cmdr brief fills it). 0 by default.
    fn identity(&self, card: u16) -> u8 {
        let _ = card;
        0
    }
    /// Whether some face changes what spells cost
    /// ([`cost_mods`](Self::cost_mods)): a fact of the program, so casting
    /// reads no modifier when false (the w10-costred brief fills it; CR
    /// 601.2f). False by default.
    fn has_cost_mods(&self) -> bool {
        false
    }
    /// The cost modifiers of face `face` of card `card` (CR 601.2f; the
    /// w10-costred brief fills it). None by default.
    fn cost_mods(&self, card: u16, face: u8) -> &[gx_prog::costmod::CostMod] {
        let _ = (card, face);
        &[]
    }
    /// Whether any static's scope carries a program filter (computed when the
    /// program is built). False keeps the layer walk on its five tests alone
    /// (the w7-filters brief fills it).
    fn has_part_filters(&self) -> bool {
        false
    }
    /// The program filter of part `part` of static routine `routine`, beside
    /// the five tests of `Part::filter` (06 "Static scopes"; CR 611.3a; the
    /// w7-filters brief fills it).
    fn part_filter(&self, routine: u16, part: u8) -> Option<&gx_prog::filter::Filter> {
        let _ = (routine, part);
        None
    }
    /// For the modal spell whose effect routine is `routine`, the first
    /// target index of each mode and one past the last (CR 700.2a,
    /// 601.2c); empty for a spell that is not modal. A program fact read
    /// only by a modal spell's mode and target stages, so `Spell` carries
    /// no field for it and a spell that is not modal pays nothing (the
    /// w10-modal brief overrides it). Empty by default.
    fn mode_targets(&self, routine: u16) -> &[u8] {
        let _ = routine;
        &[]
    }
    /// The intervening "if" of the triggered ability whose effect routine
    /// is `routine` (the routine of [`trigger`](Self::trigger)'s
    /// `effect`), tested when its event occurs (CR 603.4). A program fact,
    /// so `Trigger` carries no copy of it and a trigger without one pays
    /// nothing (the w7-flow brief overrides it). [`Cond::NONE`] by default.
    ///
    /// [`Cond::NONE`]: gx_prog::spell::Cond::NONE
    fn trigger_cond(&self, routine: u16) -> gx_prog::spell::Cond {
        let _ = routine;
        gx_prog::spell::Cond::NONE
    }
    /// Whether some face has an ability activated from a hand
    /// ([`hand_abilities`](Self::hand_abilities)): a fact of the program, so
    /// the hand is not walked when false (the w11-cycling brief fills it; CR
    /// 702.29). False by default.
    fn has_hand_abilities(&self) -> bool {
        false
    }
    /// The activated abilities of face `face` of card `card` that work from a
    /// hand, as a bit per ability index (CR 702.29; the w11-cycling brief
    /// fills it). 0 by default.
    fn hand_abilities(&self, card: u16, face: u8) -> u8 {
        let _ = (card, face);
        0
    }
    /// Whether some face has a characteristic-defining ability
    /// ([`cda`](Self::cda)): a fact of the program, so the layer walk reads
    /// none when false (the w11-cda brief fills it; CR 604.3). False by
    /// default.
    fn has_cda(&self) -> bool {
        false
    }
    /// The characteristic-defining abilities of face `face` of card `card`
    /// (CR 604.3, 613.3; the w11-cda brief fills it). None by default.
    fn cda(&self, card: u16, face: u8) -> &[gx_prog::cda::Cda] {
        let _ = (card, face);
        &[]
    }
    /// The synthetic cost ability whose routine is `routine`, run to pay a
    /// cost an instruction makes (CR 118.1; the w11-pay brief fills it). None
    /// by default.
    fn cost_ability(&self, routine: u16) -> Option<gx_prog::spell::Ability<'_>> {
        let _ = routine;
        None
    }
    /// Whether some face has a way to cast it besides the printed one
    /// ([`casting`](Self::casting)): a fact of the program (the w11-casting
    /// brief fills it; CR 601.2b). False by default.
    fn has_casting(&self) -> bool {
        false
    }
    /// The ways to cast face `face` of card `card` besides the printed one
    /// (CR 601.2b, 118.9; the w11-casting brief fills it). None by default.
    fn casting(&self, card: u16, face: u8) -> &[gx_prog::casting::Casting] {
        let _ = (card, face);
        &[]
    }
    /// Whether any mana a program produces carries a restriction on how it
    /// may be spent (CR 106.12; the w11-mana brief fills it). False by
    /// default.
    fn has_restricted_mana(&self) -> bool {
        false
    }
    /// Whether any static or effect changes a rule of the game ([`layer::RULES`]
    /// parts): a fact of the program, so the layer walk runs no rules sweep
    /// and combat reads no rule bit when false (CR 613.11). False by default.
    fn has_rules(&self) -> bool {
        false
    }
    /// Whether any face has Class level-gated abilities or level-up bars
    /// (CR 717.2a): a fact of the program, so `ce`, `trig_index` and
    /// `activate` skip level checks when false. False by default.
    fn has_class_levels(&self) -> bool {
        false
    }
    /// Minimum Class level for static ability `i` of `(card, face)` to
    /// function (CR 717.2a, 717.3): `0` or `1` means always active; `N >= 2`
    /// means active only while the permanent's level is at least `N`. `0` by
    /// default.
    fn static_min_level(&self, card: u16, face: u8, i: u8) -> u8 {
        let _ = (card, face, i);
        0
    }
    /// Minimum Class level for triggered ability `i` of `(card, face)` to
    /// function (CR 717.2a, 717.3): `0` or `1` means always active; `N >= 2`
    /// means active only while the permanent's level is at least `N`. `0` by
    /// default.
    fn trigger_min_level(&self, card: u16, face: u8, i: u8) -> u8 {
        let _ = (card, face, i);
        0
    }
    /// Class level requirement of the activated ability whose routine is
    /// `routine` (CR 717.2a): `(min_level, up_to)`.
    /// - `(0, 0)` or `(1, 0)`: an ordinary ability (always available).
    /// - `(N, 0)` with `N >= 2`: an ability granted at level `N` (usable
    ///   only while the permanent's level is `>= N`).
    /// - `(_, L)` with `L >= 2`: a "Level L" class level bar (usable only
    ///   while the permanent's level is `L - 1`, and only as a sorcery;
    ///   resolving it sets the permanent's level to `L`).
    ///
    /// `(0, 0)` by default.
    fn ability_level_req(&self, routine: u16) -> (u8, u8) {
        let _ = routine;
        (0, 0)
    }
}

/// Forwards every [`Program`] method to the program `$inner` names, so a
/// wrapper answers exactly as the program it holds, the defaulted methods
/// included (a wrapper that left one out answered its default: gx-web's
/// tables once never applied landwalk or flex mana). `impl Program for &T`
/// below and gx-web's table `Book` use it. A new `Program` method is added
/// here too: `tests/program_forward.rs` holds the trait's methods and this
/// list equal.
///
/// ```ignore
/// impl Program for Wrapper {
///     gx_view::forward_program!(self => self.inner());
/// }
/// ```
#[macro_export]
macro_rules! forward_program {
    ($s:ident => $inner:expr) => {
        fn face(&$s, card: u16, face: u8) -> $crate::ce::part::Face {
            $inner.face(card, face)
        }
        fn face_down(&$s, profile: u8) -> $crate::ce::part::Face {
            $inner.face_down(profile)
        }
        fn subtypes(&$s, card: u16, face: u8) -> gx_prog::filter::Subtypes {
            $inner.subtypes(card, face)
        }
        fn statics(&$s, card: u16, face: u8) -> &[$crate::ce::part::Static] {
            $inner.statics(card, face)
        }
        fn layout(&$s, card: u16) -> u8 {
            $inner.layout(card)
        }
        fn has_faces(&$s) -> bool {
            $inner.has_faces()
        }
        fn part(&$s, routine: u16, part: u8) -> Option<$crate::ce::part::Part> {
            $inner.part(routine, part)
        }
        fn spell(&$s, card: u16, face: u8) -> Option<gx_prog::spell::Spell<'_>> {
            $inner.spell(card, face)
        }
        fn spell_by_routine(&$s, routine: u16) -> Option<gx_prog::spell::Spell<'_>> {
            $inner.spell_by_routine(routine)
        }
        fn ability(&$s, card: u16, face: u8, i: u8) -> Option<gx_prog::spell::Ability<'_>> {
            $inner.ability(card, face, i)
        }
        fn ability_by_routine(&$s, routine: u16) -> Option<gx_prog::spell::Ability<'_>> {
            $inner.ability_by_routine(routine)
        }
        fn has_triggers(&$s) -> bool {
            $inner.has_triggers()
        }
        fn has_flex_mana(&$s) -> bool {
            $inner.has_flex_mana()
        }
        fn has_landwalk(&$s) -> bool {
            $inner.has_landwalk()
        }
        fn basic_land_subtypes(&$s) -> [u16; 5] {
            $inner.basic_land_subtypes()
        }
        fn trigger(&$s, card: u16, face: u8, i: u8) -> Option<gx_prog::spell::Trigger<'_>> {
            $inner.trigger(card, face, i)
        }
        fn trigger_by_routine(&$s, routine: u16) -> Option<gx_prog::spell::Trigger<'_>> {
            $inner.trigger_by_routine(routine)
        }
        fn has_entries(&$s) -> bool {
            $inner.has_entries()
        }
        fn entry(&$s, card: u16, face: u8) -> gx_prog::enter::Entry {
            $inner.entry(card, face)
        }
        fn identity(&$s, card: u16) -> u8 {
            $inner.identity(card)
        }
        fn has_cost_mods(&$s) -> bool {
            $inner.has_cost_mods()
        }
        fn cost_mods(&$s, card: u16, face: u8) -> &[gx_prog::costmod::CostMod] {
            $inner.cost_mods(card, face)
        }
        fn has_part_filters(&$s) -> bool {
            $inner.has_part_filters()
        }
        fn part_filter(&$s, routine: u16, part: u8) -> Option<&gx_prog::filter::Filter> {
            $inner.part_filter(routine, part)
        }
        fn mode_targets(&$s, routine: u16) -> &[u8] {
            $inner.mode_targets(routine)
        }
        fn trigger_cond(&$s, routine: u16) -> gx_prog::spell::Cond {
            $inner.trigger_cond(routine)
        }
        fn has_hand_abilities(&$s) -> bool {
            $inner.has_hand_abilities()
        }
        fn hand_abilities(&$s, card: u16, face: u8) -> u8 {
            $inner.hand_abilities(card, face)
        }
        fn has_cda(&$s) -> bool {
            $inner.has_cda()
        }
        fn cda(&$s, card: u16, face: u8) -> &[gx_prog::cda::Cda] {
            $inner.cda(card, face)
        }
        fn cost_ability(&$s, routine: u16) -> Option<gx_prog::spell::Ability<'_>> {
            $inner.cost_ability(routine)
        }
        fn has_casting(&$s) -> bool {
            $inner.has_casting()
        }
        fn casting(&$s, card: u16, face: u8) -> &[gx_prog::casting::Casting] {
            $inner.casting(card, face)
        }
        fn has_restricted_mana(&$s) -> bool {
            $inner.has_restricted_mana()
        }
        fn has_rules(&$s) -> bool {
            $inner.has_rules()
        }
        fn has_class_levels(&$s) -> bool {
            $inner.has_class_levels()
        }
        fn static_min_level(&$s, card: u16, face: u8, i: u8) -> u8 {
            $inner.static_min_level(card, face, i)
        }
        fn trigger_min_level(&$s, card: u16, face: u8, i: u8) -> u8 {
            $inner.trigger_min_level(card, face, i)
        }
        fn ability_level_req(&$s, routine: u16) -> (u8, u8) {
            $inner.ability_level_req(routine)
        }
    };
}

/// A borrowed program reads as the program, so callers may hold a
/// `&dyn Program` (`derive::PullCx`).
impl<T: Program + ?Sized> Program for &T {
    crate::forward_program!(self => (**self));
}

/// A program with no cards: every face is blank and has no statics. Views
/// that read no characteristics (`sba_cand` today) are pulled with it.
pub struct NoProgram;

impl Program for NoProgram {
    fn face(&self, _: u16, _: u8) -> Face {
        Face::default()
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }
    fn part(&self, _: u16, _: u8) -> Option<Part> {
        None
    }
}
