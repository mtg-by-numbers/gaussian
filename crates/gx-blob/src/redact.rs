//! `gx-blob::redact`: a blob to a seat blob.
//!
//! Design: [12-state-blob.md](../../../docs/hld/12-state-blob.md) ("Redact",
//! "Seat view agreement"); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).
//!
//! [`redact`] is two steps: [`cover`] takes out what the seat may not see, and [`SeatNumbers::number`]
//! gives the face-down cards new numbers, by the rewrite of the canonical form
//! (`gx-blob::canon::hidden`). [`cover`] checks the whole blob (as `decode` does), copies it into the
//! caller's buffer, and there, for every live object whose `known` mask
//! lacks the seat (CR 400.2; face-down objects too, 708.5: the fold keeps
//! their mask at the controller), writes the unknown card, no face, no
//! copiable values, no commander marker, no subgame origin and the public
//! status bits only; then blanks the value of every linked-ability record
//! (CR 607) whose owner is so hidden (702.106b), except a kind of
//! [`PUBLIC_LINKS`] (foretelling and its kin are special actions everyone sees,
//! CR 702.143a; which card lies face down stays hidden, 406.3), takes the answer out of a secret choice
//! not revealed yet (101.4), and the creature of every left row
//! of the combat table that is so hidden now, and seals the header's hash
//! again. In the control stack it clears the bit of every hidden slot in a
//! `Choose` frame's object picks and candidates and in a `Resolve` frame's
//! set registers (CR 400.2: they name hidden cards), zeroes what counts or tests
//! hidden cards (`blank_counts`) and takes the question about a card just drawn from
//! every seat not asked (`blank_drawn`); every other frame byte is public (12 "Redact"). Zone, owner, controller, position and counters stay. It reads the
//! blob's bytes only, never `gx-view`: `gx-view::seat_view` is the other
//! half of 12's agreement check, and tests hold the two equal.
//!
//! Hidden cards in libraries and hands are renumbered per owner onto their
//! sorted slot indices (libraries top-to-bottom, hands sorted by observable
//! fields and `order` sorted ascending), normalized (`incarnation = zone::HIDDEN_INCARNATION`,
//! `known = 0`, `timestamp = 0`, `facts = 0`), and `Lki::new_ref` cleared
//! where it names one (CR 401.2, 402.3; #7825). When any `Resolve` frame is
//! on the control stack its registers and `aux` are blanked, a `Replace` frame
//! whose rows tell of a hidden card (as one about to be milled) loses them, and
//! `REDACTED_RESOLVE` is set on `Control::flags`, so `StoreCodec::decode`
//! refuses the copy with `Invalid::RedactedResolve` (`decode_view` loads it
//! for read-only inspection, and `gx-core::control` refuses to play on with
//! `StepError::RedactedResolve`).
//!
//! Cost: one pass over the slot, link, combatant, control/frame and hidden
//! library/hand sections, and with a face-down card the order and the rewrite of the canonical form;
//! no allocation.

use core::mem::offset_of;

use crate::canon::{CanonError, Canonical};
use crate::codec::{Checked, CodecError, Reader, StoreCodec, check_blob, seal, section_range};
use crate::schema::d12_state_blob::BlobHeader;
use crate::schema::{Section, Wire};
use gx_state::event::emit::pile::COMP_FACE_DOWN;
use gx_state::event::emit::{
    ACTIVATE_KIND, CAST_KIND, CHOOSE_KIND, DECISION_PENDING, GAME_KIND, MAX_SETS, REDACTED_RESOLVE,
    RESOLVE_KIND, SECRET_LINK, TURN_KIND, choose_pick, frame as fr, secret, set_tail,
};
use gx_state::store::d01_store_identity_zones::{Header, SeatFacts, slot_at};
use gx_state::store::d04_control_stack::{
    Control, FrameChoose, FrameGame, FrameResolve, FrameTurn,
};
use gx_state::store::d05_cast_resolve::LinkedAbilityRecord;
use gx_state::store::d10_combat::Combatant;
use gx_state::store::d11_copy_faces::Pile;
use gx_state::zone::{self, ZoneKind, status};

