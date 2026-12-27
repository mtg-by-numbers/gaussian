//! `gx-core::control::follow`: the store controller follows layer 2 (CR
//! 613.1b, 108.4, 110.2).
//!
//! Design: [06-layers.md](../../../../docs/hld/06-layers.md) "Control
//! follow"; rules: [613](../../../../docs/rules/613-layers.md).
//!
//! Layer 2 decides who controls a permanent (`chars`, D12); the store's
//! controller is what the folds that depend on control read: summoning
//! sickness and its clear at turn begin (302.6), removal from combat (506.4),
//! the untap and the leaving seat. [`sync`] runs where the state-based
//! actions are checked (the 117.5 hook and the cleanup's 514.3a check, both
//! through `sba::check`), so it runs after every batch that can change a
//! layer-2 result and before any player receives priority or the turn moves
//! on: each permanent whose `chars` controller differs from the store's gets
//! one `ControlChange` row, all in one batch. An effect that ends returns
//! control the same way (the fold keeps the base in `ctl_base`); when the base
//! controller has left the game the permanent is exiled instead (CR 800.4c).
//!
//! A phased-out permanent keeps its store controller, the one it phased out under
//! (CR 702.26a, 702.26d): `phasing::untap` reads it. Two follow layer 2 while they are
//! out: one whose wait for a departed player is over (CR 702.26n), so that its controller has
//! had it since the turn began (CR 302.6), and one that must be exiled (CR 800.4c).
//! A turn that begins while such a permanent is back with its base controller is
//! remembered in its facts word ([`while_out`]).
//!
//! The turn start calls [`sync_as_turn_begins`] once the seat's "until your next
//! turn" durations have ended (CR 611.2b): the returns it makes happen as the
//! turn begins, before the turn's first step, so the returned permanent has been
//! its controller's since the turn began and is not summoning sick (CR 302.6).
//! Its rows carry [`gx_state::event::emit::control_flag::AS_TURN_BEGINS`].
//!
//! Cost: one `ce` pull (the `sba_cand` pull right after needs it anyway) and
//! one header bit ([`gx_view::ce::controls`]) per check; with no control
//! effect in the entry list that is all, no walk. With one, a walk of the
//! battlefield segment: one `chars` controller byte read per permanent, plus
//! one `ControlChange` per permanent that changes hands. The walk is gated on
//! the stamp [`gx_view::sba_cand::follow_seen`] holds: a pass that found
//! nothing stamps `CHARS_OUT + gen(CONTROLLER)`, and while that stamp still
//! matches after the `chars` pull nothing can have moved, so the check costs
//! two compares and no walk. A pass that emitted rows leaves the stamp alone
//! (its rows move `CONTROLLER`, so the next pass walks once and stamps).

use gx_state::event::{Event, EventKind as K};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::{self, ObjRef};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::derive::{Buffer, ViewId};
use gx_view::sba_cand::follow_seen;

use super::{Ctx, GameStore, StepError};
use crate::act::{echo, while_over};

mod hideaway;
pub(crate) mod while_out;
pub(crate) use hideaway::hides;

/// Rows gathered per walk; a longer list is finished by the next walk.
const ROWS: usize = 32;

/// CR 613.1b: emits `ControlChange` batches until every permanent's store
/// controller matches its layer-2 controller (fixed point); nothing when no
/// entry changes control. Returns whether a batch waits in a `Replace` frame
/// now on top (an 800.4c exile whose replacements need a choice): the caller
/// lets that frame run first and comes back.
pub fn sync<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> Result<bool, StepError> {
    sync_at(cx, 0)
}

/// [`sync`] for the turn start: the controls it returns come back as the turn
/// begins (CR 611.2b, the seat's "until your next turn" durations just ended),
/// so each `ControlChange` row carries
/// [`control_flag::AS_TURN_BEGINS`](gx_state::event::emit::control_flag::AS_TURN_BEGINS)
/// and the fold clears the returned permanent's summoning sickness rather than
/// setting it (CR 302.6: it has been that seat's since the turn began). The
/// caller is the turn start, before the turn's first step.
pub fn sync_as_turn_begins<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> Result<bool, StepError> {
    sync_at(cx, gx_state::event::emit::control_flag::AS_TURN_BEGINS)
}

