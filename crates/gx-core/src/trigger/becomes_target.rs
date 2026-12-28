//! `gx-core::trigger::becomes_target`: "whenever a permanent becomes the
//! target of a spell or ability" (CR 603.2, 115.1, 601.2c, 602.2b, 603.3d).
//!
//! No event of the catalogue says that an object was targeted, so the frame
//! that chose the last target, before it asks for a cost ([`chosen`]), stages
//! one `Act` row per distinct object target, with the controller of the spell or ability in `seat`, and observes
//! it as one closing batch ([`super::observe_batch`], as ward's own pends
//! are). The rows are never emitted: each trigger that matches carries the
//! seat as its event player (D-M5), so "that player" survives the spell or
//! ability leaving the stack (CR 603.10, 608.2h). Design:
//! [08-triggers.md](../../../../docs/hld/08-triggers.md) ("Observe").

use gx_state::event::emit::{act_kind, stack_word};
use gx_state::event::{Event, EventKind as K};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::{self, ObjRef};
use gx_view::derive::Buffer;

use crate::control::{Ctx, GameStore, StepError};

/// The `Act` row of object `target` becoming the target of stack object
/// `stack_obj` controlled by `caster`.
fn row(target: u32, stack_obj: u32, caster: u8) -> Event {
    Event::new(K::Act, 0)
        .with_a(target)
        .with_b(stack_obj)
        .with_seat(caster)
        .with_cause(act_kind::BECOMES_TARGET)
}

/// The `Act` row of player `target` becoming the target of stack object `stack_obj` controlled by `caster`.
#[cold]
fn player_row(target: u32, stack_obj: u32, caster: u8) -> Event {
    // Engine point (CR 603.2): wrong, whoever is targeted, the first player is named.
    let target = if gx_state::mutant::on("player-target-is-the-first-player") {
        0
    } else {
        target
    };
    Event::new(K::Act, 0)
        .with_b(stack_obj)
        .with_c(target)
        .with_seat(caster)
        .with_cause(act_kind::PLAYER_TARGETED)
}

/// The row of `target`, a player or an object; none for a player while nothing listed hears an `Act`.
/// `heard` keeps the answer for the targets after the first player.
#[inline(always)]
fn row_of<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    target: u32,
    (stack_obj, caster): (ObjRef, u8),
    heard: &mut Option<bool>,
) -> Option<Event> {
    if target >= crate::exec::SEAT_LIMIT {
        return Some(row(target, stack_obj.to_u32(), caster));
    }
    let heard = match *heard {
        Some(h) => h,
        None => *heard.insert(acts_heard(cx)),
    };
    heard.then(|| player_row(target, stack_obj.to_u32(), caster))
}

/// Whether some listed trigger may hear an `Act` row: read from the trigger index's kind mask, which is not
/// built anew for it.
#[inline(never)]
fn acts_heard<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> bool {
    gx_view::trig_index::may_hear(&*cx.g, &mut *cx.d, cx.env.derive.prog)
        .is_none_or(|kinds| kinds & K::Act.mask() != 0)
}

/// Observes every distinct object and player that stack object `stack_obj`, controlled by
/// `caster`, targets (CR 603.2c: one trigger per object), once it is put on the
/// stack with its targets chosen. Costs nothing for a stack object with no
/// target, or with only players while nothing hears an `Act` row.
#[inline(never)]
pub fn on_targets<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    stack_obj: ObjRef,
    caster: u8,
) -> Result<(), StepError> {
    let run = {
        let r = cx.g.regions();
        let Some(si) = store::resolve(r.slots, stack_obj) else {
            return Ok(());
        };
        let Some(run) = r
            .slots
            .get(usize::from(si))
            .and_then(|s| stack_word::run(s.targets_at))
        else {
            return Ok(());
        };
        run
    };
    // Filled only past the early returns: a stack object with no targets run
    // clears no rows, and one with a short run clears few.
    if run.1 > stack_word::MAX_RUN {
        return on_many(cx, stack_obj, caster, run);
    }
    aimed_at::<{ stack_word::MAX_RUN }, J, L, G, C>(cx, stack_obj, caster, run)
}

