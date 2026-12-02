//! `gx-compile::effects`: continuous effects a spell or an ability makes
//! (CR 611.2) to layer parts and an `ADD_EFFECT`.
//!
//! An effect's changes become one [`EffectPart`] each, in printed order: a
//! pump a layer-7c part (CR 613.4c), a keyword grant a layer-6 part (CR
//! 613.1f), a control change a layer-2 part (CR 613.1b). Effect `k` of a
//! routine owns part indices `k * 8 ..` of that routine's [`Table`], so a
//! record expands to its own parts and stops at the next effect's gap
//! (06 "Records": up to a non-layer part). [`rows`] builds the tables of a
//! card in the order `layout::compile` meets its routines.
//!
//! [`line`] emits the routine's ops (02 "Op catalogue", `ADD_EFFECT`):
//!
//! | Whom | Ops |
//! |---|---|
//! | a target `i`, or the source | `ADD_EFFECT #part, ri, #dur` (`ctx.self` for the source) |
//! | the objects of a set | `SET_OP s0, s0, #0`, a `FOR_EACH_OBJ` loop of `SET_ADD s0, r, #0`, then `ADD_EFFECT #part \| 1 << 8, ctx.self, #dur` |
//!
//! The set is filled before the effect is made and copied into one locked
//! set (CR 611.2c): one record, not one per object. An amount of X loads
//! `ctx.x` into a register and the part reads it from the registers when
//! the effect is made (CR 611.2d); its fixed partner is loaded beside it.
//!
//! Refusals: `engine:effect parts` (more than 7 changes),
//! `engine:effect count` (more than 32 effects in one routine),
//! `engine:effect two X pumps` (two pumps reading different numbers).
//!
//! Design: [06-layers.md](../../../docs/hld/06-layers.md), [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

use crate::filter::{Refusal, Subtypes};
use crate::layout::keyword_bit;
use crate::routine::{
    Compiled, emit_skips, event_group_filter_ref, filter_ref, patch_skips, set_filter,
};
use crate::statics::Op;
use gx_ir::ability::Ability;
use gx_ir::card::Card;
use gx_ir::change::{Amount, Change};
use gx_ir::continuous::Continuous;
use gx_ir::effect::{Body, Effect, Recipient};
use gx_ir::filter::{ObjRef, ObjSet};
use gx_prog::op::REGS;

/// Part indices each effect owns in its routine's table.
pub const SLOT: usize = 8;
/// Effects one routine may make (`SLOT` parts each in a u8 part index).
pub const MAX_EFFECTS: usize = 256 / SLOT;
/// `ADD_EFFECT`'s duration code for "until end of turn" (gx-state
/// `ce::dur::END_OF_TURN`, CR 611.2a, 514.2).
pub const END_OF_TURN: u16 = 1;
/// `ADD_EFFECT`'s `a` bit: the scope is set register `(a >> 8) - 1`.
pub const SET_SCOPE: u16 = 1 << 8;

/// The registers an X pump's two numbers are loaded into just before its
/// `ADD_EFFECT`, which copies them into the record (CR 611.2d): the last
/// two, so a target register (`r0` to `r5`) is never overwritten.
pub const X_REGS: (u8, u8) = (REGS as u8 - 2, REGS as u8 - 1);

/// One layer part of an effect.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EffectPart {
    /// What it does. For a part read from the registers, `ModPt`'s `p` and
    /// `t` are the registers holding the two numbers when the effect is made.
    pub op: Op,
    /// Its numbers are read from the registers (CR 611.2d).
    pub from_regs: bool,
}

/// One routine's effects: effect `k`'s parts are part indices `k * 8 + i`.
pub type Table = Vec<Vec<EffectPart>>;

/// A card's effect tables, one per routine (`layout::Row::effects`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Rows {
    /// The spell's routine.
    pub spell: Table,
    /// Each activated ability's, in order.
    pub abilities: Vec<Table>,
    /// Each triggered ability's, in order.
    pub triggers: Vec<Table>,
}

impl Rows {
    /// Part `part` of the table `t`.
    pub fn part(t: &Table, part: u8) -> Option<EffectPart> {
        let p = usize::from(part);
        t.get(p / SLOT)?.get(p % SLOT).copied()
    }
}

/// The registers an X pump reads, or the fixed number's immediate.
fn operand(a: Amount) -> String {
    match a {
        Amount::Fixed(n) => format!("#{}", n as u16),
        Amount::X => "ctx.x".into(),
    }
}

/// The parts of one effect; `regs` are the registers its X pump reads.
fn parts(
    x: &Continuous,
    regs: Option<(u8, u8)>,
    st: &Subtypes,
) -> Result<Vec<EffectPart>, Refusal> {
    if x.changes.len() >= SLOT {
        return Err("engine:effect parts".into());
    }
    x.changes
        .iter()
        .map(|c| {
            Ok(match *c {
                Change::Pump {
                    power: Amount::Fixed(p),
                    toughness: Amount::Fixed(t),
                } => EffectPart {
                    op: Op::ModPt { p, t },
                    from_regs: false,
                },
                Change::Pump { .. } => {
                    let (p, t) = regs.ok_or("engine:effect two X pumps")?;
                    EffectPart {
                        op: Op::ModPt {
                            p: i16::from(p),
                            t: i16::from(t),
                        },
                        from_regs: true,
                    }
                }
                Change::GrantKeyword(k) => {
                    let m = keyword_bit(k);
                    if m == 0 {
                        return Err("engine:keyword bit".to_owned());
                    }
                    EffectPart {
                        op: Op::AddKeywords(m),
                        from_regs: false,
                    }
                }
                Change::Control => EffectPart {
                    op: Op::Control,
                    from_regs: false,
                },
                Change::Rule(ref x) => EffectPart {
                    op: crate::rule::op(x),
                    from_regs: false,
                },
                Change::Cda(ref x) => EffectPart {
                    op: crate::cda::effect_op(x, st)?.ok_or("engine:effect change")?,
                    from_regs: false,
                },
            })
        })
        .collect()
}

