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
//! the effect is made (CR 611.2d); its fixed partner is loaded beside it. A
//! copy change reads its object's copiable values the same way, with
//! `COPY_VALUE` into the two registers its layer-1a part reads
//! (`crate::layout::copy`, CR 707.2).
//!
//! Refusals: `engine:effect parts` (more than 7 changes),
//! `engine:effect count` (more than 32 effects in one routine),
//! `engine:effect two X pumps` (two pumps reading different numbers).
//!
//! Design: [06-layers.md](../../../docs/hld/06-layers.md), [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

mod live;

use crate::filter::{Refusal, Subtypes};
use crate::layout::granted::Granted;
use crate::layout::granted_bits;
use crate::routine::{
    Compiled, Text, amount as routine_amount, emit_guards, emit_skips, eval_guards,
    event_group_filter_ref, filter_ref_regs, patch_skips, set_filter, set_filter_seats,
};
use crate::statics::{Op, Scope};
use gx_ir::ability::Ability;
use gx_ir::arith::Expr;
use gx_ir::card::Card;
use gx_ir::change::{Amount, Change};
use gx_ir::continuous::Continuous;
use gx_ir::effect::{Body, Effect, Recipient};
use gx_ir::filter::{ObjRef, ObjSet};
use gx_ir::keyword::Keyword;
use gx_ir::value::Value;
use gx_prog::op::REGS;

/// Part indices each effect owns in its routine's table.
pub const SLOT: usize = 8;
/// Effects one routine may make (`SLOT` parts each in a u8 part index).
pub const MAX_EFFECTS: usize = 256 / SLOT;
/// `ADD_EFFECT`'s duration code for "until end of turn" (gx-state
/// `ce::dur::END_OF_TURN`, CR 611.2a, 514.2).
pub const END_OF_TURN: u16 = 1;

/// The `ADD_EFFECT` duration operand for no stated end (`ce::dur::INDEFINITE`,
/// CR 611.2a, 611.2b, 400.7).
pub const INDEFINITE: u16 = 0;
/// `ADD_EFFECT`'s `a` bit: the scope is set register `(a >> 8) - 1`.
pub const SET_SCOPE: u16 = 1 << 8;
/// `ADD_EFFECT`'s `a` bit: no locked scope; the part's filter is read at each
/// walk (`gx_core::exec::effect`, CR 611.2c).
pub const LIVE_SCOPE: u16 = 1 << 12;
/// `CAST`'s `b` bit: cast without paying its mana cost
/// (`gx_core::exec::cast_flag::FREE`, CR 118.9).
pub const CAST_FREE: u16 = 1;
/// `CAST`'s `b` bit: cast at most one of the set's candidates, its caster's
/// choice when there are two or more (`gx_core::exec::cast_flag::ONE`;
/// CR 608.2g, 608.2d).
pub const CAST_ONE: u16 = 64;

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
    /// The part's scope when its effect is read live, as the layer walk
    /// tests it each refresh (CR 611.2c, [`live`]); `None`: the record's
    /// locked scope.
    pub live: Option<Scope>,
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

impl EffectPart {
    /// A part of a locked effect.
    pub const fn new(op: Op, from_regs: bool) -> Self {
        Self {
            op,
            from_regs,
            live: None,
        }
    }
}

impl Rows {
    /// Part `part` of the table `t`.
    pub fn part(t: &Table, part: u8) -> Option<EffectPart> {
        let p = usize::from(part);
        t.get(p / SLOT)?.get(p % SLOT).copied()
    }
}

