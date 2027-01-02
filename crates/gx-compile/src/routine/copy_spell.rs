//! `gx-compile::routine::copy_spell`: `Effect::CopySpell` as routine ops
//! (CR 707.10, 707.10c, 112.2).
//!
//! | IR | Ops | CR |
//! |---|---|---|
//! | `CopySpell { spell, controller, times: n, retarget: true }` | `COPY_STACK_OBJECT rD, <spell>, <seat>`, `n` times, each into its own `rD` | 707.10, 707.10c |
//! | `CopySpellTo` with a set | `COPY_STACK_OBJECT_TO` per member, then `ORDER_COPIES` of the copies made (`JUMP_IF rD` over a member that got none) | 707.10d |
//! | the same with `retarget: false` | `COPY_STACK_OBJECT_SAME`, which never asks for new targets | 707.10 |
//!
//! `<spell>` is the register of the target, `ctx.self` for the resolving
//! spell or ability itself (still on the stack while it resolves, CR 608.2n), or
//! the triggering spell's member of the event group (`FOR_EACH_OBJ`) — for
//! `ObjRef::EventSubject` in a trigger or `ObjRef::Source` in the cast trigger
//! of the spell itself — which holds the spell's image once it leaves the stack;
//! `<seat>` is the copy's controller, who chooses its new targets (CR 707.10c).
//! The op makes no copy of an object that has left the stack unless an event
//! group holds its image, and a seat that has left the game makes none (CR
//! 608.2b, 800.4a); the routine goes on. A copy is put on the stack, never
//! cast, so the op counts no cast (CR 707.10).
//!
//! Refusals: `engine:copy spell in a mana ability`, `engine:copy spell in a
//! batch`, `engine:copy spell from a trigger` (any trigger but the cast trigger of
//! the spell itself: no group holds the spell, CR 608.2h, 707.10) and
//! `engine:copy spell in a loop` (the op flushes and suspends for a replacement
//! choice and for the new targets, so it cannot sit in an open batch or a
//! loop's body), `engine:copy spell times` (neither a constant of 1 to 3, a
//! count nor X) and `compile:registers`.

use super::each_obj::each_obj_ops;
use super::guards::resolve_obj;
use super::{Compiled, Text, player};
use crate::filter::Refusal;
use gx_ir::effect::{CopySpell, CopySpellTo, CopyTo, Effect};
use gx_ir::filter::{ObjRef, ObjSet, PlayerRef};
use gx_ir::value::Value;

