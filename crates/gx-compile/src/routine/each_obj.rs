//! `gx-compile::routine::each_obj`: an op over one object or every member of a set.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md).

use super::*;

/// Emits `op` once for one object, or in a `FOR_EACH_OBJ` loop over every
/// member of a set. When `alone` is false, a set loop opens and closes its
/// own batch (`BATCH_OPEN`/`BATCH_CLOSE`); when `alone` is true (inside a
/// simultaneous union batch, CR 608.2f), it omits them and excludes single-
/// object arms of the same batch.
pub(super) fn each_obj(
    s: &ObjSet,
    alone: bool,
    moves: bool,
    t: &mut Text<'_>,
    c: &mut Compiled,
    op: impl Fn(&str) -> String,
) -> Result<(), Refusal> {
    each_obj_ops(s, (alone, moves, false), t, c, |o, lines| lines.push(op(o)))
}

/// Emits `emit` over a single followed or both-cards set, opening a batch when `batch` is true.
fn emit_cards(
    cards: &[&str],
    batch: bool,
    t: &mut Text<'_>,
    emit: impl Fn(&str, &mut Vec<String>),
) {
    if batch {
        t.lines.push("BATCH_OPEN".into());
    }
    for o in cards {
        emit(o, &mut t.lines);
    }
    if batch {
        t.lines.push("BATCH_CLOSE".into());
    }
}

/// Multi-op [`each_obj`]: `opts` is `(alone, moves, batch_one)`. When
/// `batch_one` is true, single-object arms outside a union batch also open and
/// close a batch and keep their object in a register so a follow-up op can
/// reference the object made by the first op (CR 122.6, 614.1c).
pub(super) fn each_obj_ops(
    s: &ObjSet,
    opts @ (alone, moves, batch_one): (bool, bool, bool),
    t: &mut Text<'_>,
    c: &mut Compiled,
    emit: impl Fn(&str, &mut Vec<String>),
) -> Result<(), Refusal> {
    if let Some(r) = results::read(s) {
        if let Some(reg) = r.card(t) {
            return one_card(reg, r.filter, batch_one && !alone, t, c, emit);
        }
        // CR 608.2c, 400.7j: the objects an earlier instruction picked and kept, or moved.
        if pick::kept(r.k) || !alone && results::has_set(usize::from(r.k), t) {
            return mill_this_way::each_moved_ops(r.k, r.filter_or_any(), !alone, c, t, emit);
        }
    }
    if let Some(cards) = follow::both_cards(s, t)? {
        // CR 713.8c, 731.3c: one event for all.
        if !alone {
            t.lines.push("BATCH_OPEN".into());
        }
        follow::each_card(&cards, t, emit);
        if !alone {
            t.lines.push("BATCH_CLOSE".into());
        }
        return Ok(());
    }
    if let Some((one, f)) = tested_one(s, t) {
        return tested_arm(one, &f, opts, t, c, emit);
    }
    if let Some((reg, f)) = gathered(s, c, t)? {
        return mill_this_way::each_in(reg, f.as_ref(), !alone, c, t, emit);
    }
    match s {
        ObjSet::One(ObjRef::SourceBecame) if !t.batched => {
            let o = follow::source_destination(t)?;
            emit_cards(&[&o], batch_one && !alone, t, emit);
            Ok(())
        }
        ObjSet::One(ObjRef::SourceBecame) => {
            each_obj_ops(&follow::source_became(t.became)?, opts, t, c, emit)
        }
        ObjSet::One(ObjRef::Returned(k)) if t.returned_set(*k).is_some() => {
            let reg = t.returned_set(*k).unwrap_or(0);
            mill_this_way::each_in(reg, None, !alone, c, t, emit)
        }
        ObjSet::One(oref) => one_obj_ops(*oref, (alone, moves, batch_one), t, emit),
        ObjSet::Created(_) => created::each_ops(alone, t, emit),
        // CR 608.2c, 611.2c: the group an earlier effect acted on.
        ObjSet::Affected(k) if !alone => affected::each_ops(*k, c, t, emit),
        ObjSet::Held if t.held => each_obj_ops(&ObjSet::EventGroup, opts, t, c, emit),
        ObjSet::EventGroupWhere(f) => each_group_where(f, alone, t, c, emit),
        set => each_zone_ops(set, alone, t, c, emit),
    }
}