mod hidden;

/// The link ids whose value stays when the record's owner is hidden: the
/// restatement of `gx_view::seat_view::PUBLIC_LINKS` (this crate reads bytes
/// only and has no `gx-view` edge); `gx-scenario` pins the two equal. A kind
/// not listed is blanked: a hidden object's named card lives there (CR 702.106b).
pub const PUBLIC_LINKS: &[u16] = &[
    0x7F5B, // FORETOLD
    0x7F5A, // PLOTTED
    0x7F6E, // WARPED
    0x7F58, // PLAY_PERMIT
    0x7F69, // HELD
];

/// The card id written for an unknown object (12: the unknown card key).
pub const UNKNOWN_CARD: u16 = 0;
/// The `origin` written for an unknown object: none.
pub const NO_ORIGIN: u16 = 0xFFFF;
/// Status bits kept on an unknown object (12: the public status bits).
pub const PUBLIC_STATUS: u16 = status::TAPPED
    | status::FACE_DOWN
    | status::PHASED_OUT
    | status::TOKEN
    | status::COPY
    | status::SICK
    | status::ATTACKING
    | status::BLOCKING;

/// One store layout's blob: its sections, schema and seats.
#[derive(Clone, Copy, Debug)]
pub struct Layout {
    /// Its sections in store order.
    pub sections: &'static [Section],
    /// Its schema version.
    pub schema: u16,
    /// Its seats.
    pub seats: u8,
}

/// The two-seat store's blob (D30).
pub const N2: Layout = Layout {
    sections: &crate::schema::n2::SECTIONS,
    schema: crate::schema::n2::SCHEMA,
    seats: crate::schema::n2::SEATS,
};

/// The four-seat store's blob.
pub const N4: Layout = Layout {
    sections: &crate::schema::n4::SECTIONS,
    schema: crate::schema::n4::SCHEMA,
    seats: crate::schema::n4::SEATS,
};

/// The eight-seat store's blob.
pub const N8: Layout = Layout {
    sections: &crate::schema::n8::SECTIONS,
    schema: crate::schema::n8::SCHEMA,
    seats: crate::schema::n8::SEATS,
};

/// The payload range of section `name` in a checked blob.
fn payload(blob: &[u8], sections: &[Section], name: &str) -> Option<(usize, usize)> {
    section_range(blob, sections, name)
}

fn u16_at(b: &[u8], at: usize) -> u16 {
    let mut x = [0u8; 2];
    if let Some(src) = b.get(at..at + 2) {
        x.copy_from_slice(src);
    }
    u16::from_le_bytes(x)
}

fn put(b: &mut [u8], at: usize, x: &[u8]) {
    if let Some(dst) = b.get_mut(at..at + x.len()) {
        dst.copy_from_slice(x);
    }
}

/// Whether the slot record `r` is live and hidden from `seat`.
fn hidden(r: &[u8], seat: u8, n: usize) -> bool {
    let (Some(&z), Some(&known)) = (r.get(slot_at::ZONE), r.get(slot_at::KNOWN)) else {
        return false;
    };
    hidden_from(z, known, seat, n)
}

/// Whether an object in zone `z` that the seats `known` know is live and hidden from `seat`.
pub(crate) fn hidden_from(z: u8, known: u8, seat: u8, n: usize) -> bool {
    let live = !matches!(zone::kind(z, n), ZoneKind::None);
    live && (seat >= 8 || known & (1u8 << (seat & 7)) == 0)
}

/// One slot record as a seat that does not know it sees it.
fn blank(r: &mut [u8]) {
    put(r, slot_at::CARD, &UNKNOWN_CARD.to_le_bytes());
    put(r, slot_at::FACE, &[0]);
    put(r, slot_at::BASE, &0u32.to_le_bytes());
    put(r, slot_at::CMDR, &[0]);
    put(r, slot_at::ORIGIN, &NO_ORIGIN.to_le_bytes());
    let st = u16_at(r, slot_at::STATUS) & PUBLIC_STATUS;
    put(r, slot_at::STATUS, &st.to_le_bytes());
}

