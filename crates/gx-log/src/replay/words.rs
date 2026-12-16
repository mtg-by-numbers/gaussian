//! Replay's read positions and the staged-word rules, moved out of
//! `replay.rs` (at its file-size line): how many staged words a row reads,
//! and which rows are control-stack bookkeeping.

use super::stamps::read_header;
use super::{ReplayError, ReplayStore};
use gx_state::event::emit::{NO_BODY, staged_len};
use gx_state::event::{EmitError, Event, EventKind, Purpose, SourceFlag, emit, next_batch};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark};
use gx_state::rng::{ChanceSource, MAX_SHUFFLE, Tape};
use gx_state::zone;

/// Replay's read positions: the tape, the unread body words and the
/// shuffle buffer.
pub(super) struct Cursor<'a> {
    pub(super) tape: Tape<'a>,
    pub(super) bodies: &'a [u16],
    pub(super) order: [u16; MAX_SHUFFLE],
}

impl<'a> Cursor<'a> {
    /// Takes row `ev`'s staged entry (#439): its header must name the row's
    /// kind ([`ReplayError::StagedKind`]) and the word count the staging rule
    /// gives ([`ReplayError::StagedLength`]); a stream cut short is
    /// [`ReplayError::BodiesLeft`]. Returns the entry's words.
    pub(super) fn entry<St: ReplayStore>(
        &mut self,
        index: u32,
        ev: &Event,
    ) -> Result<&'a [u16], ReplayError> {
        let left = ReplayError::BodiesLeft {
            words: self.bodies.len() as u32,
        };
        let (&[lo, hi], words) = self.bodies.split_first_chunk::<2>().ok_or(left)?;
        let (kind, recorded) = read_header(lo, hi);
        if kind != ev.kind {
            return Err(ReplayError::StagedKind { index });
        }
        let rule = payload_words::<St>(ev, words).ok_or(ReplayError::BadRow { index })?;
        if recorded as usize != rule {
            return Err(ReplayError::StagedLength {
                index,
                recorded,
                rule: rule as u32,
            });
        }
        let (body, rest) = words.split_at_checked(rule).ok_or(left)?;
        self.bodies = rest;
        Ok(body)
    }
}

/// The staged payload words a row reads at its offset, as `emit` reads them,
/// or `None` for a row with none: `gx_state`'s one rule ([`staged_len`],
/// #439) with the store's locked-set width (`staged` is the payload from
/// the row's offset).
pub fn payload_words<St: ReplayStore>(ev: &Event, staged: &[u16]) -> Option<usize> {
    staged_len(ev.event_kind()?, ev, staged, St::SET_WORDS)
}

/// Whether `ev` reads its staged payload at `c` (library reorders) rather than `a`.
pub(super) fn payload_at_c(ev: &Event) -> bool {
    matches!(
        ev.event_kind(),
        Some(EventKind::LibraryOrder | EventKind::LibraryRandomBottom)
    )
}

/// A control-stack row, emitted without `next_batch` (module doc).
pub(super) fn frame_row(ev: &Event) -> bool {
    matches!(
        ev.event_kind(),
        Some(
            EventKind::FramePush
                | EventKind::FramePop
                | EventKind::FrameSet
                | EventKind::SetDecision
                | EventKind::ChoiceMade
        )
    )
}

/// The `Full` log replay emits into: it keeps the last row `emit` logged.
struct Capture(Option<Event>);

impl FullLog for Capture {
    fn append(&mut self, ev: &Event) {
        self.0 = Some(*ev);
    }
    fn mark(&self) -> FullMark {
        FullMark::ZERO
    }
    fn check(&self, _mark: FullMark) -> Result<(), FullLogError> {
        Ok(())
    }
    fn restore(&mut self, _mark: FullMark) -> Result<(), FullLogError> {
        Ok(())
    }
}

