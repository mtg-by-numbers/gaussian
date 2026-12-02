//! `gx-compile::routine`: effects, costs, conditions to routines.
//!
//! Each IR effect lowers to a fixed op pattern (02 "Routine compile") over
//! the routine's registers: target `i` is register `ri` (the `Resolve`
//! frame loads and rechecks the targets, CR 608.2b), the source is
//! `ctx.self`, the controller `ctx.controller` and X `ctx.x` (CR 107.3).
//!
//! | IR | Ops | CR |
//! |---|---|---|
//! | damage to one object or player | `DEAL_DAMAGE ctx.self, o, n` | 120.2 |
//! | destroy, tap, untap one object | `DESTROY o`, `TAP o`, `UNTAP o` | 701.8, 701.26 |
//! | move one object | `MOVE o, zone, #0`; `EXILE o` | 400.3, 701.13 |
//! | counters on one object | `ADD_COUNTERS o, #k, n` | 122.1 |
//! | draw, gain, lose, mill for one player | `DRAW p, n`, `GAIN_LIFE`, `LOSE_LIFE`, `MILL` | 121.1, 119.3, 701.17 |
//! | add mana | `ADD_MANA ctx.controller, kI` | 106.3 |
//!
//! An effect over every object of a set is a `FOR_EACH_OBJ` loop over its
//! compiled filter (zone, whose, what; "other" skips the source), over
//! every player or opponent a `FOR_EACH_SEAT` loop, each between
//! `BATCH_OPEN` and `BATCH_CLOSE` so the events happen at once (608.2c,
//! D4) except draws and mills (121.2: each draw is its own batch). A
//! counted number is `COUNT` into a free register, the controller or owner
//! of an object `GET` (02 "Filters in routines"). Filters live in the
//! constant pool after the mana words ([`Compiled::words`]).
//!
//! Design: [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

use gx_ir::effect::{Body, Counter, Destination, Effect, Mana, Recipient, Target};
use gx_ir::filter::{Filter, ObjRef, ObjSet, PlayerRef, PlayerSet};
use gx_ir::value::Value;
use gx_prog::filter::{prop, seats};
use gx_prog::op::REGS;
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::On;

use crate::filter::{self, Refusal, Site, Subtypes};

mod guards;
mod tokens;
// The lowering families' routine shapes (`gx-front::lower::families`):
// stubs that refuse by `engine:<family>` until each family fills its own.
mod arith;
mod discard;
mod flow;
mod library;
mod mana;
mod modal;
mod pay;
mod players;
mod targets;

pub(crate) use guards::{emit_guards, eval_guards, patch_guards, set_filter, set_filter_owner};

/// Object counter ids (`gx-view::sba_cand::counter`, the ids state-based
/// checks read; gx-bench's family test holds them equal).
pub mod counter {
    /// +1/+1.
    pub const PLUS_ONE: u8 = 1;
    /// -1/-1.
    pub const MINUS_ONE: u8 = 2;
}

/// A compiled routine: its ops (`RET` last), the mana it adds (one constant
/// `kI` per entry: type WUBRG C as 0 to 5, amount), the filter words after
/// them, and what the 605.1a bit reads.
#[derive(Clone, Debug, Default)]
pub struct Compiled {
    /// The ops.
    pub ops: Vec<Op>,
    /// One `ADD_MANA` constant per entry: (mana type, amount).
    pub adds: Vec<(u8, u8)>,
    /// Constant words after the mana words: the encoded filters
    /// (`gx_prog::filter::Filter::encode`) its `filter` operands name.
    pub words: Vec<u32>,
    /// A card moves to or from a library (CR 605.1a).
    pub library: bool,
    /// It reads `ctx.x`.
    pub x: bool,
    /// Target registers it reads: one past the highest `ri`.
    pub targets: u8,
    /// Scalar registers it uses: targets, then loop and value registers.
    pub regs: u8,
    /// It reads the resolving batch trigger's event group (`ObjSet::EventGroup`).
    pub reads_group: bool,
}

