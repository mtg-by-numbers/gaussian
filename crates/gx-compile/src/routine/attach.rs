//! `gx-compile::routine::attach`: "attach" as an instruction (CR 701.3a).
//!
//! | IR | Ops | CR |
//! |---|---|---|
//! | `Effect::Attach { what, to }`, neither the event's object | `ATTACH_TO what, to` | 701.3a |
//! | either one `ObjRef::EventSubject`, in a trigger body | `FOR_EACH_OBJ m, #group, #end`; `ATTACH_TO` with `m` in its place; `NEXT` | 603.2, 608.2h |
//! | `Effect::AttachToChosen { what, player, set }` | the set's members into `s` (`FOR_EACH_OBJ`, `SET_ADD`); `SET_OP s, s, #5` (`#6 + r` for the object of register `r`) keeps those `what` can be attached to; `CHOOSE_HAND` among `s`; `FOR_EACH_IN m, s, #end`; `ATTACH_TO what, m`; `NEXT` (one pick list, an empty pick attaches nothing) | 608.2d, 701.3a |
//! | `KeywordAct::AttachChosen { what, player, picks, host }` | the host in `h`, or `FOR_EACH_IN h` of the hosts; the members of `what` into `s`; `SET_OP s, s, #22 + h` keeps those that can be attached to it; `CHOOSE_HAND` among `s`; `ATTACH_TO` of each | 608.2d, 701.3a |
//! | `EventSubject` outside a trigger | refused `engine:event subject outside a trigger` | 603.2 |
//!
//! `ATTACH_TO` (`gx-core::exec::attach`) does nothing when either object is
//! gone from the battlefield, when the host is one the object cannot be
//! attached to (701.3b) or when it is already attached there (701.3c). The
//! event's object is the one member of the trigger's event group, so a
//! member that left is a dead reference and nothing is attached.

pub(super) mod picked;
use super::sacrifice::CHOOSE_OBJ_UPTO;
use super::{
    Compiled, Refusal, Text, each_obj, emit_choose_objs_word, event_group_filter_ref, filter_ref,
    operand::emit_choose_hand_word, player, resolve_obj,
};
use gx_ir::effect::{AttachHost, Effect, KeywordAct};
use gx_ir::filter::{Filter, ObjRef, ObjSet, PlayerRef, Zone};
use gx_prog::op::{choose_hand, choose_objs};

/// Attaches `what` to one of the legal hosts in returned set `s` (CR 713.8c, 608.2d, 701.3a).
fn attach_returned_set(
    what: ObjRef,
    s: u8,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let a = resolve_obj(what, t)?;
    let code = hosts_code(&a)?;
    let mark = t.next;
    let d = t.reg()?;
    t.lines.push(format!("SET_OP s{s}, s{s}, #{code}"));
    t.lines.push(format!("COUNT_SET r{d}, s{s}, #0"));
    t.lines.push(format!("LE r{d}, r{d}, #1"));
    let one = t.pc();
    t.lines.push(String::new());
    emit_choose_hand_word(d, "ctx.controller", 1, 1, choose_hand::AMONG, c, t);
    t.lines.push(format!("CHOOSE_HAND r{s}, #0, r{d}"));
    let head = t.pc();
    t.lines.push(String::new());
    t.lines.push(format!("ATTACH_TO {a}, r{d}"));
    t.lines.push(format!("NEXT #{head}"));
    let end = t.pc();
    if let Some(l) = t.lines.get_mut(one) {
        *l = format!("JUMP_IF r{d}, #{head}");
    }
    if let Some(l) = t.lines.get_mut(head) {
        *l = format!("FOR_EACH_IN r{d}, s{s}, #{end}");
    }
    t.next = mark;
    Ok(())
}

