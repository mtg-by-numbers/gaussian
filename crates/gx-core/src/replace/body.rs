//! `gx-core::replace::body`: what happens in place of replaced damage or of a draw, or right after
//! a prevention of all of the damage, as a body row of the program says (CR 614.1a, 614.6, 615.5;
//! `gx_prog::repl::body`).
//!
//! [`super::rewrite`] only marks the damage as replaced or prevented; [`after`] then takes its
//! row away and stages the rows of the steps, so that both are one modified event and no
//! trigger. Counters and tokens stand behind the last damage of the batch: what one effect does
//! for damage of several sources at one time grows into one event before an effect on it is
//! looked for ([`grow`], [`super::rider::join`]; CR 614.5, 700.1). Moved cards take the place of
//! the damage. The effect's controller does it (CR 109.5); one who has left the game does
//! nothing (CR 800.4b).

use super::{Affected, Event, K, ReplEntry, ReplError, Rows, affected, amount, filters, shield};
use super::{Bits, ReplIndex, alike, repl_index, then, tokens};
use gx_prog::repl::body::{self, Body, Step, act, on, when};
use gx_state::event::EmitStore;
use gx_state::event::emit::CREATE_TOKEN;
use gx_state::store::ObjRef;
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::Program;
use gx_view::derive::{Source, View};

/// Whether `id` names a body row.
pub(super) const fn is_body(id: u16) -> bool {
    body::row(id).is_some()
}

/// After entry `e`, whose routine names body row `k`, applied to row `at`.
#[cold]
#[inline(never)]
pub(super) fn after<G: EmitStore + Source + ?Sized>(
    g: &mut G,
    prog: &dyn Program,
    ch: &View<'_>,
    rows: &mut Rows<'_>,
    at: usize,
    (e, k): (&ReplEntry, u8),
) -> Result<(), ReplError> {
    let ev = *rows.ev.get(at).ok_or(ReplError::Staging)?;
    let b = prog.repl_body(k).ok_or(ReplError::Staging)?;
    if ev.event_kind() == Some(K::Draw) {
        return for_draw(g, ch, rows, (at, &ev), (e, b));
    }
    if body::is_moved(e.routine) {
        return behind_move(g, ch, rows, (at, &ev), (e, b));
    }
    if matches!(ev.event_kind(), Some(K::SeatLeaves | K::ZoneMove))
        || super::drawn::is_about_to(&ev)
    {
        let you = filters::doer_of(g, ch, e).filter(|&s| !crate::exec::each::left(g, s));
        return in_place(rows, (at, you), e, b);
    }
    if ev.event_kind() != Some(K::DamageDealt) {
        return Ok(());
    }
    match b.steps[0].act {
        act::MORE | act::PREVENT | act::SET => return change(g, ch, rows, (at, &ev), (e, b)),
        act::HEAL => return heal(rows, (at, &ev)),
        _ => {}
    }
    // CR 615.12: damage that can't be prevented stays, and what does not count the damage
    // prevented is still done. Engine point (CR 614.6, 615.12): wrong, treats a damage
    // replacement (`!b.prevents`) as a prevention.
    let prevents = b.prevents || gx_state::mutant::on("damage-cancel-as-prevent");
    let stays = prevents && shield::unpreventable(Some(&ev));
    let there = b.steps.iter().any(|s| s.act != act::NONE && !s.prevented);
    let at = if prevents {
        match then::place(rows, at, there)? {
            Some(at) => at,
            None => return Ok(()),
        }
    } else {
        at
    };
    let n = amount(&ev);
    let prevented = if stays && !then::all_prevented() {
        0
    } else {
        n
    };
    let you = filters::doer_of(g, ch, e).filter(|&s| !crate::exec::each::left(g, s));
    let you = you.filter(|_| !dropped());
    let mut moved = 0;
    for s in b.steps.iter().filter(|_| n != 0) {
        let Some(you) = you else { break };
        let count = s.count(if s.prevented { prevented } else { n });
        if count == 0 {
            continue;
        }
        match s.act {
            act::PUT | act::REMOVE => counters(rows, (at, &ev), e, (s, count, you))?,
            act::TOKENS => create(g, rows, (at, &ev), (s.what, count, you))?,
            act::DRAW => draws(g, ch, rows, &ev, count)?,
            act::RUN => run(
                rows,
                &ev,
                (maker(g, e), 0),
                (s.what, count, you),
                super::EMPTY,
            )?,
            act::SHUFFLE_IN => shuffled(g, rows, &ev)?,
            act::MILL | act::EXILE_TOP => {
                moved = top(g, rows, (at, &ev), (s, count, you), moved)?;
            }
            _ => {}
        }
    }
    if moved == 0 {
        rows.remove(at);
    }
    Ok(())
}

