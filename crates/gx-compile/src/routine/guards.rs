//! `gx-compile::routine::guards`: runtime loop guards split out of an
//! `ObjSet::Zone` filter (`Not(SameObject(_))`, dynamic owner, and dynamic
//! `Filter::Compare`; CR 107.1, 107.3, 109.2).

use gx_ir::filter::{Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Prop, Relation};
use gx_ir::value::{Cmp, Value};
use gx_prog::filter::prop;
use gx_prog::op::REGS;

use super::{Compiled, Text, amount};
use crate::filter::Refusal;

pub(crate) fn resolve_obj(o: ObjRef, t: &mut Text<'_>) -> Result<String, Refusal> {
    match o {
        ObjRef::Source => Ok("ctx.self".into()),
        ObjRef::Target(i) => Ok(format!("r{i}")),
        ObjRef::AttachedToSource => {
            let r = t.reg()?;
            t.lines
                .push(format!("GET r{r}, ctx.self, #{}", prop::ATTACHED));
            Ok(format!("r{r}"))
        }
        // The source's card is a filter atom, never an operand: it names the
        // card the source became, which a routine holds no reference to.
        ObjRef::SourceCard => Err("compile:source card as an object".into()),
    }
}

/// Whether an object reference is one a loop can skip as an identity
/// (`Not(SameObject(o))`, CR 109.2). The source's card is not one: no routine
/// holds it, so it stays in the filter as an atom (CR 400.7).
fn skippable(o: &ObjRef) -> bool {
    matches!(o, ObjRef::Source | ObjRef::Target(_))
}

pub(crate) fn owner_needs_live_guard(p: &PlayerRef) -> bool {
    matches!(
        p,
        PlayerRef::ControllerOf(ObjRef::AttachedToSource)
            | PlayerRef::OwnerOf(ObjRef::AttachedToSource)
    )
}

/// Emits `EQ` + placeholder `JUMP_IF` skips for each object in `excluded`,
/// allocating one shared scratch register from `next` when non-empty.
pub(crate) fn emit_skips(
    lines: &mut Vec<String>,
    next: &mut u8,
    loop_reg: u8,
    excluded: &[ObjRef],
) -> Result<Vec<(u8, usize)>, Refusal> {
    if excluded.is_empty() {
        return Ok(Vec::new());
    }
    let k = *next;
    if u16::from(k) >= REGS {
        return Err("compile:registers".into());
    }
    *next += 1;
    let mut skips = Vec::with_capacity(excluded.len());
    for &ex in excluded {
        let ex_op = match ex {
            ObjRef::Source => "ctx.self".to_owned(),
            ObjRef::Target(i) => format!("r{i}"),
            ObjRef::AttachedToSource => {
                let tmp = *next;
                if u16::from(tmp) >= REGS {
                    return Err("compile:registers".into());
                }
                *next += 1;
                lines.push(format!("GET r{tmp}, ctx.self, #{}", prop::ATTACHED));
                lines.push(format!("LOAD r{k}, #0"));
                format!("r{tmp}")
            }
            ObjRef::SourceCard => return Err("compile:source card as an object".into()),
        };
        lines.push(format!("EQ r{k}, r{loop_reg}, {ex_op}"));
        skips.push((k, lines.len()));
        lines.push(String::new());
    }
    Ok(skips)
}

/// Patches placeholders from [`emit_skips`] to jump to `next`.
pub(crate) fn patch_skips(lines: &mut [String], skips: &[(u8, usize)], next: usize) {
    for &(k, at) in skips {
        if let Some(l) = lines.get_mut(at) {
            *l = format!("JUMP_IF r{k}, #{next}");
        }
    }
}

/// A dynamic `Filter::Compare` split out of a routine set filter when its
/// right-hand side is not a fixed constant (CR 107.1, 107.3).
pub(crate) struct DynCompare {
    prop: Prop,
    cmp: Cmp,
    rhs: Value,
}

/// A [`DynCompare`] whose right-hand side has already been evaluated into an
/// operand before entering a `FOR_EACH_OBJ` loop.
pub(crate) struct EvalCompare {
    prop: Prop,
    cmp: Cmp,
    rhs: String,
}