/// Compiles `Effect::Attach { what, to }`.
pub(super) fn line(
    what: ObjRef,
    to: ObjRef,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    // Scoped wrong compile (CR 701.3a): the attachment goes to the source.
    let to = if crate::toggle::on("attach-to-source") {
        ObjRef::Source
    } else {
        to
    };
    // CR 713.8c, 608.2d, 701.3a: when a melded permanent returned two cards into a set, filter to
    // legal hosts and ask the controller which one takes the attachment (skipping the choice when
    // at most one legal host exists).
    if let ObjRef::Returned(k) = to
        && what != ObjRef::EventSubject
        && let Some(s) = t.returned_set(k)
    {
        return attach_returned_set(what, s, c, t);
    }
    if what != ObjRef::EventSubject && to != ObjRef::EventSubject {
        let (a, b) = (resolve_obj(what, t)?, resolve_obj(to, t)?);
        return super::if_there(&a, t, |t| {
            super::if_there(&b, t, |t| {
                t.lines.push(format!("ATTACH_TO {a}, {b}"));
                Ok(())
            })
        });
    }
    if !t.trigger {
        return Err("engine:event subject outside a trigger".into());
    }
    super::evmember::each(c, t, |_, t, member| {
        let operand = |o: ObjRef, t: &mut Text<'_>| match o {
            ObjRef::EventSubject => Ok(member.to_owned()),
            o => resolve_obj(o, t),
        };
        let (a, b) = (operand(what, t)?, operand(to, t)?);
        t.lines.push(format!("ATTACH_TO {a}, {b}"));
        Ok(())
    })
}

/// Compiles `Effect::AttachToChosen { what, player, set }` (CR 608.2d, 701.3a):
/// the members of the battlefield set that `what` can be attached to go into a
/// set register, `player` picks one of them (`upto`: "you may", the chooser may
/// decline with no yes or no first), and `what` is attached to the pick. A
/// permanent it cannot be attached to is no choice (608.2d). Whose permanents are
/// offered is the set's filter's business, read from the ability's controller, not
/// the chooser's. With none to pick nothing is asked and nothing is attached.
pub(super) fn choose_host(
    e: &Effect,
    upto: bool,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let Effect::AttachToChosen {
        what,
        player: who,
        set,
    } = e
    else {
        return Ok(());
    };
    if !c.adds.is_empty() {
        return Err("engine:choose host in a mana ability".into());
    }
    if t.batched {
        return Err("engine:choose host in a batch".into());
    }
    let ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter,
    } = set
    else {
        return Err("engine:choose host set".into());
    };
    if *what == ObjRef::EventSubject {
        return Err("engine:choose host attachment".into());
    }
    // Wrong compile (scenario mutant, CR 608.2d): "you may attach it" has to be done.
    let upto = upto && !crate::toggle::on("attach-each-forced");
    let s = super::sacrifice::free_set(t, "choose host")?;
    let mark = t.next;
    let a = resolve_obj(*what, t)?;
    if crate::toggle::on("choose-host-chooser-only") {
        // Test-only wrong compile (CR 701.3a): the pick of a sacrifice, only
        // permanents the chooser controls.
        let f = filter_ref(c, filter, t)?;
        let seat = player(who, t)?;
        let k = t.reg()?;
        let up = if upto { CHOOSE_OBJ_UPTO } else { 0 };
        t.lines.push(format!("ADD r{k}, {seat}, #{up}"));
        t.lines.push(format!("CHOOSE_OBJ r{s}, {f}, r{k}"));
    } else {
        // The set's own filter, read from the ability's controller, says whose.
        members(filter, s, c, t)?;
        // Wrong compile (CR 608.2d): a permanent it cannot be attached to is a
        // choice too, and picking it does nothing.
        if !crate::toggle::on("choose-host-offers-what-it-cannot-enchant") {
            t.lines
                .push(format!("SET_OP s{s}, s{s}, #{}", hosts_code(&a)?));
        }
        let seat = player(who, t)?;
        let k = t.reg()?;
        let min = u8::from(!upto);
        emit_choose_hand_word(k, &seat, min, 1, choose_hand::AMONG, c, t);
        t.lines.push(format!("CHOOSE_HAND r{s}, #0, r{k}"));
    }
    let host = t.reg()?;
    let head = t.pc();
    t.lines.push(String::new());
    t.lines.push(format!("ATTACH_TO {a}, r{host}"));
    t.lines.push(format!("NEXT #{head}"));
    let end = t.pc();
    if let Some(l) = t.lines.get_mut(head) {
        *l = format!("FOR_EACH_IN r{host}, s{s}, #{end}");
    }
    t.next = mark;
    Ok(())
}