/// Routine text under construction: lines (one op each, so a line's index
/// is its pc) and the next free register.
pub(crate) struct Text<'s> {
    lines: Vec<String>,
    next: u8,
    /// The program's subtype ids (02 "Subtypes in faces and filters").
    st: &'s Subtypes,
    /// The register of each for-each-player binding in scope
    /// ([`PlayerRef::Bound`]): (binding, register), innermost last.
    bound: Vec<(u8, u8)>,
    /// The enclosing body's target specifications (for owner checks).
    targets: &'s [Target],
    /// True while emitting the arms of a simultaneous union batch (CR 608.2f):
    /// inner loops omit `BATCH_OPEN`/`BATCH_CLOSE` and single-object arms are
    /// deduplicated without clobbering target registers.
    batched: bool,
    /// Single-object arms already emitted in the current simultaneous batch.
    batch_ones: Vec<ObjRef>,
    /// All single-object arms in the current simultaneous batch, excluded from
    /// zone loops so overlapping arms do not act on the same object twice.
    batch_zone_skip: Vec<ObjRef>,
}

impl Text<'_> {
    fn reg(&mut self) -> Result<u8, Refusal> {
        let r = self.next;
        if u16::from(r) >= REGS {
            return Err("compile:registers".into());
        }
        self.next += 1;
        Ok(r)
    }
    fn pc(&self) -> usize {
        self.lines.len()
    }
}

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
    }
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

/// A placeholder for the event-group filter in [`Compiled::words`].
pub(crate) fn event_group_filter_ref(c: &mut Compiled) -> String {
    c.reads_group = true;
    let pf = gx_prog::filter::Filter::EVENT_GROUP;
    let off = c.words.len();
    c.words.resize(off + pf.words(), 0);
    if let Some(w) = c.words.get_mut(off..) {
        pf.encode(w);
    }
    format!("#@F{off}")
}

/// A placeholder for filter words at `off` in [`Compiled::words`]; the
/// immediate is fixed once the mana words are counted.
pub(crate) fn filter_ref(c: &mut Compiled, f: &Filter, st: &Subtypes) -> Result<String, Refusal> {
    let pf = filter::compile(f, Site::Other, st)?;
    let off = c.words.len();
    c.words.resize(off + pf.words(), 0);
    if let Some(w) = c.words.get_mut(off..) {
        pf.encode(w);
    }
    Ok(format!("#@F{off}"))
}

fn player(p: &PlayerRef, t: &mut Text<'_>) -> Result<String, Refusal> {
    Ok(match p {
        PlayerRef::You => "ctx.controller".into(),
        PlayerRef::Target(i) => format!("r{i}"),
        // The bound player of a for-each-player instruction: the register
        // its loop (`routine::players`) walks the seats in.
        PlayerRef::Bound(k) => match t.bound.iter().rev().find(|b| b.0 == *k) {
            Some(&(_, r)) => format!("r{r}"),
            None => return Err("engine:players".into()),
        },
        PlayerRef::ControllerOf(o) | PlayerRef::OwnerOf(o) => {
            let k = if matches!(p, PlayerRef::OwnerOf(_)) {
                prop::OWNER
            } else {
                prop::CONTROLLER
            };
            let (src, r) = match *o {
                ObjRef::AttachedToSource => {
                    let r = t.reg()?;
                    t.lines
                        .push(format!("GET r{r}, ctx.self, #{}", prop::ATTACHED));
                    (format!("r{r}"), r)
                }
                other => (resolve_obj(other, t)?, t.reg()?),
            };
            t.lines.push(format!("GET r{r}, {src}, #{k}"));
            format!("r{r}")
        }
    })
}