/// [`on_targets`] for a run past [`stack_word::MAX_RUN`] entries (CR 601.2c).
#[cold]
#[inline(never)]
fn on_many<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    stack_obj: ObjRef,
    caster: u8,
    (first, count): (usize, usize),
) -> Result<(), StepError> {
    // Engine point (CR 601.2c, 603.2c): wrong, the targets past the 32nd are not heard.
    let count = if gx_state::mutant::on("becomes-target-hears-thirty-two") {
        stack_word::MAX_RUN
    } else {
        count
    };
    let run = (first, count);
    aimed_at::<{ stack_word::MAX_TARGETS }, J, L, G, C>(cx, stack_obj, caster, run)
}

/// [`on_targets`] for the targets run `(first, count)`, of at most `N` entries.
#[inline]
fn aimed_at<const N: usize, J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    stack_obj: ObjRef,
    caster: u8,
    (first, count): (usize, usize),
) -> Result<(), StepError> {
    let mut rows = [Event::ZERO; N];
    let mut n = 0usize;
    let mut heard = None;
    for i in 0..count {
        let v = cx.g.regions().targets.get(first + i).map(|o| o.to_u32());
        let Some(to) = v.and_then(|v| row_of(cx, v, (stack_obj, caster), &mut heard)) else {
            continue;
        };
        let seen = rows
            .get(..n)
            .is_some_and(|rs| rs.iter().any(|e| (e.a, e.c()) == (to.a, to.c())));
        if !seen && let Some(dst) = rows.get_mut(n) {
            *dst = to;
            n += 1;
            // Engine point (CR 603.2c): only the first object is heard.
            if gx_state::mutant::on("becomes-target-first-only") {
                break;
            }
        }
    }

    if n == 0 {
        return Ok(());
    }
    hear(cx, rows.get(..n).unwrap_or(&[]))
}

/// Observes `rows`, one for each object that became a target.
#[inline]
fn hear<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    rows: &[Event],
) -> Result<(), StepError> {
    cx.pull(gx_view::derive::ViewId::Chars)?;
    let env = &mut *cx.env;
    super::observe_batch::<J, L, G>(cx.g, cx.d, cx.log, &mut env.derive, rows)
        .map_err(super::step_error)?;
    use gx_prog::side;
    if cx.env.derive.prog.side_flags() & side::flag(side::TARGET_WATCH) == 0 {
        return Ok(());
    }
    mark(cx, rows)
}

/// Notes on each permanent of `rows` which seat it became a target for (CR 603.2, "for the first time each
/// turn"), whether or not it has an ability that asks yet. A mark ends with the turn or its object.
#[cold]
#[inline(never)]
fn mark<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    rows: &[Event],
) -> Result<(), StepError> {
    use crate::marks::{link, link_value};
    // Engine point (CR 603.2): wrong, no target is remembered.
    if gx_state::mutant::on("targeted-turn-not-written") {
        return Ok(());
    }
    let mut batch = None;
    for r in rows {
        let there = {
            let s = cx.g.regions();
            store::resolve(s.slots, ObjRef::from_u32(r.a))
                .and_then(|i| s.slots.get(usize::from(i)))
                .is_some_and(|o| o.zone == gx_state::zone::battlefield(s.n))
        };
        let was = link_value(cx.g, r.a, link::TARGETED_TURN);
        let now = was | 1 << (r.seat() & 7);
        if !there || now == was {
            continue;
        }
        let b = match batch {
            Some(b) => b,
            None => *batch.insert(cx.batch()?),
        };
        let ev = Event::new(K::LinkSet, b)
            .with_a(r.a)
            .with_b(u32::from(link::TARGETED_TURN) | u32::from(now) << 16);
        cx.emit_with(&ev, &[])?;
    }
    Ok(())
}