/// Whether body entry `e` is for the damage `ev` as it stands now, after what already changed it
/// (CR 614.1a, 616.1f).
#[cold]
#[inline(never)]
pub(super) fn hears<G: EmitStore + Source + ?Sized>(
    g: &mut G,
    prog: &dyn Program,
    ch: &View<'_>,
    e: &ReplEntry,
    ev: &Event,
) -> bool {
    let Some(b) = body::row(e.routine).and_then(|k| prog.repl_body(k)) else {
        return true;
    };
    // Engine point (CR 614.1a, wrong): which damage it is for is not asked.
    if gx_state::mutant::on("replaced-damage-body-any-damage") {
        return true;
    }
    match b.when {
        when::AT_LEAST => amount(ev) >= u32::from(b.than),
        when::AT_MOST => amount(ev) <= u32::from(b.than),
        when::SHARES_COLOUR => shares_colour(g, ch, ev),
        when::BELOW_SET => amount(ev) < number(g, ch, e, b.steps[0].what),
        _ => true,
    }
}

/// Whether the damage `ev` is dealt to an object by another one that shares a colour with it (CR
/// 105.2); a source that left has the colours it last had (CR 113.7a, 608.2h).
fn shares_colour<G: EmitStore + ?Sized>(g: &mut G, ch: &View<'_>, ev: &Event) -> bool {
    let (Some(by), Affected::Obj(to)) = (super::source(ev), affected(ev)) else {
        return false;
    };
    let of = |g: &mut G, obj| {
        let left = super::source::departed_chars(g, obj);
        let now = super::slot_of(g, obj).and_then(|si| gx_view::chars::get(ch, si));
        left.or(now).map_or(0, |c| gx_view::chars::colours(&c))
    };
    // The field also says "colourless" and "multicoloured", which are no colours (CR 105.2).
    // Engine point (CR 105.2, wrong): two objects share those as well.
    let colours = if gx_state::mutant::on("replaced-damage-shares-no-colour") {
        u32::MAX
    } else {
        gx_prog::filter::atom::SHARED_COLOURS
    };
    by != to && u32::from(of(g, by)) & u32::from(of(g, to)) & colours != 0
}

/// Engine point (CR 614.6, 615.5, wrong): what follows the damage is left out.
fn dropped() -> bool {
    gx_state::mutant::on("replaced-damage-body-dropped")
}

/// Engine point (CR 614.1a, 615.1, wrong): the number is not asked for.
fn unasked() -> bool {
    gx_state::mutant::on("replaced-damage-body-number-ignored")
}

/// What was marked on the object the damage `ev` of row `at` is for is removed, and the damage is
/// dealt: damage of several sources at one time is one event, so all of that stays (CR 120.4, 120.6).
fn heal(rows: &mut Rows<'_>, (at, ev): (usize, &Event)) -> Result<(), ReplError> {
    let Affected::Obj(obj) = affected(ev) else {
        return Ok(());
    };
    let clear = Event::new(K::ClearDamage, ev.batch).with_a(obj);
    if rows.rows().contains(&clear) || dropped() {
        return Ok(());
    }
    crate::act::entering::insert(rows, at, clear)
}

/// The controller of the source of the damage `ev` draws `count` cards, behind all the damage of
/// that time (CR 121.2, 615.5).
fn draws<G: EmitStore + Source + ?Sized>(
    g: &mut G,
    ch: &View<'_>,
    rows: &mut Rows<'_>,
    ev: &Event,
    count: u32,
) -> Result<(), ReplError> {
    let Some(seat) = super::damage_to::dealer(g, ch, ev) else {
        return Ok(());
    };
    for _ in 0..count {
        rows.push(Event::draw(ev.batch, seat, 0))?;
    }
    Ok(())
}