/// [`sync`] with `flags` on every row it emits.
fn sync_at<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    flags: u8,
) -> Result<bool, StepError> {
    cx.pull(ViewId::Ce)?;
    if !gx_view::ce::controls(&cx.d.view()) {
        return Ok(false);
    }
    let mut first = true;
    loop {
        cx.pull(ViewId::Chars)?;
        // The gate (#483): `get` is what the last pass that found nothing
        // stamped, `now` the two generations it summed. Equal after the pull
        // means nothing moved that a walk could find, so the walk is skipped.
        if first && follow_seen::get(&*cx.d) == follow_seen::now(&*cx.d) {
            return Ok(false);
        }
        first = false;
        let mut rows = [(0u32, 0u8); ROWS];
        let (n, waits) = gather(cx, &mut rows);
        let Some(found) = rows.get(..n).filter(|r| !r.is_empty()) else {
            settled(cx.d, waits);
            return Ok(false);
        };
        let mut changes = [Event::ZERO; ROWS];
        let (m, exiles) = sort_out(cx, found, flags, &mut changes)?;
        if let Some(rows) = changes.get_mut(..m).filter(|r| !r.is_empty()) {
            let b = cx.batch()?;
            for ev in rows.iter_mut() {
                ev.batch = b;
            }
            emit_changes(cx, rows, b)?;
        }
        if exiles > 0 && exile(cx, exiles)? {
            return Ok(true);
        }
    }
}

/// Sorts what [`gather`] found: the `ControlChange` rows into `changes`, the exiles into the
/// staged events ([`super::step::stage`]); a [`while_out`] mark that is done with is cleared at
/// once. Returns how many rows and exiles.
fn sort_out<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    found: &[(u32, u8)],
    flags: u8,
    changes: &mut [Event; ROWS],
) -> Result<(usize, usize), StepError> {
    let (mut m, mut exiles) = (0, 0);
    for &(obj, seat) in found {
        if seat == while_out::SETTLED {
            while_out::clear(cx, obj)?;
            continue;
        }
        let departed =
            crate::exec::each::left(cx.g, seat) && !gx_view::chars::departed_control_applied();
        let wrong = gx_state::mutant::on("control-reverts-to-departed-seat");
        // CR 800.4c: control would revert to a seat that has left and no
        // other effect gives the object a controller: it is exiled, never
        // handed to the departed seat (800.4b). The wrong engine keeps the
        // revert.
        if departed && !wrong {
            let to = pack_dest(zone::exile(cx.layout_seats()), Pos::Top);
            super::step::stage(cx, exiles, Event::zone_move(0, obj, to, Cause::Leave))?;
            exiles += 1;
            continue;
        }
        debug_assert!(
            !departed || wrong,
            "CR 800.4b: ControlChange for departed seat {seat}"
        );
        if let Some(dst) = changes.get_mut(m) {
            *dst = Event::new(K::ControlChange, 0)
                .with_a(obj)
                .with_seat(seat)
                .with_flags(row_flags(flags));
            m += 1;
        }
    }
    Ok((m, exiles))
}

/// The flags of a `ControlChange` row the sync writes. Engine point (CR 302.6): wrong, a control
/// that ends during a turn leaves the permanent its controller's since the turn began.
fn row_flags(flags: u8) -> u8 {
    if gx_state::mutant::on("returned-control-is-never-new") {
        gx_state::event::emit::control_flag::AS_TURN_BEGINS
    } else {
        flags
    }
}

/// Nothing to move: the next pass can trust these generations. Not while a phased-out
/// permanent waits, for phasing in moves neither of them.
fn settled<D: Buffer + ?Sized>(d: &mut D, waits: bool) {
    if !waits {
        let stamp = follow_seen::now(&*d);
        follow_seen::set(d, stamp);
    }
}