/// The distinct objects and players `targets`, at most a run of them, became targets of spell
/// `stack_obj`, which `controller` controls, by a change of its targets (CR 115.7,
/// 702.21a): the ward triggers, then [`on_targets`]' own for these alone. The
/// spell's controller is asked about, whoever chose the targets.
#[cold]
#[inline(never)]
pub(crate) fn changed<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    stack_obj: ObjRef,
    controller: u8,
    targets: &[u32],
) -> Result<(), StepError> {
    super::keyword::ward_on::<{ stack_word::MAX_TARGETS }, J, L, G, C>(
        cx, stack_obj, controller, targets,
    )?;
    let mut rows = [Event::ZERO; stack_word::MAX_TARGETS];
    let (mut n, mut heard) = (0usize, None);
    for &v in targets {
        if let Some(to) = row_of(cx, v, (stack_obj, controller), &mut heard)
            && let Some(dst) = rows.get_mut(n)
        {
            *dst = to;
            n += 1;
        }
    }
    if n == 0 {
        return Ok(());
    }
    hear(cx, rows.get(..n).unwrap_or(&[]))
}

/// Whether stack object `stack_obj`'s targets include one that makes its
/// controller `caster` commit a crime (CR 700.13): an opponent, a permanent,
/// spell or ability an opponent controls, or a card in an opponent's graveyard
/// (by owner), and how many of its targets do: the caller takes one crime of
/// it however many (an engine point counts each). An unchosen entry and a
/// target that no longer exists count for nothing.
fn criminal<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    stack_obj: ObjRef,
    caster: u8,
) -> Result<usize, StepError> {
    let (first, count) = {
        let r = cx.g.regions();
        let Some(si) = store::resolve(r.slots, stack_obj) else {
            return Ok(0);
        };
        let Some((first, count)) = r
            .slots
            .get(usize::from(si))
            .and_then(|s| stack_word::run(s.targets_at))
        else {
            return Ok(0);
        };
        (first, count)
    };
    let mut pulled = false;
    let mut found = 0usize;
    // Engine point (CR 700.13): every qualifying target is a crime of its own.
    let each = gx_state::mutant::on("crime-per-target");
    for i in 0..count {
        let v = cx.g.regions().targets.get(first + i).map(|o| o.to_u32());
        if let Some(v) = v
            && qualifies(cx, v, caster, &mut pulled)?
        {
            found += 1;
            if !each {
                break;
            }
        }
    }
    Ok(found)
}

/// Whether target value `v` (a seat, or an object) is an opponent's for
/// `caster` (CR 700.13); `pulled` notes that `chars` is current.
fn qualifies<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    v: u32,
    caster: u8,
    pulled: &mut bool,
) -> Result<bool, StepError> {
    let n = cx.g.regions().n;
    if v < crate::exec::SEAT_LIMIT {
        let live = v < n as u32 && !crate::exec::each::left(cx.g, v as u8);
        return Ok(live && v as u8 != caster);
    }
    let (zone, owner, si) = {
        let r = cx.g.regions();
        let Some(si) = store::resolve(r.slots, ObjRef::from_u32(v)).map(usize::from) else {
            return Ok(false);
        };
        let Some(s) = r.slots.get(si) else {
            return Ok(false);
        };
        (s.zone, s.owner(), si)
    };
    let z = usize::from(zone);
    if z < 3 * n && z % 3 == 2 {
        // A card in a graveyard counts by its owner (CR 108.3, 404.1).
        // Engine point: a card in a graveyard is not weighed.
        return Ok(owner != caster && !gx_state::mutant::on("crime-ignores-graveyard"));
    }
    if zone != gx_state::zone::battlefield(n) && zone != gx_state::zone::stack(n) {
        return Ok(false);
    }
    if !*pulled {
        cx.pull(gx_view::derive::ViewId::Chars)?;
        *pulled = true;
    }
    let ctl = gx_view::chars::get(&cx.d.view(), si).map(|e| e.controller());
    Ok(ctl.is_some_and(|c| c != caster))
}