/// The operand of an object a change names, for an op that reads it: the
/// source, a target register, or the object its source is attached to
/// (CR 115.1, 301.5f).
pub(crate) fn object_operand(o: &ObjRef, t: &mut Text<'_>) -> Result<String, Refusal> {
    Ok(match o {
        ObjRef::Source => "ctx.self".to_owned(),
        ObjRef::Target(i) => format!("r{i}"),
        ObjRef::AttachedToSource => {
            let r = t.reg()?;
            t.lines.push(format!(
                "GET r{r}, ctx.self, #{}",
                gx_prog::filter::prop::ATTACHED
            ));
            format!("r{r}")
        }
        // The source's card is a filter atom, never an effect's object.
        ObjRef::SourceCard => return Err("engine:effect source card".into()),
        // CR 400.7j: a paid object is read only as the power its leg wrote
        // to X, never as a change's object.
        ObjRef::Paid(_) => return Err("compile:paid object as an object (effect)".into()),
        // CR 608.2h, 303.4: the host now, or the one the source last had.
        ObjRef::AttachedToSourceLki => crate::routine::host_lki(t)?,
        // CR 400.7, 400.7j, 611.2c: the register the move of target `i` left
        // holds the object it made (`exec::moved`).
        ObjRef::TargetBecame(_) if crate::toggle::on("target-became-effect-uses-source") => {
            "ctx.self".to_owned()
        }
        ObjRef::TargetBecame(i) => format!("r{i}"),
        ObjRef::SourceBecame | ObjRef::EventDestination => {
            return Err("engine:object after a move not built: effect object".into());
        }
        // SK-E1 (seam 12-04): built by that lane.
        ObjRef::EventSubject => return Err("engine:event subject".into()),
    })
}

/// The first part of the routine's next table entry: one entry per
/// `ADD_EFFECT`, per `DELAY` (a delayed trigger's row, `routine::delayed_trigger`)
/// and per `REFLEX` (a reflexive trigger's row, `routine::reflexive`) emitted
/// so far, in [`crate::walk::all`] order.
pub(crate) fn next_part(t: &Text<'_>) -> Result<usize, Refusal> {
    let k = t
        .lines
        .iter()
        .filter(|l| {
            ["ADD_EFFECT", "DELAY", "REFLEX"]
                .iter()
                .any(|p| l.starts_with(p))
        })
        .count();
    if k >= MAX_EFFECTS {
        return Err("engine:effect count".into());
    }
    Ok(k * SLOT)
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
    granted: &mut Vec<Granted>,
) -> Result<Vec<EffectPart>, Refusal> {
    if x.changes.len() >= SLOT {
        return Err("engine:effect parts".into());
    }
    // CR 707.2, 613.2a: one `COPY_VALUE` fills the registers one copy part
    // reads, so two copy changes in one effect have no registers to share.
    if crate::layout::copy::one(x)?.is_some() && regs.is_some() {
        return Err("engine:effect copy registers".into());
    }
    // A granted mana ability with a choice of types is one part per type
    // (`granted::grant_all`, CR 605.1a): its later parts follow the rest.
    let mut more = Vec::new();
    let out: Vec<EffectPart> = x
        .changes
        .iter()
        .map(|c| {
            Ok(match c.clone() {
                Change::Pump {
                    power: Amount::Fixed(p),
                    toughness: Amount::Fixed(t),
                } => EffectPart::new(Op::ModPt { p, t }, false),
                Change::Pump { .. } | Change::PumpExpr { .. } => {
                    let (p, t) = regs.ok_or("engine:effect two X pumps")?;
                    EffectPart::new(
                        Op::ModPt {
                            p: i16::from(p),
                            t: i16::from(t),
                        },
                        true,
                    )
                }
                Change::GrantKeyword(k) => granted_keyword(k, st)?,
                Change::Control => EffectPart::new(Op::Control, false),
                // Layer 7c: each affected object gets +X/+Y, X and Y its power
                // and toughness as the effect begins (CR 701.10b, 611.2c), read
                // into the registers by `line` for each object.
                Change::Double => {
                    let (p, t) = regs.ok_or("engine:effect two X pumps")?;
                    EffectPart::new(
                        Op::ModPt {
                            p: i16::from(p),
                            t: i16::from(t),
                        },
                        true,
                    )
                }
                // A combat tax is a check of a face's statics, not a layer
                // part: an effect that made one has no home (`crate::combat`).
                Change::Rule(ref x) => EffectPart::new(
                    crate::rule::op(x).ok_or_else(|| {
                        if crate::player_rule::is_seat_rule(x) {
                            "engine:player rule effect"
                        } else {
                            "engine:combat tax effect"
                        }
                    })?,
                    false,
                ),
                // A flash grant's subject is a seat: an effect's recipient is
                // an object, so the change has no home (CR 601.3e). A player
                // prohibition of the game's end is a seat's rule too
                // (`crate::replace::game_end` serves a static's; CR 101.2,
                // 104.3a, 104.2b).
                Change::FlashFor(_) | Change::ProhibitGameEnd { .. } => {
                    return Err("engine:player rule effect".to_owned());
                }
                // A check of a face's statics too: an effect that made one has
                // no home either (a layer part is per object, CR 509.1b).
                Change::BlockedBy(_) | Change::CantBlock(_) => {
                    return Err("engine:blocked by effect".to_owned());
                }
                Change::MaxBlockers(_) => return Err("engine:max blockers not built".to_owned()),
                // A granted ability (CR 113.10, 611.2a): see `grant_part`.
                Change::GrantAbility(a) => grant_part(&a, st, granted, &mut more)?,
                // Layers 4 and 7b from a linked card (seam M1Z-3): built by M1Z-5.
                Change::SetPtFromLinked(_) => {
                    return Err("engine:set pt from linked not built".to_owned());
                }
                Change::AddTypesFromLinked(_) => {
                    return Err("engine:add types from linked not built".to_owned());
                }
                // Layer 1a (CR 707.2, 613.1a): CORE-4 builds the copy part.
                Change::CopyOf(o) => EffectPart::new(crate::layout::copy::copy_of(o)?, true),
                // M1P-0b (seam M1P): the permit, mana and small lanes build these.
                Change::PlayFromTop { .. }
                | Change::PlayFromTopGrant { .. }
                | Change::CastFromHandFree(_)
                | Change::PlayFromGraveyardPerType => {
                    return crate::routine::m1p::permit::not_built();
                }
                Change::RetainMana(_) => return crate::routine::m1p::mana::not_built(),
                Change::NoLifeGain => return crate::routine::m1p::small::not_built(),
                Change::Cda(ref x) => EffectPart::new(
                    crate::cda::effect_op(x, st)?.ok_or("engine:effect change")?,
                    false,
                ),
            })
        })
        .collect::<Result<_, Refusal>>()?;
    with_more(out, more)
}