/// Emits `emit` over the members of the trigger's event group that pass `f`
/// (CR 603.2c, 608.2c): a `FOR_EACH_OBJ` loop over the group with the test.
fn each_group_where(
    f: &Filter,
    alone: bool,
    t: &mut Text<'_>,
    c: &mut Compiled,
    emit: impl Fn(&str, &mut Vec<String>),
) -> Result<(), Refusal> {
    let group = event_group_filter_ref(c);
    let all = Filter::Permanent;
    let drop = crate::toggle::on("event-group-where-ignores-filter")
        || (crate::toggle::on("suspect-pick-offers-suspected") && suspects(f));
    let f = if drop { &all } else { f };
    let test = filter_ref(c, f, t)?;
    let (yes, r) = (t.reg()?, t.reg()?);
    if !alone {
        t.lines.push("BATCH_OPEN".into());
    }
    let head = t.pc();
    t.lines.push(String::new());
    t.lines.push(format!("TEST r{yes}, {test}, r{r}"));
    let skip = t.pc();
    t.lines.push(String::new());
    emit(&format!("r{r}"), &mut t.lines);
    let next = t.pc();
    if let Some(l) = t.lines.get_mut(skip) {
        *l = format!("JUMP_IF_NOT r{yes}, #{next}");
    }
    t.lines.push(format!("NEXT #{head}"));
    let end = t.pc();
    if let Some(l) = t.lines.get_mut(head) {
        *l = format!("FOR_EACH_OBJ r{r}, {group}, #{end}");
    }
    if !alone {
        t.lines.push("BATCH_CLOSE".into());
    }
    Ok(())
}

/// Whether `f` tests the suspected designation (CR 701.60c).
fn suspects(f: &Filter) -> bool {
    match f {
        Filter::Designated(gx_ir::filter::Designation::Suspected) => true,
        Filter::Not(x) => suspects(x),
        Filter::AllOf(v) | Filter::AnyOf(v) => v.iter().any(suspects),
        _ => false,
    }
}

/// Whether `f` asks only for a card type and a zone.
fn of_types(f: &Filter) -> bool {
    match f {
        Filter::Permanent | Filter::Type(_) | Filter::Zone(_) => true,
        Filter::AllOf(v) | Filter::AnyOf(v) => v.iter().all(of_types),
        Filter::Not(x) => of_types(x),
        _ => false,
    }
}

/// The target and the test of a set that is one target if it passes, as the only arm of an act of an open
/// batch, which can't gather a set ("a loyalty counter on it if it's a planeswalker", CR 608.2c, 608.2f).
/// Only a test of what no counter changes, since an earlier act of the batch may put one on first.
fn tested_one(s: &ObjSet, t: &Text<'_>) -> Option<(ObjRef, Filter)> {
    let (refs, f) = members::tested(s).filter(|_| t.batched && t.lone)?;
    match refs[..] {
        [one] if of_types(&f) => Some((one, f)),
        _ => None,
    }
}

/// Emits `emit` for the target `one` if it passes `f`; an illegal target passes nothing (CR 608.2b).
fn tested_arm(
    one: ObjRef,
    f: &Filter,
    opts: (bool, bool, bool),
    t: &mut Text<'_>,
    c: &mut Compiled,
    emit: impl Fn(&str, &mut Vec<String>),
) -> Result<(), Refusal> {
    let (f, yes) = (filter_ref(c, f, t)?, t.reg()?);
    // Scoped wrong compile (CR 122.1): the test of an arm is left out.
    let untested = crate::toggle::on("arm-of-a-target-untested");
    members::one_obj_ops(one, opts, t, |o, lines| {
        lines.push(format!("TEST r{yes}, {f}, {o}"));
        let skip = lines.len();
        lines.push(String::new());
        emit(o, lines);
        let end = if untested { skip + 1 } else { lines.len() };
        if let Some(l) = lines.get_mut(skip) {
            *l = format!("JUMP_IF_NOT r{yes}, #{end}");
        }
    })
}