/// CR 700.13: the controller of a spell or ability that targets an opponent,
/// an opponent's permanent, spell or ability, or a card in an opponent's
/// graveyard commits a crime, once however many targets qualify. Counts it in
/// the seat's `CRIMES` tally and observes the one `Act` row of action
/// `CRIME`. Only a program with a crime trigger asks.
fn crime<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    stack_obj: ObjRef,
    caster: u8,
) -> Result<(), StepError> {
    // Engine point (CR 700.13): a crime is never committed.
    if gx_state::mutant::on("crime-never-emitted") {
        return Ok(());
    }
    let n = criminal(cx, stack_obj, caster)?.min(8);
    if n == 0 {
        return Ok(());
    }
    tally::<J, L, G>(
        cx.g,
        cx.d,
        cx.log,
        (caster, gx_prog::spell::tally::CRIMES),
        n as u32,
    )
    .map_err(super::step_error)?;
    let row = Event::new(K::Act, 0)
        .with_b(stack_obj.to_u32())
        .with_seat(caster)
        .with_cause(act_kind::CRIME);
    cx.pull(gx_view::derive::ViewId::Chars)?;
    let env = &mut *cx.env;
    super::observe_batch::<J, L, G>(
        cx.g,
        cx.d,
        cx.log,
        &mut env.derive,
        [row; 8].get(..n).unwrap_or(&[]),
    )
    .map_err(super::step_error)
}

/// Adds `n` to tally `id` of seat `caster` (`(seat, id)`), in its own batch.
pub(super) fn tally<J: Journal, L: FullLog + ?Sized, G: GameStore>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    (caster, id): (u8, u16),
    n: u32,
) -> Result<(), super::TrigError> {
    let m =
        gx_state::event::guard::<J, L, G>(g, log).map_err(|e| super::TrigError::Emit(e.into()))?;
    let res = (|| -> Result<(), super::TrigError> {
        let batch = g.regions().header.batch_next;
        gx_state::event::next_batch(g)?;
        let ev = Event::new(K::Tally, batch)
            .with_seat(caster)
            .with_c(u32::from(id) | n << 8);
        gx_state::event::emit::<J, L, G>(g, d, log, &ev, &[])?;
        Ok(())
    })();
    if let Err(err) = res {
        gx_state::event::undo_guard::<J, L, G>(g, d, log, m)?;
        return Err(err);
    }
    gx_state::event::commit_guard::<J, L, G>(g, log, m)
        .map_err(|e| super::TrigError::Emit(gx_state::event::EmitError::Mark(e)))
}

/// The last target of a spell being cast or an ability being activated is chosen (CR 601.2c, 602.2b), and
/// no cost is paid yet: what [`new_targets`] hears. The triggers wait for the next priority (CR 603.3), and
/// the mark of the cast or activation undoes them if it is taken back (CR 734.1).
pub(crate) fn chosen<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    stack_obj: ObjRef,
    caster: u8,
) -> Result<(), StepError> {
    if asked_late() {
        return Ok(());
    }
    new_targets(cx, stack_obj, caster)
}

/// Engine point (CR 601.2c, 603.2, wrong): the targets are heard once every cost is paid.
fn asked_late() -> bool {
    gx_state::mutant::on("becomes-target-after-the-costs")
}

/// The spell is cast or the ability activated (CR 601.2i, 602.2b): the crime its targets may make (CR
/// 700.13), which a targeted player makes too, so it does not wait on an object target.
pub(crate) fn committed<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    stack_obj: ObjRef,
    caster: u8,
) -> Result<(), StepError> {
    if asked_late() {
        new_targets(cx, stack_obj, caster)?;
    }
    if cx.env.derive.prog.has_crimes() {
        crime(cx, stack_obj, caster)?;
    }
    Ok(())
}

/// A triggered ability is put on the stack with its targets chosen (CR 603.3d), which costs nothing: what
/// [`new_targets`] hears, then the crime they may make (CR 700.13).
pub fn targeted<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    stack_obj: ObjRef,
    caster: u8,
) -> Result<(), StepError> {
    new_targets(cx, stack_obj, caster)?;
    if cx.env.derive.prog.has_crimes() {
        crime(cx, stack_obj, caster)?;
    }
    Ok(())
}

/// The targets of `stack_obj` are chosen, or chosen anew for a copy of it or by
/// an effect that changes them (CR 115.7, 707.10c): ward triggers (CR 702.21a),
/// then the objects that became a target ([`on_targets`]). No crime: nothing was
/// cast, activated or put on the stack as a triggered ability (CR 700.13, 707.10).
pub fn new_targets<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    stack_obj: ObjRef,
    caster: u8,
) -> Result<(), StepError> {
    super::keyword::ward_on_targets(cx, stack_obj, caster)?;
    on_targets(cx, stack_obj, caster)
}
