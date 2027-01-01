//! `gx-compile::routine::damage`: the damage effect arms of [`super::line`].
//!
//! | IR | Ops | CR |
//! |---|---|---|
//! | `Damage { to, amount }` | `DEAL_DAMAGE ctx.self, o, n`, one op per recipient | 120.2 |
//! | `Share(i)`, `i` a run word's place, in its loop | `RUN_SHARE rK, r<i>, #<first pick>` | 601.2d, 608.2b |
//! | `DamageFrom { source: Target(s), to, amount }` | `DEAL_DAMAGE rs, o, n` | 120.2, 120.3 |
//! | `Unpreventable(Damage or DamageFrom)` | the same, as `DEAL_DAMAGE_UNPREVENTABLE` | 615.12 |
//! | `DamageExcess { source, to: Target(t), amount }` | `DEAL_DAMAGE_EXCESS rs, rt, n` | 120.2, 120.4a |

use gx_ir::effect::{Effect, Recipient, TargetBase, TargetKind};
use gx_ir::filter::ObjRef;
use gx_ir::value::Value;

use super::seats;
use super::{
    Compiled, Text, amount, each_obj, each_seat, event_group_filter_ref, one_obj, resolve_obj,
};
use crate::filter::Refusal;

/// What `COLLECT_NEXT` collects of a damage step (`gx_state::event::emit::COLLECT_DAMAGED`).
pub(super) const COLLECTED: u16 = 0x08;

/// The damage instruction `e`, which leaves what it was dealt to for a later instruction.
pub(super) fn step(e: &Effect, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    super::results::acting(COLLECTED, c, t, |c, t| match e {
        // CR 615.12: the same damage ops, each flagged as unpreventable.
        Effect::Unpreventable(inner) => unpreventable(inner, c, t),
        _ => line(e, c, t),
    })
}

/// Compiles an `Effect::Damage` or `Effect::DamageFrom` instruction `e` into
/// `t`: the source operand is the ability itself (`ctx.self`), or the target
/// object's snapshot copy register (`t.copy(s)`, CR 608.2h), which the
/// `Resolve` frame leaves dead when that target is illegal, so the op skips
/// and no damage is dealt (CR 120.2, 608.2b).
/// The share of a divided amount assigned to target `i` (CR 601.2d):
/// `TARGET_SHARE` reads it from the resolving spell. Inside the loop over a run word whose
/// place is `i` (`routine::word`), `RUN_SHARE` reads the share of the pick the place's
/// register holds, its entry found from the run's first pick.
pub(super) fn share(i: u8, t: &mut Text<'_>) -> Result<String, Refusal> {
    let d = t.reg()?;
    match t.word.as_ref().and_then(|p| p.run) {
        Some((place, at)) if place == i => t.lines.push(format!("RUN_SHARE r{d}, r{i}, #{at}")),
        _ => t.lines.push(format!("TARGET_SHARE r{d}, #{i}")),
    }
    Ok(format!("r{d}"))
}

/// Whether target slot `s` can only name an object (never a player, CR 120.1, 120.2).
fn is_object_target(s: u8, t: &Text<'_>) -> bool {
    matches!(
        t.targets.get(usize::from(s)).map(|x| &x.kind),
        Some(
            TargetKind::Object(_)
                | TargetKind::UpTo(TargetBase::Object(_), _)
                | TargetKind::KickedOnly(TargetBase::Object(_))
                | TargetKind::UnkickedOnly(TargetBase::Object(_))
                | TargetKind::GiftOnly(TargetBase::Object(_))
                | TargetKind::PaidAltOnly(TargetBase::Object(_))
                | TargetKind::UnpaidAltOnly(TargetBase::Object(_))
        )
    )
}

/// The number `n` of damage `e` deals: the counters of the target that deals it, or any other.
fn dealt(e: &Effect, n: &Value, c: &mut Compiled, t: &mut Text<'_>) -> Result<String, Refusal> {
    if let Effect::DamageFrom {
        source: ObjRef::Target(s),
        ..
    } = e
        && let Some(n) = super::counters_on::of_dealer(n, *s, t)?
    {
        return Ok(n);
    }
    amount(n, c, t)
}