/// Emits `emit` for the one card of an earlier instruction in register `reg`, when there is one and
/// it passes `f` (CR 608.2c), in a batch of its own when `wrap`.
pub(super) fn one_card(
    reg: u8,
    f: Option<&Filter>,
    wrap: bool,
    t: &mut Text<'_>,
    c: &mut Compiled,
    emit: impl Fn(&str, &mut Vec<String>),
) -> Result<(), Refusal> {
    let o = format!("r{reg}");
    let mark = t.next;
    let test = match f {
        Some(f) => Some((filter_ref(c, f, t)?, t.reg()?)),
        None => None,
    };
    if_there(&o, t, |t| {
        let skip = test.as_ref().map(|(f, yes)| {
            t.lines.push(format!("TEST r{yes}, {f}, {o}"));
            t.lines.push(String::new());
            (t.lines.len() - 1, yes)
        });
        if wrap {
            t.lines.push("BATCH_OPEN".into());
        }
        emit(&o, &mut t.lines);
        if wrap {
            t.lines.push("BATCH_CLOSE".into());
        }
        let end = t.pc();
        if let Some((at, yes)) = skip
            && let Some(l) = t.lines.get_mut(at)
        {
            *l = format!("JUMP_IF_NOT r{yes}, #{end}");
        }
        Ok(())
    })?;
    c.regs = c.regs.max(t.next);
    t.next = mark;
    Ok(())
}