/// Engine point (CR 614.5, 615.5, wrong): the damage of each source is an event of its own, followed by a text
/// of its own.
fn apart() -> bool {
    gx_state::mutant::on("replaced-damage-body-per-source")
}

/// The object that entry `e` is an effect of (CR 113.7): for a shield row the one that made it, since the row keeps
/// another.
fn maker<G: EmitStore + ?Sized>(g: &mut G, e: &ReplEntry) -> u32 {
    let r = g.regions();
    let row = r.shields.get(usize::from(e.shield));
    row.filter(|_| e.shield != super::NIL)
        .map_or(e.source, |s| gx_state::event::emit::maker(r.lki, s))
}

/// The text of an effect of `from`, routine `what`, waits behind all the damage of that time for `you` to follow
/// it: once, with the `count` of all of that damage as its amount, or once for each object that it is `about`, 0
/// for none (CR 615.5; [`super::drawn::behind`]). `had` was applied to the event it is a part of (CR 614.5): nothing for a
/// text that follows a prevention.
fn run(
    rows: &mut Rows<'_>,
    ev: &Event,
    (from, about): (u32, u32),
    (what, count, you): (u16, u32, u8),
    had: Bits,
) -> Result<(), ReplError> {
    let row = super::drawn::after_damage(ev.batch, (from, what), count, you).with_c(about);
    rows.result |= super::result::MODIFIED;
    let same = |r: &&mut Event| super::drawn::one_text(r, &row) && r.c() == about;
    let there = (rows.ev.iter_mut().take(rows.n))
        .position(|mut r| same(&mut r))
        .filter(|_| !apart());
    let at = there.unwrap_or(rows.n);
    match rows.ev.get_mut(at).filter(|_| there.is_some()) {
        Some(r) => *r = super::drawn::grown(r, count),
        None => rows.push(row)?,
    }
    let all = rows.applied.get_mut(at).ok_or(ReplError::Staging)?;
    for (a, h) in all.iter_mut().zip(had) {
        *a |= h;
    }
    Ok(())
}

/// The text of body row `k` that follows the use of the shield entry `e` which stands at row `at` or right behind
/// it (CR 615.5): behind all the damage of that time, once for all that the shield prevents of it, or once for
/// each source of it ([`on::DAMAGE_SOURCE`]). Damage that can't be prevented uses none of it (CR 615.12).
#[cold]
#[inline(never)]
pub(super) fn behind_shield<G: EmitStore + ?Sized>(
    g: &mut G,
    prog: &dyn Program,
    rows: &mut Rows<'_>,
    at: usize,
    (e, k): (&ReplEntry, u8),
) -> Result<(), ReplError> {
    let s = prog.repl_body(k).ok_or(ReplError::Staging)?.steps[0];
    let row = g.regions().shields.get(usize::from(e.shield)).copied();
    let sh = row.ok_or(ReplError::Staging)?;
    let mine = |r: &&Event| r.event_kind() == Some(K::ShieldUse) && r.c() == u32::from(e.shield);
    // The uses that "the next time" makes for one source are one row, wherever the first of them was (CR 615.8).
    let once = sh.flags & gx_state::event::emit::shield_flag::ONCE != 0;
    let from = if once { 0 } else { at };
    let Some(used) = rows.rows().iter().skip(from).find(mine).copied() else {
        return Ok(());
    };
    let you = sh.controller();
    if used.b == 0 || dropped() || crate::exec::each::left(g, you) {
        return Ok(());
    }
    let each = s.on == on::DAMAGE_SOURCE;
    let all = (rows.rows().iter().filter(mine))
        .filter(|r| !each || r.a == used.a)
        .map(|r| r.b);
    let before = all.sum::<u32>().saturating_sub(used.b);
    let about = if s.on == on::DAMAGE_SOURCE {
        used.a
    } else {
        sh.recipient
    };
    let of = (maker(g, e), s.what);
    let text = super::drawn::after_damage(used.batch, of, used.b, you).with_c(about);
    rows.result |= super::result::MODIFIED;
    // Where two shields have an equal one, either may be the one that grows.
    let same = |r: &&mut Event| {
        super::drawn::one_text(r, &text)
            && r.c() == about
            && (once || super::drawn::amount(r) == before)
            && !apart()
    };
    match rows.ev.iter_mut().take(rows.n).find(same) {
        // Engine point (CR 615.5, 615.8, wrong): the text counts the first damage of the source alone.
        Some(_) if once && gx_state::mutant::on("next-time-text-counts-the-first") => Ok(()),
        Some(r) if once => {
            *r = text;
            Ok(())
        }
        Some(r) => {
            *r = super::drawn::grown(r, used.b);
            Ok(())
        }
        None => rows.push(text),
    }
}

