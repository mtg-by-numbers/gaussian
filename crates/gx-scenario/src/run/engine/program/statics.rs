//! `gx-scenario::run::engine::program::statics`: `subtype` and `static`
//! compiled: face subtype ids and static abilities with their layer parts
//! (layer 4 subtypes, 7c pumps, 6 keyword and trigger grants; CR 205.3a, 604,
//! 613.1f).

use super::super::mutant::Mutation;
use super::super::mutant::cr2_layers::M as CR2_LAYERS;
use super::ability::{ABILITIES, TRIGGER_ROUTINES};
use super::words::{self, CREATURE, Ids};
use crate::dsl::{Scope, StaticWords, SubOp, SubStatic};
use gx_prog::filter::{Filter, Subtypes};
use gx_view::ce::part::{self, Op, Part, Rel, Static, layer};
use gx_view::chars::ch_flag;

/// Routine ids of static abilities: `STATIC_ROUTINES + row * 8 + i`, one
/// band above every triggered ability's and below `ABILITY_RECORD`
/// (0x8000); `control-enchanted`'s is `i` 0.
pub(super) const STATIC_ROUTINES: u16 = 0x5000;

/// A def's face subtypes, as the mutation reads them.
pub(super) fn face_subtypes(d: &StaticWords, types: u16, ids: &mut Ids, m: Mutation) -> Subtypes {
    let mut out: Subtypes = [0; gx_prog::filter::SUBTYPE_CELLS];
    let kindred = m == Mutation::KindredSubtypesDropped && types & (1 << 7) != 0;
    if m == Mutation::FaceSubtypesDropped || m == Mutation::SpellTypesDropped || kindred {
        return out;
    }
    for (cell, s) in out.iter_mut().zip(&d.subtypes) {
        *cell = ids.id(s);
    }
    out
}

/// Whom a `static` word's part affects, as the mutation reads it.
fn scope_filter(s: Scope, m: Mutation) -> part::Filter {
    match s {
        Scope::This => part::Filter::SELF,
        Scope::Attached
            if matches!(
                m,
                Mutation::AttachedBonusOnSource
                    | Mutation::AttachedStaticOnSource
                    | Mutation::AttachedFilterIgnored
            ) =>
        {
            part::Filter::SELF
        }
        Scope::Attached => part::Filter::ATTACHED,
        _ => part::Filter {
            types_any: CREATURE,
            ctl: match s {
                _ if m == Mutation::StaticHitsEveryone => Rel::Any,
                Scope::YourCreatures | Scope::OthersYours => Rel::You,
                Scope::Opponents => Rel::Opponent,
                _ => Rel::Any,
            },
            other: matches!(s, Scope::OtherCreatures | Scope::OthersYours)
                && m != Mutation::OtherIgnored,
            ..part::Filter::default()
        },
    }
}

/// The part of "protection from [quality]" (CR 702.16a, 613.1f): the quality's
/// filter id rides in the part's top byte.
fn granted_protection(
    (d, k): (&StaticWords, u8),
    ids: &mut Ids,
    m: Mutation,
) -> Result<(u8, Op, u64, i16, i16), String> {
    let f = d.qualities.get(usize::from(k)).ok_or("no such quality")?;
    let quality = words::words_filter(f, 0, ids, m)?;
    let id = ids
        .granted_protection(quality)
        .ok_or("at most 255 granted protection qualities")?;
    let flag = u64::from(gx_view::chars::PROTECTION_FILTERED);
    let arg = gx_view::chars::kw::PROTECTION
        | flag << gx_view::chars::PROTECTION_ARG
        | u64::from(id) << gx_view::chars::PROTECTION_ID_ARG;
    Ok((layer::L6, Op::AddKeywords, arg, 0, 0))
}

/// The packed count argument of a `pump-per` static, with its optional subtype
/// and active mutation applied (CR 613.4c, 107.1a).
fn pump_per_arg(arg: u64, sub: &str, ids: &mut Ids, m: Mutation) -> u64 {
    let arg = crate::run::engine::mutant::cr_2xx_3xx_a::count(
        arg,
        gx_view::ce::part::COUNT_TYPES_NOT_SHIFT,
        m,
    );
    let base = match m {
        // CR 611.3a, 109.2: the set's "other" and "other than the host" are dropped.
        Mutation::CountOtherIgnored => {
            arg & !(gx_view::ce::part::COUNT_OTHER_SOURCE | gx_view::ce::part::COUNT_OTHER_ATTACHED)
        }
        // CR 110.5: the set's "untapped" is dropped.
        Mutation::CountUntappedIgnored => arg & !gx_view::ce::part::COUNT_UNTAPPED,
        // CR 301.5f, 402.1: the hand read is the controller's, not its host's controller's.
        Mutation::CountHandHostIgnored => arg & !gx_view::ce::part::COUNT_HAND_HOST,
        // CR 702, 205.2: the set's keyword and negated card types are dropped.
        Mutation::CountFilterIgnored => {
            arg & !((0x3Fu64 << gx_view::ce::part::COUNT_KEYWORD_SHIFT)
                | (0xFFFFu64 << gx_view::ce::part::COUNT_TYPES_NOT_SHIFT))
        }
        Mutation::CountSkipsYards => arg & !gx_view::ce::part::COUNT_YARDS,
        // CR 903.3c: two partner commanders' mana values are added instead of the greatest.
        Mutation::CommanderMvSums if arg & gx_view::ce::part::COUNT_CMDR_MV != 0 => {
            arg | gx_view::ce::part::COUNT_CMDR_MV_SUM
        }
        _ => arg,
    };
    if sub.is_empty() {
        base
    } else {
        base | (u64::from(ids.id(sub)) << 32)
    }
}

