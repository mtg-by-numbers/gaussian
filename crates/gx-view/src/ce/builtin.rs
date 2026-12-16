//! Built-in layer routines (no compiled or scenario routine reaches these ids) and
//! `part_of`, which resolves them before the program.

use super::{Program, layer, part};

/// Built-in routine id for an indefinite layer-2 control effect staged by
/// `EXCHANGE_CONTROL` (CR 701.12b): sets the scoped object's controller to
/// the record's controller ([`part::Part::EFFECT_CONTROLLER`]). No compiled or
/// scenario routine reaches `0xFFFE` (`0xFFFF` stays [`NO_RECORD`]).
pub const BUILTIN_CONTROL_ROUTINE: u16 = 0xFFFE;

/// Layer part for `(routine, part)`: returns the built-in layer-2 control
/// part for `(`[`BUILTIN_CONTROL_ROUTINE`]`, 0)`, else delegates to
/// [`Program::part`].
#[inline]
pub fn part_of(prog: &dyn Program, routine: u16, part: u8) -> Option<part::Part> {
    if routine == BUILTIN_MOD_PT_ROUTINE {
        return (part == 0).then_some(part::Part {
            ext: 0,
            layer: part::layer::L7C,
            op: part::Op::ModPt,
            arg: 0,
            p: 0,
            t: 0,
            from_regs: true,
            cda: false,
            filter: part::Filter::SELF,
        });
    }
    if routine == BUILTIN_CONTROL_ROUTINE {
        return (part == 0).then_some(part::Part {
            ext: 0,
            layer: layer::L2,
            op: part::Op::Control,
            arg: part::Part::EFFECT_CONTROLLER,
            p: 0,
            t: 0,
            from_regs: false,
            cda: false,
            filter: part::Filter {
                self_only: false,
                types_any: 0,
                ctl: part::Rel::Any,
                other: false,
                attached: false,
            },
        });
    }
    if routine == BUILTIN_HONE_ROUTINE {
        return (part == 0).then_some(part::Part {
            ext: 0,
            layer: part::layer::L7C,
            op: part::Op::ModPt,
            arg: 0,
            p: 1,
            t: 0,
            from_regs: true,
            cda: false,
            filter: part::Filter::ATTACHED,
        });
    }
    if routine == BUILTIN_RIOT_HASTE_ROUTINE {
        return (part == 0).then_some(part::Part {
            ext: 0,
            layer: layer::L6,
            op: part::Op::AddKeywords,
            arg: crate::chars::kw::HASTE,
            p: 0,
            t: 0,
            from_regs: false,
            cda: false,
            filter: part::Filter::SELF,
        });
    }
    if routine == BUILTIN_ENTRY_COPY_ROUTINE {
        // CR 707.2, 613.2a: the copiable values sit in the record's registers, as a compiled
        // copy effect leaves them; no routine runs.
        return (part == 0).then_some(part::Part {
            ext: 0,
            layer: layer::L1A,
            op: part::Op::Copy,
            arg: 0,
            p: 0,
            t: 1,
            from_regs: true,
            cda: false,
            filter: part::Filter::SELF,
        });
    }
    if routine == BUILTIN_ENCORE_ROUTINE {
        return encore_part(part);
    }
    prog.part(routine, part)
}

/// Layer parts for [`BUILTIN_ENCORE_ROUTINE`] (CR 702.141a, 702.10b, 508.1d).
#[rustfmt::skip]
fn encore_part(part: u8) -> Option<part::Part> {
    use crate::chars::{ch_flag, kw};
    let haste = part::Part {
        ext: 0, layer: layer::L6, op: part::Op::AddKeywords, arg: kw::HASTE,
        p: 0, t: 0, from_regs: false, cda: false, filter: part::Filter::SELF,
    };
    match part {
        0 => Some(haste),
        8 => Some(part::Part {
            layer: layer::RULES, op: part::Op::Rule,
            arg: u64::from(ch_flag::spare::ATTACK_PLAYER) << ch_flag::RULE_SPARE_SHIFT,
            p: 5, t: 7, from_regs: true, ..haste
        }),
        _ => None,
    }
}

/// Built-in layer-7c `Op::ModPt` routine (`from_regs: true`), used by keyword
/// triggered abilities (Exalted CR 702.83a, Flanking CR 702.25a).
pub const BUILTIN_MOD_PT_ROUTINE: u16 = 0xFFFD;

/// Built-in layer-7c routine of the CR 122.1j hone counter: +1/+0 to the
/// object the entry's source is attached to, times the hone counters it carries
/// (the entry's `value`, read as register 0 since `from_regs` is set) ([`part::Filter::ATTACHED`], so an
/// Equipment with a hone counter pumps the creature it equips). Staged by
/// [`super::hone`] once per Equipment carrying one; no compiled or scenario
/// routine reaches `0xFFFC` (`0xFFFE` and `0xFFFD` are taken above).
pub const BUILTIN_HONE_ROUTINE: u16 = 0xFFFC;

/// Built-in layer-6 routine of riot's haste (CR 702.136a): the permanent
/// whose controller chose haste as it entered gains haste, an effect carried
/// by its riot mark, not an ability ([`super::riot`]). No compiled or scenario
/// routine reaches `0xFFFB` (`0xFFFC` to `0xFFFE` are taken above).
pub const BUILTIN_RIOT_HASTE_ROUTINE: u16 = 0xFFFB;

/// Built-in layer-1a routine of a permanent that entered as a copy (CR 614.1c, 707.2): one
/// `Op::Copy` part, the copiable values in the record's registers. Nothing else reaches `0xFFFA`.
pub const BUILTIN_ENTRY_COPY_ROUTINE: u16 = 0xFFFA;

/// Built-in routine of a granted graveyard encore activation's token effects
/// (CR 702.141a, 702.10b, 508.1d): part 0 haste (layer 6) and part 8
/// `ATTACK_PLAYER` (layer RULES, seat in r7). Nothing else reaches `0xFFF9`.
pub const BUILTIN_ENCORE_ROUTINE: u16 = 0xFFF9;