/// `gx_state::event::emit::secret::known` over the seat facts of a blob.
fn answers_known(facts: &[u8], seat: u8) -> u8 {
    let mut of = [SeatFacts::ZERO; 8];
    let rows = facts.as_chunks::<{ SeatFacts::SIZE }>().0;
    for (f, r) in of.iter_mut().zip(rows) {
        f.ctl_by = r[offset_of!(SeatFacts, ctl_by)];
    }
    secret::known(&of, seat)
}

/// Blanks non-public link values whose owning slot is hidden from `seat`, and the secret answers it doesn't know.
fn blank_links_section(
    layout: &Layout,
    blob: &[u8],
    dst: &mut [u8],
    slots_range: (usize, usize),
    seat: u8,
) -> Result<(), CodecError> {
    let n = usize::from(layout.seats);
    let (s0, s1) = slots_range;
    let (l0, l1) = payload(blob, layout.sections, "links").ok_or(CodecError::Hash)?;
    let (head, links) = dst
        .split_at_mut_checked(l0)
        .ok_or(CodecError::Truncated { at: l0, need: l1 })?;
    let slots = head
        .get(s0..s1)
        .ok_or(CodecError::Truncated { at: s0, need: s1 })?;
    let (f0, f1) = payload(blob, layout.sections, "seat_facts").ok_or(CodecError::Hash)?;
    let facts = head
        .get(f0..f1)
        .ok_or(CodecError::Truncated { at: f0, need: f1 })?;
    let known = answers_known(facts, seat);
    let links = links
        .get_mut(..l1 - l0)
        .ok_or(CodecError::Truncated { at: l0, need: l1 })?;
    for r in links.as_chunks_mut::<{ LinkedAbilityRecord::SIZE }>().0 {
        let owner = u16_at(r, offset_of!(LinkedAbilityRecord, owner));
        let inc = u16_at(r, offset_of!(LinkedAbilityRecord, owner) + 2);
        let link = u16_at(r, offset_of!(LinkedAbilityRecord, link));
        if link == SECRET_LINK {
            // CR 101.4: of another player's answer it says only that there is one.
            let at = offset_of!(LinkedAbilityRecord, value);
            let value = u16_at(r, at);
            if (owner, inc) != (0, 0) && secret::hidden(value, known) {
                put(r, at, &secret::covered(value).to_le_bytes());
            }
            continue;
        }
        let at = usize::from(owner) * slot_at::SIZE;
        let hid = slots
            .get(at..at + slot_at::SIZE)
            .is_some_and(|s| hidden(s, seat, n));
        if (owner, inc) != (0, 0) && hid && !PUBLIC_LINKS.contains(&link) {
            put(
                r,
                offset_of!(LinkedAbilityRecord, value),
                &0u16.to_le_bytes(),
            );
        }
    }
    Ok(())
}

/// A store whose blobs [`redact`] gives to a seat: what gives the cards it hides new numbers
/// (`gx-blob::canon`).
pub trait SeatNumbers: StoreCodec + Sized {
    /// Its blob.
    const LAYOUT: Layout;
    /// No game.
    const EMPTY: Self;
    /// The work buffers of its canonical form.
    type Work;
    /// Empty buffers.
    const WORK: Self::Work;

    /// Decodes a covered blob whose framing was already checked by [`cover_body`], skipping a
    /// second full-blob hash pass.
    #[doc(hidden)]
    fn decode_covered(&mut self, bytes: &[u8], checked: &Checked) -> Result<(), CodecError>;

    /// Gives the face-down cards that this store, the copy of `seat` without what it hides, still shows
    /// by their slots new numbers, renumbers public incarnations per slot, and closes an open undo
    /// mark, whose records name what was written. `None` when there is neither; else `out` with the
    /// order to encode it in. This store is overwritten.
    fn number<'a>(
        &mut self,
        seat: u8,
        work: &'a mut Self::Work,
        out: &'a mut Self,
    ) -> Result<Option<Canonical<'a, Self>>, CanonError>;
}

/// The caller's buffers for [`redact`].
pub struct Room<St: SeatNumbers> {
    copy: St,
    numbered: St,
    work: St::Work,
}

