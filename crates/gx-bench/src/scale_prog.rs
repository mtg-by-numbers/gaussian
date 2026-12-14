//! `gx-bench::scale_prog`: the scaling benches' program and board points.
//!
//! The board is built from four stub shapes: a vanilla 2/2 creature (whose
//! spell is the suite's one test spell), an anthem ("creatures you control
//! get +1/+1": one layer 7c static, CR 613.4c), and the trigger and
//! replacement stubs of `trig_index::stub` and `repl_index::stub`, which this
//! program gives a noncreature (enchantment) face so that adding them adds no
//! creature. A [`Point`] is one board of a sweep; [`BASE`] is the fixed base
//! every axis starts from (14 "Flow: one batch measurement"; the sweep is
//! docs/bench/scaling.md).
//!
//! Design: [14-speed-alloc.md](../../../docs/hld/14-speed-alloc.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

use gx_prog::spell::Spell;
use gx_view::ce::part::{Face, Filter, Op, Part, Program, Rel, Static, layer};
use gx_view::repl_index::stub as rstub;
use gx_view::trig_index::stub as tstub;

use crate::prog::{Book, CREATURE};

/// "Enchantment" in the signature's type bits (02-signature).
pub const ENCHANTMENT: u16 = 1 << 5;
/// The vanilla creature's card id (also every library, hand and graveyard card).
pub const VANILLA: u16 = 1;
/// The anthem's card id.
pub const ANTHEM: u16 = 2;
/// The anthem static's routine id.
pub const ANTHEM_ROUTINE: u16 = 0x0100;
/// The set-power-and-toughness static's card id (layer 7b, CR 613.4b).
pub const SETTER: u16 = 3;
/// The setter static's routine id.
pub const SETTER_ROUTINE: u16 = 0x0101;
/// The trigger watcher: "whenever a creature dies, each opponent loses 1 life".
pub const WATCHER: u16 = tstub::DEATH_WATCH;
/// The replacement: "if a creature would die, exile it instead".
pub const SHIELD: u16 = rstub::DIE_TO_EXILE;

const OWN_CREATURES: Filter = Filter {
    self_only: false,
    types_any: CREATURE,
    ctl: Rel::You,
    other: false,
    attached: false,
};

const ANTHEM_STATICS: [Static; 1] = [Static {
    routine: ANTHEM_ROUTINE,
    parts: 1,
    zones: 0,
}];

const ANTHEM_PART: Part = Part {
    ext: 0,
    layer: layer::L7C,
    op: Op::ModPt,
    arg: 0,
    p: 1,
    t: 1,
    from_regs: false,
    cda: false,
    filter: OWN_CREATURES,
};

const SETTER_STATICS: [Static; 1] = [Static {
    routine: SETTER_ROUTINE,
    parts: 1,
    zones: 0,
}];

const SETTER_PART: Part = Part {
    ext: 0,
    layer: layer::L7B,
    op: Op::SetPt,
    arg: 0,
    p: 1,
    t: 1,
    from_regs: false,
    cda: false,
    filter: OWN_CREATURES,
};

/// The scaling program: the suite's [`Book`] spell, plus an anthem face and
/// noncreature faces for the stub watchers.
pub struct ScaleBook {
    book: Book,
}

impl ScaleBook {
    /// Assembles the spell's routine.
    pub fn new() -> Result<Self, crate::suite::Error> {
        Ok(Self { book: Book::new()? })
    }
}

impl Program for ScaleBook {
    /// No part of the program is rare (`gx_prog::rare`): no dungeon, Saga, state trigger and the like.
    fn rare(&self) -> u32 {
        0
    }
    fn face(&self, card: u16, face: u8) -> Face {
        if card == VANILLA {
            return Face {
                power: 2,
                toughness: 2,
                ..self.book.face(card, face)
            };
        }
        Face {
            types: ENCHANTMENT,
            name: u32::from(card),
            ..Face::default()
        }
    }
    fn statics(&self, card: u16, _: u8) -> &[Static] {
        match card {
            ANTHEM => &ANTHEM_STATICS,
            SETTER => &SETTER_STATICS,
            _ => &[],
        }
    }
    fn part(&self, routine: u16, part: u8) -> Option<Part> {
        if part != 0 {
            return None;
        }
        match routine {
            ANTHEM_ROUTINE => Some(ANTHEM_PART),
            SETTER_ROUTINE => Some(SETTER_PART),
            _ => None,
        }
    }
    fn spell(&self, card: u16, face: u8) -> Option<Spell<'_>> {
        if card == VANILLA {
            self.book.spell(card, face)
        } else {
            None
        }
    }
    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        self.book.spell_by_routine(r)
    }
}