/// A zone object set split into its static filter, negated object-identity
/// skips (CR 109.2), an optional runtime owner guard `(player, want_equal)`,
/// and any dynamic `Filter::Compare` guards.
pub(crate) struct ZoneSet {
    pub(crate) filter: Filter,
    pub(crate) excluded: Vec<ObjRef>,
    pub(crate) owner: Option<(PlayerRef, bool)>,
    pub(crate) guards: Vec<DynCompare>,
    pub(crate) event_group: bool,
}

fn invert_cmp(c: Cmp) -> Cmp {
    match c {
        Cmp::Eq => Cmp::Ne,
        Cmp::Ne => Cmp::Eq,
        Cmp::Lt => Cmp::Ge,
        Cmp::Le => Cmp::Gt,
        Cmp::Gt => Cmp::Le,
        Cmp::Ge => Cmp::Lt,
    }
}

/// Splits top-level conjunction clauses of `f` into static filter atoms,
/// negated object-identity skips (`Not(SameObject(_))`, including De Morgan
/// `Not(AnyOf([...]))`), and dynamic `Compare` guards.
fn split_clauses(
    f: &Filter,
    keep: &mut Vec<Filter>,
    excluded: &mut Vec<ObjRef>,
    guards: &mut Vec<DynCompare>,
) {
    match f {
        Filter::Any => {}
        Filter::AllOf(parts) => {
            for p in parts {
                split_clauses(p, keep, excluded, guards);
            }
        }
        Filter::Not(inner) => match inner.as_ref() {
            Filter::SameObject(o) if skippable(o) => {
                if !excluded.contains(o) {
                    excluded.push(*o);
                }
            }
            Filter::AnyOf(v)
                if v.iter()
                    .any(|x| matches!(x, Filter::SameObject(o) if skippable(o))) =>
            {
                for x in v {
                    if let Filter::SameObject(o) = x
                        && skippable(o)
                    {
                        if !excluded.contains(o) {
                            excluded.push(*o);
                        }
                    } else {
                        split_clauses(&Filter::Not(Box::new(x.clone())), keep, excluded, guards);
                    }
                }
            }
            Filter::Compare(p, c, v) if !matches!(v, Value::Fixed(_)) => {
                guards.push(DynCompare {
                    prop: *p,
                    cmp: invert_cmp(*c),
                    rhs: v.clone(),
                });
            }
            _ => keep.push(f.clone()),
        },
        Filter::Compare(p, c, v) if !matches!(v, Value::Fixed(_)) => {
            guards.push(DynCompare {
                prop: *p,
                cmp: *c,
                rhs: v.clone(),
            });
        }
        _ => keep.push(f.clone()),
    }
}

/// Splits an `ObjSet::Zone` into its static filter, excluded-object skips,
/// dynamic owner guard, and dynamic `Filter::Compare` guards.
pub(crate) fn set_filter_owner(s: &ObjSet) -> Result<ZoneSet, Refusal> {
    if matches!(s, ObjSet::EventGroup) {
        return Ok(ZoneSet {
            filter: Filter::Any,
            excluded: Vec::new(),
            owner: None,
            guards: Vec::new(),
            event_group: true,
        });
    }
    let ObjSet::Zone {
        zone,
        players,
        filter,
    } = s
    else {
        return Err("compile:one object as a set".into());
    };
    let mut keep = vec![Filter::Zone(*zone)];
    let mut excluded = Vec::new();
    let mut guards = Vec::new();
    split_clauses(filter, &mut keep, &mut excluded, &mut guards);
    let owner = match players {
        None | Some(PlayerSet::All) => None,
        Some(PlayerSet::One(PlayerRef::You)) => {
            keep.push(Filter::Owner(Relation::You));
            None
        }
        Some(PlayerSet::Opponents(PlayerRef::You)) => {
            keep.push(Filter::Owner(Relation::Opponent));
            None
        }
        Some(PlayerSet::One(p)) => Some((*p, true)),
        Some(PlayerSet::Opponents(p)) => Some((*p, false)),
    };
    Ok(ZoneSet {
        filter: Filter::AllOf(keep),
        excluded,
        owner,
        guards,
        event_group: false,
    })
}