/// A set no filter finds by a scan, put into a set register of its own first: the top cards
/// of a library (CR 401.1), the cards in exile linked to the source (CR 607.2a), a set
/// without the objects just created (CR 608.2c) and those of the targets that pass a test (CR 608.2b). The
/// register and the test its members still have to pass; `None` for every other set.
fn gathered(
    s: &ObjSet,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<Option<(u8, Option<Filter>)>, Refusal> {
    let linked = linked::picked_mapped(s);
    // Scoped wrong compile (CR 608.2b): a scan finds a target that is no longer legal too.
    let targets = members::tested(s).filter(|_| !crate::toggle::on("illegal-target-in-the-set"));
    if linked.is_none() && targets.is_none() && !matches!(s, ObjSet::Top(_) | ObjSet::Without(..)) {
        return Ok(None);
    }
    if let Some((_, f)) = &linked
        && let Some((_, reg)) = t.linked_ahead.as_ref().filter(|(ahead, _)| ahead == s)
    {
        return Ok(Some((*reg, Some(f.clone()).filter(|f| *f != Filter::Any))));
    }
    // CR 101.4: "all the others" of what was picked reads nothing the open batch has yet to
    // write, so it is gathered inside the batch too.
    let others = matches!(s, ObjSet::Without(all, those)
        if results::any(all).is_none() && results::any(those).is_some_and(|r| pick::kept(r.k)));
    if t.batched && !others || t.found_live {
        return Err("engine:gathered set in a batch".into());
    }
    if matches!(s, ObjSet::Without(_, those) if matches!(**those, ObjSet::Created(_))) {
        created::ready(t)?;
    }
    let reg = sacrifice::free_set(t, "gathered set")?;
    if let Some((link, f)) = linked {
        t.lines.push(format!("LINKED_SET s{reg}, #{link}"));
        return Ok(Some((reg, Some(f).filter(|f| *f != Filter::Any))));
    }
    if let Some((refs, rest)) = targets {
        t.lines.push(format!("SET_OP s{reg}, s{reg}, #0"));
        for o in refs {
            one_obj(o, false, false, t, |o| format!("SET_ADD s{reg}, {o}, #0"))?;
        }
        return Ok(Some((reg, Some(rest))));
    }
    if let ObjSet::Without(all, those) = s {
        if results::any(all).is_none() {
            t.lines.push(format!("SET_OP s{reg}, s{reg}, #0"));
        }
        without_into(all, those, reg, c, t)?;
    }
    if let ObjSet::Top(x) = s {
        take_from_end(x, reg, c, t)?;
    }
    Ok(Some((reg, None)))
}

/// Emits `TAKE_TOP` for `ObjSet::Top(x)` (top or bottom of library or graveyard, optionally
/// scanning for the first card matching `x.filter`; CR 401.1, 404.2).
pub(super) fn take_from_end(
    x: &gx_ir::filter::Top,
    reg: u8,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let mark = t.next;
    let seat = player(&x.player, t)?;
    if x.zone == Zone::Library {
        c.library = true;
    }
    let gy = x.zone == Zone::Graveyard;
    if x.filter != Filter::Any {
        if x.n != gx_ir::value::Value::Fixed(1) {
            return Err("engine:filtered take count".into());
        }
        let f = filter_ref(c, &x.filter, t)?;
        let (i, o, yes) = (t.reg()?, t.reg()?, t.reg()?);
        // `TAKE_ONE` (256 * 256) + optional `TAKE_GRAVEYARD` (256 * 512).
        let mul = if gy { 768 } else { 256 };
        t.lines.push(format!("LOAD r{i}, #256"));
        t.lines.push(format!("MUL r{i}, r{i}, #{mul}"));
        if x.bottom {
            t.lines.push(format!("ADD r{i}, r{i}, #32768"));
        }
        t.lines.push(format!("ADD r{i}, r{i}, #1"));
        let again = t.pc();
        t.lines.push(format!("TAKE_TOP s{reg}, {seat}, r{i}"));
        let head = t.pc();
        t.lines.push(String::new());
        t.lines.push(format!("TEST r{yes}, {f}, r{o}"));
        let found = t.pc();
        t.lines.push(String::new());
        // Wrong compile (CR 404.2): only inspects the very top card instead of scanning.
        if !crate::toggle::on("take-filtered-only-checks-top-card") {
            t.lines.push(format!("ADD r{i}, r{i}, #1"));
            t.lines.push(format!("JUMP #{again}"));
        } else {
            t.lines.push(format!("SET_OP s{reg}, s{reg}, #0"));
        }
        let done = t.pc();
        super::flow::fill(t, head, format!("FOR_EACH_IN r{o}, s{reg}, #{done}"));
        super::flow::fill(t, found, format!("JUMP_IF r{yes}, #{done}"));
        c.regs = c.regs.max(t.next);
        t.next = mark;
        return Ok(());
    }
    let n = amount(&x.n, c, t)?;
    if !gy && !x.bottom {
        t.lines.push(format!("TAKE_TOP s{reg}, {seat}, {n}"));
    } else if !gy
        && x.bottom
        && let gx_ir::value::Value::Fixed(k) = x.n
        && (0..0x8000).contains(&k)
    {
        t.lines
            .push(format!("TAKE_TOP s{reg}, {seat}, #{}", (k as u32) | 0x8000));
    } else {
        let r = t.reg()?;
        if gy {
            t.lines.push(format!("LOAD r{r}, #256"));
            t.lines.push(format!("MUL r{r}, r{r}, #512"));
        } else {
            t.lines.push(format!("LOAD r{r}, #0"));
        }
        if x.bottom {
            t.lines.push(format!("ADD r{r}, r{r}, #32768"));
        }
        t.lines.push(format!("ADD r{r}, r{r}, {n}"));
        t.lines.push(format!("TAKE_TOP s{reg}, {seat}, r{r}"));
    }
    c.regs = c.regs.max(t.next);
    t.next = mark;
    Ok(())
}

/// Puts `all` without `those` into the empty set register `reg` (CR 608.2c).
pub(crate) fn without_into(
    all: &ObjSet,
    those: &ObjSet,
    reg: u8,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    if results::any(all).is_some() {
        // The rest of what an earlier instruction looked at or revealed.
        let from = earlier_set(all, c, t)?;
        // Scoped wrong compile (CR 608.2c): the rest is nothing, and stays where it is.
        let op = u8::from(!crate::toggle::on("rest-of-a-look-stays"));
        t.lines.push(format!("SET_OP s{reg}, s{from}, #{op}"));
    } else {
        each_zone_ops(all, true, t, c, |o, lines| {
            lines.push(format!("SET_ADD s{reg}, {o}, #0"));
        })?;
    }
    // Scoped wrong compile (CR 608.2c): the objects just created are among them.
    if !crate::toggle::on("others-hold-the-created") {
        let out = earlier_set(those, c, t)?;
        t.lines.push(format!("SET_OP s{reg}, s{out}, #3"));
    }
    Ok(())
}

/// The set register that holds `those`, what an earlier instruction made or moved (CR 608.2c, 400.7j).
pub(super) fn earlier_set(
    those: &ObjSet,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<u8, Refusal> {
    let Some(r) = results::any(those) else {
        return match those {
            ObjSet::Created(_) => Ok(0),
            _ => Err("engine:gathered set".into()),
        };
    };
    let Some(f) = r.filter else {
        return r.set(t);
    };
    let part = sacrifice::free_set(t, "gathered set")?;
    t.lines.push(format!("SET_OP s{part}, s{part}, #0"));
    if r.before {
        mill_this_way::read_before(mill_this_way::Fold::Into(part), r.k, f, c, t)?;
    } else {
        mill_this_way::each_moved_ops(r.k, f, false, c, t, |o, lines| {
            lines.push(format!("SET_ADD s{part}, {o}, #0"));
        })?;
    }
    Ok(part)
}

/// Gathers the linked cards `s` in front of the batch to come, whose instructions then read that set
/// ([`gathered`]): the op that finds them closes a batch. Any other set is left to them.
pub(super) fn ahead(s: &ObjSet, t: &mut Text<'_>) -> Result<(), Refusal> {
    if let Some((link, _)) = linked::picked_mapped(s) {
        let reg = sacrifice::free_set(t, "gathered set")?;
        t.lines.push(format!("LINKED_SET s{reg}, #{link}"));
        t.linked_ahead = Some((s.clone(), reg));
    }
    Ok(())
}

/// Emits the live-owner pre-check jump before a zone loop when needed.
fn dead_owner_jump(
    r: u8,
    owner: Option<&(String, bool)>,
    need: bool,
    t: &mut Text<'_>,
) -> Option<usize> {
    let (who, _) = owner.filter(|_| need)?;
    t.lines.push(format!("LOAD r{r}, #0"));
    t.lines.push(format!("EQ r{r}, {who}, {who}"));
    let at = t.pc();
    t.lines.push(String::new());
    Some(at)
}

/// Whether target `i` may be unchosen or dead on resolution (CR 601.2c, 608.2b).
fn target_may_be_dead(i: u8, targets: &[Target]) -> bool {
    targets.get(usize::from(i)).is_some_and(|x| {
        !matches!(
            x.kind,
            gx_ir::effect::TargetKind::Player
                | gx_ir::effect::TargetKind::Object(_)
                | gx_ir::effect::TargetKind::Any
        ) || targets.len() > 1
    })
}

/// Emits a `FOR_EACH_OBJ` loop over a zone/event-group set, running `emit`
/// for each surviving member register.
fn each_zone_ops(
    set: &ObjSet,
    alone: bool,
    t: &mut Text<'_>,
    c: &mut Compiled,
    emit: impl Fn(&str, &mut Vec<String>),
) -> Result<(), Refusal> {
    let mut zs = set_filter_owner(set)?;
    if alone {
        for &o in &t.batch_zone_skip {
            if !zs.excluded.contains(&o) {
                zs.excluded.push(o);
            }
        }
    }
    let need_guard = zs.owner.as_ref().is_some_and(|(p, _)| {
        owner_needs_live_guard(p)
            || matches!(p, PlayerRef::Target(i) if target_may_be_dead(*i, t.targets))
    });
    let owner = zs
        .owner
        .map(|(p, eq)| Ok::<_, Refusal>((player(&p, t)?, eq)))
        .transpose()?;
    let eval = eval_guards(&zs.guards, c, t)?;
    let f = if zs.event_group {
        event_group_filter_ref(c)
    } else {
        members::only_legal(&zs.filter, t)?;
        filter_ref(c, &zs.filter, t)?
    };
    let r = t.reg()?;
    let dead_skip = dead_owner_jump(r, owner.as_ref(), need_guard, t);
    if !alone {
        t.lines.push("BATCH_OPEN".into());
    }
    let head = t.pc();
    t.lines.push(String::new());
    let skips = emit_guards(r, &zs.excluded, owner, &eval, t)?;
    emit(&format!("r{r}"), &mut t.lines);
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
    Ok(())
}

/// Compiles `Effect::Tap`: host LKI, chosen up-to, a zone set whose members a
/// later `Moved(k)` reads (collected into a set register while tapping in one
/// batch, CR 608.2c, 608.2f), or a plain per-object tap.
pub(super) fn tap(
    s: &ObjSet,
    alone: bool,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    match s {
        ObjSet::One(ObjRef::AttachedToSourceLki) => guards::tap_host_lki(t),
        ObjSet::ChosenUpTo(x) => chosen::tap(x, c, t),
        ObjSet::Zone { .. } if t.this_way.read() && !t.batched => {
            let reg = sacrifice::free_set(t, "tap")?;
            t.lines.push(format!("SET_OP s{reg}, s{reg}, #0"));
            each_obj_ops(s, (false, false, false), t, c, |o, lines| {
                if !crate::toggle::on("tapped-this-way-empty") {
                    lines.push(format!("SET_ADD s{reg}, {o}, #0"));
                }
                lines.push(format!("TAP {o}"));
            })?;
            sacrifice::record_this_way_reg(t, reg);
            Ok(())
        }
        _ => {
            let by = pick::tapper(s, t)?;
            each_obj(s, alone, false, t, c, |o| format!("TAP {o}{by}"))
        }
    }
}