impl<St: SeatNumbers> Room<St> {
    /// Empty buffers.
    pub const ZERO: Self = Self {
        copy: St::EMPTY,
        numbered: St::EMPTY,
        work: St::WORK,
    };
}

/// Takes out which card each part of a merged permanent is that lies face down (CR 708.5, 731.2e): the top one for
/// whoever may not look at the permanent, one under it for all but the permanent's controller. Whose it is and that
/// it is there stay.
fn blank_piles(
    layout: &Layout,
    blob: &[u8],
    dst: &mut [u8],
    (s0, s1): (usize, usize),
    seat: u8,
) -> Result<(), CodecError> {
    let (p0, p1) = payload(blob, layout.sections, "piles").ok_or(CodecError::Hash)?;
    let (head, piles) = dst
        .split_at_mut_checked(p0)
        .ok_or(CodecError::Truncated { at: p0, need: p1 })?;
    let slots = head.get(s0..s1).unwrap_or(&[]);
    let comps = [
        offset_of!(Pile, comp_0_top),
        offset_of!(Pile, comp_1),
        offset_of!(Pile, comp_2),
        offset_of!(Pile, comp_3),
        offset_of!(Pile, comp_4),
        offset_of!(Pile, comp_5),
        offset_of!(Pile, comp_6),
        offset_of!(Pile, comp_7),
        offset_of!(Pile, comp_8),
        offset_of!(Pile, comp_9),
    ];
    let rows = piles.get_mut(..p1 - p0).unwrap_or(&mut []);
    for r in rows.as_chunks_mut::<{ Pile::SIZE }>().0 {
        if r[offset_of!(Pile, len)] == 0 {
            continue;
        }
        let at = usize::from(u16_at(r, offset_of!(Pile, obj))) * slot_at::SIZE;
        let slot = slots.get(at..at + slot_at::SIZE).unwrap_or(&[]);
        let ctl = slot.get(slot_at::CONTROLLER).map_or(u8::MAX, |b| b >> 4);
        for (i, c) in comps.into_iter().enumerate() {
            let own = r.as_slice().get(c + 3).copied().unwrap_or(0);
            let blind = if i == 0 {
                hidden(slot, seat, usize::from(layout.seats))
            } else {
                ctl != seat
            };
            if blind && own >> 4 & COMP_FACE_DOWN != 0 {
                // The card, its face and its commander marker.
                put(r, c, &[0, 0, 0, own & 0x3F]);
            }
        }
    }
    Ok(())
}

/// Writes the copy of blob `blob` that `seat` gets into `out`; returns its length: [`cover`], then
/// per-slot incarnation renumbering and the new numbers of face-down cards. A bad blob writes
/// nothing the caller may read.
pub fn redact<St: SeatNumbers>(
    blob: &[u8],
    seat: u8,
    room: &mut Room<St>,
    out: &mut [u8],
) -> Result<usize, CodecError> {
    let (n, checked) = cover_body(&St::LAYOUT, blob, seat, out)?;
    room.copy
        .decode_covered(out.get(..n).unwrap_or(&[]), &checked)?;
    match room.copy.number(seat, &mut room.work, &mut room.numbered) {
        Ok(Some(c)) => c.encode(out),
        Ok(None) => {
            seal_out(out, n)?;
            Ok(n)
        }
        Err(e) => Err(CodecError::Numbers(e)),
    }
}

/// Seals the redacted blob bytes `out[..end]` with a fresh header hash.
fn seal_out(out: &mut [u8], end: usize) -> Result<(), CodecError> {
    let mut h = BlobHeader::ZERO;
    h.get(&mut Reader::new(out))?;
    seal(out, end, h)
}

/// The first step of [`redact`], the half that `gx-view::seat_view` agrees with: `blob` without what it
/// hides from `seat`, in `out`; returns its length. The slot of a face-down card and the raw
/// incarnation of a public card still tell hidden history, so this is no copy to give away. A bad
/// blob writes nothing the caller may read (the checks of `decode`).
pub fn cover(layout: &Layout, blob: &[u8], seat: u8, out: &mut [u8]) -> Result<usize, CodecError> {
    let (end, _) = cover_body(layout, blob, seat, out)?;
    seal_out(out, end)?;
    Ok(end)
}