/// The object the damage `ev` would be dealt to is shuffled into its owner's library, behind all
/// the damage of that time; the library is shuffled wherever the object goes (CR 701.24c).
fn shuffled<G: EmitStore + ?Sized>(
    g: &mut G,
    rows: &mut Rows<'_>,
    ev: &Event,
) -> Result<(), ReplError> {
    let Affected::Obj(obj) = affected(ev) else {
        return Ok(());
    };
    let moves = |r: &Event| r.event_kind() == Some(K::ZoneMove) && r.a == obj;
    if rows.rows().iter().any(moves) {
        return Ok(());
    }
    let owner = super::owner_of(g, obj).ok_or(ReplError::Staging)?;
    let to = pack_dest(zone::library(usize::from(owner)), Pos::Top);
    rows.push(Event::zone_move(ev.batch, obj, to, Cause::Effect))?;
    rows.push(crate::act::shuffle::marker(ev.batch, owner, 0))?;
    Ok(())
}

/// The damage `ev` of row `at` as the first step of `b` changes it (CR 614.1a, 615.1): a number is
/// added to it or prevented of it, or it becomes one. The number is as the damage would be dealt,
/// and one below 0 is 0 (CR 107.1b). Counters a second step removes are one for each 1 damage the
/// number reaches, also of damage that can't be prevented (CR 615.12).
#[cold]
#[inline(never)]
fn change<G: EmitStore + Source + ?Sized>(
    g: &mut G,
    ch: &View<'_>,
    rows: &mut Rows<'_>,
    (at, ev): (usize, &Event),
    (e, b): (&ReplEntry, &Body),
) -> Result<(), ReplError> {
    let [s, then] = &b.steps;
    if s.act == act::SET {
        let n = match s.what {
            0 => s.count(amount(ev)),
            what => number(g, ch, e, what),
        };
        let you = filters::doer_of(g, ch, e).filter(|&s| !crate::exec::each::left(g, s));
        if let Some(you) = you.filter(|_| then.act == act::RUN && !dropped()) {
            // CR 614.1a: the damage stays, and a text about its source is followed beside it.
            let of = (maker(g, e), super::source(ev).unwrap_or(0));
            // Both are the one event as it was changed, so what was already applied to it is not applied to
            // what the text does either (CR 614.5, 616.1f). Engine point (wrong): it is an event of its own.
            let had = if gx_state::mutant::on("text-beside-damage-starts-unapplied") {
                super::EMPTY
            } else {
                rows.applied_of(at)
            };
            run(rows, ev, of, (then.what, then.count(amount(ev)), you), had)?;
        }
        return set(rows, at, if unasked() { amount(ev) } else { n });
    }
    let n = if unasked() {
        0
    } else {
        number(g, ch, e, s.what).saturating_sub(taken(rows, e, then))
    };
    if then.act == act::REMOVE {
        let count = n.min(amount(ev));
        let you = filters::doer_of(g, ch, e).filter(|_| count != 0);
        if let Some(you) = you {
            counters(rows, (at, ev), e, (then, count, you))?;
        }
    }
    let left = if s.act == act::MORE {
        amount(ev).saturating_add(n)
    } else if shield::unpreventable(Some(ev)) {
        // CR 615.12: it can't be prevented.
        return Ok(());
    } else {
        amount(ev).saturating_sub(n)
    };
    set(rows, at, left)
}

/// Row `at` with `n` damage; none is no event.
fn set(rows: &mut Rows<'_>, at: usize, n: u32) -> Result<(), ReplError> {
    if n == 0 {
        rows.remove(at);
    } else {
        let r = rows.ev.get_mut(at).ok_or(ReplError::Staging)?;
        *r = super::with_amount(r, n);
    }
    Ok(())
}