/// Folds one logged row through `emit` and returns the row `emit` logged,
/// with replay's rewrites put back (parent module doc).
pub(super) fn apply<St: ReplayStore>(
    st: &mut St,
    d: &mut St::Derived,
    cx: &mut Cursor<'_>,
    index: u32,
    row: &Event,
) -> Result<Event, ReplayError> {
    let bad = ReplayError::BadRow { index };
    let tape_err = |err| ReplayError::Chance { index, err };
    // The row names the id it opens; replay takes exactly that one (#486).
    if !frame_row(row) && row.batch == st.regions().header.batch_next {
        next_batch(st).map_err(|err| ReplayError::Emit { index, err })?;
    }
    // A random row's source flag is rewritten below: check the logged one
    // first, so a corrupt nibble is refused, never hashed (#488).
    if matches!(
        row.event_kind(),
        Some(EventKind::Chance | EventKind::Shuffle)
    ) && SourceFlag::from_u8(row.flags()).is_none()
    {
        return Err(bad);
    }
    let mut ev = *row;
    let mut payload: &[u16] = &[];
    // The fields this function rewrote before the emit; only these take the
    // recorded values back, so any other difference reaches the chain hash
    // (F32).
    let (mut own_a, mut own_fc) = (false, false);
    match ev.event_kind() {
        Some(EventKind::Chance) => {
            let purpose = Purpose::from_u8(ev.cause).ok_or(bad)?;
            let got = cx.tape.chance(purpose, ev.a).map_err(tape_err)?;
            if got != ev.b {
                return Err(ReplayError::ChanceValue {
                    index,
                    logged: ev.b,
                    tape: got,
                });
            }
            ev = ev.with_flags(SourceFlag::Tape as u8);
            own_fc = true;
        }
        Some(EventKind::Shuffle) => {
            let r = st.regions();
            let lib = zone::library(ev.seat() as usize);
            let h = zone::header_of(r.index, lib).filter(|_| (ev.seat() as usize) < r.n);
            let len = h.map(|h| r.zones[h].len as usize).ok_or(bad)?;
            let order = cx.order.get_mut(..len).ok_or(bad)?;
            cx.tape.shuffle(order).map_err(tape_err)?;
            payload = order;
            ev = ev.with_flags(SourceFlag::Tape as u8).with_c(0);
            own_fc = true;
        }
        Some(
            EventKind::FramePush
            | EventKind::CeAdd
            | EventKind::TriggerPend
            | EventKind::PendingLki
            | EventKind::TargetLki
            | EventKind::GroupLki
            | EventKind::SetLki
            | EventKind::SourceLki
            | EventKind::DelayedAdd
            | EventKind::ShieldAdd
            | EventKind::LibraryOrder
            | EventKind::LibraryRandomBottom,
        ) if ev.a != NO_BODY || ev.event_kind() != Some(EventKind::FramePush) => {
            payload = cx.entry::<St>(index, &ev)?;
            if payload_at_c(&ev) {
                // The words sit at `c` for `emit`; the logged row keeps its own.
                ev = ev.with_c(0);
                own_fc = true;
            } else {
                ev.a = 0;
                own_a = true;
            }
        }
        _ => {}
    }
    let mut cap = Capture(None);
    emit::<Full, Capture, St>(st, d, &mut cap, &ev, payload).map_err(|err| match err {
        EmitError::Move(err) => ReplayError::Move { index, err },
        EmitError::Undefined(_) | EmitError::Unsupported(_) => ReplayError::Unsupported {
            index,
            kind: row.kind,
        },
        EmitError::Stale(_) | EmitError::BadOperand(_) => bad,
        err => ReplayError::Emit { index, err },
    })?;
    let mut logged = cap.0.ok_or(bad)?;
    if own_a {
        logged.a = row.a;
    }
    if own_fc {
        logged = logged.with_flags(row.flags()).with_c(row.c());
    }
    Ok(logged)
}
