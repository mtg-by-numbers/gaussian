//! `gx-scenario::run::engine::program::cr2_layers`: the `layers` lane's card-table
//! words compiled for the engine. A layer word becomes one layer part: of a
//! static of its row (routine `STATIC_ROUTINES + row * 8 + k`), or, with
//! `eot`, of the effect its spell makes (routine `row + 1`, the parts after the
//! base `effect` words'), whose routine is generated as the base's is.
//! Mutations (`mutant::cr2_layers`) read the layer or the part wrongly.

use super::{Ids, Row, STATIC_ROUTINES, ScenarioProgram, TriggerWord, routine};
use crate::dsl::{Def, EffectScope, LayerOp, LayerPart, LayerScope, Scope};
use crate::run::engine::Mutation;
use crate::run::engine::mutant::core_copy::M as CoreCopy;
use crate::run::engine::mutant::cr2_layers::M;
use gx_view::ce::part::{Filter, Op, Part, Rel, Static, layer, zone_bit};

const CREATURE: u16 = 1 << 3;

/// The two registers a copy word's `CopyVal` is held in while its effect is
/// made: the same last two `gx_compile::layout::copy::COPY_REGS` names, so a
/// card and a def read one 1a part the same way (CR 707.2, 611.2d).
const COPY_REGS: (i16, i16) = (6, 7);

/// The `COPY_VALUE` that fills [`COPY_REGS`] with the copiable values of def
/// `d`'s copy-of target, in printed order (CR 707.2). `CopyValuesLost` reads
/// none of them: the registers stay zero, so the part makes a blank object.
fn copy_values(d: &Def, m: Mutation) -> String {
    if m == Mutation::CopyValuesLost {
        return String::new();
    }
    d.cr2_layers
        .list
        .iter()
        .filter_map(|l| match l.op {
            LayerOp::CopyOf { index, .. } => {
                Some(format!("COPY_VALUE r{}, r{index}\n", COPY_REGS.0))
            }
            _ => None,
        })
        .collect()
}

/// The `layers` lane's `triggered` event words.
pub(super) const TRIGGERS: &[TriggerWord] = &[];

fn wrong(m: Mutation) -> Option<M> {
    match m {
        Mutation::Cr2Layers(w) => Some(w),
        _ => None,
    }
}

/// Whom a static layer word affects.
fn static_filter(s: Scope) -> Filter {
    match s {
        Scope::This => Filter::SELF,
        Scope::Attached => Filter::ATTACHED,
        _ => Filter {
            types_any: CREATURE,
            ctl: match s {
                Scope::YourCreatures | Scope::OthersYours => Rel::You,
                Scope::Opponents => Rel::Opponent,
                _ => Rel::Any,
            },
            other: matches!(s, Scope::OtherCreatures | Scope::OthersYours),
            ..Filter::default()
        },
    }
}

fn layer_filter(scope: LayerScope) -> Filter {
    match scope {
        LayerScope::Static(s) => static_filter(s),
        LayerScope::YourPermanents => Filter {
            ctl: Rel::You,
            ..Filter::default()
        },
        LayerScope::OfType(types_any) => Filter {
            types_any,
            ..Filter::default()
        },
        LayerScope::Effect(e) => Filter {
            ctl: if e == EffectScope::EachYours {
                Rel::You
            } else {
                Rel::Any
            },
            ..Filter::default()
        },
    }
}

/// A counted part's `arg` as the mutation reads it: `CountSkipsYards` reads
/// the battlefield alone, so a count's graveyard bits are clear (CR 107.1a,
/// 613.4a).
fn counted(arg: u64, m: Mutation) -> u64 {
    if m == Mutation::CountSkipsYards {
        arg & !gx_view::ce::part::COUNT_YARDS
    } else {
        arg
    }
}

/// The layer-1a part of a `copy-of` word (CR 707.2, 613.1a): it reads the
/// `CopyVal` the routine's `COPY_VALUE` left in [`COPY_REGS`]. `None` for
/// every other word. `CopyPartIgnored` serves a layer-7c +0/+0 part in its
/// place, so the effect adds nothing.
fn copy_part(l: &LayerPart, m: Mutation) -> Option<Part> {
    if !matches!(l.op, LayerOp::CopyOf { .. }) {
        return None;
    }
    let (layer, op, p, t) = match m {
        Mutation::CoreCopy(CoreCopy::CopyPartIgnored) => (layer::L7C, Op::ModPt, 0, 0),
        _ => (layer::L1A, Op::Copy, COPY_REGS.0, COPY_REGS.1),
    };
    Some(Part {
        ext: 0,
        layer,
        op,
        arg: 0,
        p,
        t,
        from_regs: true,
        cda: false,
        filter: layer_filter(l.scope),
    })
}