/// [`cover`] without sealing `out`: shared by [`cover`] and [`redact`] so `redact` hashes `out`
/// once rather than sealing and immediately re-checking before re-encoding.
fn cover_body(
    layout: &Layout,
    blob: &[u8],
    seat: u8,
    out: &mut [u8],
) -> Result<(usize, Checked), CodecError> {
    let c = check_blob(blob, layout.sections, layout.schema, layout.seats)?;
    let end = blob.len();
    let have = out.len();
    let dst = out
        .get_mut(..end)
        .ok_or(CodecError::Space { need: end, have })?;
    let src = blob
        .get(..end)
        .ok_or(CodecError::Truncated { at: 0, need: end })?;
    dst.copy_from_slice(src);
    let n = usize::from(layout.seats);
    let (s0, s1) = payload(blob, layout.sections, "slots").ok_or(CodecError::Hash)?;
    let slots = dst
        .get_mut(s0..s1)
        .ok_or(CodecError::Truncated { at: s0, need: s1 })?;
    for r in slots.as_chunks_mut::<{ slot_at::SIZE }>().0 {
        if hidden(r, seat, n) {
            blank(r);
        }
    }
    // CR 401.2, 701.24a: nobody may know how a library will be shuffled, so the copy holds no generator.
    let (h0, _) = payload(blob, layout.sections, "header").ok_or(CodecError::Hash)?;
    put(
        dst,
        h0 + offset_of!(Header, rng),
        &[0; size_of_val(&Header::ZERO.rng)],
    );
    blank_links_section(layout, blob, dst, (s0, s1), seat)?;
    blank_piles(layout, blob, dst, (s0, s1), seat)?;
    let (r0, r1) = payload(blob, layout.sections, "combatants").ok_or(CodecError::Hash)?;
    let (head, rows) = dst
        .split_at_mut_checked(r0)
        .ok_or(CodecError::Truncated { at: r0, need: r1 })?;
    let slots = head
        .get(s0..s1)
        .ok_or(CodecError::Truncated { at: s0, need: s1 })?;
    let rows = rows
        .get_mut(..r1 - r0)
        .ok_or(CodecError::Truncated { at: r0, need: r1 })?;
    blank_left(rows, slots, seat, n);
    let (c0, c1) = payload(blob, layout.sections, "control").ok_or(CodecError::Hash)?;
    let (f0, f1) = payload(blob, layout.sections, "frames").ok_or(CodecError::Hash)?;
    let (head, tail) = dst
        .split_at_mut_checked(f0)
        .ok_or(CodecError::Truncated { at: f0, need: f1 })?;
    let ctl = head
        .get(c0..c1)
        .ok_or(CodecError::Truncated { at: c0, need: c1 })?;
    let slots = head
        .get(s0..s1)
        .ok_or(CodecError::Truncated { at: s0, need: s1 })?;
    let frames = tail
        .get_mut(..f1 - f0)
        .ok_or(CodecError::Truncated { at: f0, need: f1 })?;
    let _ = blank_frames(frames, ctl, slots, seat, n);
    blank_told(dst, (c0, c1), (f0, f1), seat);
    // `blank_told` may have taken a frame off, so what is walked is read again.
    let (head, tail) = dst
        .split_at_mut_checked(f0)
        .ok_or(CodecError::Truncated { at: f0, need: f1 })?;
    let short = CodecError::Truncated { at: f0, need: f1 };
    let frames = tail.get_mut(..f1 - f0).ok_or(short)?;
    let ctl = head.get(c0..c1).ok_or(short)?;
    let slots = head.get(s0..s1).ok_or(short)?;
    if hidden::blank_rows(frames, ctl, slots, (seat, n))
        && let Some(fl) = head.get_mut(c0 + offset_of!(Control, flags))
    {
        *fl |= REDACTED_RESOLVE;
    }
    hidden::renumber_hidden(layout, blob, dst, seat)?;
    if let Some(at) = c.mark {
        blank_marks(dst.get_mut(at..).unwrap_or(&mut []));
    }
    Ok((end, c))
}