/// The first part of a granted ability (CR 113.10, 611.2a): it compiles onto
/// the card's granted list and the part names it (rebased by
/// `granted::finish`). A granted mana ability with a choice of types is one
/// row per type (CR 605.1a): the parts past the first go to `more`.
fn grant_part(
    a: &gx_ir::ability::Ability,
    st: &Subtypes,
    granted: &mut Vec<Granted>,
    more: &mut Vec<EffectPart>,
) -> Result<EffectPart, Refusal> {
    let mut ops = crate::layout::granted::grant_all(a, st, granted)?.into_iter();
    let op = ops.next().ok_or("engine:granted ability kind")?;
    more.extend(ops.map(|op| EffectPart {
        op,
        from_regs: false,
        live: None,
    }));
    Ok(EffectPart {
        op,
        from_regs: false,
        live: None,
    })
}

/// `out` and then `more`, within one effect's [`SLOT`] parts.
fn with_more(
    mut out: Vec<EffectPart>,
    mut more: Vec<EffectPart>,
) -> Result<Vec<EffectPart>, Refusal> {
    out.append(&mut more);
    if out.len() >= SLOT {
        return Err("engine:effect parts".into());
    }
    Ok(out)
}

/// The layer-6 part of an effect's keyword grant (CR 613.1f): a keyword
/// with no signature bit, or one the part cannot carry, refuses by name.
fn granted_keyword(k: Keyword, st: &Subtypes) -> Result<EffectPart, Refusal> {
    match k {
        Keyword::Devoid => return Err("engine:granted devoid".to_owned()),
        Keyword::Toxic(_) => return Err("engine:granted toxic".to_owned()),
        // CR 702.16a, 613.1f: a quality's filter id rides in the part.
        Keyword::ProtectionFrom(ref q) => {
            return Ok(EffectPart::new(
                Op::AddKeywords(crate::granted_protection::bits(q, st)?),
                false,
            ));
        }
        _ => {}
    }
    let m = granted_bits(k);
    if m == 0 {
        return Err("engine:keyword bit".to_owned());
    }
    Ok(EffectPart::new(Op::AddKeywords(m), false))
}