pub(crate) fn amount(v: &Value, c: &mut Compiled, t: &mut Text<'_>) -> Result<String, Refusal> {
    match v {
        Value::Fixed(n) => u16::try_from(*n)
            .map(|n| format!("#{n}"))
            .map_err(|_| "compile:negative amount".into()),
        Value::X => {
            c.x = true;
            Ok("ctx.x".into())
        }
        Value::Count(s) => {
            let zs = set_filter_owner(s)?;
            if zs.owner.is_none() && zs.excluded.is_empty() && zs.guards.is_empty() {
                let f = if zs.event_group {
                    event_group_filter_ref(c)
                } else {
                    filter_ref(c, &zs.filter, t.st)?
                };
                let r = t.reg()?;
                t.lines.push(format!("COUNT r{r}, {f}"));
                return Ok(format!("r{r}"));
            }
            let owner_guard = zs
                .owner
                .as_ref()
                .is_some_and(|(p, _)| owner_needs_live_guard(p));
            let owner = match zs.owner {
                Some((p, want_eq)) => Some((player(&p, t)?, want_eq)),
                None => None,
            };
            let eval = eval_guards(&zs.guards, c, t)?;
            let f = filter_ref(c, &zs.filter, t.st)?;
            let (acc, o) = (t.reg()?, t.reg()?);
            t.lines.push(format!("LOAD r{acc}, #0"));
            let dead_skip = if let Some((who, _)) = owner.as_ref().filter(|_| owner_guard) {
                t.lines.push(format!("LOAD r{o}, #0"));
                t.lines.push(format!("EQ r{o}, {who}, {who}"));
                let at = t.pc();
                t.lines.push(String::new());
                Some(at)
            } else {
                None
            };
            let head = t.pc();
            t.lines.push(String::new());
            let skips = emit_guards(o, &zs.excluded, owner, &eval, t)?;
            t.lines.push(format!("ADD r{acc}, r{acc}, #1"));
            let next = t.pc();
            t.lines.push(format!("NEXT #{head}"));
            let end = t.pc();
            if let Some(l) = t.lines.get_mut(head) {
                *l = format!("FOR_EACH_OBJ r{o}, {f}, #{end}");
            }
            if let Some(at) = dead_skip
                && let Some(l) = t.lines.get_mut(at)
            {
                *l = format!("JUMP_IF_NOT r{o}, #{end}");
            }
            patch_guards(&skips, next, t);
            Ok(format!("r{acc}"))
        }
        Value::Expr(x) => arith::amount(x, c, t),
    }
}

/// Emits `op` for one single-object arm. Inside a simultaneous union batch
/// (`alone`), skips if `oref` matches an earlier single-object arm, and when
/// `moves` is true copies a target register so `exec::moved` does not clobber
/// it for later arms in the same batch.
fn one_obj(
    oref: ObjRef,
    alone: bool,
    moves: bool,
    t: &mut Text<'_>,
    op: impl Fn(&str) -> String,
) -> Result<(), Refusal> {
    let o = resolve_obj(oref, t)?;
    if !alone {
        t.lines.push(op(&o));
        return Ok(());
    }
    if t.batch_ones.contains(&oref) {
        return Ok(());
    }
    let mut skips = Vec::new();
    if !t.batch_ones.is_empty() {
        let k = t.reg()?;
        let prevs = t.batch_ones.clone();
        for prev in prevs {
            let p = resolve_obj(prev, t)?;
            if prev == ObjRef::AttachedToSource {
                t.lines.push(format!("LOAD r{k}, #0"));
            }
            t.lines.push(format!("EQ r{k}, {o}, {p}"));
            let at = t.pc();
            t.lines.push(String::new());
            skips.push((k, at));
        }
    }
    let operand = if moves && matches!(oref, ObjRef::Target(_)) {
        let tmp = t.reg()?;
        t.lines.push(format!("LOAD r{tmp}, {o}"));
        format!("r{tmp}")
    } else {
        o
    };
    t.lines.push(op(&operand));
    let after = t.pc();
    patch_skips(&mut t.lines, &skips, after);
    t.batch_ones.push(oref);
    Ok(())
}