/// Clears the creature of every left row of the combat table (a row of no combatant, CR 508.5)
/// whose slot holds an object hidden from `seat` now: it would say which card that is.
fn blank_left(rows: &mut [u8], slots: &[u8], seat: u8, n: usize) {
    for r in rows.as_chunks_mut::<{ Combatant::SIZE }>().0 {
        if r.starts_with(&[0; 4]) {
            let was = offset_of!(Combatant, declared_target);
            let at = usize::from(u16_at(r, was)) * slot_at::SIZE;
            let now = slots.get(at..at + slot_at::SIZE);
            if now.is_some_and(|s| hidden(s, seat, n)) {
                put(r, was, &0u32.to_le_bytes());
            }
        }
    }
}

/// Clears the hidden slots' bits in the control stack's slot bitsets: the
/// pick set (and, for a framed kind, the candidate set) of a `Choose` frame
/// of an object kind, and the set registers of a `Resolve` frame (12
/// "Redact"). Walks `below` from the top frame, at most `depth` frames, and
/// stops at a header that runs past `used` or the section. Returns whether an object is being cast or activated.
fn blank_frames(frames: &mut [u8], ctl: &[u8], slots: &[u8], seat: u8, n: usize) -> bool {
    let used = usize::from(u16_at(ctl, offset_of!(Control, used))).min(frames.len());
    let depth = ctl.get(offset_of!(Control, depth)).copied().unwrap_or(0);
    let mut at = usize::from(u16_at(ctl, offset_of!(Control, top)));
    let per = slots.len() / slot_at::SIZE;
    let mut cast = false;
    let row = |i: usize| {
        let r = slots.get(i * slot_at::SIZE..(i + 1) * slot_at::SIZE)?;
        // Wrong copy (CR 402.3, 800.4a): a pick of a card that left with its player stays, as if it still had a zone.
        let told = gx_state::mutant::on("seat-copy-keeps-the-picks-of-who-left");
        let zone = if told { 0 } else { *r.get(slot_at::ZONE)? };
        Some((hidden(r, seat, n), zone))
    };
    // Wrong copy (CR 609.7a): it forgets a source of damage that is gone.
    let forgets = gx_state::mutant::on("seat-copy-forgets-a-source-that-is-gone");
    for _ in 0..depth {
        let Some(h) = frames.get(at..at + fr::HEADER) else {
            break;
        };
        let size = usize::from(u16_at(h, fr::SIZE));
        let below = u16_at(h, fr::BELOW);
        let end = at + size;
        if size < fr::HEADER || end > used {
            break;
        }
        cast |= matches!(h[fr::KIND], CAST_KIND | ACTIVATE_KIND);
        if h[fr::KIND] == CHOOSE_KIND && size >= FrameChoose::SIZE {
            let k = frames[at + offset_of!(FrameChoose, ckind)] & 0x0f;
            let bytes = choose_pick::set_bytes(per);
            let source = !forgets && choose_pick::of_source(&frames[at..end], per);
            let from = at + FrameChoose::SIZE;
            let sets = 1 + usize::from(choose_pick::FRAMED_KINDS >> k & 1);
            if choose_pick::OBJECT_KINDS >> k & 1 != 0 && from + sets * bytes <= end {
                for set in frames[from..from + sets * bytes].chunks_mut(bytes) {
                    choose_pick::clear_hidden(set, source, row);
                }
            }
        } else if h[fr::KIND] == RESOLVE_KIND && size > FrameResolve::SIZE {
            let t = at + FrameResolve::SIZE;
            let k = usize::from(frames.get(t + set_tail::K).copied().unwrap_or(0)).min(MAX_SETS);
            let bytes = per / 8;
            let from = t + set_tail::SETS;
            if bytes > 0 && from + k * bytes <= end {
                for set in frames[from..from + k * bytes].chunks_mut(bytes) {
                    choose_pick::clear_hidden(set, false, row);
                }
            }
        }
        if below == fr::NONE_BELOW {
            break;
        }
        at = usize::from(below);
    }
    cast
}