thread_local! {
    /// Set while the cast trigger of the spell itself compiles (CR 702.40a).
    static OWN_CAST: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

thread_local! {
    /// The operand of the spell a `CopySpellTo` over a set copies, while the
    /// set's loop compiles: "the sole target of that spell" reads it.
    static SPELL: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
}

/// The operand of the spell being copied, for the loop that excludes its sole target.
pub(crate) fn spell_operand() -> Option<String> {
    SPELL.with_borrow(Clone::clone)
}

/// Runs `f`, a compile of the cast trigger of the spell itself: its source is
/// still on the stack under the trigger, so a copy of it is made.
pub(crate) fn own_cast<T>(f: impl FnOnce() -> T) -> T {
    OWN_CAST.set(true);
    let r = f();
    OWN_CAST.set(false);
    r
}

/// Compiles `Effect::CopySpell` or `Effect::CopySpellTo` into `t`.
pub(super) fn effect(e: &Effect, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    match e {
        Effect::CopySpell(x) => line(x, c, t),
        Effect::CopySpellTo(x) => line_to(x, c, t),
        Effect::ChangeTargets(o) => change(*o, "CHANGE_TARGETS", c, t),
        // Scoped wrong compile (CR 115.7a): the target may be left as it is.
        Effect::MustChangeTarget(o) if crate::toggle::on("must-change-target-optional") => {
            change(*o, "CHANGE_TARGETS", c, t)
        }
        Effect::MustChangeTarget(o) => change(*o, "MUST_CHANGE_TARGET", c, t),
        _ => Ok(()),
    }
}

/// Compiles `Effect::ChangeTargets` into `t`: `CHANGE_TARGETS <spell>` (`op`; for
/// `Effect::MustChangeTarget` the op with no choice to keep the target), which
/// asks the ability's controller for the new targets (CR 115.7a, 601.2c) and
/// leaves a spell that is gone or has no target alone. Refusals as [`line`].
fn change(spell: ObjRef, op: &str, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    guards(spell, c, t)?;
    // Scoped wrong compile (CR 115.7a): the targets are never changed.
    if crate::toggle::on("change-targets-lost") {
        return Ok(());
    }
    // The spell a trigger is about is the member of its event group (CR 603.2).
    if spell == ObjRef::EventSubject {
        return super::evmember::each(c, t, |_, t, s| {
            t.lines.push(format!("{op} {s}"));
            Ok(())
        });
    }
    // Scoped wrong compile (CR 115.7a): the ability changes its own targets.
    let s = if crate::toggle::on("change-targets-own-spell") {
        "ctx.self".to_owned()
    } else {
        resolve_obj(spell, t)?
    };
    t.lines.push(format!("{op} {s}"));
    Ok(())
}

/// Compiles `Effect::CopySpell` into `t`.
pub(super) fn line(x: &CopySpell, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    guards(x.spell, c, t)?;
    let n = match x.times {
        Value::Fixed(n @ 1..=3) => Some(n),
        // Scoped wrong compile (CR 707.10): a counted copy makes one copy only.
        Value::Expr(_) | Value::X if crate::toggle::on("copy-spell-count-fixed-one") => Some(1),
        // A count read as the ability resolves (storm, commander casts): a loop below.
        // The payments of the spell's own cost (replicate, CR 702.56a) are a count too.
        // So is the X that was announced (CR 107.3a).
        Value::Expr(_) | Value::Kicks | Value::X => None,
        _ => return Err("engine:copy spell times".into()),
    };
    // Scoped wrong compile (CR 707.10): the copy is never made.
    if crate::toggle::on("spell-copy-lost") {
        return Ok(());
    }
    // Scoped wrong compile (CR 707.10, 112.2): the spell's controller is the
    // copy's, not the player the card names.
    let who = if crate::toggle::on("copy-spell-for-the-caster") {
        player(&PlayerRef::You, t)?
    } else {
        player(&x.controller, t)?
    };
    let op = if x.retarget {
        "COPY_STACK_OBJECT"
    } else {
        "COPY_STACK_OBJECT_SAME"
    };
    // CR 707.9, 707.10: the copy's exceptions, a template of the routine; the abilities among them are an entry
    // of its effect table, as those of a token copy are (CR 707.9a).
    let except = match &x.except {
        e if e.is_empty() => None,
        e if n.is_none() || e.this_ability => {
            return Err("engine:copy spell exceptions".into());
        }
        e => Some(super::m1p::copytok::template(e, 0, c, t)?),
    };
    let make = |c: &mut Compiled, t: &mut Text<'_>, spell: &str| {
        let Some(n) = n else {
            return counted(x, op, spell, &who, c, t);
        };
        for _ in 0..n {
            let d = t.reg()?;
            t.lines.push(match except {
                Some(tmpl) => {
                    let packed = gx_prog::copy::pack_op(d, x.retarget, tmpl);
                    format!("COPY_STACK_OBJECT_EXCEPT #{packed}, {spell}, {who}")
                }
                None => format!("{op} r{d}, {spell}, {who}"),
            });
            hold((n, except), d, spell, t);
        }
        Ok(())
    };
    // Scoped wrong compile (CR 707.10, 608.2h): copies the trigger's own source
    // instead of the triggering spell.
    if x.spell == ObjRef::EventSubject && crate::toggle::on("copy-event-subject-copies-source") {
        return make(c, t, "ctx.self");
    }
    // A trigger copying its triggering spell (`EventSubject`), or the cast
    // trigger of the spell itself (`Source`), reads its member of the event
    // group, which holds the image of a spell that left the stack (CR 608.2h, 707.10).
    if x.spell == ObjRef::EventSubject || (t.trigger && OWN_CAST.get() && x.spell == ObjRef::Source)
    {
        return super::evmember::each(c, t, make);
    }
    let spell = resolve_obj(x.spell, t)?;
    make(c, t, &spell)
}

/// Holds the one copy with no exceptions, in register `d`, as the body's pick when the body reads one (CR 608.2c,
/// 707.10); with no copy made the register is dead.
fn hold(how: (i32, Option<u16>), d: u8, spell: &str, t: &mut Text<'_>) {
    if matches!(how, (1, None)) && format!("{:?}", t.effects).contains("Picked(") {
        // Scoped wrong compile (CR 608.2c): what "the copy" gains, the spell that was copied gains.
        if crate::toggle::on("the-copy-read-as-its-original") {
            t.lines.push(format!("LOAD r{d}, {spell}"));
        }
        t.picked.push(d);
    }
}

/// The refusals every copy shares.
fn guards(spell: ObjRef, c: &Compiled, t: &Text<'_>) -> Result<(), Refusal> {
    if c.in_mana_ability() {
        return Err("engine:copy spell in a mana ability".into());
    }
    // CR 701.6a, 707.10: a spell already countered in this routine left the stack and has no held image.
    if t.effects.iter().any(|e| {
        matches!(
            e,
            Effect::Counter(gx_ir::filter::ObjSet::One(o), _)
                | Effect::CounterWhen {
                    on: gx_ir::filter::ObjSet::One(o),
                    ..
                } if *o == spell
        )
    }) {
        return Err("engine:copy countered spell".into());
    }
    if t.batched {
        return Err("engine:copy spell in a batch".into());
    }
    if !t.bound.is_empty() {
        return Err("engine:copy spell in a loop".into());
    }
    // An ordinary, granted, delayed or reflexive trigger: the spell may be gone.
    if t.trigger && !OWN_CAST.get() && spell == ObjRef::Source {
        return Err("engine:copy spell from a trigger".into());
    }
    Ok(())
}

