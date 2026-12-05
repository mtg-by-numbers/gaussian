//! `gx-view::chars`: CR 613 characteristics and signatures, one entry per slot (D9).
//!
//! Design: [06-layers.md](../../../docs/hld/06-layers.md) ("The walk over
//! R", "Started is per effect"); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).
//!
//! A refresh walks the re-derive set R through the layers in order (613.1,
//! 613.4), layer-major: every entry of a layer, in `ce`'s walk order (CDAs
//! first, 613.3; then timestamp, 613.7), is applied to its members in R.
//! R is the slots whose dirty facets meet [`SLOT_INPUTS`]. It is every slot
//! (the full-R fallback) on a first build, when `ce`'s entry set changed,
//! when a dirty slot is the source of an entry that reaches other objects,
//! and while an entry that removes abilities is live (whose sources must be
//! walked for 613.6). An effect that started in an earlier layer keeps
//! applying to the same objects even if its ability is gone (613.6, one
//! started bit per effect id); a static whose ability is gone before its
//! first layer is dormant.
//!
//! Not built: layers 1a, 1b and 3, player and rules effects, and 613.8
//! dependencies beyond layers 2, 4, 6 and 7 ([`dep`]); a pull with an entry in one
//! of them reports [`DeriveError::NotBuilt`]. Text maps are not built either; a
//! face's subtypes are the program's ([`subtypes`]), and an entry holds its own
//! only after a layer-4 change. The `chars` spill pool holds layer 6's granted
//! trigger routines ([`granted`]) and nothing else. Nothing allocates.
//!
//! Keyword bits (02 "Keyword bits"): layer 0 takes the face's printed
//! keywords, layer 6 adds and removes them (`AddKeywords`, `RemoveKeywords`,
//! and `RemoveAll`, which also sets `LOST_ALL`), and keyword counters
//! (CR 122.1b) add theirs at their timestamps within layer 6.

use crate::ce::part::{Op, Part, copy_val, layer};
use crate::ce::{self, flag};
use crate::derive::{
    self, Buffer, DeriveError, Facts, Program, Pull, Refresh, Source, View, ViewId, Work, seat_bit,
};
use gx_state::event::chars_field as cf;
use gx_state::event::facet::{self, FacetSet};
use gx_state::store::d06_layers::{CeEntry, ChEntry};

/// This view's id in derive's dependency order (D4).
pub const ID: ViewId = ViewId::Chars;

/// Store facets `chars` reads per slot: 06's `CHAR_INPUTS` and the status
/// facets its signature copies (`CONTROL_SINCE` owns `status::SICK`, F2).
pub const SLOT_INPUTS: FacetSet = facet::ZONE
    | facet::INCARNATION
    | facet::CHARS_BASE
    | facet::COUNTERS
    | facet::TIMESTAMP
    | facet::ATTACH
    | facet::CONTROLLER
    | facet::OWNER
    | facet::DESIGNATION
    | facet::CE
    | facet::TAPPED
    | facet::PHASING
    | facet::FACE_DOWN
    | facet::COMBAT
    | facet::CONTROL_SINCE
    | facet::STACK;

// gx-state sets the slot's `chars` dirty-summary bit from exactly these facets
// (03 "Incremental behaviour"); keep the two in step at compile time, as
// `OWED_READS` is kept against the specs' slot inputs.
const _: () = assert!(SLOT_INPUTS == gx_state::event::emit::CHARS_READS);

/// Header-level store facets `chars` reads: `SEAT_STATUS` (13-seat-header
/// `left` mask; CR 800.4a, 800.4b: layer-2 control effects ignore a departed
/// seat). Invalidates `chars` on departure/rollback without holding per-seat
/// dirty bits back from `sba_cand`.
pub const HEADER_INPUTS: FacetSet = facet::SEAT_STATUS;

/// Most slots of R the walk lists once; a larger R is read from its set.
const RLIST: usize = 16;

/// Slot-set words the walk holds on its stack for one entry's members: the
/// eight-seat store's S (D17), the largest layout.
const MAX_WORDS: usize = gx_state::store::n8::SET_WORDS;