/// Takes out of the control stack what would tell `seat` of cards it may not look at.
fn blank_told(dst: &mut [u8], c: (usize, usize), f: (usize, usize), seat: u8) {
    blank_counts(dst, c, f, seat);
    blank_drawn(dst, c, f, seat);
}

/// Takes a question that only the holder of a certain card is asked off the control stack of a seat that is not
/// asked, as if nobody were asked anything yet: the question itself tells what is in the hand. It is the one about a
/// card just drawn (CR 402.3, 702.94a), or the one about the cards of an opening hand (CR 103.6, 400.2); below that
/// one the game stands as if its first turn were next, where a game in which nobody holds such a card is.
fn blank_drawn(dst: &mut [u8], c: (usize, usize), f: (usize, usize), seat: u8) {
    let Some(ctl) = dst.get(c.0..c.1) else { return };
    let (top, used) = (
        u16_at(ctl, offset_of!(Control, top)),
        u16_at(ctl, offset_of!(Control, used)),
    );
    let asked = |at: usize| ctl.get(at) == Some(&seat);
    let depth = ctl.get(offset_of!(Control, depth)).copied().unwrap_or(0);
    let flags = ctl.get(offset_of!(Control, flags)).copied().unwrap_or(0);
    let (from, to) = (usize::from(top), usize::from(used));
    let frame = dst.get(f.0 + from..(f.0 + to).min(f.1)).unwrap_or(&[]);
    let choose = depth != 0 && frame.len() >= FrameChoose::SIZE && frame[fr::KIND] == CHOOSE_KIND;
    let drawn = choose && frame[offset_of!(FrameChoose, kindx)] == choose_pick::DRAWN_KIND;
    // The `Game` frame at the stage of the opening hands, right below the question.
    let game = usize::from(if choose {
        u16_at(frame, fr::BELOW)
    } else {
        fr::NONE_BELOW
    });
    let opening = choose
        && !drawn
        && (dst.get(f.0 + game..f.1)).is_some_and(|g| {
            g.len() >= FrameGame::SIZE
                && g[fr::KIND] == GAME_KIND
                && u16_at(g, fr::PC) == choose_pick::OPENING_PC
        });
    if !(drawn || opening)
        || asked(offset_of!(Control, seat))
        || asked(offset_of!(Control, answerer))
    {
        return;
    }
    let below = match u16_at(frame, fr::BELOW) {
        fr::NONE_BELOW => 0,
        at => at,
    };
    if let Some(b) = dst.get_mut(f.0 + from..f.0 + to) {
        b.fill(0);
    }
    if opening && let Some(g) = dst.get_mut(f.0 + game..f.1) {
        put(g, fr::PC, &choose_pick::TURNS_PC.to_le_bytes());
        put(g, offset_of!(FrameGame, reserve), &[0; 2]);
    }
    let Some(ctl) = dst.get_mut(c.0..c.1) else {
        return;
    };
    put(ctl, offset_of!(Control, top), &below.to_le_bytes());
    put(ctl, offset_of!(Control, used), &top.to_le_bytes());
    put(ctl, offset_of!(Control, depth), &[depth - 1]);
    put(
        ctl,
        offset_of!(Control, flags),
        &[flags & !DECISION_PENDING],
    );
    for at in [
        offset_of!(Control, seat),
        offset_of!(Control, answerer),
        offset_of!(Control, dkind),
        offset_of!(Control, dflags),
    ] {
        put(ctl, at, &[0]);
    }
    put(ctl, offset_of!(Control, frame), &[0; 2]);
}

