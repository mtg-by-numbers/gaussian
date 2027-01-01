//! Door triggers of a Room (CR 709.5h, 709.5i). Neither is heard from the
//! event stream: a batch with a `SetFace` unlock, or a cast half moving onto the
//! battlefield with its door, pends the Room's own rows as compiled triggered
//! abilities, controlled by the Room's controller: each half's [`On::Unlock`]
//! row for the door just opened, and every [`On::FullyUnlock`] row once both
//! are open (once, however many doors the batch opened).
//!
//! Cost: a program with no Room pays one bit test of the rare-parts word per batch.

use super::*;
use gx_prog::spell::On;
use gx_state::event::emit::{act_kind, face_change};
use gx_state::facts::{self, DOOR_0, DOOR_1};

/// The door (0 left, 1 right) bits of a facts word.
fn doors(w: u64) -> [bool; 2] {
    [facts::get(w, DOOR_0) != 0, facts::get(w, DOOR_1) != 0]
}

/// The live battlefield slot of the object `a` names and the doors this row
/// opens: an unlock opens its door; a move onto the battlefield opens each door
/// the object enters with.
fn opened<G: EmitStore + ?Sized>(g: &mut G, ev: &Event) -> Option<(u16, [bool; 2])> {
    let r = g.regions();
    let slot = ObjRef::from_u32(ev.a).slot;
    let s = r.slots.get(usize::from(slot))?;
    if s.zone != zone::battlefield(r.n) {
        return None;
    }
    let now = doors(r.facts.get(usize::from(slot)).copied().unwrap_or(0));
    match ev.event_kind() {
        Some(K::SetFace) if ev.cause == face_change::UNLOCK => {
            let d = ev.c() as usize;
            let mut o = [false; 2];
            *o.get_mut(d)? = *now.get(d)?;
            Some((slot, o))
        }
        Some(K::ZoneMove) if zone::unpack_dest(ev.c()).0 == zone::battlefield(r.n) => {
            (now[0] || now[1]).then_some((slot, now))
        }
        _ => None,
    }
}

/// Whether `rows` opens a door, so the batch is never quiet. It reads the store
/// before the rows are written: an unlock, or a Room spell cast as a half moving
/// onto the battlefield.
#[inline]
pub fn any<G: EmitStore + ?Sized>(g: &mut G, prog: &dyn Program, rows: &[Event]) -> bool {
    prog.has_rooms()
        && rows.iter().any(|ev| match ev.event_kind() {
            Some(K::SetFace) => ev.cause == face_change::UNLOCK,
            Some(K::ZoneMove) => {
                let r = g.regions();
                zone::unpack_dest(ev.c()).0 == zone::battlefield(r.n)
                    && r.slots
                        .get(usize::from(ObjRef::from_u32(ev.a).slot))
                        .is_some_and(|s| {
                            s.zone == zone::stack(r.n)
                                && s.cast_as == gx_state::event::emit::cast_as::HALF
                        })
            }
            _ => false,
        })
}

/// Pends the triggered ability `routine` of `source`, controlled by `ctl`.
pub(crate) fn pend_row<J: Journal, L: FullLog + ?Sized, G: EmitStore + ?Sized>(
    (g, d, log): (&mut G, &mut G::Derived, &mut L),
    (source, ctl, routine): (u32, u8, u16),
    batch: u16,
) -> Result<(), TrigError> {
    let p = Pending {
        source,
        subject: 0,
        ability: routine,
        amount: 0,
        batch,
        source_lki: NO_LKI,
        subject_lki: NO_LKI,
        controller: ctl,
        flags: pflag::PROGRAM,
        group_at: 0,
        reserve: 0,
    };
    let mut w = [0u16; TRIG_RECORD_WORDS];
    bytes_to_words(&pending_to_bytes(&p), &mut w);
    emit::<J, L, G>(g, d, log, &Event::new(K::TriggerPend, batch), &w)?;
    Ok(())
}

/// Pends each half's rows of kind `on` that `want` accepts for the Room `src`
/// (a controller `ctl`, card `card`), each as often as it triggers (CR 603.2d):
/// its event is the door that opens, also when the Room enters with it open
/// (709.5h). Expects fresh `chars`.
fn pend_rows<J: Journal, L: FullLog + ?Sized, G: EmitStore + gx_view::derive::Source>(
    (g, d, log): (&mut G, &mut G::Derived, &mut L),
    (prog, card): (&dyn Program, u16),
    (src, ctl, batch): (u32, u8, u16),
    (on, door): (On, Option<u8>),
) -> Result<(), TrigError>
where
    G::Derived: gx_view::derive::Buffer,
{
    let ev = Event::new(K::SetFace, batch).with_a(src);
    for face in 1..=2u8 {
        for k in 0..gx_prog::spell::MAX_TRIGGERS {
            let Some(t) = prog.trigger(card, face, k).filter(|t| t.on == on) else {
                continue;
            };
            // Engine point (CR 709.5j): a door is not the half that holds the
            // ability, so every half's unlock row answers any door.
            if door.is_none_or(|w| {
                prog.trigger_door(card, face, k) == w
                    || gx_state::mutant::on("room-door-not-the-half")
            }) {
                for _ in 0..times(g, &*d, prog, src, &ev) {
                    pend_row::<J, L, G>((g, d, log), (src, ctl, t.effect.routine), batch)?;
                }
            }
        }
    }
    Ok(())
}