/// `ChEntry.flags` bits (06-ch-entry.toml).
pub mod ch_flag;

// ---------------------------------------------------------------- signature

/// Signature field bit positions, in 02-signature.toml's field order.
pub mod sig;

mod base;
mod cda;
pub mod chosen;
mod cmdr;
mod codec;
mod colour;
mod copy;
pub mod count;
mod dep;
pub use copy::{ability_face, copies, face_of, printed_face};
#[cfg(debug_assertions)]
#[doc(hidden)]
pub use dep::trial_count;
pub(crate) use dep::{
    reads_colours as dep_reads_colours, reads_keywords as dep_reads_keywords,
    reads_pt as dep_reads_pt, reads_types as dep_reads_types, writes_colours as dep_writes_colours,
    writes_keywords as dep_writes_keywords, writes_pt as dep_writes_pt,
    writes_types as dep_writes_types,
};
mod keyword;
mod level;
pub use level::{casting_active, cda_active, level_of, record_active};
mod granted;
pub(crate) use granted::high_water as granted_high_water;
mod members;
#[cfg(debug_assertions)]
#[doc(hidden)]
pub use members::words_visited;
use members::{counter_pt_pass, seed_walk};
mod patch;
mod protect;
pub use protect::{face_entry, protected_from};
mod rules;
pub use rules::cant_untap;
mod scope;
mod seed;
mod subtype;
mod trace;
use base::base;
pub use cmdr::{commander_of, is_commander};
pub use codec::controller_at;
use codec::put_entry;
pub(crate) use codec::{entry_at, flags_at, grants_at};
pub use colour::colour_byte;
use keyword::keyword_counters_pass;
pub use keyword::{
    PROTECTION_ARG, PROTECTION_CHOSEN, PROTECTION_EVERYTHING, PROTECTION_FILTERED, TOXIC_ARG,
    WARD_ARG, has, kw, protection, with_keywords,
};
use patch::{diff, patch_status};
use seed::seed;
use sig::{field, of as sig_of, set_field};
pub use subtype::{candidate, filter_subtypes, has_subtype, of as subtypes};
pub use trace::{L6Step, has_layer6, layer6_trace};

// ---------------------------------------------------------------- read

/// Slot `slot`'s current entry (pull first). `trig_index`, `repl_index` and
/// `sba_cand`'s object checks read through this and the helpers below.
pub fn get(v: &View<'_>, slot: usize) -> Option<ChEntry> {
    (slot < v.s).then(|| entry_at(v.chars, slot))
}

/// The entry a 48-byte copy holds (an LKI record's `chars_copy`, D17).
pub fn from_bytes(b: &[u8]) -> ChEntry {
    entry_at(b, 0)
}

/// Card type bit of a creature (02-signature bit order).
const CREATURE: u16 = 1 << 3;

/// Whether the object has a power and toughness to read: a noncreature
/// object has none, even with a printed one, until it is a creature (CR
/// 208.3, 208.3a); the layer walk still applies the effects that change them.
fn has_size(e: &ChEntry) -> bool {
    types(e) & CREATURE != 0
}

/// Toughness after layer 7 (CR 613.4; 704.5f, 704.5g read it); 0 for no
/// value (CR 208.5), as for a noncreature object (CR 208.3).
pub fn toughness(v: &View<'_>, slot: usize) -> Option<i16> {
    get(v, slot).map(|e| if has_size(&e) { e.toughness } else { 0 })
}

/// Power after layer 7; 0 for no value (CR 208.5, 208.3).
pub fn power(v: &View<'_>, slot: usize) -> Option<i16> {
    get(v, slot).map(|e| if has_size(&e) { e.power } else { 0 })
}

/// Card types after layer 4 (02-signature bit order).
pub fn types(e: &ChEntry) -> u16 {
    field(sig_of(e), sig::TYPES, 16) as u16
}