#[derive(PartialEq, Eq)]
enum DynPump<'a> {
    X(Amount, Amount),
    Expr(&'a Value, &'a Value),
}

/// The one dynamic pump of an effect, if any; two different ones refuse.
fn x_pump(x: &Continuous) -> Result<Option<DynPump<'_>>, Refusal> {
    let mut found: Option<DynPump<'_>> = None;
    for c in &x.changes {
        let cur = match c {
            Change::Pump { power, toughness } if *power == Amount::X || *toughness == Amount::X => {
                Some(DynPump::X(*power, *toughness))
            }
            Change::PumpExpr { power, toughness } => Some(DynPump::Expr(power, toughness)),
            _ => None,
        };
        if let Some(cur) = cur {
            if found.as_ref().is_some_and(|f| *f != cur) {
                return Err("engine:effect two X pumps".into());
            }
            found = Some(cur);
        }
    }
    Ok(found)
}

/// Whether the effect doubles its objects' power and toughness (CR 701.10b).
fn has_double(x: &Continuous) -> bool {
    x.changes.iter().any(|c| matches!(c, Change::Double))
}

/// Loads an object's power and toughness into the X registers just before
/// `ADD_EFFECT`, which copies them into the record (CR 701.10b, 611.2d).
fn load_size(o: &str, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    use gx_prog::filter::prop;
    let (rp, rt) = X_REGS;
    if c.targets > rp || t.next > rp {
        return Err("engine:effect X registers".into());
    }
    t.lines.push(format!("GET r{rp}, {o}, #{}", prop::POWER));
    t.lines
        .push(format!("GET r{rt}, {o}, #{}", prop::TOUGHNESS));
    c.regs = c.regs.max(rt + 1);
    Ok(())
}

/// Signed number evaluation for dynamic pump deltas (CR 611.2d, 613.4c):
/// supports negative constants, negative constant multipliers (`-N * expr`)
/// and unclamped subtraction in addition to `routine::amount`.
fn signed_amount(v: &Value, c: &mut Compiled, t: &mut Text<'_>) -> Result<String, Refusal> {
    match v {
        Value::Fixed(n) => i16::try_from(*n)
            .map(|n| format!("#{}", n as u16))
            .map_err(|_| "compile:pump amount".into()),
        Value::Expr(e) => match &**e {
            Expr::Mul(Value::Fixed(k), other) | Expr::Mul(other, Value::Fixed(k)) if *k < 0 => {
                let x = signed_amount(other, c, t)?;
                let pos = if *k == -1 {
                    x
                } else {
                    let mag = u16::try_from(-*k).map_err(|_| "compile:pump amount")?;
                    let r = t.reg()?;
                    t.lines.push(format!("MUL r{r}, #{mag}, {x}"));
                    format!("r{r}")
                };
                let r = t.reg()?;
                t.lines.push(format!("SUB r{r}, #0, {pos}"));
                Ok(format!("r{r}"))
            }
            Expr::Sub(a, b) => {
                let (a, b) = (signed_amount(a, c, t)?, signed_amount(b, c, t)?);
                let r = t.reg()?;
                t.lines.push(format!("SUB r{r}, {a}, {b}"));
                Ok(format!("r{r}"))
            }
            _ => routine_amount(v, c, t),
        },
        _ => routine_amount(v, c, t),
    }
}

/// One body's table, in the order [`line`] numbers its effects, nested
/// ones included ([`crate::walk::all`]).
pub(crate) fn table(b: &Body, st: &Subtypes) -> Result<Table, Refusal> {
    let mut scratch = Vec::new();
    let t = table_with(b, st, &mut scratch)?;
    // A grant names an index into the card's list: a scratch list has none.
    if scratch.is_empty() {
        Ok(t)
    } else {
        Err("engine:granted trigger nested".into())
    }
}