/// Compiles `Effect::CopySpellTo` into `t`: one `COPY_STACK_OBJECT_TO` per
/// object the copies target, which makes no copy for an object that is not a
/// legal target of the spell (CR 707.10d, 707.10e). Refusals as [`line`].
pub(super) fn line_to(x: &CopySpellTo, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    guards(x.spell, c, t)?;
    // CR 112.2: a copy another player controls (`COPY_STACK_OBJECT_FOR`, the
    // player loaded into its own register first); the ability's own, `_TO`.
    // Scoped wrong compile (CR 707.10d, 112.2): the copy is the ability controller's.
    let who = (x.controller != PlayerRef::You && !crate::toggle::on("copy-to-for-the-controller"))
        .then(|| player(&x.controller, t))
        .transpose()?;
    // Scoped wrong compile (CR 707.10): the copy is never made.
    if crate::toggle::on("spell-copy-lost") {
        return Ok(());
    }
    let d = t.reg()?;
    // The copies made, counted for their order (CR 707.10d).
    let n = t.reg()?;
    let copy = |lines: &mut Vec<String>, spell: &str, o: &str| match &who {
        Some(w) => {
            lines.push(format!("LOAD r{d}, {w}"));
            lines.push(format!("COPY_STACK_OBJECT_FOR r{d}, {spell}, {o}"));
        }
        None => lines.push(format!("COPY_STACK_OBJECT_TO r{d}, {spell}, {o}")),
    };
    let make = |c: &mut Compiled, t: &mut Text<'_>, spell: &str| match &x.to {
        CopyTo::One(o) => {
            let o = resolve_obj(*o, t)?;
            copy(&mut t.lines, spell, &o);
            Ok(())
        }
        CopyTo::Each(set) => {
            t.lines.push(format!("LOAD r{n}, #0"));
            SPELL.set(Some(spell.to_owned()));
            let one = |o: &str, lines: &mut Vec<String>| {
                copy(lines, spell, o);
                // A step that made no copy leaves `d` dead, and a dead condition is not
                // jumped on: the count stays (CR 707.10d).
                let at = lines.len();
                // Scoped wrong compile (CR 707.10d): such a step ends the count.
                if !crate::toggle::on("copy-order-count-lost") {
                    lines.push(format!("JUMP_IF r{d}, #{}", at + 2));
                    lines.push(format!("JUMP #{}", at + 3));
                    lines.push(format!("ADD r{n}, r{n}, #1"));
                } else {
                    lines.push(format!("ADD r{n}, r{n}, r{d}"));
                }
            };
            // CR 608.2c: "that token" is one of the tokens an effect made instead of one.
            let made = if one_token(set, t) {
                super::attach::one_made(set, &PlayerRef::You, c, t)
                    .and_then(|s| super::mill_this_way::each_in(s, None, false, c, t, one))
            } else {
                each_obj_ops(set, (true, false, false), t, c, one)
            };
            SPELL.set(None);
            made?;
            // Their controller orders the copies as they go on the stack.
            t.lines.push(format!("ORDER_COPIES r{n}"));
            Ok(())
        }
    };
    if x.spell == ObjRef::EventSubject || (t.trigger && OWN_CAST.get() && x.spell == ObjRef::Source)
    {
        return super::evmember::each(c, t, make);
    }
    let spell = resolve_obj(x.spell, t)?;
    make(c, t, &spell)
}

/// Whether `set` is what an effect that makes one token made: more than one, when a replacement
/// effect doubled it (CR 614.1a).
fn one_token(set: &ObjSet, t: &Text<'_>) -> bool {
    let ObjSet::Created(k) = set else {
        return false;
    };
    matches!(t.effects.get(usize::from(*k)), Some(Effect::CreateTokens(x)) if x.count == Value::Fixed(1))
        // Scoped wrong compile (CR 608.2c, 707.10d): a copy for each token made.
        && !crate::toggle::on("copy-for-each-made-token")
}

/// The copies of a count read at resolution (CR 702.40a): the count is held in
/// a register and one copy is made per step until it is spent; a count below
/// zero makes none.
fn counted(
    x: &CopySpell,
    op: &str,
    spell: &str,
    who: &str,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let n = super::amount(&x.times, c, t)?;
    let left = t.reg()?;
    t.lines.push(format!("ADD r{left}, {n}, #0"));
    t.lines.push(format!("MAX r{left}, r{left}, #0"));
    let head = t.pc();
    t.lines.push(String::new());
    let d = t.reg()?;
    t.lines.push(format!("{op} r{d}, {spell}, {who}"));
    t.lines.push(format!("SUB r{left}, r{left}, #1"));
    t.lines.push(format!("JUMP #{head}"));
    let end = t.pc();
    if let Some(l) = t.lines.get_mut(head) {
        *l = format!("JUMP_IF_NOT r{left}, #{end}");
    }
    Ok(())
}