/// The object that gave the ability, which deals the damage (CR 113.10, 201.5a).
fn dealt_by_giver(t: &mut Text<'_>) -> Result<String, Refusal> {
    // Wrong, on purpose, for the scenario mutant: the object that has the ability deals it.
    if crate::toggle::on("giver-damage-is-the-holders") {
        return Ok("ctx.self".to_owned());
    }
    super::giver(t)
}

pub(super) fn line(e: &Effect, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    if let Effect::DamageExcess {
        source,
        to,
        amount: a,
    } = e
    {
        let src = match source {
            ObjRef::Source => "ctx.self".to_owned(),
            // CR 120.1, 120.2: only an object can deal damage.
            ObjRef::Target(s) => {
                if !is_object_target(*s, t) {
                    return Err("compile:damage source".into());
                }
                resolve_obj(*source, t)?
            }
            _ => return Err("compile:damage source".into()),
        };
        let to = match to {
            ObjRef::Target(_) => resolve_obj(*to, t)?,
            // The rider's recipient is one damaged object, never a player.
            _ => return Err("compile:damage excess".into()),
        };
        let n = amount(a, c, t)?;
        t.lines.push(format!("DEAL_DAMAGE_EXCESS {src}, {to}, {n}"));
        return Ok(());
    }
    let alone = t.batched;
    let (src, to, n) = match e {
        Effect::Damage { to, amount: n } => ("ctx.self".to_owned(), to, n),
        Effect::DamageFrom {
            source: ObjRef::Target(s),
            to,
            amount: n,
        } => {
            // CR 120.1, 120.2: only an object can deal damage; reject player or
            // player-capable (`Any`) source targets.
            if !is_object_target(*s, t) {
                return Err("compile:damage source".into());
            }
            // CR 608.2h: read the source target through its pc-0 copy register
            // when the body also moves it, so a moved source uses its LKI
            // instead of the followed register.
            (format!("r{}", t.copy(*s)), to, n)
        }
        Effect::DamageFrom {
            source: ObjRef::EventSubject,
            to,
            amount: n,
        } => return by_event_subject(to, n, c, t),
        // CR 120.2, 608.2h: the permanent this is attached to, as it was if it has left.
        Effect::DamageFrom {
            source: ObjRef::AttachedToSourceLki,
            to,
            amount: n,
        } => (super::guards::host_lki(t)?, to, n),
        // CR 113.10, 201.5a, 120.2, 608.2h: the object that gave the ability, as it was if it has left.
        Effect::DamageFrom {
            source: ObjRef::GrantingObject,
            to,
            amount: n,
        } => (dealt_by_giver(t)?, to, n),
        // CR 608.2c, 120.2: the permanent the body's pick chose deals the damage.
        Effect::DamageFrom {
            source: ObjRef::Picked(k),
            to,
            amount: n,
        } => (t.picked_operand(*k)?, to, n),
        // CR 608.2c, 120.2: the object the enclosing loop is at deals it.
        Effect::DamageFrom {
            source: ObjRef::Bound(k),
            to,
            amount: n,
        } => (t.bound_object(*k)?, to, n),
        Effect::DamageFrom { .. } => return Err("compile:damage source".into()),
        _ => return Err("compile:damage op".into()),
    };
    let n = dealt(e, n, c, t)?;
    deal(&src, to, &n, alone, c, t)
}

/// `Effect::Unpreventable(inner)` (CR 615.12): the ops of the damage effect
/// `inner`, each `DEAL_DAMAGE` becoming `DEAL_DAMAGE_UNPREVENTABLE` (same
/// operands, so the jump targets stay). Any other inner effect has no
/// unpreventable op and is refused by name.
pub(super) fn unpreventable(
    inner: &Effect,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    if !matches!(inner, Effect::Damage { .. } | Effect::DamageFrom { .. }) {
        return Err("compile:unpreventable effect".into());
    }
    let from = t.lines.len();
    line(inner, c, t)?;
    let mut flagged = false;
    for l in t.lines.iter_mut().skip(from) {
        if let Some(rest) = l.strip_prefix("DEAL_DAMAGE ") {
            *l = format!("DEAL_DAMAGE_UNPREVENTABLE {rest}");
            flagged = true;
        }
    }
    if flagged {
        Ok(())
    } else {
        Err("compile:unpreventable damage op".into())
    }
}