/// [`table`] with the card's granted list, which a grant part appends to.
pub(crate) fn table_with(
    b: &Body,
    st: &Subtypes,
    granted: &mut Vec<Granted>,
) -> Result<Table, Refusal> {
    let mut t = Table::new();
    for e in crate::walk::all(&b.effects) {
        if t.len() == MAX_EFFECTS
            && matches!(
                e,
                Effect::Continuous(_)
                    | Effect::DelayedTrigger(_)
                    | Effect::Reflexive { .. }
                    | Effect::Amass { .. }
            )
        {
            return Err("engine:effect count".into());
        }
        if let Effect::Continuous(x) = e {
            let doubles = has_double(x);
            if doubles && x_pump(x)?.is_some() {
                return Err("engine:effect two X pumps".into());
            }
            let regs = (doubles || x_pump(x)?.is_some()).then_some(X_REGS);
            t.push(live::scope(x, st, parts(x, regs, st, granted)?)?);
        }
        // CR 701.47a, 613.1d: the Army amass chooses becomes the subtype
        // (`routine::seam::amass`'s `ADD_EFFECT`).
        if let Effect::Amass { subtype, .. } = e {
            t.push(parts(&amass_type(subtype), None, st, granted)?);
        }
        // CR 603.7a: a delayed trigger's row, compiled onto the card's list of
        // unprinted rows; the part names it for `DELAY` (never applied).
        if let Effect::DelayedTrigger(d) = e {
            let a = Ability::Triggered {
                event: d.event.clone(),
                body: d.body.clone(),
            };
            let k = crate::layout::granted::compile(&a, st, granted)?;
            t.push(vec![EffectPart::new(Op::GrantTrigger(k), false)]);
        }
        // CR 603.12: a reflexive trigger's row, put by `REFLEX` alone.
        if let Effect::Reflexive { body, .. } = e {
            let k = crate::routine::reflexive::row(body, st, granted)?;
            t.push(vec![EffectPart::new(Op::GrantTrigger(k), false)]);
        }
    }
    Ok(t)
}

/// The indefinite layer-4 effect amass gives the Army it chooses: it
/// becomes a `subtype` in addition to its other types (CR 701.47a, 613.1d).
fn amass_type(subtype: &str) -> Continuous {
    use gx_ir::cda::{Cda, CdaChange, Mode, Types};
    let change = CdaChange::CreatureTypes {
        mode: Mode::Add,
        set: Types::Listed(vec![subtype.to_owned()]),
    };
    Continuous {
        duration: gx_ir::continuous::Duration::Indefinite,
        changes: vec![Change::Cda(Box::new(Cda { change, cda: false }))],
        on: Recipient::Objects(ObjSet::One(ObjRef::Source)),
    }
}

/// A card's effect tables (`layout::compile` order: the spell, each
/// activated ability, each triggered ability).
pub fn rows(c: &Card, st: &Subtypes) -> Result<Rows, Refusal> {
    // A grant part here names its index in the card's granted list, before
    // `layout::compile` rebases it past the printed triggers: read these
    // tables for their shape; the compiled row's are the ones served.
    rows_with(c, st, &mut Vec::new())
}

/// [`rows`] with the card's granted list, which an effect's grant appends to
/// (numbered before the card's static grants, CR 113.10).
pub(crate) fn rows_with(
    c: &Card,
    st: &Subtypes,
    granted: &mut Vec<Granted>,
) -> Result<Rows, Refusal> {
    let mut r = Rows::default();
    for a in &c.abilities {
        match a {
            Ability::Spell(b) => r.spell = table_with(b, st, granted)?,
            Ability::Activated { body, .. } => r.abilities.push(table_with(body, st, granted)?),
            Ability::Triggered { body, .. } => r.triggers.push(table_with(body, st, granted)?),
            _ => {}
        }
    }
    Ok(r)
}

/// The set registers a routine's text names, as its `regs` byte's high
/// nibble: one past the highest `sN` (02 "Set registers").
pub fn sets(lines: &[String]) -> u8 {
    // One past the highest set register an op names (`s0` to `s5`).
    let k = lines
        .iter()
        .flat_map(|l| l.split(|ch: char| !ch.is_ascii_alphanumeric()))
        .filter_map(|w| w.strip_prefix('s')?.parse::<u8>().ok())
        .filter(|&i| i < 6)
        .map(|i| i + 1)
        .max()
        .unwrap_or(0);
    k << 4
}