/// The counters step `then` already removes from the source of `e` for other damage of that time.
fn taken(rows: &Rows<'_>, e: &ReplEntry, then: &Step) -> u32 {
    let gone = |r: &&Event| {
        r.event_kind() == Some(K::RemoveCounters)
            && r.a == e.source
            && r.c() & 0xFF == u32::from(then.what & 0xFF)
    };
    if then.act != act::REMOVE {
        return 0;
    }
    rows.rows().iter().filter(gone).map(amount).sum()
}

/// The number `what` ([`body::number`]) names for the effect `e`.
fn number<G: EmitStore + Source + ?Sized>(
    g: &mut G,
    ch: &View<'_>,
    e: &ReplEntry,
    what: u16,
) -> u32 {
    use gx_view::chars;
    if what == body::number::KEPT {
        // Engine point (CR 614.1a): wrong, the number the effect kept is not read.
        let kept = g.regions().shields.get(usize::from(e.shield));
        return kept
            .filter(|_| !gx_state::mutant::on("kept-damage-bonus-unread"))
            .map_or(0, |s| u32::from(s.remaining));
    }
    if what == body::number::CREATURES {
        let you = filters::you_of(g, ch, e);
        let r = g.regions();
        let mine = |si: &usize| {
            let there = (r.slots.get(*si)).is_some_and(|s| {
                s.zone == zone::battlefield(r.n) && s.status & zone::status::PHASED_OUT == 0
            });
            there
                && chars::get(ch, *si).is_some_and(|c| {
                    chars::types(&c) & crate::control::combat::ty::CREATURE != 0
                        && Some(c.controller()) == you
                })
        };
        return (0..r.slots.len()).filter(mine).count() as u32;
    }
    let Some(si) = super::slot_of(g, e.source) else {
        return 0;
    };
    if what == body::number::POWER {
        let c = chars::get(ch, si);
        return c.map_or(0, |c| u32::try_from(chars::size_of(&c, false)).unwrap_or(0));
    }
    crate::exec::counters::counters_on(g, si, (what & 0xFF) as u8)
}

/// The loss of the game, the destruction or the keyword action at row `at` becomes the text of `e`, which `you`
/// follow behind every
/// other row, for all that goes on at that time goes on first (CR 104.3, 614.6, 701.8a, 704.3). It names the
/// object that was to be destroyed or to do the action ([`super::drawn::replaced`]), and of how many cards.
fn in_place(
    rows: &mut Rows<'_>,
    (at, you): (usize, Option<u8>),
    e: &ReplEntry,
    b: &body::Body,
) -> Result<(), ReplError> {
    let Some(you) = you.filter(|_| !dropped()) else {
        rows.remove(at);
        return Ok(());
    };
    let ev = rows.ev.get_mut(at).ok_or(ReplError::Staging)?;
    if b.steps[0].act != act::RUN {
        return Err(ReplError::Staging);
    }
    // The player who would draw draws in its place too, whoever has the effect.
    let draws = super::drawn::is_about_to_draw(ev);
    let you = if draws { ev.seat() } else { you };
    let it = match affected(ev) {
        Affected::Obj(it) => it,
        _ if draws => super::drawn::WHOLE,
        _ => 0,
    };
    // Engine point (CR 614.6): wrong, the text in place of a keyword action is told no number.
    let n = match super::drawn::is_about_to(ev)
        && !gx_state::mutant::on("keyword-action-number-unread")
    {
        true => ev.c() >> 8,
        false => 1,
    };
    *ev = super::drawn::after_damage(ev.batch, (e.source, b.steps[0].what), n, you).with_c(it);
    rows.result |= super::result::MODIFIED;
    Ok(())
}

