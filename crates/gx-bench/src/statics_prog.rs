//! `gx-bench::statics_prog`: program for `statics_dirty1@4` (#361, #362).
//!
//! Composes [`ScaleBook`] with three layer-7c (`CR 613.4c`) `Op::ModPt`
//! statics: an anthem (+1/+1 to creatures you control), a lord (+1/+0 to
//! other creatures you control), and an attached pump (+2/+2 to the
//! creature it is attached to).
//!
//! Design: [14-speed-alloc.md](../../../docs/hld/14-speed-alloc.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

use gx_prog::spell::Spell;
use gx_view::ce::part::{Face, Filter, Op, Part, Program, Rel, Static, layer};

use crate::prog::CREATURE;
pub use crate::scale_prog::{ANTHEM, ANTHEM_ROUTINE, ENCHANTMENT, ScaleBook, VANILLA};

/// The lord's card id ("other creatures you control get +1/+0").
pub const LORD: u16 = 3;
/// The lord static's routine id.
pub const LORD_ROUTINE: u16 = 0x0101;
/// The attached pump's card id ("attached creature gets +2/+2").
pub const PUMP: u16 = 4;
/// The attached pump static's routine id.
pub const PUMP_ROUTINE: u16 = 0x0102;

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
    filter: Filter {
        self_only: false,
        types_any: CREATURE,
        ctl: Rel::You,
        other: false,
        attached: false,
    },
};

const LORD_STATICS: [Static; 1] = [Static {
    routine: LORD_ROUTINE,
    parts: 1,
    zones: 0,
}];

const LORD_PART: Part = Part {
    ext: 0,
    layer: layer::L7C,
    op: Op::ModPt,
    arg: 0,
    p: 1,
    t: 0,
    from_regs: false,
    cda: false,
    filter: Filter {
        self_only: false,
        types_any: CREATURE,
        ctl: Rel::You,
        other: true,
        attached: false,
    },
};

const PUMP_STATICS: [Static; 1] = [Static {
    routine: PUMP_ROUTINE,
    parts: 1,
    zones: 0,
}];

const PUMP_PART: Part = Part {
    ext: 0,
    layer: layer::L7C,
    op: Op::ModPt,
    arg: 0,
    p: 2,
    t: 2,
    from_regs: false,
    cda: false,
    filter: Filter {
        self_only: false,
        types_any: 0,
        ctl: Rel::Any,
        other: false,
        attached: true,
    },
};

/// Program wrapping [`ScaleBook`] with anthem, lord and attached-pump statics.
pub struct StaticsBook {
    inner: ScaleBook,
}

impl StaticsBook {
    /// Builds the wrapped program.
    pub fn new() -> Result<Self, crate::suite::Error> {
        Ok(Self {
            inner: ScaleBook::new()?,
        })
    }
}

impl Program for StaticsBook {
    /// No part of the program is rare (`gx_prog::rare`): no dungeon, Saga, state trigger and the like.
    fn rare(&self) -> u32 {
        0
    }
    fn face(&self, card: u16, face: u8) -> Face {
        match card {
            LORD | PUMP => Face {
                types: ENCHANTMENT,
                name: u32::from(card),
                ..Face::default()
            },
            _ => self.inner.face(card, face),
        }
    }

    fn statics(&self, card: u16, _: u8) -> &[Static] {
        match card {
            ANTHEM => &ANTHEM_STATICS,
            LORD => &LORD_STATICS,
            PUMP => &PUMP_STATICS,
            _ => &[],
        }
    }

    fn part(&self, routine: u16, part: u8) -> Option<Part> {
        if part != 0 {
            return None;
        }
        match routine {
            ANTHEM_ROUTINE => Some(ANTHEM_PART),
            LORD_ROUTINE => Some(LORD_PART),
            PUMP_ROUTINE => Some(PUMP_PART),
            _ => None,
        }
    }

    fn spell(&self, card: u16, face: u8) -> Option<Spell<'_>> {
        self.inner.spell(card, face)
    }

    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        self.inner.spell_by_routine(r)
    }
}

/// The banner's card id ("creatures have two triggered abilities").
pub const BANNER: u16 = 6;
/// The banner static's routine id.
pub const BANNER_ROUTINE: u16 = 0x0110;
/// The hush's card id ("creatures lose all abilities"), older than the banner.
pub const HUSH: u16 = 7;
/// The hush static's routine id.
pub const HUSH_ROUTINE: u16 = 0x0111;
/// The first and second granted routine ids.
pub const GRANTED_ROUTINES: [u16; 2] = [0x0120, 0x0121];

const BANNER_STATICS: [Static; 1] = [Static {
    routine: BANNER_ROUTINE,
    parts: 2,
    zones: 0,
}];

const HUSH_STATICS: [Static; 1] = [Static {
    routine: HUSH_ROUTINE,
    parts: 1,
    zones: 0,
}];

const ALL_CREATURES: Filter = Filter {
    self_only: false,
    types_any: CREATURE,
    ctl: Rel::Any,
    other: false,
    attached: false,
};

const fn banner_part(routine: u16) -> Part {
    Part {
        ext: 0,
        layer: layer::L6,
        op: Op::GrantTrigger,
        arg: routine as u64,
        p: 0,
        t: 0,
        from_regs: false,
        cda: false,
        filter: ALL_CREATURES,
    }
}

/// Program wrapping [`ScaleBook`] with a layer-6 banner that grants every
/// creature two triggered abilities (CR 113.10, 613.1f) after a hush that
/// removes all abilities (113.10b, 113.10c), for `granted_marks`.
pub struct GrantedBook {
    inner: ScaleBook,
}

impl GrantedBook {
    /// Builds the wrapped program.
    pub fn new() -> Result<Self, crate::suite::Error> {
        Ok(Self {
            inner: ScaleBook::new()?,
        })
    }
}

impl Program for GrantedBook {
    /// No part of the program is rare (`gx_prog::rare`): no dungeon, Saga, state trigger and the like.
    fn rare(&self) -> u32 {
        0
    }
    fn face(&self, card: u16, face: u8) -> Face {
        self.inner.face(card, face)
    }

    fn statics(&self, card: u16, _: u8) -> &[Static] {
        match card {
            BANNER => &BANNER_STATICS,
            HUSH => &HUSH_STATICS,
            _ => self.inner.statics(card, 0),
        }
    }

    fn part(&self, routine: u16, part: u8) -> Option<Part> {
        match (routine, part) {
            (HUSH_ROUTINE, 0) => Some(Part {
                ext: 0,
                layer: layer::L6,
                op: Op::RemoveAll,
                arg: 0,
                p: 0,
                t: 0,
                from_regs: false,
                cda: false,
                filter: ALL_CREATURES,
            }),
            (BANNER_ROUTINE, 0..=1) => Some(banner_part(GRANTED_ROUTINES[usize::from(part)])),
            _ => self.inner.part(routine, part),
        }
    }

    fn spell(&self, card: u16, face: u8) -> Option<Spell<'_>> {
        self.inner.spell(card, face)
    }

    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        self.inner.spell_by_routine(r)
    }
}