/// The layer, op, argument and numbers of one `static` word's part (CR 613).
fn part_shape(
    (d, s): (&StaticWords, &SubStatic),
    row: usize,
    trig: (usize, usize),
    ids: &mut Ids,
    m: Mutation,
) -> Result<(u8, Op, u64, i16, i16), String> {
    Ok(match s.op {
        SubOp::Add => (layer::L4, Op::AddSubtypes, u64::from(ids.id(&s.name)), 0, 0),
        // CR 613.1d, 607.2: the walk reads the source's own mark, so the
        // part's operand is unused.
        SubOp::AddChosenType => (layer::L4, Op::AddChosenType, 0, 0, 0),
        SubOp::Remove => (
            layer::L4,
            Op::RemoveSubtypes,
            u64::from(ids.id(&s.name)),
            0,
            0,
        ),
        SubOp::Set => (
            layer::L4,
            if m == Mutation::TypeSetAdds {
                Op::AddSubtypes
            } else {
                Op::SetSubtypes
            },
            u64::from(ids.id(&s.name)),
            0,
            0,
        ),
        SubOp::SetPt(p, t) => (layer::L7B, Op::SetPt, 0, p, t),
        // CR 607.2a, 613.4b, 613.1d: the walk reads the last linked card.
        SubOp::SetPtLinked(n) => (
            // `SetPtLate` applies the base size after the pumps (CR 613.4b).
            if m == Mutation::Cr2Layers(CR2_LAYERS::SetPtLate) {
                layer::L7D
            } else {
                layer::L7B
            },
            Op::SetPt,
            part::linked::arg(part::linked::SET_PT, n),
            0,
            0,
        ),
        SubOp::AddTypesLinked(n) => (
            layer::L4,
            Op::AddChosenType,
            part::linked::arg(part::linked::ADD_TYPES, n),
            0,
            0,
        ),
        SubOp::Pump(p, t) => (layer::L7C, Op::ModPt, 0, p, t),
        // CR 613.4c, 107.1a: a counted pump; `CountSkipsYards` reads the
        // battlefield alone, so a count of graveyard cards is 0.
        SubOp::PumpPer(p, t, arg, _) => (
            layer::L7C,
            Op::ModPtCount,
            pump_per_arg(arg, &s.name, ids, m),
            p,
            t,
        ),
        // The `double-size` effect word's part; a `static` word never makes
        // one, and the walk reads each object's own size.
        SubOp::Double => (layer::L7C, Op::Double, 0, 0, 0),
        SubOp::Grant(k) => {
            let arg = if m == Mutation::GrantedWardIgnored {
                k & !(0xFFu64 << gx_view::chars::WARD_ARG)
            } else if m == Mutation::GrantedToxicIgnored {
                k & !(0xFFu64 << gx_view::chars::TOXIC_ARG)
            } else {
                k & !m.dropped_keywords()
            };
            (layer::L6, Op::AddKeywords, arg, 0, 0)
        }
        // CR 702.16a, 613.1f: protection from a quality; its filter id rides
        // in the part's top byte.
        SubOp::GrantProtectionFrom(k) => granted_protection((d, k), ids, m)?,
        // CR 613.1f, 702.11e: a keyword removal in layer 6.
        SubOp::Lose(k) => (layer::L6, Op::RemoveKeywords, k, 0, 0),
        // CR 113.10, 613.1f: the granted routine is the `K`th of the card's
        // granted triggers, numbered after its own.
        SubOp::GrantTrigger(k) => (
            layer::L6,
            Op::GrantTrigger,
            granted_routine(row, trig, k)?,
            0,
            0,
        ),
        // CR 502.3, 613.11: the rules layer, after every other continuous
        // effect, so the part's scope filter reads the final values
        // (`RulesAppliedEarly` sweeps it with the layer-2 effects instead).
        SubOp::CantUntap => (
            if m == Mutation::RulesAppliedEarly {
                layer::L2
            } else {
                layer::RULES
            },
            Op::Rule,
            u64::from(ch_flag::spare::CANT_UNTAP << ch_flag::RULE_SPARE_SHIFT),
            0,
            0,
        ),
        // A player prohibition is a replacement definition of the face, not
        // a layer part (`dsl::words::statics`; CR 101.2, 104.3a, 104.2b).
        SubOp::CantLose
        | SubOp::CantWinOpponents
        | SubOp::CantEnterFromGraveyard
        | SubOp::CantEnterFromLibrary => {
            return Err("a player prohibition is no layer part".to_string());
        }
    })
}