/// The steps of `b` in place of the draw `ev` of row `at` (CR 121.6, 614.6). They stand where the
/// draw was, as cards are drawn one at a time (CR 121.2), and remember what applied to it (CR
/// 614.5): "that player skips that draw and you draw a card" is one draw changed twice at most.
fn for_draw<G: EmitStore + Source + ?Sized>(
    g: &mut G,
    ch: &View<'_>,
    rows: &mut Rows<'_>,
    (at, ev): (usize, &Event),
    (e, b): (&ReplEntry, &body::Body),
) -> Result<(), ReplError> {
    if b.steps[0].act == act::RUN {
        // The row waits for its routine, with what was applied to it (CR 614.5, 614.11).
        let run = Event::new(K::Act, ev.batch)
            .with_cause(gx_state::event::emit::act_kind::DRAW_ROUTINE)
            .with_a(e.source)
            .with_b(u32::from(b.steps[0].what))
            .with_seat(ev.seat());
        *rows.ev.get_mut(at).ok_or(ReplError::Staging)? = run;
        return Ok(());
    }
    let you = filters::doer_of(g, ch, e).filter(|&s| !crate::exec::each::left(g, s));
    // Engine point (CR 614.6, wrong): nothing is done in place of the draw.
    let you = you.filter(|_| !gx_state::mutant::on("replaced-draw-body-dropped"));
    for s in b.steps.iter().rev() {
        let (Some(you), count) = (you, s.count(1)) else {
            break;
        };
        match s.act {
            act::TOKENS => create(g, rows, (at, ev), (s.what, count, you))?,
            act::GAIN => rows.insert_child(at, Event::gain_life(ev.batch, you, count, 0))?,
            act::PUT if s.on == on::SOURCE => {
                let put = Event::new(K::AddCounters, ev.batch)
                    .with_a(e.source)
                    .with_c(u32::from(s.what & 0xFF) | count.min(0xFFFF) << 8)
                    .with_seat(you);
                rows.insert_child(at, put)?;
            }
            act::DRAW => {
                for _ in 0..count {
                    rows.insert_child(at, Event::draw(ev.batch, you, 0))?;
                }
            }
            _ => {}
        }
    }
    rows.remove(at);
    Ok(())
}

/// The steps of `b` with the move `ev` of row `at`, which goes to exile now (CR 614.6). Counters for the card
/// that moves are put on what it is in exile (CR 400.7). What is put on the source stands behind the last
/// move; a source that leaves at that time gets none, and what it says of the others holds (the published
/// rulings of such cards).
#[cold]
#[inline(never)]
fn behind_move<G: EmitStore + Source + ?Sized>(
    g: &mut G,
    ch: &View<'_>,
    rows: &mut Rows<'_>,
    (at, ev): (usize, &Event),
    (e, b): (&ReplEntry, &Body),
) -> Result<(), ReplError> {
    let to_exile = zone::unpack_dest(ev.c()).0 == zone::exile(g.regions().n);
    if ev.event_kind() != Some(K::ZoneMove)
        || !to_exile
        // Engine point (CR 614.6, wrong): the object is exiled and nothing else happens.
        || gx_state::mutant::on("replaced-move-body-dropped")
    {
        return Ok(());
    }
    let you = filters::doer_of(g, ch, e).filter(|&s| !crate::exec::each::left(g, s));
    let power = super::slot_of(g, ev.a)
        .and_then(|si| gx_view::chars::get(ch, si))
        .map_or(0, |c| gx_view::chars::size_of(&c, false));
    let mut power = u32::try_from(power).unwrap_or(0);
    // Engine point (CR 608.2h, wrong): "that much" is one, whatever the power was.
    if gx_state::mutant::on("replaced-move-power-is-one") {
        power = 1;
    }
    let leaves = |r: &Event| r.event_kind() == Some(K::ZoneMove) && r.a == e.source;
    for s in b.steps.iter().rev() {
        let (Some(you), count) = (you, s.count(power)) else {
            break;
        };
        let there = {
            let o = ObjRef::from_u32(ev.a);
            let incarnation = zone::next_incarnation(o.incarnation);
            ObjRef { incarnation, ..o }.to_u32()
        };
        let put = |on: u32| {
            Event::new(K::AddCounters, ev.batch)
                .with_a(on)
                .with_c(u32::from(s.what & 0xFF) | count.min(0xFFFF) << 8)
                .with_seat(you)
        };
        match (s.act, s.on) {
            _ if count == 0 => {}
            (act::GAIN, _) => rows.insert_child(at, Event::gain_life(ev.batch, you, count, 0))?,
            (act::PUT, on::AFFECTED) => {
                // The effects on counters are about permanents and players, not a card in exile (CR 110.1).
                rows.insert_final(at, put(there))?;
            }
            (act::LINK, _) => linked(g, rows, (at, ev), (e.source, s.what, there))?,
            // Each object that moves has a text of its own, which waits behind all that goes on at that time.
            (act::RUN, _) => {
                let text = super::drawn::after_damage(ev.batch, (maker(g, e), s.what), 1, you);
                // Engine points (CR 614.6, wrong): one text for all that moves; or it is about the
                // object that was to move, which is no more.
                let same = |r: &Event| super::drawn::one_text(r, &text);
                if gx_state::mutant::on("replaced-move-one-text") && rows.rows().iter().any(same) {
                    continue;
                }
                let gone = gx_state::mutant::on("replaced-move-text-of-what-left");
                rows.result |= super::result::MODIFIED;
                rows.push(text.with_c(if gone { ev.a } else { there }))?;
            }
            (act::PUT, on::SOURCE) if !rows.rows().iter().any(leaves) => {
                // Engine point (CR 614.6, 700.1, wrong): each object that moves is an event of its own.
                let one = s.times != 0 && !gx_state::mutant::on("replaced-move-body-per-object");
                grow(rows, at, put(e.source), K::ZoneMove, one)?;
            }
            _ => {}
        }
    }
    Ok(())
}

