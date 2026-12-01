//! The board's static program for `rollback_oracle` (a pure move out of it).

use gx_compile::layout::types::{ARTIFACT, CREATURE, ENCHANTMENT};
use gx_view::ce::part::{Face, Filter, Op, Part, Program, Rel, Static, attach, layer};

/// Cards: 1 a bear; 2 a lord (other creatures you control get +1/+1,
/// 613.4c); 5 an Aura that gives +2/+2; 6 an Equipment that gives +1/+0;
/// 8 an anthem; 9 a type changer (613.1d); 14 an Aura whose controller
/// controls the enchanted creature (613.1b). Routines 100 on are effect
/// records: a pump from regs, a control change to regs' seat, a switch.
pub struct Prog;

pub const fn st(routine: u16) -> [Static; 1] {
    [Static {
        routine,
        parts: 1,
        zones: 0,
    }]
}
pub const LORD: [Static; 1] = st(2);
pub const PUMP: [Static; 1] = st(10);
pub const EQUIP: [Static; 1] = st(11);
pub const ANTHEM: [Static; 1] = st(12);
pub const TYPER: [Static; 1] = st(13);
pub const CTL_AURA: [Static; 1] = st(14);
pub const CREATURES: Filter = Filter {
    self_only: false,
    types_any: CREATURE,
    ctl: Rel::Any,
    other: false,
    attached: false,
};
pub const YOURS: Filter = Filter {
    ctl: Rel::You,
    ..CREATURES
};

pub const fn part(layer: u8, op: Op, p: i16, t: i16, filter: Filter) -> Part {
    Part {
        layer,
        op,
        arg: 0,
        p,
        t,
        from_regs: false,
        cda: false,
        filter,
    }
}

impl Program for Prog {
    fn face(&self, card: u16, _face: u8) -> Face {
        let name = u32::from(card);
        match card {
            5 | 14 => Face {
                types: ENCHANTMENT,
                attach: attach::AURA,
                enchant: CREATURE,
                name,
                ..Face::default()
            },
            6 => Face {
                types: ARTIFACT,
                attach: attach::EQUIPMENT,
                name,
                ..Face::default()
            },
            _ => Face {
                types: CREATURE,
                power: 1,
                toughness: 1,
                name,
                ..Face::default()
            },
        }
    }
    fn subtype_types(&self, _: u16) -> u16 {
        0
    }
    fn statics(&self, card: u16, _face: u8) -> &[Static] {
        match card {
            2 => &LORD,
            5 => &PUMP,
            6 => &EQUIP,
            8 => &ANTHEM,
            9 => &TYPER,
            14 => &CTL_AURA,
            _ => &[],
        }
    }
    fn part(&self, routine: u16, i: u8) -> Option<Part> {
        if i != 0 {
            return None;
        }
        Some(match routine {
            2 => part(
                layer::L7C,
                Op::ModPt,
                1,
                1,
                Filter {
                    other: true,
                    ..YOURS
                },
            ),
            10 => part(layer::L7C, Op::ModPt, 2, 2, Filter::ATTACHED),
            11 => part(layer::L7C, Op::ModPt, 1, 0, Filter::ATTACHED),
            12 => part(layer::L7C, Op::ModPt, 1, 1, YOURS),
            13 => Part {
                arg: 1,
                ..part(layer::L4, Op::AddTypes, 0, 0, YOURS)
            },
            14 => Part {
                arg: Part::EFFECT_CONTROLLER,
                ..part(layer::L2, Op::Control, 0, 0, Filter::ATTACHED)
            },
            100 => Part {
                from_regs: true,
                ..part(layer::L7C, Op::ModPt, 0, 0, Filter::SELF)
            },
            101 => Part {
                from_regs: true,
                ..part(layer::L2, Op::Control, 0, 0, Filter::SELF)
            },
            102 => part(layer::L7D, Op::Switch, 0, 0, Filter::SELF),
            _ => return None,
        })
    }
}