/// CR 709.5i: the other permanents' "whenever you fully unlock a Room" rows hear
/// the Room `src` (controller `ctl`) as an `Act` of [`act_kind::FULLY_UNLOCKED`]
/// matched like any observed event, never emitted.
fn heard<J: Journal, L: FullLog + ?Sized, G: EmitStore + gx_view::derive::Source>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    pcx: &mut gx_view::derive::PullCx<'_>,
    (src, ctl, batch): (u32, u8, u16),
) -> Result<(), TrigError>
where
    G::Derived: gx_view::derive::Buffer,
{
    // Engine point (CR 709.5i): only a Room's own rows hear it.
    if gx_state::mutant::on("fully-unlock-heard-by-none") {
        return Ok(());
    }
    let ev = Event::new(K::Act, batch)
        .with_a(src)
        .with_seat(ctl)
        .with_cause(act_kind::FULLY_UNLOCKED);
    observe_act::<J, L, G>((g, d, log), pcx, ev, batch)
}

/// Pends in `batch` the rows that hear `ev`, an `Act` that is matched as an observed event is and never emitted.
pub(super) fn observe_act<J: Journal, L: FullLog + ?Sized, G: EmitStore + gx_view::derive::Source>(
    (g, d, log): (&mut G, &mut G::Derived, &mut L),
    pcx: &mut gx_view::derive::PullCx<'_>,
    ev: Event,
    batch: u16,
) -> Result<(), TrigError>
where
    G::Derived: gx_view::derive::Buffer,
{
    pcx.pull(&*g, d, gx_view::derive::ViewId::TrigIndex)
        .map_err(TrigError::Derive)?;
    let rows = [ev];
    let mut m = Matches::new();
    super::observe::collect(g, &*d, pcx.prog, &rows, batch, false, &mut m)?;
    super::pend::<J, L, G>(
        g,
        d,
        log,
        (&rows, crate::act::lki::LeftRows::default()),
        batch,
        &m,
    )
}

/// Phase 4: pends the door triggers of `rows` (module docs).
#[cold]
#[inline(never)]
pub fn pend_opened<J: Journal, L: FullLog + ?Sized, G: EmitStore + gx_view::derive::Source>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    pcx: &mut gx_view::derive::PullCx<'_>,
    (rows, batch): (&[Event], u16),
) -> Result<(), TrigError>
where
    G::Derived: gx_view::derive::Buffer,
{
    let prog = pcx.prog;
    if !prog.has_rooms() {
        return Ok(());
    }
    // Engine point (CR 709.5h): a Room that enters with its cast half's door
    // unlocked triggers nothing for it.
    let skip_entry = gx_state::mutant::on("unlock-trigger-skipped-on-entry");
    // Engine point (CR 709.5i): a fully unlocked Room triggers nothing.
    let never = gx_state::mutant::on("fully-unlock-never");
    for (i, ev) in rows.iter().enumerate() {
        let Some((slot, open)) = opened(g, ev) else {
            continue;
        };
        if skip_entry && ev.event_kind() == Some(K::ZoneMove) {
            continue;
        }
        let r = g.regions();
        let Some(s) = r.slots.get(usize::from(slot)) else {
            continue;
        };
        let src = ObjRef {
            slot,
            incarnation: s.incarnation,
        };
        let both = doors(r.facts.get(usize::from(slot)).copied().unwrap_or(0)) == [true; 2];
        let (own, ctl) = (s.card, s.controller());
        // CR 709.5b: a copy of a Room has the Room's halves, so its rows.
        pcx.pull(&*g, d, gx_view::derive::ViewId::Chars)
            .map_err(TrigError::Derive)?;
        let card = if gx_state::mutant::on("room-copy-trigger-reads-own-card") {
            own
        } else {
            super::super::exec::faces::door::card_of(&d.view(), usize::from(slot), own)
        };
        let at = (src.to_u32(), ctl, batch);
        for door in (0..2u8).filter(|&k| open.get(usize::from(k)) == Some(&true)) {
            let on = (On::Unlock, Some(door + 1));
            pend_rows::<J, L, G>((g, d, log), (prog, card), at, on)?;
        }
        // Once for the Room: on the last row of this object that opened a door.
        let later = rows
            .get(i + 1..)
            .unwrap_or_default()
            .iter()
            .any(|e| opened(g, e).is_some_and(|(s, _)| s == slot));
        if both && !later && !never {
            pend_rows::<J, L, G>((g, d, log), (prog, card), at, (On::FullyUnlock, None))?;
            heard::<J, L, G>(g, d, log, pcx, (src.to_u32(), ctl, batch))?;
        }
    }
    Ok(())
}