/// Zeroes what the control stack counts about cards `seat` may not look at (CR 402.3, 401.2, 708.5):
/// for a seat that neither decides nor answers the number of legal actions and the bounds of a
/// choice of objects (`FrameChoose` `min` and `max`, cut to what can be chosen), and for every seat
/// the registers and the saved word of a resolution (a test of a card another player looks at, the
/// order of a scry),
/// the answers of the turn that had a second option (`FrameTurn::choices`) and the loop detection's
/// count and fingerprints, taken over every hidden card (`FrameGame` from `forced`).
fn blank_counts(dst: &mut [u8], c: (usize, usize), f: (usize, usize), seat: u8) {
    let Some((head, frames)) = dst.split_at_mut_checked(f.0) else {
        return;
    };
    let Some(ctl) = head.get_mut(c.0..c.1).filter(|c| c.len() >= Control::SIZE) else {
        return;
    };
    let asked =
        ctl[offset_of!(Control, seat)] == seat || ctl[offset_of!(Control, answerer)] == seat;
    if !asked {
        put(ctl, offset_of!(Control, count), &[0; 2]);
    }
    let used = usize::from(u16_at(ctl, offset_of!(Control, used))).min(f.1 - f.0);
    let mut at = usize::from(u16_at(ctl, offset_of!(Control, top)));
    let mut has_resolve = false;
    for _ in 0..ctl[offset_of!(Control, depth)] {
        if at + fr::HEADER > used {
            break;
        }
        let size = usize::from(u16_at(frames, at + fr::SIZE));
        let below = u16_at(frames, at + fr::BELOW);
        if size < fr::HEADER || at + size > used {
            break;
        }
        let one = &mut frames[at..at + size];
        if one[fr::KIND] == RESOLVE_KIND && size >= FrameResolve::SIZE {
            has_resolve = true;
        }
        blank_frame_counts(one, asked);
        if below == fr::NONE_BELOW {
            break;
        }
        at = usize::from(below);
    }
    if has_resolve && let Some(fl) = ctl.get_mut(offset_of!(Control, flags)) {
        *fl |= REDACTED_RESOLVE;
    }
}

/// [`blank_counts`] for the one frame `one`, header included.
fn blank_frame_counts(one: &mut [u8], asked: bool) {
    let size = one.len();
    match one[fr::KIND] {
        GAME_KIND if size >= FrameGame::SIZE => {
            let (from, to) = (
                offset_of!(FrameGame, forced),
                offset_of!(FrameGame, reserve),
            );
            // Not armed, the ring may hold the mulligans' counts, which all players see.
            if one[from..to] != [0; 4] {
                one[from..to].fill(0);
                one[offset_of!(FrameGame, ring)..FrameGame::SIZE].fill(0);
            }
        }
        TURN_KIND if size >= FrameTurn::SIZE => {
            put(one, offset_of!(FrameTurn, choices), &[0; 2]);
        }
        RESOLVE_KIND if size >= FrameResolve::SIZE => {
            one[offset_of!(FrameResolve, regs)..offset_of!(FrameResolve, iter)].fill(0);
            put(one, offset_of!(FrameResolve, aux), &[0; 4]);
        }
        CHOOSE_KIND if !asked && size >= FrameChoose::SIZE => {
            let k = one[offset_of!(FrameChoose, ckind)] & 0x0f;
            if choose_pick::OBJECT_KINDS >> k & 1 != 0 {
                one[offset_of!(FrameChoose, min)] = 0;
                one[offset_of!(FrameChoose, max)] = 0;
            }
        }
        _ => {}
    }
}

/// Zeroes the saved bytes of every undo record in a mark section (cursor,
/// records, marks): prior bytes can hold a hidden card's identity (a draw
/// under the mark), and a seat view is never rolled back. Record headers
/// stay, so the section still decodes (12 "Redact").
fn blank_marks(sec: &mut [u8]) {
    use gx_state::journal::{CURSOR_BYTES, KEEP_BYTES, region};
    let Some((cur, rec)) = sec.split_at_mut_checked(CURSOR_BYTES) else {
        return;
    };
    let head = cur
        .first_chunk::<4>()
        .map_or(0, |b| u32::from_le_bytes(*b) as usize);
    let mut at = 0usize;
    while at < head {
        let (reg, len) = match rec.get(at..at + 2) {
            Some(&[r, l]) => (r, usize::from(l)),
            _ => return,
        };
        let body = if reg == region::KEEP {
            KEEP_BYTES * len
        } else {
            len.next_multiple_of(8)
        };
        let from = at + gx_state::journal::UndoRec::SIZE;
        if let Some(b) = rec.get_mut(from..from + body) {
            b.fill(0);
        }
        at = from + body;
    }
}