/// The routine a `grant-trigger K` part names: the `K`th granted trigger of
/// the row, numbered after its `own` triggers (CR 113.10, 613.1f).
fn granted_routine(row: usize, (own, granted): (usize, usize), k: u8) -> Result<u64, String> {
    let at = own + usize::from(k);
    (usize::from(k) < granted && at < ABILITIES)
        .then(|| u16::try_from(row * ABILITIES + at).ok())
        .flatten()
        .and_then(|r| TRIGGER_ROUTINES.checked_add(r))
        .map(u64::from)
        .ok_or_else(|| {
            format!(
                "grant-trigger {k}: {granted} granted triggers, own and granted at most {ABILITIES} a row"
            )
        })
}

/// The scope filter of a static's part: under `GrantTriggerOnRole` the Role
/// itself holds the granted trigger instead of its host (CR 603.3a broken).
fn part_scope_filter(s: &SubStatic, m: Mutation) -> part::Filter {
    if m == Mutation::Cr2Tokens(super::super::mutant::cr2_tokens::M::GrantTriggerOnRole)
        && matches!(s.op, SubOp::GrantTrigger(_))
    {
        part::Filter::SELF
    } else {
        scope_filter(s.scope, m)
    }
}

/// A row's statics, their parts by routine, and any program filters by routine.
type Statics = (Vec<Static>, Vec<(u16, Part)>, Vec<(u16, Filter)>);

/// A def's `static` words as statics of row `row`, with their parts by
/// routine: layer 4 for subtypes (none under `SubtypeEffectsDropped`),
/// 7c for `pump`, 6 for `grant`, and 6 for `grant-trigger`, whose part names
/// the granted routine after the row's `own` triggers and among its
/// `granted` ones (CR 613.1f, 113.10).
pub(super) fn statics(
    d: &StaticWords,
    row: usize,
    first: usize,
    (own, granted): (usize, usize),
    ids: &mut Ids,
    m: Mutation,
) -> Result<Statics, String> {
    let mut st = Vec::new();
    let mut parts = Vec::new();
    let mut filters = Vec::new();
    for (i, s) in d.list.iter().enumerate() {
        // A player prohibition serves its replacement definition instead
        // (`dsl::words::statics`; CR 101.2, 104.3a, 104.2b).
        if matches!(
            s.op,
            SubOp::CantLose
                | SubOp::CantWinOpponents
                | SubOp::CantEnterFromGraveyard
                | SubOp::CantEnterFromLibrary
        ) {
            continue;
        }
        let subtype = matches!(
            s.op,
            SubOp::Add
                | SubOp::Remove
                | SubOp::Set
                | SubOp::AddChosenType
                | SubOp::AddTypesLinked(_)
        );
        if (subtype && m == Mutation::SubtypeEffectsDropped)
            || (!subtype && m == Mutation::StaticPumpIgnored)
            || (matches!(s.op, SubOp::SetPt(..) | SubOp::SetPtLinked(_))
                && (m == Mutation::StaticSizeIgnored
                    || m == Mutation::Cr2Layers(CR2_LAYERS::StaticSizeIgnored)))
            // CR 613.1d broken: the layer-4 part that adds the source's chosen
            // creature type adds nothing, as the atom that reads it matches
            // every object (`ChosenAtomIgnoresMark`).
            || (s.op == SubOp::AddChosenType && m == Mutation::ChosenAtomIgnoresMark)
        {
            continue;
        }
        // At most eight statics a row, so no routine reaches the next row's.
        let k = first + i;
        let routine = u16::try_from(row * 8 + k)
            .ok()
            .filter(|_| k < 8)
            .and_then(|r| STATIC_ROUTINES.checked_add(r))
            .ok_or_else(|| format!("at most 8 static abilities, not {}", k + 1))?;
        let (layer, op, arg, p, t) = part_shape((d, s), row, (own, granted), ids, m)?;
        let ext = match s.op {
            SubOp::PumpPer(.., ext) => ext,
            _ => 0,
        };
        st.push(Static {
            routine,
            parts: 1,
            zones: m.cr61_zones(),
        });
        parts.push((
            routine,
            Part {
                ext,
                layer,
                op,
                arg,
                p,
                t: if m == Mutation::PumpToughnessDropped {
                    0
                } else {
                    t
                },
                from_regs: false,
                cda: (m == Mutation::SetStaticFirst && matches!(s.op, SubOp::Set))
                    || (m == Mutation::AbilityDependencyIgnored && matches!(s.op, SubOp::Grant(_))),
                filter: part_scope_filter(s, m),
            },
        ));
        if !s.wheres.is_empty() {
            let ws: Vec<&_> = s.wheres.iter().collect();
            let mut pf = words::filter(0, &ws, 0, ids, m)?;
            if m == Mutation::PtDependencyIgnored {
                pf.chars_reads &= !gx_state::event::chars_field::CHARS_PT;
            }
            if m == Mutation::KeywordFilterDependencyIgnored {
                pf.chars_reads &= !gx_state::event::chars_field::CHARS_ABILITIES;
            }
            filters.push((routine, pf));
        }
    }
    Ok((st, parts, filters))
}