/// The part a layer word is, as the mutation reads it; `None` when it is
/// dropped.
fn part(l: &LayerPart, m: Mutation) -> Option<Part> {
    let w = wrong(m);
    let (lay, op, arg, p, t) = match l.op {
        LayerOp::SetPt(_, _)
            if !l.cda
                && !matches!(l.scope, LayerScope::Effect(_))
                && w == Some(M::StaticSizeIgnored) =>
        {
            return None;
        }
        LayerOp::SetPt(p, t) => {
            let effect = matches!(l.scope, LayerScope::Effect(_));
            let lay = match (l.cda, w) {
                (_, Some(M::SetPtLate)) => layer::L7D,
                _ if effect && w == Some(M::EffectsFirst) => layer::L7A,
                _ if effect && w == Some(M::EffectsLast) => layer::L7C,
                (true, _) => layer::L7A,
                _ => layer::L7B,
            };
            (lay, Op::SetPt, 0, p, t)
        }
        LayerOp::SetPtCount(_) if w == Some(M::CdaCountDropped) => return None,
        LayerOp::SetPtCount(arg) => {
            let lay = if w == Some(M::SetPtLate) {
                layer::L7D
            } else {
                layer::L7A
            };
            (lay, Op::SetPtCount, counted(arg, m), 1, 1)
        }
        LayerOp::Switch => {
            let lay = if w == Some(M::SwitchEarly) {
                layer::L7A
            } else {
                layer::L7D
            };
            (lay, Op::Switch, 0, 0, 0)
        }
        LayerOp::SetColours(_) | LayerOp::AddColours(_) if w == Some(M::ColoursDropped) => {
            return None;
        }
        LayerOp::SetColours(c) => (layer::L5, Op::SetColors, u64::from(c), 0, 0),
        LayerOp::AddColours(c) => {
            let op = if w == Some(M::ColourAddReplaces) {
                Op::SetColors
            } else {
                Op::AddColors
            };
            (layer::L5, op, u64::from(c), 0, 0)
        }
        LayerOp::AddTypes(_)
            if w == Some(M::TypeAddDropped) || m == Mutation::SubtypeEffectsDropped =>
        {
            return None;
        }
        LayerOp::AddTypes(ty) => {
            let op = if w == Some(M::TypeAddReplaces) {
                Op::SetTypes
            } else {
                Op::AddTypes
            };
            (layer::L4, op, u64::from(ty), 0, 0)
        }
        // `AddTypes` reads bits 16..24 of its `arg` as supertypes (the walk's
        // 24-bit field, CR 613.1d).
        LayerOp::AddSupertypes(s) => (layer::L4, Op::AddTypes, u64::from(s) << 16, 0, 0),
        LayerOp::SetTypes(_) if m == Mutation::SubtypeEffectsDropped => return None,
        LayerOp::SetTypes(ty) => {
            let op = if w == Some(M::TypeSetAdds) {
                Op::AddTypes
            } else {
                Op::SetTypes
            };
            (layer::L4, op, u64::from(ty), 0, 0)
        }
        LayerOp::LoseAll
            if w == Some(M::LoseAllDropped) || m == Mutation::ToxicRemoveAllIgnored =>
        {
            return None;
        }
        LayerOp::LoseAll => (layer::L6, Op::RemoveAll, 0, 0, 0),
        // A copy word is [`copy_part`]'s; `part` never sees one.
        LayerOp::CopyOf { .. } => return copy_part(l, m),
    };
    let (op, p, t) = crate::run::engine::mutant::cr_2xx_3xx_a::part(l.cda, op, p, t, m);
    Some(Part {
        ext: 0,
        layer: lay,
        op,
        arg,
        p,
        t,
        from_regs: false,
        cda: (l.cda && w != Some(M::CdaNotFirst))
            || (m == Mutation::SetStaticFirst && l.op == LayerOp::LoseAll),
        filter: layer_filter(l.scope),
    })
}