/// The X pump's registers, loaded before its `ADD_EFFECT` reads them (CR
/// 107.3a, 611.2d), when the effect has one.
fn emit_pump(x: &Continuous, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    if let Some(dp) = x_pump(x)? {
        let (rp, rt) = X_REGS;
        if c.targets > rp {
            return Err("engine:effect X registers".into());
        }
        let (p_op, t_op) = match dp {
            DynPump::X(p, ta) => {
                c.x |= p == Amount::X || ta == Amount::X;
                (operand(p), operand(ta))
            }
            DynPump::Expr(p, ta) => {
                let po = signed_amount(p, c, t)?;
                let to = if p == ta {
                    po.clone()
                } else {
                    signed_amount(ta, c, t)?
                };
                (po, to)
            }
        };
        if t.next > rp {
            return Err("engine:effect X registers".into());
        }
        t.lines.push(format!("LOAD r{rp}, {p_op}"));
        t.lines.push(format!("LOAD r{rt}, {t_op}"));
        c.regs = c.regs.max(rt + 1);
    }
    Ok(())
}

/// A doubling over a set (CR 701.10b, 611.2c): one effect per object of the
/// set, each fixed at that object's size as the doubling begins; the records
/// are staged together, so none reads another's bonus. `set` is the loop
/// register, the set's filter operand and the excluded objects.
fn double_each(
    x: &Continuous,
    c: &mut Compiled,
    t: &mut Text<'_>,
    set: (u8, &str, &[ObjRef]),
    (part, dur): (usize, u16),
) -> Result<(), Refusal> {
    let (r, f, excluded) = set;
    if crate::layout::copy::one(x)?.is_some() {
        return Err("engine:effect copy registers".into());
    }
    let head = t.lines.len();
    t.lines.push(String::new());
    let skips = emit_skips(&mut t.lines, &mut t.next, r, excluded)?;
    load_size(&format!("r{r}"), c, t)?;
    t.lines.push(format!("ADD_EFFECT #{part}, r{r}, #{dur}"));
    let nx = t.lines.len();
    t.lines.push(format!("NEXT #{head}"));
    let end = t.lines.len();
    if let Some(l) = t.lines.get_mut(head) {
        *l = format!("FOR_EACH_OBJ r{r}, {f}, #{end}");
    }
    patch_skips(&mut t.lines, &skips, nx);
    Ok(())
}