/// One board of a sweep: seats, then counts that sit in play.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Point {
    /// Seats in the game (2 to the layout's N).
    pub seats: u8,
    /// Vanilla creatures per seat on the battlefield.
    pub perms: u16,
    /// Anthems on the battlefield, dealt round the seats.
    pub effects: u16,
    /// Death watchers on the battlefield, dealt round the seats.
    pub triggers: u16,
    /// Die-to-exile shields on the battlefield, dealt round the seats.
    pub replacements: u16,
    /// Cards in graveyards and exile, dealt round the seats, alternating.
    pub yard: u16,
    /// Used rows of the links pool, all on one permanent: the marks a game
    /// of cast spells leaves (CR 400.7).
    pub links: u16,
}

/// The fixed base: four seats, 10 creatures each, nothing else in play, no used link rows.
pub const BASE: Point = Point {
    seats: 4,
    perms: 10,
    effects: 0,
    triggers: 0,
    replacements: 0,
    yard: 0,
    links: 0,
};

/// What one scaling unit does at a point's position.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScaleOp {
    /// Restore the position (copy store and `derived`): the cost every
    /// other restoring op includes, subtracted by the sweep.
    Restore,
    /// Restore, then the seat with priority passes: `apply` to the next decision.
    Pass,
    /// A pass-only game walked from the position, per posed decision (turns,
    /// steps, untap, draw, cleanup): no restore.
    Turn,
    /// Restore, tap one creature, re-pose the decision (`step`).
    Tap,
    /// Restore, an anthem enters (every creature its controller has changes
    /// power and toughness), re-pose.
    Anthem,
    /// Restore, a vanilla creature enters, the trigger hook runs (watchers
    /// observe the move), re-pose.
    Enter,
    /// Enumerate the legal list at the posed decision: no restore.
    Legal,
    /// Restore, 8 anthems and a layer-7b set-power static enter, re-pose.
    Layers,
    /// 64 alternating clear Tap/Untap events through `act`, no restore, no re-pose.
    ActClear,
    /// 64 alternating clear Tap/Untap events through `emit` only, no restore, no re-pose.
    EmitClear,
    /// Restore, one 10 against 10 combat (attack, block, damage), re-pose.
    Combat,
}

impl ScaleOp {
    /// Every op, in report order.
    pub const ALL: [ScaleOp; 11] = [
        ScaleOp::Restore,
        ScaleOp::Pass,
        ScaleOp::Turn,
        ScaleOp::Tap,
        ScaleOp::Anthem,
        ScaleOp::Enter,
        ScaleOp::Legal,
        ScaleOp::Layers,
        ScaleOp::ActClear,
        ScaleOp::EmitClear,
        ScaleOp::Combat,
    ];

    /// Its name on the command line and in the registry (`scale_<name>`).
    pub const fn name(self) -> &'static str {
        match self {
            ScaleOp::Restore => "restore",
            ScaleOp::Pass => "pass",
            ScaleOp::Turn => "turn",
            ScaleOp::Tap => "tap",
            ScaleOp::Anthem => "anthem",
            ScaleOp::Enter => "enter",
            ScaleOp::Legal => "legal",
            ScaleOp::Layers => "layers",
            ScaleOp::ActClear => "act_clear",
            ScaleOp::EmitClear => "emit_clear",
            ScaleOp::Combat => "combat",
        }
    }

    /// The op named `s`.
    pub fn parse(s: &str) -> Option<ScaleOp> {
        ScaleOp::ALL.into_iter().find(|o| o.name() == s)
    }

    /// Whether each unit starts with a restore copy.
    pub const fn restores(self) -> bool {
        !matches!(
            self,
            ScaleOp::Turn | ScaleOp::Legal | ScaleOp::ActClear | ScaleOp::EmitClear
        )
    }
}