/// The one X pump of an effect, if any; two different ones refuse.
fn x_pump(x: &Continuous) -> Result<Option<(Amount, Amount)>, Refusal> {
    let mut found = None;
    for c in &x.changes {
        if let Change::Pump { power, toughness } = *c
            && (power == Amount::X || toughness == Amount::X)
        {
            if found.is_some_and(|f| f != (power, toughness)) {
                return Err("engine:effect two X pumps".into());
            }
            found = Some((power, toughness));
        }
    }
    Ok(found)
}

/// One body's table, in the order [`line`] numbers its effects, nested
/// ones included ([`crate::walk::all`]).
fn table(b: &Body, st: &Subtypes) -> Result<Table, Refusal> {
    let mut t = Table::new();
    for e in crate::walk::all(&b.effects) {
        if let Effect::Continuous(x) = e {
            if t.len() == MAX_EFFECTS {
                return Err("engine:effect count".into());
            }
            let regs = x_pump(x)?.map(|_| X_REGS);
            t.push(parts(x, regs, st)?);
        }
    }
    Ok(t)
}

/// A card's effect tables (`layout::compile` order: the spell, each
/// activated ability, each triggered ability).
pub fn rows(c: &Card, st: &Subtypes) -> Result<Rows, Refusal> {
    let mut r = Rows::default();
    for a in &c.abilities {
        match a {
            Ability::Spell(b) => r.spell = table(b, st)?,
            Ability::Activated { body, .. } => r.abilities.push(table(body, st)?),
            Ability::Triggered { body, .. } => r.triggers.push(table(body, st)?),
            _ => {}
        }
    }
    Ok(r)
}

fn reg(next: &mut u8) -> Result<u8, Refusal> {
    let r = *next;
    if u16::from(r) >= REGS {
        return Err("compile:registers".into());
    }
    *next += 1;
    Ok(r)
}

/// Whether a routine's text names set register 0: its `regs` byte then
/// asks for one set register (02 "Set registers").
pub fn sets(lines: &[String]) -> u8 {
    u8::from(lines.iter().any(|l| l.contains(" s0,"))) << 4
}

/// Emits one effect's ops: the X registers, the set fill, `ADD_EFFECT`.
/// `k` is the effect's index in its routine (count of earlier ones).
pub(crate) fn line(
    x: &Continuous,
    c: &mut Compiled,
    lines: &mut Vec<String>,
    next: &mut u8,
    st: &Subtypes,
) -> Result<(), Refusal> {
    let k = lines.iter().filter(|l| l.starts_with("ADD_EFFECT")).count();
    if k >= MAX_EFFECTS {
        return Err("engine:effect count".into());
    }
    if let Some((p, t)) = x_pump(x)? {
        let (rp, rt) = X_REGS;
        if c.targets > rp {
            return Err("engine:effect X registers".into());
        }
        c.x |= p == Amount::X || t == Amount::X;
        lines.push(format!("LOAD r{rp}, {}", operand(p)));
        lines.push(format!("LOAD r{rt}, {}", operand(t)));
        *next = (*next).max(rt + 1);
    }
    let part = k * SLOT;
    let dur = END_OF_TURN;
    match &x.on {
        Recipient::Target(i) => lines.push(format!("ADD_EFFECT #{part}, r{i}, #{dur}")),
        Recipient::Objects(ObjSet::One(o)) => {
            let o = match o {
                ObjRef::Source => "ctx.self".to_owned(),
                ObjRef::Target(i) => format!("r{i}"),
                ObjRef::AttachedToSource => {
                    let r = reg(next)?;
                    lines.push(format!(
                        "GET r{r}, ctx.self, #{}",
                        gx_prog::filter::prop::ATTACHED
                    ));
                    format!("r{r}")
                }
            };
            lines.push(format!("ADD_EFFECT #{part}, {o}, #{dur}"));
        }
        Recipient::Objects(s) => {
            let (f, excluded) = if matches!(s, ObjSet::EventGroup) {
                (event_group_filter_ref(c), Vec::new())
            } else {
                let (fl, ex) = set_filter(s)?;
                (filter_ref(c, &fl, st)?, ex)
            };
            let r = reg(next)?;
            lines.push("SET_OP s0, s0, #0".into());
            let head = lines.len();
            lines.push(String::new());
            let skips = emit_skips(lines, next, r, &excluded)?;
            lines.push(format!("SET_ADD s0, r{r}, #0"));
            let nx = lines.len();
            lines.push(format!("NEXT #{head}"));
            let end = lines.len();
            let a = part as u16 | SET_SCOPE;
            lines.push(format!("ADD_EFFECT #{a}, ctx.self, #{dur}"));
            if let Some(l) = lines.get_mut(head) {
                *l = format!("FOR_EACH_OBJ r{r}, {f}, #{end}");
            }
            patch_skips(lines, &skips, nx);
        }
        Recipient::Players(_) => return Err("EffectSubjects::Players".into()),
    }
    Ok(())
}