/// Emits one effect's ops: the set fill (if a set), the dynamic pump
/// registers (if any), and `ADD_EFFECT`. `k` is the effect's index in its
/// routine (count of earlier ones).
pub(crate) fn line(x: &Continuous, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    let part = next_part(t)?;
    let dur = match x.duration {
        gx_ir::continuous::Duration::EndOfTurn => END_OF_TURN,
        gx_ir::continuous::Duration::Indefinite => INDEFINITE,
    };
    let doubles = has_double(x);
    match &x.on {
        Recipient::Target(i) => {
            crate::layout::copy::line(x, c, t)?;
            emit_pump(x, c, t)?;
            if doubles {
                load_size(&format!("r{i}"), c, t)?;
            }
            t.lines.push(format!("ADD_EFFECT #{part}, r{i}, #{dur}"));
        }
        Recipient::Objects(ObjSet::One(o)) => {
            let o = object_operand(o, t)?;
            // The affected object's register must survive the COPY_VALUE: it
            // is read again by ADD_EFFECT (CR 611.2d).
            if t.next > crate::layout::copy::COPY_REGS.0 && crate::layout::copy::one(x)?.is_some() {
                return Err("engine:effect copy registers".into());
            }
            crate::layout::copy::line(x, c, t)?;
            emit_pump(x, c, t)?;
            if doubles {
                load_size(&o, c, t)?;
            }
            t.lines.push(format!("ADD_EFFECT #{part}, {o}, #{dur}"));
        }
        // CR 611.2c, 111.1: the objects the last creation made, already in
        // `s0` (`routine::created`).
        Recipient::Objects(ObjSet::Created(_)) => {
            if doubles {
                return Err("engine:effect double created".into());
            }
            crate::routine::created::ready(t)?;
            crate::layout::copy::line(x, c, t)?;
            emit_pump(x, c, t)?;
            let a = part as u16 | SET_SCOPE;
            t.lines.push(format!("ADD_EFFECT #{a}, ctx.self, #{dur}"));
        }
        Recipient::Objects(s) => {
            let (f, excluded, seats) = if matches!(s, ObjSet::EventGroup) {
                (event_group_filter_ref(c), Vec::new(), Vec::new())
            } else {
                // CR 115.1, 109.5: "controlled by target player" is a guard
                // the loop tests per object against the target's seat.
                let (fl, ex, seats) = set_filter_seats(s)?;
                (filter_ref_regs(c, &fl, t)?, ex, seats)
            };
            let seats = eval_guards(&seats, c, t)?;
            let r = t.reg()?;
            if doubles && !seats.is_empty() {
                return Err("engine:effect double target player".into());
            }
            if doubles {
                return double_each(x, c, t, (r, &f, &excluded), (part, dur));
            }
            t.lines.push("SET_OP s0, s0, #0".into());
            let head = t.lines.len();
            t.lines.push(String::new());
            let mut skips = emit_skips(&mut t.lines, &mut t.next, r, &excluded)?;
            skips.extend(emit_guards(r, &[], None, &seats, t)?);
            t.lines.push(format!("SET_ADD s0, r{r}, #0"));
            let nx = t.lines.len();
            t.lines.push(format!("NEXT #{head}"));
            let end = t.lines.len();
            if let Some(l) = t.lines.get_mut(head) {
                *l = format!("FOR_EACH_OBJ r{r}, {f}, #{end}");
            }
            patch_skips(&mut t.lines, &skips, nx);
            crate::layout::copy::line(x, c, t)?;
            emit_pump(x, c, t)?;
            let a = part as u16 | SET_SCOPE;
            t.lines.push(format!("ADD_EFFECT #{a}, ctx.self, #{dur}"));
        }
        Recipient::Live(_) => live::line(part, dur, t),
        Recipient::Players(_) => return Err("EffectSubjects::Players".into()),
        Recipient::AttackedBy(_) => crate::routine::m1z_10::attacked_by()?,
    }
    Ok(())
}

/// Emits an [`gx_ir::play::PlayCards`] effect (CR 608.2g, 608.2d, 118.9):
/// fills `s0` from the plain zone set with `FOR_EACH_OBJ` + `SET_ADD s0`, then
/// emits `CAST s0, #flags, #65535` (`flags = CAST_FREE` when `free`, else `0`,
/// always with `CAST_ONE`: one card is cast, its caster's choice among the
/// candidate set; never `MAY`, because "you may" is compiled by `Effect::May`).
pub(crate) fn play_cards(
    x: &gx_ir::play::PlayCards,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    if x.count != 1 {
        return Err("engine:play cards count".into());
    }
    if !matches!(x.set, ObjSet::Zone { .. }) {
        return Err("engine:play cards set".into());
    }
    let (fl, excluded) = set_filter(&x.set).map_err(|_| "engine:play cards set".to_owned())?;
    let f = filter_ref_regs(c, &fl, t)?;
    let r = t.reg()?;
    t.lines.push("SET_OP s0, s0, #0".into());
    let head = t.lines.len();
    t.lines.push(String::new());
    let skips = emit_skips(&mut t.lines, &mut t.next, r, &excluded)?;
    t.lines.push(format!("SET_ADD s0, r{r}, #0"));
    let nx = t.lines.len();
    t.lines.push(format!("NEXT #{head}"));
    let end = t.lines.len();
    if let Some(l) = t.lines.get_mut(head) {
        *l = format!("FOR_EACH_OBJ r{r}, {f}, #{end}");
    }
    patch_skips(&mut t.lines, &skips, nx);
    let flags = if x.free { CAST_FREE } else { 0 } | CAST_ONE;
    t.lines.push(format!("CAST s0, #{flags}, #65535"));
    Ok(())
}
