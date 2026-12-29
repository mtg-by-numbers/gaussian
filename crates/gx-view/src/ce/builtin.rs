//! Built-in layer routines (no compiled or scenario routine reaches these ids) and
//! `part_of`, which resolves them before the program.

use super::{Program, layer, part};
use gx_state::store::d06_layers::CeEntry;

/// Built-in routine id for an indefinite layer-2 control effect staged by
/// `EXCHANGE_CONTROL` (CR 701.12b): sets the scoped object's controller to
/// the record's controller ([`part::Part::EFFECT_CONTROLLER`]). No compiled or
/// scenario routine reaches `0xFFFE` (`0xFFFF` stays [`NO_RECORD`]).
pub const BUILTIN_CONTROL_ROUTINE: u16 = 0xFFFE;

/// The part of [`BUILTIN_RIOT_HASTE_ROUTINE`] that is an ability of the permanent: "as long as this
/// permanent's dash cost was paid, it has haste" (CR 702.109a, 702.152a).
pub const ABILITY: u8 = 0;

/// Whether the entry `e` comes from an ability of its source, which ends with the abilities of that object.
/// An effect with a record does not, and no other part of a built-in routine does: riot's haste, a keyword a
/// permanent entered with and the hone counter's bonus are effects of their own (CR 611.2, 614.1c, 122.1j),
/// so what takes the abilities takes only what is older (CR 613.7). Nor does what a sticker does (`text_map`,
/// [`super::sticker`]).
#[inline(always)]
pub const fn from_ability(e: &CeEntry) -> bool {
    e.record == super::NO_RECORD
        && e.text_map == 0
        && (e.routine < BUILTIN_ENTRY_COPY_ROUTINE
            || e.routine == BUILTIN_RIOT_HASTE_ROUTINE && e.part == ABILITY)
}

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
        let kw = marked_keyword(part)?;
        return Some(own(layer::L6, part::Op::AddKeywords, kw));
    }
    if routine == BUILTIN_NAME_STICKER_ROUTINE {
        return (part == 0).then_some(own(layer::L3, part::Op::SetName, 0));
    }
    if routine == BUILTIN_ENTRY_COPY_ROUTINE {
        // CR 707.2, 613.2a: the copiable values sit in the record's registers, as a compiled
        // copy effect leaves them; no routine runs. Engine point: wrong, the permanent stays itself.
        return (part == 0 && !gx_state::mutant::on("entry-copy-values-lost")).then_some(
            part::Part {
                ext: 0,
                layer: layer::L1A,
                op: part::Op::Copy,
                arg: 0,
                p: 0,
                t: 1,
                from_regs: true,
                cda: false,
                filter: part::Filter::SELF,
            },
        );
    }
    let p = prog.part(routine, part)?;
    Some(if gx_state::mutant::LIVE {
        walked_in(p)
    } else {
        p
    })
}

/// A part that changes its source alone.
const fn own(layer: u8, op: part::Op, arg: u64) -> part::Part {
    part::Part {
        ext: 0,
        layer,
        op,
        arg,
        p: 0,
        t: 0,
        from_regs: false,
        cda: false,
        filter: part::Filter::SELF,
    }
}

/// The part of [`BUILTIN_RIOT_HASTE_ROUTINE`] that gives the keyword of bit `n - 1`, `n` being the value of
/// [`super::riot::ENTERED_LINK`]. No part follows another: a record is every part from its own up to the
/// first that is none, and one that gives haste for a turn gives nothing else.
pub(super) const fn keyword_part(n: u8) -> Option<u8> {
    if n == 0 || n > 64 { None } else { Some(2 * n) }
}

/// The keyword that part `part` of [`BUILTIN_RIOT_HASTE_ROUTINE`] gives ([`ABILITY`], [`keyword_part`]).
const fn marked_keyword(part: u8) -> Option<u64> {
    match part {
        ABILITY => Some(crate::chars::kw::HASTE),
        p if p % 2 == 0 && p <= 128 => Some(1 << (p / 2 - 1)),
        _ => None,
    }
}

/// Engine points (CR 613.1d, 613.4, 613.4d, 613.11): a program part read in
/// another layer than its own, as a wrong walk would apply it. Debug builds
/// only: [`part_of`] never calls it without engine points.
#[cold]
fn walked_in(mut p: part::Part) -> part::Part {
    use gx_state::mutant;
    use part::Op;
    let size = matches!(
        p.op,
        Op::SetPt | Op::SetPower | Op::SetToughness | Op::SetPtCount
    );
    p.layer = match p.layer {
        // A set of power and toughness, a defining one too, after the switch.
        layer::L7A | layer::L7B if size && mutant::on("set-pt-late") => layer::L7D,
        layer::L7D if mutant::on("switch-early") => layer::L7A,
        // A type change after the power and toughness sublayers.
        layer::L4 if p.op.is_type_op() && mutant::on("types-change-after-size") => layer::L7D,
        // A rules effect swept with the control effects, before the others.
        layer::RULES if mutant::on("rules-applied-early") => layer::L2,
        l => l,
    };
    p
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

/// Built-in layer-3 routine of a name sticker (CR 612.9): one part, whose name the walk works out from the
/// stickers of its object ([`super::sticker::name`]). Nothing else reaches `0xFFF9`.
pub const BUILTIN_NAME_STICKER_ROUTINE: u16 = 0xFFF9;

/// Routine ids the shadow agent's program (`gx-server`'s `shadow::prog`) answers above the
/// card program for observed keywords staged until end of turn: `0xFF00..0xFF11` grant one
/// keyword bit each and `0xFF20..0xFF33` remove one. No compiled or scenario routine reaches
/// `0xFF00..0xFF40`; the shadow probes the card program and stages none if one does.
pub const SHADOW_KEYWORD_ROUTINES: core::ops::Range<u16> = 0xFF00..0xFF40;