/// Puts the battlefield permanents `filter` names into set register `s`.
pub(super) fn members(
    filter: &Filter,
    s: u8,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    t.lines.push(format!("SET_OP s{s}, s{s}, #0"));
    let f = filter_ref(c, filter, t)?;
    let m = t.reg()?;
    let head = t.pc();
    t.lines
        .push(format!("FOR_EACH_OBJ r{m}, {f}, #{}", head + 3));
    t.lines.push(format!("SET_ADD s{s}, r{m}, #0"));
    t.lines.push(format!("NEXT #{head}"));
    Ok(())
}

/// `SET_OP`'s codes that name a scalar register, `HOSTS_OF + r` and `FIT_ON + r`
/// (`gx-core::exec::sets::set_op`).
const HOSTS_OF: u8 = 6;
const FIT_ON: u8 = HOSTS_OF + 16;

/// The register that `SET_OP`'s `code` names.
pub(super) fn code_reg(code: u16) -> Option<u8> {
    let r = code.checked_sub(u16::from(HOSTS_OF))?;
    // From 0x100 on the code names a kind of counter (`shared_counters::takes`).
    (code < 0x100).then_some((r % 16) as u8)
}

/// `SET_OP`'s code that keeps the permanents `what` can be attached to
/// (`gx-core::exec::sets::set_op::HOSTS`): the source, or a scalar register's
/// object.
fn hosts_code(what: &str) -> Result<u8, Refusal> {
    if what == "ctx.self" {
        return Ok(HOSTS_OF - 1);
    }
    what.strip_prefix('r')
        .and_then(|r| r.parse::<u8>().ok())
        .map(|r| HOSTS_OF + r)
        .ok_or_else(|| "engine:choose host attachment".into())
}

/// The pick list of one battlefield `set` for `who`, `min..=max` picks, as
/// the set register its picks are left in (the same parking `choose_host` does).
pub(super) fn pick(
    set: &ObjSet,
    who: &PlayerRef,
    (min, max): (u8, u8),
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<u8, Refusal> {
    let ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter,
    } = set
    else {
        return Err("engine:choose host set".into());
    };
    super::sacrifice::with_s0("choose host", c, t, |c, t| {
        let mark = t.next;
        let f = filter_ref(c, filter, t)?;
        let seat = player(who, t)?;
        let (k, mask) = (t.reg()?, t.reg()?);
        emit_choose_objs_word(k, &seat, min, max, choose_objs::PLAIN, c, t);
        t.lines.push(format!("CHOOSE_OBJS r{mask}, {f}, r{k}"));
        t.next = mark;
        Ok(())
    })
}