/// Emits one batch of `ControlChange` rows (plus echo/suspend updates),
/// observing triggers when `trig_index` can hear `ControlChange` (CR 603.10d).
fn emit_changes<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    changes: &[Event],
    b: u16,
) -> Result<(), StepError> {
    let prog = cx.env.derive.prog;
    let may = prog.features().triggers || {
        let r = cx.g.regions();
        !super::step::none_used(r.delayed_free, r.delayed.len())
    };
    let listen = may
        && gx_view::trig_index::may_hear(&*cx.g, &mut *cx.d, prog)
            .is_none_or(|k| k & K::ControlChange.mask() != 0);
    if listen {
        cx.pull(ViewId::TrigIndex)?;
        let kinds = gx_view::trig_index::read(&*cx.d)
            .map_err(super::derive_error)?
            .kinds();
        if kinds & K::ControlChange.mask() != 0 {
            return crate::trigger::with_matches(
                changes.len(),
                |matches| -> Result<(), StepError> {
                    crate::trigger::look_back(cx.g, cx.d, &mut cx.env.derive, changes, b, matches)
                        .map_err(crate::trigger::step_error)?;
                    emit_change_rows(cx, changes, b)?;
                    crate::trigger::pend::<J, L, G>(
                        cx.g,
                        cx.d,
                        cx.log,
                        (changes, crate::act::lki::LeftRows::default()),
                        b,
                        matches,
                    )
                    .map_err(crate::trigger::step_error)?;
                    crate::trigger::after_write::<J, L, G>(
                        cx.g,
                        cx.d,
                        cx.log,
                        &mut cx.env.derive,
                        (changes, crate::act::lki::LeftRows::default()),
                        b,
                        matches,
                    )
                    .map_err(crate::trigger::step_error)
                },
            );
        }
    }
    emit_change_rows(cx, changes, b)
}

fn emit_change_rows<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    changes: &[Event],
    b: u16,
) -> Result<(), StepError> {
    // CR 611.2b: before the rows, which say who loses the permanent.
    if cx.env.derive.prog.rare() & gx_prog::rare::SOURCE_WHILE != 0 {
        let prog = cx.env.derive.prog;
        while_over::note::<J, L, G>((&mut *cx.g, &mut *cx.d, &mut *cx.log), prog, changes, b)?;
    }
    for ev in changes {
        cx.emit_with(ev, &[])?;
        hideaway::new_controller_looks(cx, ev.a, ev.seat())?;
        if echo_face(cx, ev.a) {
            echo::regain(cx, ev.a, ev.seat(), b)?;
        }
        let prog = cx.env.derive.prog;
        if let Some(ev) = super::cast::suspend::haste_lost(cx.g, prog, (ev.a, b)) {
            cx.emit_with(&ev, &[])?;
        }
    }
    Ok(())
}

/// Proposes the `n` staged 800.4c exiles as one batch through `act`, so the
/// exile is an event like any other: replacement effects apply to it (CR
/// 800.4c, 614.1a). Returns whether the batch waits in a `Replace` frame. The
/// wrong engine writes the rows straight into the log, past every
/// replacement.
fn exile<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    n: usize,
) -> Result<bool, StepError> {
    if gx_state::mutant::on("departed-exile-skips-replacements") {
        let b = cx.batch()?;
        for i in 0..n {
            let ev = cx.env.staged.get(i).copied().ok_or(StepError::Derive)?;
            cx.emit_with(&Event::zone_move(b, ev.a, ev.c(), Cause::Leave), &[])?;
        }
        return Ok(false);
    }
    let at = cx.top().map_or(0, |t| t.at);
    Ok(super::step::propose(cx, at, n)? == super::step::Proposed::Suspended)
}

/// Whether the permanent `obj`'s face carries the echo entry flag.
fn echo_face<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    obj: u32,
) -> bool {
    let prog = cx.env.derive.prog;
    let r = cx.g.regions();
    store::resolve(r.slots, ObjRef::from_u32(obj))
        .and_then(|si| r.slots.get(usize::from(si)))
        .is_some_and(|s| echo::is_echo(prog, s.card, s.face))
}