/// "It deals N damage" by the object the trigger fired for (CR 603.2, 120.3):
/// a loop over the one-member event group whose member is the damage source,
/// so a member that left reads from the copy the group held (CR 608.2h). Only a
/// trigger body has an event.
fn by_event_subject(
    to: &Recipient,
    n: &gx_ir::value::Value,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    if !t.trigger {
        return Err("engine:event subject outside a trigger".into());
    }
    let n = amount(n, c, t)?;
    let group = event_group_filter_ref(c);
    let member = t.reg()?;
    let head = t.pc();
    t.lines.push(String::new());
    deal(&format!("r{member}"), to, &n, t.batched, c, t)?;
    t.lines.push(format!("NEXT #{head}"));
    let end = t.pc();
    if let Some(l) = t.lines.get_mut(head) {
        *l = format!("FOR_EACH_OBJ r{member}, {group}, #{end}");
    }
    Ok(())
}

/// The damage ops from source operand `src` to `to`.
pub(super) fn deal(
    src: &str,
    to: &Recipient,
    n: &str,
    alone: bool,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    super::if_there(src, t, |t| deal_to(src, to, n, alone, c, t))
}

/// [`deal`] from a source that is there.
fn deal_to(
    src: &str,
    to: &Recipient,
    n: &str,
    alone: bool,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let op = |o: &str| format!("DEAL_DAMAGE {src}, {o}, {n}");
    match to {
        Recipient::Target(i) if alone => seats::target_arm(*i, t, op)?,
        Recipient::Target(i) => one_obj(ObjRef::Target(*i), alone, false, t, op)?,
        Recipient::Objects(s) => each_obj(s, alone, false, t, c, op)?,
        // A live set is a continuous effect's recipient, never a damage one.
        Recipient::Live(_) => return Err("engine:live damage".to_owned()),
        Recipient::Players(p) => each_seat(p, alone, t, op)?,
        Recipient::AttackedBy(o) => super::m1z_10::damage_to(*o, c, t, op)?,
        Recipient::PlayerOrPlaneswalker(p) => player_or_planeswalker(p, c, t, op)?,
    }
    Ok(())
}

/// One mixed pick list (`CHOOSE_OBJS` with `choose_objs::RECIPIENT`, CR 608.2d)
/// offering `p` and each planeswalker controlled by `p`, then applying `op` to
/// whichever was picked (nothing if `p` left the game).
fn player_or_planeswalker(
    p: &gx_ir::filter::PlayerRef,
    c: &mut Compiled,
    t: &mut Text<'_>,
    op: impl Fn(&str) -> String,
) -> Result<(), Refusal> {
    if t.batched {
        return Err("engine:recipient choice in a batch".into());
    }
    if super::sacrifice::free_set(t, "recipient choice")? != 0 {
        return Err("engine:recipient choice beside a set register".into());
    }
    let seat = super::player(p, t)?;
    let filter = gx_ir::filter::Filter::AllOf(vec![
        gx_ir::filter::Filter::Type(gx_ir::filter::CardType::Planeswalker),
        gx_ir::filter::Filter::Controller(gx_ir::filter::Relation::You),
    ]);
    let f = super::filter_ref(c, &filter, t)?;
    let (shift, base) = (c.words.len(), c.words.len() + 1);
    c.words.push(1u32 << 28);
    c.words.push(gx_prog::op::choose_objs::pack(
        1,
        1,
        gx_prog::op::choose_objs::RECIPIENT,
    ));
    let mark = t.next;
    let (w, mask) = (t.reg()?, t.reg()?);
    t.lines.push(format!("MUL r{w}, {seat}, k@F{shift}"));
    t.lines.push(format!("ADD r{w}, r{w}, ctx.controller"));
    t.lines.push(format!("ADD r{w}, r{w}, k@F{base}"));
    t.lines.push(format!("CHOOSE_OBJS r{mask}, {f}, r{w}"));
    let to_pw = super::flow::hole(t);
    t.lines.push(op(&seat));
    let to_end = super::flow::hole(t);
    let pw = t.pc();
    super::flow::fill(t, to_pw, format!("JUMP_IF_NOT r{mask}, #{pw}"));
    let head = super::flow::hole(t);
    t.lines.push(op(&format!("r{w}")));
    t.lines.push(format!("NEXT #{head}"));
    let end = t.pc();
    super::flow::fill(t, head, format!("FOR_EACH_IN r{w}, s0, #{end}"));
    super::flow::fill(t, to_end, format!("JUMP #{end}"));
    t.release(mark, c);
    Ok(())
}