/// What moves with row `at` is exiled with the source of the effect, there or gone (CR 607.2a): `there` is the card in
/// exile and `link` the ability of the source that reads it.
fn linked<G: EmitStore + Source + ?Sized>(
    g: &mut G,
    rows: &mut Rows<'_>,
    (at, ev): (usize, &Event),
    (source, link, there): (u32, u16, u32),
) -> Result<(), ReplError> {
    // Engine point (CR 607.2a, wrong): no ability of the source knows the card.
    if gx_state::mutant::on("replaced-move-unlinked") {
        return Ok(());
    }
    let origin = crate::exec::origin(crate::chosen::choices(&g.regions()), (0, source));
    let from = (crate::marks::link::LINK_ORIGIN, origin);
    if let Some(mut o) = crate::exec::origin_mark(there, from) {
        o.batch = ev.batch;
        rows.insert_final(at, o)?;
    }
    let by = u32::from(crate::trigger::link::tag(source));
    let row = Event::new(K::LinkSet, ev.batch).with_a(there);
    rows.insert_final(at, row.with_b(u32::from(link) | by << 16))
}

/// Whether what routine `id` names is done to the permanent it belongs to, so that two of them are
/// not one effect twice (CR 616.1).
pub(super) fn on_source(prog: &dyn Program, id: u16) -> bool {
    let b = body::row(id).and_then(|k| prog.repl_body(k));
    b.is_some_and(|b| {
        b.steps
            .iter()
            .any(|s| s.act != act::NONE && s.on == on::SOURCE)
    })
}

/// The candidates `sub` for damage `ev` without those that are one with an effect which already took
/// other damage of the same time to the same player: damage of several sources at one time is one
/// event, so one of them applies to all of it (CR 616.1, 120.4).
#[cold]
#[inline(never)]
pub(super) fn one_for_all<G: EmitStore + ?Sized>(
    g: &mut G,
    prog: &dyn Program,
    (idx, ch): (&ReplIndex<'_>, &View<'_>),
    rows: &[Event],
    (ev, sub): (&Event, Bits),
) -> Bits {
    // Engine point (CR 616.1, wrong): each source's damage is chosen for apart.
    let apart = gx_state::mutant::on("replaced-damage-body-chosen-per-source");
    if apart || !matches!(affected(ev), Affected::Seat(_)) {
        return sub;
    }
    let each = |set: Bits| {
        let mut m = set;
        core::iter::from_fn(move || {
            let i = repl_index::first(&m)?;
            repl_index::remove(&mut m, i);
            Some((i, idx.entry(i)))
        })
    };
    let took = |e: &ReplEntry| {
        let puts = |r: &Event| {
            matches!(r.event_kind(), Some(K::AddCounters | K::RemoveCounters))
                && (r.a, r.batch) == (e.source, ev.batch)
        };
        on_source(prog, e.routine) && rows.iter().any(puts)
    };
    let Some((_, by)) = each(sub).find(|(_, e)| took(e)) else {
        return sub;
    };
    let whose = alike::origin(g, ch, by.source);
    let mut out = sub;
    for (i, e) in each(sub).filter(|(_, e)| e.source != by.source && e.routine == by.routine) {
        if whose.is_some() && alike::origin(g, ch, e.source) == whose {
            repl_index::remove(&mut out, i);
        }
    }
    out
}

