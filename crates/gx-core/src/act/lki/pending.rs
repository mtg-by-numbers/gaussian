//! Pre-batch source-LKI snapshots for live pending triggers whose source
//! leaves its zone or phases out before `TriggerPut` runs (CR 603.3, 608.2h, 702.26b, 702.33d).

use gx_state::event::emit::{
    NO_LKI, Regions, TRIG_LKI_WORDS, bytes_to_words, image_renewed, lki_to_bytes, pending_lki,
};
use gx_state::event::{EmitStore, Event, EventKind as K, emit};
use gx_state::journal::{FullLog, Journal};
use gx_state::store::ObjRef;
use gx_state::store::d01_store_identity_zones::Lki;
use gx_state::store::d08_triggers::Pending;
use gx_state::zone;
use gx_view::ce::part::Program;

use super::target::Packed;
use super::{MAX_SNAPS, canon_chars};
use crate::act::ActError;
use crate::replace::ReplError;

/// The staged words of a source image: the 36-word `Lki` image, then the
/// departing object's facts word when it has one (D-ARCH1).
pub(super) type LkiWords = [u16; TRIG_LKI_WORDS + gx_state::facts::WORDS];

/// One staged source image, shared by every pending row of that source (CR
/// 603.3, 608.2h, 702.33d).
#[derive(Clone, Copy)]
pub(in crate::act) struct PendingImage {
    pub(super) lki_words: LkiWords,
    /// Whether the words carry the source's facts word (D-ARCH1).
    pub(super) facts: bool,
    /// Whether an ability of the source that waits reads what it is attacking (CR 608.2h).
    pub(super) attacked: bool,
}

impl PendingImage {
    pub(super) const fn new(lki_words: LkiWords, facts: bool, attacked: bool) -> Self {
        Self {
            lki_words,
            facts,
            attacked,
        }
    }

    pub(super) const ZERO: Self = Self {
        lki_words: [0; TRIG_LKI_WORDS + gx_state::facts::WORDS],
        facts: false,
        attacked: false,
    };
}

/// One pending trigger row whose source is about to leave its zone before
/// `TriggerPut`, naming its source's staged image by index.
#[derive(Clone, Copy)]
pub(in crate::act) struct PendingSnap {
    row: u16,
    image: u8,
}

impl PendingSnap {
    pub(super) const ZERO: Self = Self { row: 0, image: 0 };
}

/// The collected pending-trigger staging: at most `MAX_SNAPS` source images
/// (one per moved source) and one row entry per pending trigger.
#[derive(Clone, Copy)]
pub(in crate::act) struct PendingSnaps<'a> {
    pub(super) rows: &'a [PendingSnap],
    pub(super) images: &'a [PendingImage],
}

impl PendingSnaps<'_> {
    pub(super) const EMPTY: Self = Self {
        rows: &[],
        images: &[],
    };
}

/// Whether any pending row in `0..pending_len` is currently in use.
#[inline]
pub(super) fn has_pending(pending_len: usize, pending_free: &[u32]) -> bool {
    let full = pending_len / 32;
    if pending_free
        .get(..full)
        .is_some_and(|w| w.iter().any(|&x| x != u32::MAX))
    {
        return true;
    }
    let rem = pending_len % 32;
    rem != 0
        && pending_free
            .get(full)
            .is_some_and(|&x| x != (1u32 << rem) - 1)
}

/// Used row indices of `pending` (`0..len`) from its free bitmask.
pub(super) fn used_pending(pending_free: &[u32], len: usize) -> impl Iterator<Item = usize> + '_ {
    pending_free
        .iter()
        .enumerate()
        .flat_map(|(wi, &w)| {
            let mut m = !w;
            core::iter::from_fn(move || {
                if m == 0 {
                    return None;
                }
                let bit = m.trailing_zeros() as usize;
                m &= m - 1;
                Some(32 * wi + bit)
            })
        })
        .take_while(move |&row| row < len)
}

/// Whether the pending trigger `p` is of `src` and holds no row of it, or one that a new image takes the place
/// of ([`image_renewed`]).
fn awaits<B: ?Sized>(r: &Regions<'_, B>, p: &Pending, src: u32) -> bool {
    p.source == src
        && (p.source_lki == NO_LKI
            || (r.lki.get(usize::from(p.source_lki)))
                .is_some_and(|l| image_renewed(r.slots, l, ObjRef::from_u32(src))))
}

/// The live pending triggers that [await](awaits) a row of `src`.
pub(super) fn pending_awaiting<B: ?Sized>(
    r: &Regions<'_, B>,
    src: u32,
) -> impl Iterator<Item = usize> {
    used_pending(r.pending_free, r.pending.len())
        .filter(move |&row| r.pending.get(row).is_some_and(|p| awaits(r, p, src)))
}