/// Emits `op` once for one object, or in a `FOR_EACH_OBJ` loop over every
/// member of a set. When `alone` is false, a set loop opens and closes its
/// own batch (`BATCH_OPEN`/`BATCH_CLOSE`); when `alone` is true (inside a
/// simultaneous union batch, CR 608.2f), it omits them and excludes single-
/// object arms of the same batch.
fn each_obj(
    s: &ObjSet,
    alone: bool,
    moves: bool,
    t: &mut Text<'_>,
    c: &mut Compiled,
    op: impl Fn(&str) -> String,
) -> Result<(), Refusal> {
    match s {
        ObjSet::One(oref) => one_obj(*oref, alone, moves, t, op)?,
        set => {
            let mut zs = set_filter_owner(set)?;
            if alone {
                for &o in &t.batch_zone_skip {
                    if !zs.excluded.contains(&o) {
                        zs.excluded.push(o);
                    }
                }
            }
            let owner_guard = zs
                .owner
                .as_ref()
                .is_some_and(|(p, _)| owner_needs_live_guard(p));
            let owner = match zs.owner {
                Some((p, want_eq)) => Some((player(&p, t)?, want_eq)),
                None => None,
            };
            let eval = eval_guards(&zs.guards, c, t)?;
            let f = if zs.event_group {
                event_group_filter_ref(c)
            } else {
                filter_ref(c, &zs.filter, t.st)?
            };
            let r = t.reg()?;
            let dead_skip = if let Some((who, _)) = owner.as_ref().filter(|_| owner_guard) {
                t.lines.push(format!("LOAD r{r}, #0"));
                t.lines.push(format!("EQ r{r}, {who}, {who}"));
                let at = t.pc();
                t.lines.push(String::new());
                Some(at)
            } else {
                None
            };
            if !alone {
                t.lines.push("BATCH_OPEN".into());
            }
            let head = t.pc();
            // The exit is patched once the loop's length is known.
            t.lines.push(String::new());
            let skips = emit_guards(r, &zs.excluded, owner, &eval, t)?;
            t.lines.push(op(&format!("r{r}")));
            let next = t.pc();
            t.lines.push(format!("NEXT #{head}"));
            let end = t.pc();
            if !alone {
                t.lines.push("BATCH_CLOSE".into());
            }
            let after = t.pc();
            if let Some(l) = t.lines.get_mut(head) {
                *l = format!("FOR_EACH_OBJ r{r}, {f}, #{end}");
            }
            if let Some(at) = dead_skip
                && let Some(l) = t.lines.get_mut(at)
            {
                *l = format!("JUMP_IF_NOT r{r}, #{after}");
            }
            patch_guards(&skips, next, t);
        }
    }
    Ok(())
}

/// [`each_obj`] for players: one seat, or a `FOR_EACH_SEAT` loop.
fn each_seat(
    p: &PlayerSet,
    alone: bool,
    t: &mut Text<'_>,
    op: impl Fn(&str) -> String,
) -> Result<(), Refusal> {
    let code = match p {
        PlayerSet::One(r) => {
            let s = player(r, t)?;
            t.lines.push(op(&s));
            return Ok(());
        }
        PlayerSet::All => seats::ALL,
        PlayerSet::Opponents(PlayerRef::You) => seats::OPPONENTS,
        PlayerSet::Opponents(_) => return Err("engine:opponents of another player".into()),
    };
    let r = t.reg()?;
    if !alone {
        t.lines.push("BATCH_OPEN".into());
    }
    let head = t.pc();
    t.lines.push(String::new());
    t.lines.push(op(&format!("r{r}")));
    t.lines.push(format!("NEXT #{head}"));
    let end = t.pc();
    if let Some(l) = t.lines.get_mut(head) {
        *l = format!("FOR_EACH_SEAT r{r}, #{code}, #{end}");
    }
    if !alone {
        t.lines.push("BATCH_CLOSE".into());
    }
    Ok(())
}

fn mana_index(m: Mana) -> u8 {
    m as u8
}