/// Fills `rows` with (object, layer-2 controller) for permanents whose
/// store controller differs, and (object, [`while_out::SETTLED`]) for those whose
/// [`while_out`] mark is done with, in ascending slot order; returns how many, and whether a
/// phased-out one differs, which moves once it is phased in (CR 702.26a).
fn gather<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    rows: &mut [(u32, u8); ROWS],
) -> (usize, bool) {
    let bf = zone::battlefield(cx.layout_seats());
    let live = cx.live_mask();
    let view = cx.d.view();
    let r = cx.g.regions();
    let (mut n, mut waits) = (0, false);
    for &slot in zone::segment(r.order, r.zones, r.index, bf) {
        let si = usize::from(slot);
        let Some(s) = r.slots.get(si) else {
            continue;
        };
        // CR 303.4e: an attached permanent keeps its own controller. Engine
        // point: the wrong engine gives it its host's.
        let at = if gx_state::mutant::on("attached-follows-host-control") {
            store::resolve(r.slots, ObjRef::from_u32(s.attached)).map_or(si, usize::from)
        } else {
            si
        };
        let Some(ctl) = gx_view::chars::controller_at(&view, at) else {
            continue;
        };
        let obj = ObjRef {
            slot,
            incarnation: s.incarnation,
        };
        if ctl == s.controller() {
            if while_out::settled(r.facts, si) {
                insert_sorted(rows, &mut n, (obj.to_u32(), while_out::SETTLED));
            }
            continue;
        }
        // CR 702.26a, 702.26d: a phased-out permanent keeps the controller it phased out
        // under, whatever happens to the effect that gave the control: its untap step
        // reads it. Once it is phased in, this walk gives it its layer-2 controller.
        // Engine point: it goes back to the controller it has with no effect.
        if s.status & zone::status::PHASED_OUT != 0
            && !follows_while_out(r.facts.get(si).copied().unwrap_or(0), live, ctl)
            && !gx_state::mutant::on("phased-out-control-reverts")
        {
            waits = true;
            continue;
        }
        insert_sorted(rows, &mut n, (obj.to_u32(), ctl));
    }
    (n, waits)
}

/// Whether a phased-out permanent with facts `w` and layer-2 controller `ctl` follows layer 2
/// at once: no untap step reads the controller it phased out under any more (CR 702.26n), or
/// `ctl` is not one of the seats `live`, so it is exiled as the control effect ends (CR 800.4c).
fn follows_while_out(w: u64, live: u8, ctl: u8) -> bool {
    use gx_state::facts;
    // Engine points: wrong, either one waits until it is phased in.
    (facts::get(w, facts::PHASE_IN_AFTER_LEAVER) != 0
        && !gx_state::mutant::on("leaver-control-returns-at-phase-in"))
        || (!super::choose::has(live, ctl) && !gx_state::mutant::on("phased-out-exile-waits"))
}

/// Keeps up to `ROWS` hits in ascending slot order (matching the
/// `0..slot_high` scan even when more than `ROWS` permanents change).
fn insert_sorted(rows: &mut [(u32, u8); ROWS], n: &mut usize, item: (u32, u8)) {
    let slot = item.0 as u16;
    if *n == ROWS && rows.last().is_some_and(|&(o, _)| slot >= o as u16) {
        return;
    }
    let mut i = if *n < ROWS {
        let end = *n;
        *n += 1;
        end
    } else {
        ROWS - 1
    };
    while let Some(prev) = i.checked_sub(1).and_then(|j| rows.get(j).copied()) {
        if prev.0 as u16 <= slot {
            break;
        }
        if let Some(dst) = rows.get_mut(i) {
            *dst = prev;
        }
        i -= 1;
    }
    if let Some(dst) = rows.get_mut(i) {
        *dst = item;
    }
}
