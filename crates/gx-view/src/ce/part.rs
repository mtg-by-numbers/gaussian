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
    /// 1a: copy effects (CR 613.2a). Not built.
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
    /// Rules effects (CR 613.11). Not built.
    pub const RULES: u8 = 13;
    /// Every layer the walk runs, in order.
    /// Player effects join it when they are built (F18).
    pub const WALK: [u8; 8] = [L2, L4, L5, L6, L7A, L7B, L7C, L7D];
    /// Whether the walk applies parts of this layer (1a, 1b, 3 and rules are not built).
    pub const fn built(l: u8) -> bool {
        matches!(l, L2 | L4 | L5 | L6 | L7A | L7B | L7C | L7D)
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
    /// CR 301.5c, 303.4e): the scope is the source's attached-to link.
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
    /// Fortifications read their own rule (301.5c, 301.6).
    pub enchant: u16,
    /// The colours the face has protection from (CR 702.16a), read with
    /// its protection keyword.
    pub protection: u8,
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

/// The program reads of `ce` and `chars` (F6): the one input besides the
/// store, `derived` and `Scratch`.
pub trait Program {
    /// Face `face` of card `card`, layer 0.
    fn face(&self, card: u16, face: u8) -> Face;
    /// The static abilities of that face, in printed order.
    fn statics(&self, card: u16, face: u8) -> &[Static];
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
}

/// A borrowed program reads as the program, so callers may hold a
/// `&dyn Program` (`derive::PullCx`).
impl<T: Program + ?Sized> Program for &T {
    fn face(&self, card: u16, face: u8) -> Face {
        (**self).face(card, face)
    }
    fn statics(&self, card: u16, face: u8) -> &[Static] {
        (**self).statics(card, face)
    }
    fn part(&self, routine: u16, part: u8) -> Option<Part> {
        (**self).part(routine, part)
    }
    fn spell(&self, card: u16, face: u8) -> Option<gx_prog::spell::Spell<'_>> {
        (**self).spell(card, face)
    }
    fn spell_by_routine(&self, routine: u16) -> Option<gx_prog::spell::Spell<'_>> {
        (**self).spell_by_routine(routine)
    }
    fn ability(&self, card: u16, face: u8, i: u8) -> Option<gx_prog::spell::Ability<'_>> {
        (**self).ability(card, face, i)
    }
    fn ability_by_routine(&self, routine: u16) -> Option<gx_prog::spell::Ability<'_>> {
        (**self).ability_by_routine(routine)
    }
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