/// The routine of a def with `eot` layer words and no `effect` word or `does`:
/// the base's (`program::effects::text`), for the first such word's scope.
/// A copy-of word reads its `CopyVal` first (CR 707.2, 611.2d).
fn effect_text(d: &Def, m: Mutation) -> Option<String> {
    if !d.effects.list.is_empty() || d.does.is_some() {
        return None;
    }
    let first = d.cr2_layers.list.iter().find_map(|l| match l.scope {
        LayerScope::Effect(s) => Some((l, s)),
        _ => None,
    })?;
    let (l, s) = first;
    // A layer word's `eot` scope is always until end of turn; `copy-of` may
    // be written without it (an indefinite effect).
    let dur = match l.op {
        LayerOp::CopyOf { eot, .. } => u8::from(eot),
        _ => 1,
    };
    let copy = copy_values(d, m);
    Some(match s {
        EffectScope::Target => format!("{copy}ADD_EFFECT #0, r0, #{dur}; RET"),
        EffectScope::EachYours | EffectScope::Each => format!(
            "{copy}SET_OP s0, s0, #0; FOR_EACH_OBJ r1, #0, #4; SET_ADD s0, r1, #0; NEXT #1; \
             ADD_EFFECT #256, ctx.self, #{dur}; RET"
        ),
    })
}

/// The `layers` lane's part of def `i`'s row: the routine that makes its
/// `eot` effects.
pub(super) fn row(
    d: &Def,
    _i: usize,
    _ids: &mut Ids,
    mutation: Mutation,
    row: &mut Row,
) -> Result<(), String> {
    if let Some(t) = effect_text(d, mutation) {
        row.ops = routine(Some(&t))?;
    }
    Ok(())
}

/// The wrong engines that read a built row: `SelfStaticOnlyOnBattlefield`
/// drops a spell's own cost reduction (CR 604.5), and
/// `ReturnsEvenIfSourceGone` drops the check that an "until this leaves"
/// exile makes first, whether its source is still there (CR 610.3b).
fn wrong_rows(p: &mut ScenarioProgram, defs: &[&Def], mutation: Mutation) {
    use gx_prog::casting::flag;
    use gx_prog::op::Opcode;
    for (i, d) in defs.iter().enumerate() {
        let Some(row) = p.rows.get_mut(i) else {
            continue;
        };
        match mutation {
            Mutation::SelfStaticOnlyOnBattlefield => {
                row.casting.retain(|c| c.flags != flag::REDUCE);
            }
            Mutation::ReturnsEvenIfSourceGone if !d.cr2_delayed.until.is_empty() => {
                let guarded = |ops: &[gx_prog::op::d02_ir_program_filters::Op]| {
                    ops.len() > 4 && ops[0].is(Opcode::BasePt) && ops[3].is(Opcode::Ret)
                };
                let routines = std::iter::once(&mut row.ops)
                    .chain(row.abilities.iter_mut().map(|a| &mut a.ops))
                    .chain(row.triggers.iter_mut().map(|t| &mut t.ops));
                for ops in routines {
                    if guarded(ops) {
                        ops.drain(..4);
                    }
                }
            }
            _ => {}
        }
    }
}

/// The `layers` lane's links between rows, after every row is built: each
/// static word a static of its row, each `eot` word a part of its effect.
pub(super) fn link(
    p: &mut ScenarioProgram,
    defs: &[&Def],
    _ids: &mut Ids,
    mutation: Mutation,
) -> Result<(), (usize, String)> {
    wrong_rows(p, defs, mutation);
    for (i, d) in defs.iter().enumerate() {
        let mut effect_at = u8::try_from(d.effects.list.len()).unwrap_or(u8::MAX);
        for l in &d.cr2_layers.list {
            let made = part(l, mutation);
            match l.scope {
                LayerScope::Effect(_) => {
                    if let Some(x) = made {
                        p.effects
                            .insert((u16::try_from(i + 1).unwrap_or(u16::MAX), effect_at), x);
                        effect_at = effect_at.saturating_add(1);
                    }
                }
                LayerScope::Static(_) | LayerScope::YourPermanents | LayerScope::OfType(_) => {
                    let Some(x) = made else { continue };
                    let Some(row) = p.rows.get_mut(i) else {
                        continue;
                    };
                    let k = row.statics.len();
                    let r = u16::try_from(i * 8 + k)
                        .ok()
                        .filter(|_| k < 8)
                        .and_then(|r| STATIC_ROUTINES.checked_add(r))
                        .ok_or_else(|| (i, "at most 8 static abilities".to_string()))?;
                    // CR 604.3: a characteristic-defining ability functions in
                    // every zone; `CdaBattlefieldOnly` keeps it on the battlefield.
                    let zones = match (l.cda, wrong(mutation)) {
                        (true, Some(M::CdaBattlefieldOnly)) => zone_bit::BATTLEFIELD,
                        (true, _) => zone_bit::ALL,
                        (false, _) => 0,
                    };
                    row.statics.push(Static {
                        routine: r,
                        parts: 1,
                        zones,
                    });
                    p.parts.insert(r, x);
                }
            }
        }
    }
    Ok(())
}