/// Builds the staged 36-word `Lki` image of departing object `p` before
/// `ZoneMove` `ev` runs, with canonical `chars` bytes (CR 603.3, 608.2h,
/// 702.33d). The image is 64 bytes: a facts word travels beside it, never in
/// it (D-ARCH1).
pub(super) fn pack_image(ev: &Event, p: &Packed<'_>) -> [u16; TRIG_LKI_WORDS] {
    let mut rec = Lki::ZERO;
    rec.old = ev.a;
    rec.from = p.slot.zone;
    if ev.event_kind() == Some(K::PopStack) {
        rec.to = zone::NONE;
        rec.new_ref = ObjRef::NONE.to_u32();
    } else if super::group::phases_out(ev) {
        rec.to = rec.from; // It goes to no other zone and is the same object (CR 702.26d).
        rec.new_ref = ObjRef::NONE.to_u32();
    } else {
        rec.to = zone::unpack_dest(ev.c()).0;
        rec.new_ref = ObjRef {
            slot: p.si,
            incarnation: zone::next_incarnation(p.slot.incarnation),
        }
        .to_u32();
    }
    rec.bits_owner = p.slot.bits_owner;
    rec.attached = p.host;
    rec.chars_copy.copy_from_slice(p.raw);
    canon_chars(&mut rec.chars_copy, p.kept);
    rec.set_controller(p.ctl);
    let mut lki_words = [0u16; TRIG_LKI_WORDS];
    bytes_to_words(&lki_to_bytes(&rec), &mut lki_words);
    lki_words
}

/// [`pack_image`] followed by the departing object's facts word when it has
/// one (D-ARCH1): reports whether the words carry it, so the row's cause bit
/// says so.
pub(super) fn pack_pending_lki(ev: &Event, p: &Packed<'_>) -> (LkiWords, bool) {
    let mut words = [0u16; TRIG_LKI_WORDS + gx_state::facts::WORDS];
    words[..TRIG_LKI_WORDS].copy_from_slice(&pack_image(ev, p));
    words[TRIG_LKI_WORDS..].copy_from_slice(&gx_state::facts::to_words(p.facts));
    (words, p.facts != 0)
}

/// The staging arrays [`record_pending`] fills.
pub(in crate::act) struct PendingStage {
    images: [PendingImage; MAX_SNAPS],
    ni: usize,
    rows: [PendingSnap; gx_state::store::n8::PENDING_ROWS],
    n: usize,
}

impl PendingStage {
    pub(super) const NEW: Self = Self {
        images: [PendingImage::ZERO; MAX_SNAPS],
        ni: 0,
        rows: [PendingSnap::ZERO; gx_state::store::n8::PENDING_ROWS],
        n: 0,
    };

    /// The collected rows and images.
    pub(super) fn view(&self) -> PendingSnaps<'_> {
        PendingSnaps {
            rows: self.rows.get(..self.n).unwrap_or(&[]),
            images: self.images.get(..self.ni).unwrap_or(&[]),
        }
    }
}

/// Appends one image for a departing object and one row entry for each of `rows`, the
/// pending rows awaiting it ([`pending_awaiting`]). The image is kept once per source, not once
/// per trigger. [`ReplError::Staging`]: `st` has no room for them all, and the caller captures the source again
/// on its own ([`rest`](super::rest)).
pub(super) fn record_pending(
    rows: impl Iterator<Item = usize>,
    image: PendingImage,
    st: &mut PendingStage,
) -> Result<(), ReplError> {
    let PendingStage {
        images,
        ni,
        rows: out,
        n,
    } = st;
    let mut at = None;
    for row in rows {
        let row_u16 = row as u16;
        if out
            .get(..*n)
            .is_some_and(|s| s.iter().any(|x| x.row == row_u16))
        {
            continue;
        }
        let idx = match at {
            Some(i) => i,
            None => {
                let dst = images.get_mut(*ni).ok_or(ReplError::Staging)?;
                *dst = image;
                *ni += 1;
                *ni - 1
            }
        };
        at = Some(idx);
        let dst = out.get_mut(*n).ok_or(ReplError::Staging)?;
        *dst = PendingSnap {
            row: row_u16,
            image: idx as u8,
        };
        *n += 1;
    }
    Ok(())
}

/// What some ability of the game asks of an object that left, which is kept only then (CR 608.2h).
#[derive(Clone, Copy)]
pub(super) struct Asks {
    /// What fought it (`rare::FOUGHT`).
    pub(super) fought: bool,
    /// The stickers on it ([`Program::counts_stickers`]).
    pub(super) stickers: bool,
}

impl Asks {
    /// What the abilities of `prog` ask.
    pub(super) fn of(prog: &dyn Program) -> Self {
        Self {
            fought: prog.rare() & gx_prog::rare::FOUGHT != 0,
            stickers: prog.has_stickers() && prog.counts_stickers(),
        }
    }
}

/// Emits `PendingLki` for every captured pending-trigger row inside the
/// batch's undo guard, before the batch's `ZoneMove` rows run.
pub(super) fn emit_pending_snaps<J: Journal, L: FullLog + ?Sized, G: EmitStore + ?Sized>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    pending: PendingSnaps<'_>,
    (asks, batch): (Asks, u16),
) -> Result<(), ActError> {
    for ps in pending.rows {
        let Some(img) = pending.images.get(usize::from(ps.image)) else {
            continue;
        };
        let ev = Event::new(K::PendingLki, batch)
            .with_c(u32::from(ps.row))
            .with_cause(
                if img.facts { pending_lki::FACTS } else { 0 }
                    | if img.attacked {
                        pending_lki::ATTACKED
                    } else {
                        0
                    }
                    | if asks.fought { pending_lki::FOUGHT } else { 0 }
                    | if asks.stickers {
                        pending_lki::STICKERS
                    } else {
                        0
                    },
            );
        let n = TRIG_LKI_WORDS + if img.facts { gx_state::facts::WORDS } else { 0 };
        let words = img.lki_words.get(..n).unwrap_or(&img.lki_words);
        emit::<J, L, G>(g, d, log, &ev, words).map_err(|err| ActError::Emit { row: 0, err })?;
    }
    Ok(())
}