fn line(e: &Effect, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    let alone = t.batched;
    match e {
        Effect::Damage { to, amount: n } => {
            let n = amount(n, c, t)?;
            let op = |o: &str| format!("DEAL_DAMAGE ctx.self, {o}, {n}");
            match to {
                Recipient::Target(i) => one_obj(ObjRef::Target(*i), alone, false, t, op)?,
                Recipient::Objects(s) => each_obj(s, alone, false, t, c, op)?,
                Recipient::Players(p) => each_seat(p, alone, t, op)?,
            }
        }
        Effect::Destroy(s) => each_obj(s, alone, true, t, c, |o| format!("DESTROY {o}"))?,
        Effect::Tap(s) => each_obj(s, alone, false, t, c, |o| format!("TAP {o}"))?,
        Effect::Untap(s) => each_obj(s, alone, false, t, c, |o| format!("UNTAP {o}"))?,
        Effect::Move(s, d) => {
            let op = match d {
                Destination::Exile => "EXILE {o}".to_owned(),
                Destination::Hand => "MOVE {o}, #1, #0".to_owned(),
                Destination::Graveyard => "MOVE {o}, #3, #0".to_owned(),
                Destination::LibraryTop | Destination::LibraryBottom => {
                    c.library = true;
                    let pos = if *d == Destination::LibraryTop {
                        0
                    } else {
                        256
                    };
                    format!("MOVE {{o}}, #{pos}, #0")
                }
            };
            each_obj(s, alone, true, t, c, |o| op.replace("{o}", o))?;
        }
        Effect::AddCounters {
            on,
            counter: k,
            count,
        } => {
            let id = match k {
                Counter::PlusOne => counter::PLUS_ONE,
                Counter::MinusOne => counter::MINUS_ONE,
            };
            let n = amount(count, c, t)?;
            each_obj(on, alone, false, t, c, |o| {
                format!("ADD_COUNTERS {o}, #{id}, {n}")
            })?;
        }
        Effect::Draw(p, n) | Effect::Mill(p, n) => {
            c.library = true;
            let name = if matches!(e, Effect::Draw(..)) {
                "DRAW"
            } else {
                "MILL"
            };
            let n = amount(n, c, t)?;
            each_seat(p, true, t, |s| format!("{name} {s}, {n}"))?;
        }
        Effect::GainLife(p, n) | Effect::LoseLife(p, n) => {
            let name = if matches!(e, Effect::GainLife(..)) {
                "GAIN_LIFE"
            } else {
                "LOSE_LIFE"
            };
            let n = amount(n, c, t)?;
            each_seat(p, alone, t, |s| format!("{name} {s}, {n}"))?;
        }
        // Split into one ability per type before compiling
        // ([`mana_choices`]); reached only outside an activated ability.
        Effect::AddManaChoice { .. } => return Err("engine:mana choice outside an ability".into()),
        Effect::AddMana(list) => {
            for &(m, n) in list {
                let k = c.adds.len();
                c.adds.push((mana_index(m), n));
                t.lines.push(format!("ADD_MANA ctx.controller, k{k}"));
            }
        }
        Effect::CreateTokens(k) => tokens::line(k, c, t)?,
        Effect::Continuous(x) => crate::effects::line(x, c, &mut t.lines, &mut t.next, t.st)?,
        Effect::If { .. } | Effect::May(_) | Effect::Intervening(_) => flow::line(e, c, t)?,
        Effect::Library(x) => library::line(x, c, t)?,
        Effect::Modal(x) => modal::line(x, c, t)?,
        Effect::Pay(x) => pay::line(x, c, t)?,
        Effect::ForEachPlayer(x) => players::line(x, c, t)?,
        Effect::AddManaMore(x) => mana::line(x, c, t)?,
        Effect::Discard(x) => discard::line(x, c, t)?,
    }
    Ok(())
}

/// The intervening "if" a triggered ability's body tests when its event
/// occurs (CR 603.4), for its trigger row (`layout::trigger_row`): the flow
/// family's (`routine/flow.rs` `cond`), [`gx_prog::spell::Cond::NONE`]
/// until it builds one.
pub fn trigger_cond(b: &Body, st: &Subtypes) -> Result<gx_prog::spell::Cond, Refusal> {
    flow::cond(b, st)
}

/// Whether a batch trigger on `on` carries an event group of objects: mirrors
/// `gx-core::trigger::subject_of`, which returns an object only for `ZoneMove`,
/// `Tap`, `DeclareAttacker`, `DeclareBlocker`, `CastCommitted`, `SetFace` and
/// `TurnFaceUp` rows. Limitation, not a rule: a trigger that reads the group on
/// any other event is refused, `engine:event group without a batch of objects`.
pub fn carries_group(on: &On) -> bool {
    match on {
        On::Enter
        | On::Die
        | On::Leave
        | On::LeaveToExile
        | On::LeaveToHand
        | On::ToGraveyard
        | On::Attacks
        | On::Blocks
        | On::Tapped
        | On::Cast
        | On::Discard
        | On::Transforms
        | On::TurnedFaceUp => true,
        On::Step(_)
        | On::Draw
        | On::GainLife
        | On::LoseLife
        | On::Damage
        | On::ManifestDread
        | On::RingTempts => false,
    }
}