/// Compiles `KeywordAct::AttachChosen { what, player, picks, host }` (CR 701.3a, 608.2d): the host in
/// a scalar register ([`hosts`]), the members of `what` that can be attached to it (`SET_OP` 22 + r),
/// a `CHOOSE_HAND` of `picks` among them (`may`: of none too), then an `ATTACH_TO` of each pick to the
/// host. With no host nothing more is asked; of several hosts each has its question, one after the other.
pub(super) fn chosen(
    a: &KeywordAct,
    may: bool,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let KeywordAct::AttachChosen {
        what,
        player: who,
        picks: (min, max),
        host,
    } = a
    else {
        return Err("compile:keyword action routed to attach".into());
    };
    if !c.adds.is_empty() {
        return Err("engine:choose host in a mana ability".into());
    }
    if t.batched {
        return Err("engine:choose host in a batch".into());
    }
    let ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter,
    } = what
    else {
        return Err("engine:choose host set".into());
    };
    let min = if may { 0 } else { *min };
    let max = if crate::toggle::on("attach-any-picks-one") {
        1
    } else {
        *max
    };
    let mark = t.next;
    let from = hosts(host, who, c, t)?;
    let (h, w) = (t.reg()?, t.reg()?);
    let outer = t.pc();
    // Names the hosts' set before `free_set` looks for another; its end follows below.
    match &from {
        Host::Set(s) => t.lines.push(format!("FOR_EACH_IN r{h}, s{s}, #0")),
        Host::Object(o) => t.lines.push(format!("LOAD r{h}, {o}")),
    }
    let things = super::sacrifice::free_set(t, "choose host")?;
    members(filter, things, c, t)?;
    // Wrong compile (CR 608.2d): what cannot be attached to the host is a choice too.
    if !crate::toggle::on("attach-any-offers-what-cannot-be-attached") {
        t.lines
            .push(format!("SET_OP s{things}, s{things}, #{}", FIT_ON + h));
    }
    let seat = player(who, t)?;
    let k = t.reg()?;
    emit_choose_hand_word(k, &seat, min, max, choose_hand::AMONG, c, t);
    t.lines.push(format!("CHOOSE_HAND r{things}, #0, r{k}"));
    let inner = t.pc();
    t.lines.push(String::new());
    t.lines.push(format!("ATTACH_TO r{w}, r{h}"));
    t.lines.push(format!("NEXT #{inner}"));
    let end = t.pc();
    if let Some(l) = t.lines.get_mut(inner) {
        *l = format!("FOR_EACH_IN r{w}, s{things}, #{end}");
    }
    if let Host::Set(s) = from {
        // Wrong compile (CR 608.2c): only the first host has its question.
        if !crate::toggle::on("attach-each-asks-once") {
            t.lines.push(format!("NEXT #{outer}"));
        }
        let end = t.pc();
        if let Some(l) = t.lines.get_mut(outer) {
            *l = format!("FOR_EACH_IN r{h}, s{s}, #{end}");
        }
    }
    t.next = mark;
    Ok(())
}