/// The change of `count` counters step `s` makes, for the damage `ev` of row `at`.
fn counters(
    rows: &mut Rows<'_>,
    (at, ev): (usize, &Event),
    e: &ReplEntry,
    (s, count, you): (&Step, u32, u8),
) -> Result<(), ReplError> {
    let obj = match (s.on, affected(ev)) {
        (on::SOURCE, _) => e.source,
        (on::AFFECTED, Affected::Obj(o)) => o,
        _ => return Ok(()),
    };
    let put = s.act == act::PUT;
    let kind = if put {
        K::AddCounters
    } else {
        K::RemoveCounters
    };
    let change = Event::new(kind, ev.batch)
        .with_a(obj)
        .with_c(u32::from(s.what & 0xFF) | count.min(0xFFFF) << 8);
    let change = if put { change.with_seat(you) } else { change };
    // A fixed number is for the event, whatever it holds; one that counts the damage is of all
    // the damage at one time.
    let one = s.on == on::SOURCE && s.times != 0;
    grow(rows, at, change, K::DamageDealt, one)
}

/// Stages `change` behind the last event of kind `behind`, the damage or the moves, or in the change of the same counters of the same
/// object that stands there (`one`): one effect counts all the damage of one time (CR 615.5).
fn grow(
    rows: &mut Rows<'_>,
    at: usize,
    change: Event,
    behind: K,
    one: bool,
) -> Result<(), ReplError> {
    let damage = |r: &Event| r.event_kind() == Some(behind);
    let from = rows
        .rows()
        .iter()
        .rposition(damage)
        .map_or(at + 1, |i| i + 1);
    let from = from.max(at + 1);
    let same = |r: &Event| amount(r) != 0 && super::with_amount(r, amount(&change)) == change;
    let one = one && !apart();
    let staged = rows.rows().iter().skip(from).position(same);
    if let Some(r) = staged
        .filter(|_| one)
        .and_then(|j| rows.ev.get_mut(from + j))
    {
        *r = super::with_amount(r, amount(r).saturating_add(amount(&change)));
        return Ok(());
    }
    crate::act::entering::insert(rows, from, change)
}

/// The creation of `count` tokens of card id `token` for `seat`.
fn create<G: EmitStore + Source + ?Sized>(
    g: &mut G,
    rows: &mut Rows<'_>,
    (at, ev): (usize, &Event),
    (token, count, seat): (u16, u32, u8),
) -> Result<(), ReplError> {
    let dest = pack_dest(zone::battlefield(g.regions().n), Pos::Top);
    for _ in 0..count {
        let slot = tokens::fresh_slot(g, rows, *ev)?.a & 0xFFFF;
        let make = Event::zone_move(ev.batch, slot | u32::from(token) << 16, dest, Cause::Create)
            .with_b(u32::from(token) | u32::from(seat) << 24)
            .with_flags(CREATE_TOKEN);
        // A player who leaves is dealt no damage, so nothing is made for it (CR 614.6, 800.4a).
        let make = match affected(ev) {
            Affected::Seat(to) => super::rider::for_damage(make, to),
            _ => make,
        };
        super::rider::join(g, rows, at + 1, make)?;
    }
    Ok(())
}

/// The top `count` cards of a library move in place of the damage, from row `at + k` on: the
/// next `k`.
fn top<G: EmitStore + ?Sized>(
    g: &mut G,
    rows: &mut Rows<'_>,
    (at, ev): (usize, &Event),
    (s, count, you): (&Step, u32, u8),
    k: usize,
) -> Result<usize, ReplError> {
    let seat = match (s.on, affected(ev)) {
        (on::YOU, _) => you,
        (on::AFFECTED, Affected::Seat(s)) => s,
        _ => return Ok(k),
    };
    if crate::exec::each::left(g, seat) {
        return Ok(k);
    }
    let exile = s.act == act::EXILE_TOP;
    let count = crate::exec::mill_asked(count as usize);
    let to = then::top_rows(g, rows, (at, ev.batch), (seat, count, exile), k)?;
    if let (false, Affected::Seat(hit)) = (exile, affected(ev)) {
        let lib = (hit, zone::library(usize::from(seat)), count - (to - k));
        super::milled::note(g, rows, (at + k, at + to), lib);
    }
    Ok(to)
}