/// Activated abilities a face may have (`gx-core` `MAX_ABILITIES`).
const ABILITIES: usize = 8;

/// The bodies of the mana abilities a body with a choice of mana types
/// compiles to (CR 106.1, 605.1a): one per type in W U B R G C order, each
/// with the choice replaced by that type, so the player chooses the type
/// by choosing the ability and no choice op exists. Each comes with the
/// colour's WUBRG bit its controller's commander identity must have when
/// the choice is limited to that identity (CR 903.4f), else 0. None for a
/// body with no choice; refused for two choices in one body, nested ones
/// included ([`crate::walk::all`]), and for a choice nested in another
/// effect, which cannot be split into abilities (made at resolution, CR
/// 608.2d: not built).
pub fn mana_choices(b: &Body) -> Result<Option<Vec<(Body, u8)>>, Refusal> {
    let all = crate::walk::all(&b.effects);
    let mut at = all
        .iter()
        .filter(|e| matches!(e, Effect::AddManaChoice { .. }));
    let Some(Effect::AddManaChoice {
        colours,
        amount,
        identity,
    }) = at.next().copied()
    else {
        return Ok(None);
    };
    if at.next().is_some() {
        return Err("engine:two mana choices".into());
    }
    let Some(i) = b
        .effects
        .iter()
        .position(|e| matches!(e, Effect::AddManaChoice { .. }))
    else {
        return Err("engine:mana choice outside an ability".into());
    };
    if colours.len() > ABILITIES {
        return Err("engine:ability count".into());
    }
    let mut out = Vec::with_capacity(colours.len());
    for &m in colours {
        let mut one = b.clone();
        if let Some(e) = one.effects.get_mut(i) {
            *e = Effect::AddMana(vec![(m, *amount)]);
        }
        let bit = if *identity { crate::cmdr::bit(m) } else { 0 };
        out.push((one, bit));
    }
    Ok(Some(out))
}

/// Assembles op text into a routine ending in `RET`.
pub fn assemble_text(text: &str) -> Result<Vec<Op>, Refusal> {
    let lines = text.lines().count() + 1;
    let mut ops = vec![Op::ZERO; lines + 1];
    let n = assemble(text, &mut ops).map_err(|e| format!("compile:assemble {e:?}"))?;
    ops.truncate(n + 1);
    Ok(ops)
}

/// Compiles a body's effects (its targets are the caller's); registers past
/// the body's targets hold loop members and computed values.
pub fn compile(b: &Body, st: &Subtypes) -> Result<Compiled, Refusal> {
    let mut c = Compiled {
        targets: targets::used(b),
        ..Compiled::default()
    };
    let mut t = Text {
        lines: Vec::new(),
        next: c.targets.max(b.targets.len().min(8) as u8),
        st,
        bound: Vec::new(),
        targets: &b.targets,
        batched: false,
        batch_ones: Vec::new(),
        batch_zone_skip: Vec::new(),
    };
    for e in &b.effects {
        line(e, &mut c, &mut t)?;
    }
    t.lines.push("RET".into());
    let base = c.adds.len();
    let mut text = String::new();
    for l in &t.lines {
        // `#@F<off>` is a filter immediate, `k@F<off>` a constant operand
        // (a raw word, `routine::mana`); both name `words[off]`.
        let l = match l.find("@F").filter(|&at| at > 0) {
            Some(at) => {
                let end = l[at + 2..]
                    .find(|ch: char| !ch.is_ascii_digit())
                    .map_or(l.len(), |k| at + 2 + k);
                let off: usize = l[at + 2..end].parse().map_err(|_| "compile:filter ref")?;
                format!("{}{}{}", &l[..at], base + off, &l[end..])
            }
            None => l.clone(),
        };
        text.push_str(&l);
        text.push('\n');
    }
    c.regs = t.next.max(1) | crate::effects::sets(&t.lines);
    c.ops = assemble_text(text.trim_end())?;
    Ok(c)
}