/// Signature status bits (02-signature `status`: bit 13 card, bit 14 permanent).
pub fn status(e: &ChEntry) -> u16 {
    field(sig_of(e), sig::STATUS, 16) as u16
}

/// Colours after layer 5.
pub fn colours(e: &ChEntry) -> u8 {
    field(sig_of(e), sig::COLOURS, 8) as u8
}

/// Keywords after layer 6 (48 bits).
pub fn keywords(e: &ChEntry) -> u64 {
    field(sig_of(e), sig::KEYWORDS, 48)
}

/// The (epoch, `gen`) pair a reader keeps to tell whether a slot changed (06 "Data").
pub fn version(v: &View<'_>, slot: usize) -> (u32, u16) {
    let g = get(v, slot).map_or(0, |e| e.r#gen);
    (v.view_generation(derive::CHARS_EPOCH), g)
}

/// Pulls `chars` current (and `ce` before it).
pub fn pull<G, D, P, W>(g: &G, d: &mut D, p: &P, w: &mut W) -> Result<Pull, DeriveError>
where
    G: Source + ?Sized,
    D: Buffer + ?Sized,
    P: Program,
    W: Work + ?Sized,
{
    derive::pull(g, d, p, w, ID)
}

// ---------------------------------------------------------------- walk

/// Who controls effect `e` (the record's controller, or the source's chars controller).
fn effect_controller(f: &Facts<'_>, walk: &[ChEntry], e: &CeEntry) -> u8 {
    if e.record != ce::NO_RECORD {
        return f.ce.get(e.record as usize).map_or(0, |r| r.controller());
    }
    let src = e.src as u16 as usize;
    walk.get(src).map_or(0, |w| w.controller())
}

struct Walk<'w, 'f> {
    f: &'w Facts<'f>,
    prog: &'w dyn Program,
    walk: &'w mut [ChEntry],
    started: &'w mut [u32],
    sets: &'w mut [u32],
    /// Slot-set words below `derived`'s slot high-water mark
    /// (`stride.min(high().div_ceil(32))`), bounding every member scan.
    words: usize,
    /// Full `S/32` stride of fixed sets in `sets` and locked sets in `f.locked`.
    stride: usize,
    /// Effect ids holding a fixed member set, by set index - 1.
    fixed: [u16; 63],
    nfixed: usize,
    /// Whether any static's scope carries a program filter, read once per
    /// walk (06 "Static scopes").
    pfs: bool,
    /// Effects whose multi-part condition failed at its first layer, so no
    /// later part applies (CR 611.3a, 613.6).
    declined: [u16; 16],
    ndeclined: usize,
    /// Layer-6 grant records this walk makes, in walk order (06 "Granted
    /// abilities"): word 0 is the count. A full table is a counted capacity
    /// stall.
    grants: &'w mut [u32],
    /// The last source whose chosen marks a program filter read, and its
    /// marks: the links pool does not change during a walk, so one lookup per
    /// source serves every slot its scope tests (CR 607.2).
    chosen_memo: core::cell::Cell<Option<(u32, chosen::Marks)>>,
    /// The battlefield segment's slots as a set, built once per walk: the
    /// only slots a filtered scope can reach (CR 611.3a).
    bf: [u32; MAX_WORDS],
    /// The layer-6 trace ([`layer6_trace`]): the slot whose membership each
    /// applied layer-6 entry reports, and where it reports it. `None` on
    /// every refresh path.
    visit: Option<(usize, &'w mut dyn FnMut(L6Step))>,
}

impl Walk<'_, '_> {
    fn fixed_set(&self, effect: u16) -> Option<usize> {
        self.fixed
            .get(..self.nfixed)?
            .iter()
            .position(|&x| x == effect)
            .map(|i| i + 1)
    }

    /// Applies `e` to its members in R. More than 63 started multi-part
    /// effects is a capacity stall (06 "Cost and allocation", F7).
    fn apply_entry(&mut self, e: &CeEntry, mem_buf: &mut [u32]) -> Result<(), DeriveError> {
        let Some(mut p) = ce::part_of(self.prog, e.routine, e.part) else {
            return Ok(());
        };
        // CR 122.1j: the hone effect is +1/+0 per counter; the build carries
        // the count in `value` and the part reads it as its first register.
        let hone = e.routine == ce::BUILTIN_HONE_ROUTINE;
        p.from_regs |= hone;
        if !self.live(e) {
            self.note_declined(e)?;
            return Ok(());
        }
        let started = derive::has(self.started, e.effect as usize);
        let fixed = started.then(|| self.fixed_set(e.effect)).flatten();
        let record_new = !started && e.flags & flag::MULTI != 0;
        if record_new && self.nfixed >= self.fixed.len() {
            return Err(DeriveError::Capacity(ID));
        }
        let w = self.words;
        let mem = mem_buf.get_mut(..w).ok_or(DeriveError::Mismatch)?;
        mem.fill(0);
        self.members(e, &p, fixed, mem);
        if record_new {
            let k = self.nfixed + 1;
            let stride = self.stride;
            let dst = self
                .sets
                .get_mut(k * stride..k * stride + w)
                .ok_or(DeriveError::Mismatch)?;
            dst.copy_from_slice(mem);
            if let Some(slot) = self.fixed.get_mut(self.nfixed) {
                *slot = e.effect;
            }
            self.nfixed += 1;
        }
        // One branch per entry, not per member: the trace reports a layer-6
        // entry once, with the member set the walk fixed for it (613.6).
        if e.layer == layer::L6
            && let Some((target, visit)) = self.visit.as_mut()
        {
            visit(L6Step {
                op: p.op,
                arg: p.arg,
                reaches: derive::has(mem, *target),
            });
        }
        let ctl = effect_controller(self.f, self.walk, e);
        if p.op.is_pt_count() {
            self.apply_mod_pt_count(&p, mem, ctl, e);
            derive::put(self.started, e.effect as usize, true);
            return Ok(());
        }
        let regs = if hone {
            Some([e.value, 0, 0])
        } else {
            (e.record != ce::NO_RECORD)
                .then(|| self.f.ce.get(e.record as usize).map(|r| r.regs))
                .flatten()
        };
        // CR 113.10, 613.1f: layer 6's one grant op and its removal, decided
        // once per entry so a member loop over any other entry pays one test.
        // None is a removal (113.10b); the recording stays out of `apply`, so
        // the trial apply (`chars::dep`) never acts on it.
        let grants = match p.op {
            Op::GrantTrigger => Some(Some(p.arg as u16)),
            Op::RemoveAll => Some(None),
            _ => None,
        };
        for o in derive::members(mem) {
            // CR 613.1d, 607.2: a layer-4 "is the chosen type" part adds what
            // its source chose; a source with no mark adds nothing.
            let Some((x, resolved)) = self.walk.get_mut(o).zip(chosen::part_of(self.f, e.src, &p))
            else {
                continue;
            };
            let p = &resolved;
            match (p.op, regs) {
                (Op::Copy, Some(r)) => copy::apply(self.prog, x, copy_val::from_regs(r)),
                (Op::Copy, None) => {}
                (Op::SetTypes | Op::RemoveTypes, _) => {
                    apply(p, x, (ctl, self.f.left), regs);
                    subtype::retain_fitting(self.prog, x, types(x));
                }
                (op, _) if subtype::is_op(op) => {
                    subtype::apply(self.prog, x, p)?;
                }
                _ => apply(p, x, (ctl, self.f.left), regs),
            }
            // In this member's walk order, so a grant applied after a
            // removal stays and one before it is dropped (113.10b, 113.10c).
            match grants {
                Some(Some(routine)) => granted::grant(self.grants, o, routine)?,
                Some(None) => granted::revoke(self.grants, o),
                None => {}
            }
        }
        derive::put(self.started, e.effect as usize, true);
        Ok(())
    }
}

fn apply(p: &Part, x: &mut ChEntry, (ctl, left): (u8, u8), regs: Option<[i16; 3]>) {
    let (pp, tt) = match (p.from_regs, regs) {
        (true, Some(r)) => (r[0], r[1]),
        _ => (p.p, p.t),
    };
    let mut s = sig_of(x);
    let types = field(s, sig::TYPES, 16);
    let col = field(s, sig::COLOURS, 8);
    let kw = field(s, sig::KEYWORDS, 48);
    match p.op {
        Op::Control => {
            let seat = match (p.arg, p.from_regs, regs) {
                (_, true, Some(r)) => r[0] as u8,
                (Part::EFFECT_CONTROLLER, _, _) => ctl,
                (a, _, _) => a as u8,
            };
            // CR 800.4a, 800.4b: a control effect for a departed seat changes
            // nothing; keep the prior layer-2 controller.
            if left & seat_bit(seat as usize) != 0 {
                return;
            }
            x.set_controller(seat);
            set_field(&mut s, sig::CTL, 8, seat_bit(seat as usize) as u64);
        }
        Op::AddTypes => {
            let t = field(s, sig::TYPES, 24) | p.arg;
            set_field(&mut s, sig::TYPES, 24, t);
        }
        Op::SetTypes => set_field(&mut s, sig::TYPES, 16, p.arg),
        Op::RemoveTypes => set_field(&mut s, sig::TYPES, 16, types & !p.arg),
        Op::AddColors => set_field(&mut s, sig::COLOURS, 8, colour_byte(col | p.arg)),
        Op::SetColors => set_field(&mut s, sig::COLOURS, 8, colour_byte(p.arg)),
        // Protection's quality rides in `arg` bits 48 to 55 (702.16a).
        Op::AddKeywords => {
            set_field(&mut s, sig::KEYWORDS, 48, kw | p.arg);
            if p.arg & self::kw::PROTECTION != 0 {
                x.protection |= (p.arg >> PROTECTION_ARG) as u8;
            }
        }
        Op::RemoveKeywords => {
            // CR 702.11e: losing hexproof also loses every "hexproof from [quality]".
            let drop = if p.arg & self::kw::HEXPROOF != 0 {
                p.arg | self::kw::HEXPROOF_FROM
            } else {
                p.arg
            };
            set_field(&mut s, sig::KEYWORDS, 48, kw & !drop);
            if p.arg & self::kw::PROTECTION != 0 {
                x.protection = 0;
            }
        }
        Op::RemoveAll => {
            x.protection = 0;
            set_field(&mut s, sig::KEYWORDS, 48, 0);
            x.flags |= ch_flag::LOST_ALL;
        }
        Op::SetPt => (x.power, x.toughness) = (pp, tt),
        Op::SetPower => x.power = pp,
        Op::SetToughness => x.toughness = tt,
        Op::ModPt => {
            x.power = x.power.saturating_add(pp);
            x.toughness = x.toughness.saturating_add(tt);
        }
        // CR 613.4c, 613.8b: each side doubles the value the walk holds for
        // this object, including what the earlier 7c effects made it.
        Op::Double => {
            x.power = x.power.saturating_mul(2);
            x.toughness = x.toughness.saturating_mul(2);
        }
        Op::Switch => (x.power, x.toughness) = (x.toughness, x.power),
        // Rules effects: the object's rule bits (CR 613.11).
        Op::Rule => rules::apply(p, x, &mut s),
        // Sublayer 1a and the subtype parts read the program; never here.
        _ => {}
    }
    x.signature = s.to_le_bytes();
}

/// Writes `work` as slot `si`'s entry when it differs; bumps `gen` and the
/// epoch on a wrap (06 "Data", D11). Returns whether a chars field changed
/// (a status-only change, a tap, returns false).
fn commit(r: &mut Refresh<'_, '_, '_>, si: usize, work: &ChEntry) -> bool {
    // A full refresh rebuilds from zero: no prior bytes carry over (F13, D11).
    let old = if r.full {
        ChEntry::ZERO
    } else {
        // The committed bytes, compared before they are decoded: the codec
        // is a bijection on the 48 bytes (every byte is one field's), so
        // equal encodings are equal entries, and an unchanged entry (most
        // of a wide walk's members) decodes nothing.
        let at = ChEntry::SIZE * si;
        let old_b = r
            .parts
            .chars
            .get(at..)
            .and_then(|b| b.first_chunk::<{ ChEntry::SIZE }>())
            .copied()
            .unwrap_or([0; ChEntry::SIZE]);
        let mut same = *work;
        let u16_of = |i: usize| {
            old_b
                .get(i..)
                .and_then(|b| b.first_chunk::<2>())
                .map_or(0, |b| u16::from_le_bytes(*b))
        };
        same.r#gen = u16_of(core::mem::offset_of!(ChEntry, r#gen));
        same.changed = u16_of(core::mem::offset_of!(ChEntry, changed));
        if codec::encode(&same) == old_b {
            return false;
        }
        codec::decode(&old_b)
    };
    let mut new = *work;
    new.r#gen = old.r#gen;
    new.changed = old.changed;
    let changed = diff(&old, &new);
    let moved = changed != 0;
    let (g, wrapped) = old.r#gen.overflowing_add(1);
    new.r#gen = if wrapped { 0 } else { g };
    new.changed = changed;
    if wrapped {
        r.parts.dr.bump_view(derive::CHARS_EPOCH);
    }
    put_entry(r.parts.chars, si, &new);
    // A chars field moved: `sba_cand` re-tests the slot (09); a status-only
    // change (a tap) moves none.
    if moved && !r.full {
        r.parts.dr.set_chars_moved(si);
    }
    // The indexes read `LOST_ALL` and the copy value (which face's
    // abilities, `ability_face`): a slot whose either moved is owed to both
    // (06 "Incremental behaviour"). A refresh from zero owes every slot.
    if (old.flags ^ new.flags) & ch_flag::LOST_ALL != 0 || old.copy != new.copy {
        for which in 0..gx_state::event::emit::OWED_VIEWS {
            r.parts.dr.set_owed(which, si);
        }
    }
    moved
}

/// Refreshes `chars` over R (06 "The walk over R"). Returns |R|.
pub(crate) fn refresh(r: &mut Refresh<'_, '_, '_>) -> Result<u32, DeriveError> {
    let n_entries = ce::count_raw(r.parts.ce_orders);
    let unbuilt = (0..n_entries).any(|i| !layer::built(ce::layer_at(r.parts.ce_entries, i)));
    if unbuilt {
        return Err(DeriveError::NotBuilt(ID));
    }
    // `CHANGED` is cleared only once the walk succeeds, so a failed walk
    // retries in full (F18).
    let changed = ce::changed(r.parts.ce_orders);
    let full = r.full || ce::wide(r.parts.ce_orders);
    let seeded = seed(r, full);
    let all = seeded.all;
    if r.full {
        // Rebuilt from zero: every entry may differ from what `sba_cand` read.
        r.parts.dr.set_all_chars_moved();
        for which in 0..gx_state::event::emit::OWED_VIEWS {
            r.parts.dr.set_all_owed(which);
        }
    }
    let s = r.parts.dr.s;
    let words = s / 32;
    if let Some(n) = r.work.grants.first_mut() {
        *n = 0;
    }
    let mut count = 0;
    for &si in seeded.patch.iter().take(seeded.patches) {
        patch_status(r, usize::from(si));
        count += 1;
    }
    let mut moved = r.full;
    // R empty: a status-only change, or an entry added with nothing to reach.
    if seeded.nonempty {
        // Does the pool hold a granted chain? A game with no grant reads this
        // one word and then touches neither the pool nor a slot's link (06
        // "Granted abilities").
        let pool = granted::high_water(r.parts.chars_spill) != 0;
        let keep_links = pool && !r.full;
        let hi = r.parts.dr.high();
        let r_words = words.min(hi.div_ceil(32));
        count += seed_walk(r, n_entries, r_words, hi, seeded.counted);
        if n_entries != 0 {
            r.work.started.fill(0);
        }
        let list = seeded.list.get(..seeded.listed).unwrap_or(&[]);
        walk_layers(r, n_entries, words, r_words, list, None)?;
        if changed {
            ce::take_changed(r.parts.ce_orders, s);
        }
        // R's members are below `derived`'s mark (REVIEW F23).
        for k in 0..r_words {
            let word = r.work.sets.get(k).copied().unwrap_or(0);
            for si in derive::members(&[word]).map(|b| 32 * k + b) {
                let mut w = r.work.walk.get(si).copied().unwrap_or(ChEntry::ZERO);
                // The pool link is layer 6's cache, rewritten by
                // `granted::commit` right after this loop: keep the committed
                // one, so that rewrite can tell an unchanged list from a
                // changed one and nothing here writes a stale link as new. A
                // refresh from zero carries nothing over (F13, D11).
                if keep_links {
                    let (head, count) = grants_at(r.parts.chars, si);
                    w.spill = head;
                    w.granted = count;
                }
                moved |= commit(r, si, &w);
                if !all {
                    r.parts.dr.take_slot(si, r.take_slot);
                }
            }
        }
        moved |= granted::after_commit(r, pool)?;
    } else if changed {
        ce::take_changed(r.parts.ce_orders, s);
    }
    if all {
        // R was every slot: take over the `chars` dirty summary in one pass
        // (the set of slots `chars` has something to read in, 06
        // "Incremental behaviour").
        r.parts.dr.take_chars_slots(r.take_slot);
    }
    // Dependents stamp the output generation (derive::CHARS_OUT): bumped
    // only when some entry's chars field moved.
    if moved {
        r.parts.dr.bump_view(derive::CHARS_OUT);
    }
    Ok(count)
}

/// Small per-walk member buffer cap (up to 256 live slots) to avoid zeroing
/// all `MAX_WORDS` (160 bytes) when `r_words` is small.
const SMALL_WORDS: usize = 8;

fn walk_layers<'a>(
    r: &'a mut Refresh<'_, '_, '_>,
    n_entries: usize,
    stride: usize,
    r_words: usize,
    _rlist: &[u16],
    visit: Option<(usize, &'a mut dyn FnMut(L6Step))>,
) -> Result<(), DeriveError> {
    // No `ce` entries: only layer 6's keyword counters and layer 7c's P/T
    // counters can apply, without zeroing `Walk.fixed` or a member buffer.
    if n_entries == 0 {
        let set = r.work.sets.get(..r_words).unwrap_or(&[]);
        keyword_counters_pass(r.facts, r.work.walk, set, 0, u32::MAX);
        counter_pt_pass(r.facts, r.work.walk, set);
        return Ok(());
    }
    let mut w = Walk {
        f: r.facts,
        prog: r.prog,
        walk: &mut *r.work.walk,
        started: &mut *r.work.started,
        sets: &mut *r.work.sets,
        words: r_words,
        stride,
        fixed: [0; 63],
        nfixed: 0,
        pfs: r.prog.has_part_filters(),
        declined: [0; 16],
        ndeclined: 0,
        grants: &mut *r.work.grants,
        chosen_memo: core::cell::Cell::new(None),
        bf: [0; MAX_WORDS],
        visit,
    };
    {
        let f = r.facts;
        let field = gx_state::zone::battlefield(f.n);
        for &si in gx_state::zone::segment(f.order, f.zones, f.index, field) {
            if usize::from(si) < 32 * r_words {
                derive::put(&mut w.bf, usize::from(si), true);
            }
        }
    }
    if r_words <= SMALL_WORDS {
        let mut small = [0u32; SMALL_WORDS];
        walk_entries(
            &mut w,
            r.parts.ce_orders,
            r.parts.ce_entries,
            n_entries,
            &mut small,
        )
    } else {
        let mut big = [0u32; MAX_WORDS];
        walk_entries(
            &mut w,
            r.parts.ce_orders,
            r.parts.ce_entries,
            n_entries,
            &mut big,
        )
    }
}

/// Runs the walk a from-zero refresh runs over the work buffers, reporting
/// every applied layer-6 entry to `visit` and committing nothing: no `chars`
/// byte, no dirty bit and no generation moves. The full seed puts every slot
/// below `derived`'s mark in R, so nothing the walk reads is a committed
/// entry of a slot the seed left alone. [`layer6_trace`] wraps it.
pub(super) fn trace_walk(
    r: &mut Refresh<'_, '_, '_>,
    target: usize,
    visit: &mut dyn FnMut(L6Step),
) -> Result<(), DeriveError> {
    let n_entries = ce::count_raw(r.parts.ce_orders);
    if let Some(n) = r.work.grants.first_mut() {
        *n = 0;
    }
    let seeded = seed(r, true);
    if !seeded.nonempty {
        return Ok(());
    }
    let words = r.parts.dr.s / 32;
    let hi = r.parts.dr.high();
    let r_words = words.min(hi.div_ceil(32));
    seed_walk(r, n_entries, r_words, hi, seeded.counted);
    if n_entries != 0 {
        r.work.started.fill(0);
    }
    walk_layers(r, n_entries, words, r_words, &[], Some((target, visit)))
}

fn walk_entries(
    w: &mut Walk<'_, '_>,
    ce_orders: &[u8],
    ce_entries: &[u8],
    n_entries: usize,
    mem: &mut [u32],
) -> Result<(), DeriveError> {
    // Entries are in walk order, layer first (`ce` sorts them), so each
    // layer's entries are one run and one sweep decodes each entry once.
    // Sublayer 1a (CR 613.2a): copy entries sort first, in timestamp order
    // (613.7); that pass stops at the first entry of a later layer.
    let mut next = 0;
    while next < n_entries && ce::layer_at(ce_entries, next) == layer::L1A {
        let at = CeEntry::SIZE * next;
        let e = ce::entry_from_bytes(ce_entries.get(at..).unwrap_or(&[]));
        next += 1;
        w.apply_entry(&e, mem)?;
    }
    let dep_mask = ce::special(ce_orders) & dep::MASK;
    let dep_layers = if dep_mask == 0 {
        0
    } else {
        dep::layers(dep_mask)
    };
    for l in layer::WALK {
        // Keyword counters are layer-6 effects at their own timestamps (CR
        // 613.1f, 613.7c): those older than an entry apply before it.
        let mut kw_from = 0u32;
        // Characteristic-defining abilities of layers 4, 5 and 7a go first
        // within their layer (CR 613.3).
        if matches!(l, layer::L4 | layer::L5 | layer::L7A) {
            cda::apply(w, l);
        }
        // CR 613.8a: layer dependency order when `ce`'s header flags a pair.
        if dep_layers != 0 && dep_layers & (1u16 << l) != 0 {
            next = dep::order(w, l, ce_entries, (next, n_entries), &mut kw_from, mem)?;
        }
        while next < n_entries && ce::layer_at(ce_entries, next) <= l {
            let at = CeEntry::SIZE * next;
            let e = ce::entry_from_bytes(ce_entries.get(at..).unwrap_or(&[]));
            next += 1;
            // CDAs apply first whatever their timestamps (CR 613.3), so
            // only a non-CDA entry moves the counters' window (F14).
            if l == layer::L6 && e.flags & ce::flag::CDA == 0 {
                w.keyword_counters(kw_from, e.ts);
                kw_from = kw_from.max(e.ts);
            }
            w.apply_entry(&e, mem)?;
        }
        if l == layer::L6 {
            w.keyword_counters(kw_from, u32::MAX);
        }
        if l == layer::L7C {
            w.counter_pt();
        }
    }
    // Rules effects, after the last layer (CR 613.11): the last sweep, over
    // the rule entries only, when the program has a rule.
    if w.prog.has_rules() {
        while next < n_entries {
            let at = CeEntry::SIZE * next;
            let e = ce::entry_from_bytes(ce_entries.get(at..).unwrap_or(&[]));
            next += 1;
            w.apply_entry(&e, mem)?;
        }
    }
    Ok(())
}