/// "You may" of a [`chosen`] that you do and nothing after it: the pick, of none too (CR 608.2d);
/// `None` for any other optional action.
pub(super) fn may(
    a: &KeywordAct,
    rest: &[Effect],
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Option<Result<(), Refusal>> {
    let KeywordAct::AttachChosen {
        player: PlayerRef::You,
        ..
    } = a
    else {
        return None;
    };
    // Wrong compile (CR 608.2d): a yes or no comes before the pick list.
    if crate::toggle::on("attach-may-asks-yes-no") {
        return None;
    }
    if !rest.is_empty() {
        return Some(Err("engine:attach beside other optional steps".into()));
    }
    Some(chosen(a, true, c, t))
}

/// Where a routine holds the host of [`chosen`].
enum Host {
    /// Each member of a set register.
    Set(u8),
    /// An operand.
    Object(String),
}

/// The host of [`chosen`]: an object as it is, each of a set, or one of a set, picked by `who`
/// (`CHOOSE_OBJS` of exactly one). Of several objects just created `who` picks one (CR 608.2c: "it" is one of them).
fn hosts(
    host: &AttachHost,
    who: &PlayerRef,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<Host, Refusal> {
    match host {
        AttachHost::Object(o) => Ok(Host::Object(resolve_obj(*o, t)?)),
        AttachHost::Each(set) => {
            let s = super::sacrifice::free_set(t, "choose host")?;
            t.lines.push(format!("SET_OP s{s}, s{s}, #0"));
            each_obj(set, true, false, t, c, |o| format!("SET_ADD s{s}, {o}, #0"))?;
            Ok(Host::Set(s))
        }
        AttachHost::Among(ObjSet::Created(_)) => one_created(who, c, t).map(Host::Set),
        AttachHost::Among(set) => pick(set, who, (1, 1), c, t).map(Host::Set),
    }
}

/// "It", "that token": the set register of the one object just created, picked by `who` when
/// there are several (CR 608.2c).
pub(super) fn one_created(
    who: &PlayerRef,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<u8, Refusal> {
    super::created::ready(t)?;
    let s = super::sacrifice::free_set(t, "choose host")?;
    t.lines.push(format!("SET_OP s{s}, s0, #1"));
    let seat = player(who, t)?;
    let (one, k) = (t.reg()?, t.reg()?);
    // One object is "it": nothing is asked.
    t.lines.push(format!("COUNT_SET r{one}, s{s}, #0"));
    t.lines.push(format!("EQ r{one}, r{one}, #1"));
    let skip = t.pc();
    t.lines.push(String::new());
    emit_choose_hand_word(k, &seat, 1, 1, choose_hand::AMONG, c, t);
    t.lines.push(format!("CHOOSE_HAND r{s}, #0, r{k}"));
    let end = t.pc();
    if let Some(l) = t.lines.get_mut(skip) {
        *l = format!("JUMP_IF r{one}, #{end}");
    }
    Ok(s)
}

/// Compiles `Effect::PutAttached { set, controller, host }` (CR 303.4h, 303.4i,
/// 400.6): puts each object of `set` onto the battlefield under `controller`'s
/// control attached to `host` via `PUT_ATTACHED`.
pub(super) fn put_attached(
    set: &ObjSet,
    controller: &PlayerRef,
    host: ObjRef,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let who = player(controller, t)?;
    let alone = t.batched;
    c.library = true;
    if host != ObjRef::EventSubject {
        let host_op = resolve_obj(host, t)?;
        if matches!(set, ObjSet::Found(0)) {
            if !super::library::searched(t) {
                return Err("compile:selected without search".into());
            }
            let mark = t.next;
            let r = t.reg()?;
            if !alone {
                t.lines.push("BATCH_OPEN".into());
            }
            let head = t.pc();
            t.lines.push(String::new());
            t.lines.push(format!("PUT_ATTACHED r{r}, {who}, {host_op}"));
            t.lines.push(format!("NEXT #{head}"));
            let end = t.pc();
            if !alone {
                t.lines.push("BATCH_CLOSE".into());
            }
            if let Some(l) = t.lines.get_mut(head) {
                *l = format!("FOR_EACH_IN r{r}, s0, #{end}");
            }
            c.regs = c.regs.max(t.next);
            t.next = mark;
            t.clear_found();
            return Ok(());
        }
        return each_obj(set, alone, true, t, c, |o| {
            format!("PUT_ATTACHED {o}, {who}, {host_op}")
        });
    }
    if !t.trigger {
        return Err("engine:event subject outside a trigger".into());
    }
    let group = event_group_filter_ref(c);
    let member = t.reg()?;
    if !alone {
        t.lines.push("BATCH_OPEN".into());
    }
    let head = t.lines.len();
    t.lines.push(String::new());
    let host_op = format!("r{member}");
    each_obj(set, true, true, t, c, |o| {
        format!("PUT_ATTACHED {o}, {who}, {host_op}")
    })?;
    t.lines.push(format!("NEXT #{head}"));
    let end = t.lines.len();
    if !alone {
        t.lines.push("BATCH_CLOSE".into());
    }
    if let Some(l) = t.lines.get_mut(head) {
        *l = format!("FOR_EACH_OBJ r{member}, {group}, #{end}");
    }
    Ok(())
}

/// The `Attach`, `PutAttached` and `DelayedTrigger` instructions, split out of
/// `line` to keep it under the lint's length limit; any other effect is not
/// routed here.
pub(super) fn later(e: &Effect, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    match e {
        Effect::DelayedTrigger(d) => super::delayed_trigger::line(d, c, t),
        Effect::Attach { what, to } => line(*what, *to, c, t),
        Effect::AttachToChosen { .. } => choose_host(e, false, c, t),
        Effect::ChoosePermanent(..) => picked::line(e, c, t),
        Effect::PutAttached {
            set,
            controller,
            host,
        } => put_attached(set, controller, *host, c, t),
        Effect::LookAtRandomInHand { player, n } => super::m1p::look::random_hand(player, *n, c, t),
        _ => Err("compile:effect routed to attach::later".into()),
    }
}