/// A set's object filter: its zone, whose, and what, with negated object
/// identity (`Not(SameObject(_))`) split off as skips (CR 109.2). Refuses
/// dynamic owner, dynamic numeric guards, or an event group.
pub(crate) fn set_filter(s: &ObjSet) -> Result<(Filter, Vec<ObjRef>), Refusal> {
    let zs = set_filter_owner(s)?;
    if zs.event_group {
        return Err("engine:event group".into());
    }
    if zs.owner.is_some() {
        return Err("engine:set of another player's zone".into());
    }
    if !zs.guards.is_empty() {
        return Err("engine:filter number".into());
    }
    Ok((zs.filter, zs.excluded))
}

/// Evaluates every dynamic comparison's right-hand side before the loop.
pub(crate) fn eval_guards(
    guards: &[DynCompare],
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<Vec<EvalCompare>, Refusal> {
    let mut out = Vec::with_capacity(guards.len());
    for g in guards {
        let rhs = amount(&g.rhs, c, t)?;
        out.push(EvalCompare {
            prop: g.prop,
            cmp: g.cmp,
            rhs,
        });
    }
    Ok(out)
}

/// Emits excluded-object, dynamic owner, and dynamic comparison skip guards
/// for loop register `r{o}`, returning `(flag_reg, patch_pc, jump_if_true)`.
pub(crate) fn emit_guards(
    o: u8,
    excluded: &[ObjRef],
    owner: Option<(String, bool)>,
    guards: &[EvalCompare],
    t: &mut Text<'_>,
) -> Result<Vec<(u8, usize, bool)>, Refusal> {
    let mut skips = Vec::new();
    let mut k_reg = None;
    if !excluded.is_empty() {
        let k = t.reg()?;
        k_reg = Some(k);
        for &ex in excluded {
            let ex_op = resolve_obj(ex, t)?;
            if ex == ObjRef::AttachedToSource {
                t.lines.push(format!("LOAD r{k}, #0"));
            }
            t.lines.push(format!("EQ r{k}, r{o}, {ex_op}"));
            let at = t.pc();
            t.lines.push(String::new());
            skips.push((k, at, true));
        }
    }
    if let Some((who, want_eq)) = owner {
        let k = match k_reg {
            Some(k) => k,
            None => {
                let k = t.reg()?;
                k_reg = Some(k);
                k
            }
        };
        let cmp_op = if want_eq { "NE" } else { "EQ" };
        t.lines.push(format!("GET r{k}, r{o}, #{}", prop::OWNER));
        t.lines.push(format!("{cmp_op} r{k}, r{k}, {who}"));
        let at = t.pc();
        t.lines.push(String::new());
        skips.push((k, at, true));
    }
    if !guards.is_empty() {
        let v = t.reg()?;
        let k = match k_reg {
            Some(k) => k,
            None => t.reg()?,
        };
        for g in guards {
            let code = match g.prop {
                Prop::Power => prop::POWER,
                Prop::Toughness => prop::TOUGHNESS,
                Prop::ManaValue => prop::MANA_VALUE,
            };
            t.lines.push(format!("GET r{v}, r{o}, #{code}"));
            let cmp_line = match g.cmp {
                Cmp::Eq => format!("EQ r{k}, r{v}, {}", g.rhs),
                Cmp::Ne => format!("NE r{k}, r{v}, {}", g.rhs),
                Cmp::Lt => format!("LT r{k}, r{v}, {}", g.rhs),
                Cmp::Le => format!("LE r{k}, r{v}, {}", g.rhs),
                Cmp::Gt => format!("LT r{k}, {}, r{v}", g.rhs),
                Cmp::Ge => format!("LE r{k}, {}, r{v}", g.rhs),
            };
            t.lines.push(cmp_line);
            let at = t.pc();
            t.lines.push(String::new());
            skips.push((k, at, false));
        }
    }
    Ok(skips)
}

/// Patches skip jumps produced by [`emit_guards`] to jump to `next`.
pub(crate) fn patch_guards(skips: &[(u8, usize, bool)], next: usize, t: &mut Text<'_>) {
    for &(k, at, on_true) in skips {
        if let Some(l) = t.lines.get_mut(at) {
            let op = if on_true { "JUMP_IF" } else { "JUMP_IF_NOT" };
            *l = format!("{op} r{k}, #{next}");
        }
    }
}
