//! `gx-core::act::entering::copying`: "you may have it enter as a copy of a permanent on the
//! battlefield", or of a card in a graveyard (CR 614.1c, 614.12, 614.12a, 616.1c, 707.2, 707.5, 707.6).
//!
//! A face whose [`Entry::copies`](gx_prog::enter::Entry::copies) is set stages one
//! [`ENTRY_COPY_LINK`](crate::chosen::ENTRY_COPY_LINK) mark row after its move and nothing else of
//! its own entry: the question comes first, in the `Replace` frame's read-ahead stage, before any
//! other replacement runs (CR 616.1c). The chosen permanent is a choice, not a target. Only a
//! permanent already on the battlefield passes: neither the entering object nor one that enters
//! in the same batch. A card in a graveyard is one there now, before the batch moves anything
//! (CR 614.12a), and the copy has what is printed on it.
//!
//! The answer is the chosen permanent's slot plus 1, or 0 for none. [`restage`] then takes the mark
//! out of the batch and stages the entry as the permanent would have it: the entry of the card and
//! face the chosen permanent's copiable values name (what that card does as it enters happens now,
//! and the printed card's entry does not; CR 614.12, 707.6), or the printed entry for none. With a
//! permanent chosen it also stages one layer-1a record in the same batch (`CeAdd` of
//! [`BUILTIN_ENTRY_COPY_ROUTINE`]), scoped to the object the move makes and lasting while it is on
//! the battlefield, so whatever watches the entry already sees the copied card (CR 603.6a, 614.12).
//! A copied card that itself may enter as a copy is asked again with a fresh mark (CR 707.5): the
//! answers so far are a [`Chain`], which bounds the asks; only the last one's record is emitted.
//! The copiable values are the chosen permanent's `chars` entry's `copy`: an earlier copy and its
//! exceptions are in it, counters, size effects and its choices are not (CR 707.2, 707.9b).
//!
//! Cost: nothing unless the program has an entry that may copy and a move enters with it.

use gx_prog::enter::{Entry, With, flags};
use gx_state::event::emit::patch::{PatchBody, patch_body_to_words, patch_from_row, patch_row};
use gx_state::event::emit::{
    CE_ADD_MADE, PATCH_WORDS, RECORD_WORDS, ce_flag, dur, record_from_words, record_to_words,
};
use gx_state::event::{EmitStore, Event, EventKind as K, stack_word};
use gx_state::journal::{FullLog, Journal};
use gx_state::store::ObjRef;
use gx_state::store::d06_layers::CeRecord;
use gx_state::store::d11_copy_faces::Patch;
use gx_state::zone::{self, status};
use gx_view::ce::BUILTIN_ENTRY_COPY_ROUTINE;
use gx_view::ce::part::{copy_val, layer};
use gx_view::chars;
use gx_view::derive::{Buffer, Program, PullCx, Source, ViewId};

use super::aura::Outcome;
use super::{chosen, grant, insert, own};
use crate::chosen::ENTRY_COPY_LINK;
use crate::replace::{ReplError, Rows};

/// The staged mark of a move that may enter as a copy: asked before anything else.
pub(super) fn stage_mark(
    rows: &mut Rows<'_>,
    at: usize,
    (batch, me): (u16, u32),
) -> Result<usize, ReplError> {
    insert(rows, at, chosen::mark_row(batch, me, ENTRY_COPY_LINK))?;
    Ok(at + 1)
}

/// Wrong engine `entry-copy-after-the-triggers` is on (debug builds only).
fn late_record() -> bool {
    gx_state::mutant::on("entry-copy-after-the-triggers")
}

/// Wrong engine `entry-copy-takes-the-pump` is on (debug builds only).
fn pumped() -> bool {
    gx_state::mutant::on("entry-copy-takes-the-pump")
}

/// The bit of a mark's answer that says its entry is staged (only a wrong engine keeps the mark).
const STAGED: u16 = 0x8000;

/// Whether `ev` is a mark of this kind that its controller has answered and that is not staged.
fn answered(ev: &Event) -> bool {
    chosen::link_of(ev) == Some(ENTRY_COPY_LINK)
        && !chosen::pending(ev)
        && (ev.b >> 16) as u16 & STAGED == 0
}

/// The entry `e` of the card and face a copy value names, as it enters when it enters as that
/// card: its own entry, with its own "may enter as a copy" kept. That is a different ability from
/// the one just applied, so it is asked once more with a fresh mark (CR 614.5, 616.2, 707.5, 614.12).
///
/// A copy of a merged permanent has what each card of it says ([`own::value_entry`]).
pub(crate) fn copied_entry((prog, patches): Texts<'_>, v: u32) -> Entry {
    let mut e = own::value_entry(prog, patches, v).unwrap_or(Entry::NONE);
    if wrong_asks_once() {
        e = e.uncopied();
    }
    e
}

/// The value `v` on the patches that the store has: a patch that the batch itself makes (`made` finds its row) is none
/// of them yet, and holds an exception or what it is made on ([`stage_exceptions`], [`keep_patch`]), never a card
/// under the top. So how the copy enters is read from the first below it that is there (CR 702.140e, 707.2, 614.12).
pub(crate) fn on_store(v: u32, mut made: impl FnMut(u32) -> Option<Event>) -> u32 {
    // Engine point (CR 702.140e, wrong): the cards under a patch that the batch makes are not read.
    if copy_val::patch(v) == 0 || gx_state::mutant::on("entry-reads-no-card-under-a-new-patch") {
        return v;
    }
    let mut id = copy_val::patch(v);
    // Each patch of a batch is made on one before it, so this ends; the bound is that of the ids.
    for _ in 0..=u8::MAX {
        let Some(row) = made(u32::from(id)) else {
            break;
        };
        id = patch_from_row(&row).map_or(0, |p| p.parent);
    }
    copy_val::pack(copy_val::card(v), copy_val::face(v), id)
}

/// What a copied value is read with: the program, and the store's copy exceptions.
pub(crate) type Texts<'a> = (&'a dyn Program, &'a [Patch]);

/// Wrong engine `entry-copy-asks-once` is on (debug builds only): the copied card's own copy
/// condition is dropped, so what it copied is never asked again (CR 707.5).
fn wrong_asks_once() -> bool {
    gx_state::mutant::on("entry-copy-asks-once")
}

/// The most answers in a row one entry holds: a frame's payload words over a record's. One more is
/// a counted capacity stall (it takes as many different copiers that copied nothing).
const MAX_CHAIN: usize = crate::control::replace::MAX_PAY / RECORD_WORDS;

/// The permanents an entering object was told to copy so far, in order: each but the last is a card
/// that may itself enter as a copy, so it was asked again (CR 707.5, 614.5). The state of the entry
/// after an answer is the copied value and whether some ability that asked said "enters tapped", which
/// never goes away. The counters an answer adds wait in the next mark and go when it copies something.
///
/// [`Chain::had`] names the states the entry was already in. An answer that leads back to one is not
/// offered: it would be a lap of an optional loop, which a player may run any number of times and
/// then must leave by another choice (CR 733.2), and that other choice is offered now. So a chain has
/// at most two answers for each different value on the battlefield, and it ends whatever is picked.
pub(crate) struct Chain {
    vals: [u32; MAX_CHAIN],
    n: usize,
    /// Whether the printed card's own ability says "enters tapped".
    tapped: bool,
}

impl Chain {
    /// No answer yet, for an object with the printed entry `printed`.
    pub(crate) fn new(printed: &Entry) -> Self {
        Self {
            vals: [0; MAX_CHAIN],
            n: 0,
            tapped: tapped(printed),
        }
    }

    /// Takes the staged record `words` when it is an answer for `me`; whether it is one.
    pub(crate) fn take(&mut self, me: u32, words: &[u16]) -> bool {
        record_from_words(words).is_some_and(|rec| {
            rec.scope == me
                && rec.routine == BUILTIN_ENTRY_COPY_ROUTINE
                && self.push(copy_val::from_regs(rec.regs)).is_some()
        })
    }

    /// Takes the answers for `me` at the head of `rows`, their words in `staging`; how many.
    fn read(&mut self, me: u32, rows: &[Event], staging: &[u16]) -> usize {
        rows.iter()
            .take_while(|r| {
                r.event_kind() == Some(K::CeAdd)
                    && staging
                        .get(r.a as usize..)
                        .is_some_and(|w| self.take(me, w))
            })
            .count()
    }

    fn push(&mut self, v: u32) -> Option<()> {
        *self.vals.get_mut(self.n)? = v;
        self.n += 1;
        Some(())
    }

    /// The value the entry has now, `None` for the printed one.
    pub(crate) fn last(&self) -> Option<u32> {
        self.vals.get(self.n.checked_sub(1)?).copied()
    }

    /// The entry as it is now, with nothing left to copy: the last copied card's, else `printed`.
    fn entry(&self, prog: Texts<'_>, printed: Entry) -> Entry {
        let e = self.last().map_or(printed, |v| copied_entry(prog, v));
        // Engine point (CR 614.1c, wrong): the counters that go with the copy are on what copies nothing.
        if gx_state::mutant::on("entry-copy-counters-without-copy") {
            return Entry {
                copy: gx_prog::spell::Cond::NONE,
                ..e
            };
        }
        e.uncopied()
    }

    /// The entry of the ability that asked for answer `n` (from 1): the printed card's, then that of the card
    /// copied before (CR 614.5).
    fn asked_by(&self, prog: Texts<'_>, printed: &Entry, n: usize) -> Entry {
        let before = n.checked_sub(2).and_then(|i| self.vals.get(i));
        before.map_or(*printed, |&v| copied_entry(prog, v))
    }

    /// What the ability that asked for answer `n` (from 1) adds to the copy: the printed card's for the
    /// first, that of the card copied before for a later one (CR 614.5, 707.9a, 611.2a).
    fn extras(&self, prog: Texts<'_>, printed: &Entry, n: usize) -> (u16, bool) {
        self.asked_by(prog, printed, n).copy_extras()
    }

    /// Whether the entry is tapped after its first `n` answers: the ability that asked for each of
    /// them is the printed card's, then that of the card copied before.
    fn tapped_after(&self, prog: Texts<'_>, n: usize) -> bool {
        let mut asked = self.vals.iter().take(n.saturating_sub(1));
        n > 0 && (self.tapped || asked.any(|&v| tapped(&copied_entry(prog, v))))
    }

    /// Whether copying the value `v` next gives a state the entry was already in.
    pub(crate) fn had(&self, prog: Texts<'_>, v: u32) -> bool {
        if gx_state::mutant::on("entry-copy-offers-had-states") {
            return false;
        }
        let next = self.tapped_after(prog, self.n + 1);
        let blind = gx_state::mutant::on("entry-copy-chain-blind-to-tapped");
        (1..=self.n).any(|k| {
            self.vals.get(k - 1) == Some(&v) && (blind || self.tapped_after(prog, k) == next)
        })
    }
}

/// Whether the "may enter as a copy" of `e` says "enters tapped".
fn tapped(e: &Entry) -> bool {
    e.copies().is_some_and(|(_, t)| t)
}

/// Stages the entry of every move whose "enter as a copy" mark is answered (the answers made at
/// the read-ahead stage, before phase 1), and the record of each copy, and of every move whose
/// "enters under" mark is ([`super::under`]; CR 616.1b, 616.1c). `pay` is the batch's
/// payload staging and the words of it in use. Nothing happens for a batch with no such mark.
pub(crate) fn restage<G: EmitStore + Source>(
    g: &mut G,
    d: &mut G::Derived,
    pcx: &mut PullCx<'_>,
    rows: &mut Rows<'_>,
    pay: (&mut [u16], usize),
) -> Result<(), ReplError>
where
    G::Derived: Buffer,
{
    let (staging, mut used) = pay;
    let mut i = 0;
    while i < rows.n {
        let mark = *rows.ev.get(i).ok_or(ReplError::Staging)?;
        let under = super::under::answered(&mark);
        if under.is_none() && !answered(&mark) {
            i += 1;
            continue;
        }
        // Wrong engine `entry-copy-after-the-triggers`: the mark stays for the late record.
        let late = late_record() || pumped();
        if late && under.is_none() {
            let b = mark.b | u32::from(STAGED) << 16;
            *rows.ev.get_mut(i).ok_or(ReplError::Staging)? = Event { b, ..mark };
        } else {
            rows.remove(i);
        }
        let slots = g.regions().slots;
        let made = |m: &Event| {
            super::made_ref_in(slots, m, usize::from(ObjRef::from_u32(m.a).slot)) == mark.a
        };
        let Some(mi) = (0..i).rev().find(|&j| {
            (rows.ev.get(j)).is_some_and(|m| m.event_kind() == Some(K::ZoneMove) && made(m))
        }) else {
            continue;
        };
        let value = under.is_none().then_some((mark.b >> 16) as u16);
        if let Some(seat) = under
            && let Some(mv) = rows.ev.get_mut(mi)
        {
            *mv = super::under::named(mv, seat);
        }
        let before = if under.is_none() { mark.c() } else { 0 };
        used = one(g, d, pcx, rows, mi, (value, before), (staging, used))?;
        i = mi + 1;
    }
    // What stood behind a move that is gone goes with it.
    super::when::settle(g, d, pcx, rows, false)
}

/// A free record index no staged `CeAdd` row of `rows` already claims.
pub(super) fn free_record<G: EmitStore + ?Sized>(g: &mut G, staged: &[Event]) -> Option<usize> {
    let r = g.regions();
    (0..r.ce.len()).find(|&k| {
        r.ce_free
            .get(k / 32)
            .is_some_and(|w| w & (1 << (k % 32)) != 0)
            && !staged
                .iter()
                .any(|e| e.event_kind() == Some(K::CeAdd) && e.c() as usize == k)
    })
}

/// The slot of what a mark's answer `value` names, if it is still a phased-in permanent
/// on the battlefield or a card in a graveyard.
fn chosen_slot<G: EmitStore + ?Sized>(g: &mut G, value: u16) -> Option<usize> {
    let si = usize::from(value.checked_sub(1)?);
    let r = g.regions();
    let s = r.slots.get(si)?;
    let yard = (0..r.n).any(|p| s.zone == zone::graveyard(p));
    let there = s.zone == zone::battlefield(r.n) && s.status & status::PHASED_OUT == 0;
    (yard || there).then_some(si)
}

/// The record of an object `me` that is a copy: scoped to it, lasting while it is on the battlefield,
/// or until end of turn when its entry says so (CR 611.2a, 707.2).
fn record(me: u32, ctl: u8, regs: [i16; 3], (routine, layer): (u16, u8), eot: bool) -> CeRecord {
    let mut rec = CeRecord {
        src: me,
        until: if eot { 0 } else { me },
        scope: me,
        routine,
        part: 0,
        layer,
        dur_kind: if eot {
            dur::END_OF_TURN
        } else {
            dur::WHILE_ON_BATTLEFIELD
        },
        regs,
        ..CeRecord::ZERO
    };
    rec.set_controller(ctl);
    rec.set_flags(ce_flag::LOCKED);
    rec
}

/// Stages at `at` the record that makes `me` a copy with the value `v`, its words at `used` of
/// `staging`; whether it did (no one to choose, or the late wrong engine, stages none). No free
/// record or no room is a counted capacity stall.
pub(crate) fn stage_record<G: EmitStore + Source>(
    g: &mut G,
    rows: &mut Rows<'_>,
    at: usize,
    (me, batch, v): (u32, u16, u32),
    (staging, used): (&mut [u16], usize),
    eot: bool,
) -> Result<bool, ReplError> {
    let chooser = chosen::chooser_in(g, rows.rows(), at, me);
    let Some(ctl) = chooser.filter(|_| !late_record()) else {
        return Ok(false);
    };
    let k = free_record(g, rows.rows()).ok_or(ReplError::Staging)?;
    let rec = record(
        me,
        ctl,
        copy_val::to_regs(v),
        (BUILTIN_ENTRY_COPY_ROUTINE, layer::L1A),
        eot,
    );
    let words = staging
        .get_mut(used..used + RECORD_WORDS)
        .ok_or(ReplError::Staging)?;
    record_to_words(&rec, words);
    // `b` names the copied value on the row itself, so a filter probing the batch reads what the
    // object enters as without the payload words (`staged_copy`).
    let ev = Event::new(K::CeAdd, batch)
        .with_a(used as u32)
        .with_b(v)
        .with_c(k as u32);
    insert(rows, at, ev)?;
    Ok(true)
}

/// A free patch id that no row of the batch takes.
pub(crate) fn new_patch<G: EmitStore + ?Sized>(
    g: &mut G,
    rows: &Rows<'_>,
) -> Result<u8, ReplError> {
    let mut taken = [0u32; 4];
    for r in rows.rows() {
        if r.event_kind() == Some(K::PatchAdd)
            && let Some(i) = r.c().checked_sub(1)
            && let Some(w) = taken.get_mut(i as usize / 32)
        {
            *w |= 1 << (i % 32);
        }
    }
    crate::exec::faces::free_patch_id(g, &taken).ok_or(ReplError::Staging)
}

/// Makes the record at `first`, that of the last answer, name the exceptions `template` too: they are part of
/// what the copy is (CR 707.9a, 707.9b), over those the copied permanent has. The row that makes them goes in
/// before the move at `mi`, as with a token that enters with some; whether one did. A record of an earlier
/// answer never has them: it goes when the asking ends.
#[cold]
#[inline(never)]
fn stage_exceptions<G: EmitStore + ?Sized>(
    g: &mut G,
    rows: &mut Rows<'_>,
    (mi, first): (usize, usize),
    template: u16,
    (staging, used): (&mut [u16], usize),
) -> Result<bool, ReplError> {
    // Engine point (CR 707.9a, wrong): the copy has none of its exceptions.
    if gx_state::mutant::on("entry-copy-has-no-exceptions") {
        return Ok(false);
    }
    let v = rows.rows().get(first).ok_or(ReplError::Staging)?.b;
    let id = new_patch(g, rows)?;
    let body = PatchBody {
        parent: copy_val::patch(v),
        template,
        size: None,
    };
    let words = staging
        .get_mut(used..used + PATCH_WORDS)
        .ok_or(ReplError::Staging)?;
    if !patch_body_to_words(&body, words) {
        return Err(ReplError::Staging);
    }
    renamed(rows, (first, id), staging)?;
    let batch = rows.rows().get(first).ok_or(ReplError::Staging)?.batch;
    let ev = Event::new(K::PatchAdd, batch)
        .with_a(used as u32)
        .with_b(patch_row(&body))
        .with_c(u32::from(id));
    insert(rows, mi, ev)?;
    rows.result |= crate::replace::result::HAS_PATCH;
    Ok(true)
}

/// Keeps the patch of every entering copy in `rows` (both `CeAdd` copy records and `Cause::Create`
/// token copies carrying `CREATE_PATCH`): a patch of its own over each external store patch, made
/// at row 0 ahead of any sacrifice in the same batch (CR 707.2, 614.12a, 702.82a). A patch the
/// batch makes already holds its own parent. Returns how many `PatchAdd` rows were inserted at the
/// front of `rows`.
#[cold]
#[inline(never)]
pub(crate) fn keep_patch<G: EmitStore + ?Sized>(
    g: &mut G,
    rows: &mut Rows<'_>,
    staging: &mut [u16],
) -> Result<usize, ReplError> {
    let mut added = 0usize;
    let mut i = 0usize;
    while i < rows.n {
        let row = *rows.rows().get(i).ok_or(ReplError::Staging)?;
        let is_ce = record_of(&row).is_some();
        let is_tok = !is_ce
            && row.event_kind() == Some(K::ZoneMove)
            && row.cause == zone::Cause::Create as u8
            && row.flags() & gx_state::event::emit::CREATE_PATCH != 0;
        if !is_ce && !is_tok {
            i += 1;
            continue;
        }
        let parent = copy_val::patch(row.b);
        let made = |r: &Event| r.event_kind() == Some(K::PatchAdd) && r.c() == u32::from(parent);
        if parent == 0 || rows.rows().iter().any(made) {
            i += 1;
            continue;
        }
        // Engine point (CR 707.2, wrong): the copy loses what the patch says as that object leaves.
        if gx_state::mutant::on("entry-copy-keeps-no-patch") {
            if is_ce {
                renamed(rows, (i, 0), staging)?;
            } else if let Some(ev) = rows.ev.get_mut(i) {
                let b = (ev.b & 0x00FF_FFFF) | u32::from(ev.seat()) << 24;
                *ev = ev
                    .with_b(b)
                    .with_flags(ev.flags() & !gx_state::event::emit::CREATE_PATCH);
            }
            i += 1;
            continue;
        }
        let id = new_patch(g, rows)?;
        if is_ce {
            renamed(rows, (i, id), staging)?;
        } else if let Some(ev) = rows.ev.get_mut(i) {
            ev.b = (ev.b & 0x00FF_FFFF) | u32::from(id) << 24;
        }
        let body = PatchBody {
            parent,
            template: 0,
            size: None,
        };
        let ev = Event::new(K::PatchAdd, row.batch)
            .with_b(patch_row(&body))
            .with_c(u32::from(id))
            .with_flags(CE_ADD_MADE);
        insert(rows, 0, ev)?;
        rows.result |= crate::replace::result::HAS_PATCH;
        added += 1;
        i += 2;
    }
    Ok(added)
}

/// Makes the record at row `at`, on the row and in its words, name patch `id`.
pub(crate) fn renamed(
    rows: &mut Rows<'_>,
    (at, id): (usize, u8),
    staging: &mut [u16],
) -> Result<(), ReplError> {
    let ce = rows.ev.get_mut(at).ok_or(ReplError::Staging)?;
    let v = copy_val::pack(copy_val::card(ce.b), copy_val::face(ce.b), id);
    ce.b = v;
    let at = ce.a as usize;
    let words = staging
        .get_mut(at..at + RECORD_WORDS)
        .ok_or(ReplError::Staging)?;
    let mut rec = record_from_words(words).ok_or(ReplError::Staging)?;
    rec.regs = copy_val::to_regs(v);
    record_to_words(&rec, words);
    Ok(())
}

/// The copiable value `copied` an entering object has, as what it is asked and earns as it enters reads
/// it (CR 707.2, 614.12).
pub(crate) fn enters_as(copied: Option<u32>) -> Option<u32> {
    // Engine point (CR 707.2, 614.12, wrong): the printed card is read though it enters as a copy.
    copied.filter(|_| !gx_state::mutant::on("entry-choice-reads-printed-face"))
}

/// The copiable value the batch `rows` stages for the object move `ev` makes: the `CeAdd` row
/// [`stage_record`] put after that move (its `b`), before the next move. `None` for an object
/// that copies nothing (CR 614.12, 707.5).
pub(crate) fn staged_copy(rows: &[Event], ev: &Event) -> Option<u32> {
    if gx_state::mutant::on("repl-entering-read-ignores-copy") {
        return None;
    }
    record_row(rows, ev).and_then(|i| rows.get(i)).map(|r| r.b)
}

/// Engine point (CR 107.3g, wrong): the copied card has the X of the copier.
fn keeps_x() -> bool {
    gx_state::mutant::on("copied-card-has-the-copiers-x")
}

/// Whether the X of the spell that the object move `ev` puts down is none of what it is then: it enters as a copy,
/// and the X of what it copies is 0 (CR 107.3g).
#[cold]
pub(super) fn ends_x(rows: &[Event], ev: &Event) -> bool {
    record_row(rows, ev).is_some() && !keeps_x()
}

/// Stages before the move at row `mi` that the spell it puts down has no X any more ([`ends_x`]): what the copied
/// card says of X as it has entered reads 0 too. Returns by how many rows the move is further on.
fn stage_no_x<G: EmitStore + ?Sized>(
    g: &mut G,
    rows: &mut Rows<'_>,
    (mi, si, mv): (usize, usize, &Event),
) -> Result<usize, ReplError> {
    let r = g.regions();
    let stack = gx_state::zone::stack(r.n);
    let cast = (r.slots.get(si)).is_some_and(|s| s.cast_x != 0 && s.zone == stack);
    if !cast || super::late::is_create(mv) || !ends_x(rows.rows(), mv) {
        return Ok(0);
    }
    let ev = Event::new(K::StackWord, mv.batch)
        .with_a(mv.a)
        .with_c(stack_word::c(stack_word::X, 0, 1));
    insert(rows, mi, ev)?;
    Ok(1)
}

/// The row of `rows` with the newest record of what the object move `ev` makes copies.
pub(crate) fn record_row(rows: &[Event], ev: &Event) -> Option<usize> {
    let me = super::made_ref(ev);
    let is = |r: &Event, k: K| r.event_kind() == Some(k);
    let mv = (rows.iter()).position(|r| is(r, K::ZoneMove) && super::made_ref(r) == me)?;
    (mv + 1..rows.len())
        .take_while(|&i| rows.get(i).is_some_and(|r| !is(r, K::ZoneMove)))
        .filter(|&i| rows.get(i).is_some_and(|r| record_of(r).is_some()))
        .last()
}

/// The value that the row `r` makes an entering object a copy with; `None` for any other row.
pub(crate) fn record_of(r: &Event) -> Option<u32> {
    (r.event_kind() == Some(K::CeAdd) && r.b != 0 && !super::changed::is(r)).then_some(r.b)
}

/// The flag of a copy's record row while phase 1 runs: what the copied card does itself as it enters is an
/// option of the order (CR 616.1c, 616.1e). A record without it had that staged with the answer. [`settled`]
/// takes it off.
const WAITS: u8 = 8;

/// The entry of the object move `ev` makes, when it enters as a copy and that entry waits for the order.
pub(super) fn waiting(prog: Texts<'_>, rows: &[Event], ev: &Event) -> Option<Entry> {
    let r = rows.get(record_row(rows, ev)?)?;
    (r.flags() & WAITS != 0).then(|| copied_entry(prog, r.b).uncopied())
}

/// The entry of the object move `ev` makes, when it enters as a copy.
pub(super) fn copied(prog: Texts<'_>, rows: &[Event], ev: &Event) -> Option<Entry> {
    // Engine point (CR 707.5, wrong): a copy whose entry had nothing to wait for counts nothing.
    if gx_state::mutant::on("copied-choice-not-counted") {
        return waiting(prog, rows, ev);
    }
    let r = rows.get(record_row(rows, ev)?)?;
    Some(copied_entry(prog, r.b).uncopied())
}

/// Phase 1 is over: no copy waits any more.
pub(crate) fn settled(rows: &mut Rows<'_>) {
    for r in rows.ev.iter_mut().take(rows.n) {
        if r.event_kind() == Some(K::CeAdd) && r.flags() & WAITS != 0 {
            *r = r.with_flags(r.flags() & !WAITS);
        }
    }
}

/// Whether what the copied card does itself as the move at row `mi` puts it down can wait for the order (CR
/// 616.1e): other objects' own effects do already, or one meets the copy and no other object of the batch has
/// its own staged, which phase 1 would then apply once more.
fn can_wait<G: EmitStore + Source>(
    (g, d, pcx): (&mut G, &mut G::Derived, &mut PullCx<'_>),
    rows: &mut Rows<'_>,
    mi: usize,
) -> Result<bool, ReplError>
where
    G::Derived: Buffer,
{
    // Engine point (CR 616.1e, wrong): what the copied card does itself is no option of the order.
    if gx_state::mutant::on("copied-entry-goes-first") {
        return Ok(false);
    }
    if rows.result & crate::replace::result::OWN_DEFERRED != 0 {
        return Ok(true);
    }
    for i in (0..rows.n).filter(|&i| i != mi) {
        let made = rows.rows().get(i).is_some_and(super::late::is_create);
        if !made && own::deferred_own((g, d, pcx), rows, i, false)? {
            return Ok(false);
        }
    }
    super::asks::meets_other((g, d, pcx), rows, mi..mi + 1)
}

/// Wrong engines `entry-copy-after-the-triggers` and `entry-copy-takes-the-pump` (debug builds
/// only): the copy's record is written by a batch of its own after the entering batch, so what
/// watched the entry saw the printed card (CR 603.6a); or the copy also takes the size the copied
/// permanent has now above its printed one (CR 707.2).
#[cold]
#[inline(never)]
pub(crate) fn wrong_records<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    pcx: &mut PullCx<'_>,
    rows: &Rows<'_>,
) -> Result<(), crate::act::ActError>
where
    G::Derived: Buffer,
{
    let (late, pump) = (late_record(), pumped());
    if !late && !pump {
        return Ok(());
    }
    for (i, mark) in rows.rows().iter().enumerate() {
        if chosen::link_of(mark) != Some(ENTRY_COPY_LINK) {
            continue;
        }
        let value = (mark.b >> 16) as u16 & !STAGED;
        let Some(h) = chosen_slot(g, value) else {
            continue;
        };
        pcx.pull(&*g, d, ViewId::Chars).map_err(ReplError::Derive)?;
        let v = d.view();
        let Some(c) = chars::get(&v, h) else {
            continue;
        };
        let (power, copy) = (
            chars::power(&v, h).unwrap_or(0),
            crate::exec::faces::door::copy(pcx.prog, c.copy),
        );
        let printed = chars::face_of(pcx.prog, copy).power;
        let Some(ctl) = chosen::chooser_in(g, rows.rows(), i, mark.a) else {
            continue;
        };
        let mut recs = [None, None];
        if late {
            recs[0] = Some(record(
                mark.a,
                ctl,
                copy_val::to_regs(copy),
                (BUILTIN_ENTRY_COPY_ROUTINE, layer::L1A),
                false,
            ));
        }
        if pump {
            let delta = power - printed;
            recs[1] = Some(record(
                mark.a,
                ctl,
                [delta, delta, 0],
                (gx_view::ce::BUILTIN_MOD_PT_ROUTINE, layer::L7C),
                false,
            ));
        }
        for rec in recs.into_iter().flatten() {
            let Some(k) = free_record(g, &[]) else {
                continue;
            };
            let mut words = [0u16; RECORD_WORDS];
            record_to_words(&rec, &mut words);
            let ev = Event::new(K::CeAdd, 0).with_c(k as u32);
            crate::act::act::<J, L, G>(g, d, log, pcx, &[ev], &[], &words)?;
        }
    }
    Ok(())
}

/// Whether the entering move `mi` of `rows` ends before its entry is staged: its object is
/// removed with the rest of its name ([`super::remove_all::check`]), or it is a copy of an Aura
/// with nothing to enchant ([`copied_aura`]).
fn gone<G: EmitStore + Source>(
    g: &mut G,
    d: &mut G::Derived,
    pcx: &mut PullCx<'_>,
    rows: &mut Rows<'_>,
    (si, mi, first, at): (usize, usize, usize, usize),
    last: Option<u32>,
) -> Result<bool, ReplError>
where
    G::Derived: Buffer,
{
    let mv = *rows.ev.get(mi).ok_or(ReplError::Staging)?;
    let face = super::meld::face(rows.rows(), &mv);
    let made = super::exceptions::Exceptions::of(rows.rows(), &mv);
    Ok(
        super::remove_all::check(g, d, pcx, (si, face, made), (&mv, rows.rows()))?
            || !copied_aura(g, d, pcx, rows, (mi, first, at), last)?,
    )
}

/// What a copy of the Aura value `v` does to the move `mi` of `rows` (CR 707.5, 303.4f, 303.4g),
/// its record at `first..at` and the last copied value `last`. A legal object to enchant stages the pending host row at `at`, the
/// one its controller answers (the rows the entry adds go before it); nothing to enchant drops the
/// record and the move, or sends it to its owner's graveyard, so the object does not become a copy
/// and the entry goes no further: false.
fn copied_aura<G: EmitStore + Source>(
    g: &mut G,
    d: &mut G::Derived,
    pcx: &mut PullCx<'_>,
    rows: &mut Rows<'_>,
    (mi, first, at): (usize, usize, usize),
    last: Option<u32>,
) -> Result<bool, ReplError>
where
    G::Derived: Buffer,
{
    // No record staged (no one to choose): the object is no copy.
    let Some(v) = last.filter(|_| at > first) else {
        return Ok(true);
    };
    let mv = *rows.ev.get(mi).ok_or(ReplError::Staging)?;
    let out = super::aura::after_copy(g, d, pcx, &mv, v)?;
    match out {
        Outcome::Keep => return Ok(true),
        Outcome::Choose => {
            insert(rows, at, super::aura::host_row(g, mv.batch, &mv))?;
            return Ok(true);
        }
        Outcome::To(dest) => {
            *rows.ev.get_mut(mi).ok_or(ReplError::Staging)? = mv.with_c(dest);
        }
        Outcome::Stay => rows.result |= crate::replace::result::SKIPPED,
    }
    for _ in first..at {
        rows.remove(first);
    }
    if out == Outcome::Stay {
        rows.remove(mi);
        super::changed::drop_after(rows, mi);
    } else {
        super::changed::drop_after(rows, mi + 1);
    }
    Ok(false)
}

/// The row after the move at row `mi` and the rows of its object `me` that belong right behind it.
fn after_children(rows: &Rows<'_>, mi: usize, me: u32) -> usize {
    let rest = rows.rows().get(mi + 1..).unwrap_or(&[]);
    let child = |r: &&Event| super::meld::is_child_after_move(r) && r.a == me;
    mi + 1 + rest.iter().take_while(child).count()
}

/// What an object that enters as a copy of the permanent or card in slot `h` copies (CR 707.2, 707.5).
fn value_of<G: EmitStore + Source>(
    g: &mut G,
    d: &mut G::Derived,
    pcx: &mut PullCx<'_>,
    h: usize,
) -> Result<Option<u32>, ReplError>
where
    G::Derived: Buffer,
{
    pcx.pull(&*g, d, ViewId::Chars).map_err(ReplError::Derive)?;
    // CR 709.5b: what is copied of a Room is both halves and no door open.
    let v = chars::get(&d.view(), h).map(|c| crate::exec::faces::door::copy(pcx.prog, c.copy));
    if v.is_some_and(|v| own::entries_clash(pcx.prog, g.regions().patches, v)) {
        return Err(ReplError::Staging);
    }
    Ok(v)
}

/// Stages move `mi`'s entry for the answer `value`, `None` when only its controller was asked; returns the payload words in use after it.
#[inline(never)]
fn one<G: EmitStore + Source>(
    g: &mut G,
    d: &mut G::Derived,
    pcx: &mut PullCx<'_>,
    rows: &mut Rows<'_>,
    mut mi: usize,
    (value, before): (Option<u16>, u32),
    (staging, mut used): (&mut [u16], usize),
) -> Result<usize, ReplError>
where
    G::Derived: Buffer,
{
    let mv = *rows.ev.get(mi).ok_or(ReplError::Staging)?;
    let Some((si, Some(printed))) = own::entering_move(g, pcx.prog, rows.rows(), &mv, true, false)
    else {
        return Ok(used);
    };
    let mut chain = Chain::new(&printed);
    let me = super::made_ref_of(g, &mv, si);
    let mut at = after_children(rows, mi, me);
    // The records of the answers before this one, oldest first.
    let mut first = at;
    at += chain.read(me, rows.rows().get(at..).unwrap_or(&[]), staging);
    let mut e = chain.entry((pcx.prog, g.regions().patches), printed);
    let mut value_copied = None;
    // The counters of the answer before, which this one takes away when it copies something (CR 707.9e).
    let mut with = given_before(rows, at, before)?;
    if let Some(h) = value.and_then(|v| chosen_slot(g, v)) {
        value_copied = value_of(g, d, pcx, h)?;
    }
    if let Some(v) = value_copied {
        if !gx_state::mutant::on("entry-copy-keeps-printed-entry") {
            e = copied_entry((pcx.prog, g.regions().patches), v);
        }
        let (_, eot) = chain.extras((pcx.prog, g.regions().patches), &printed, chain.n + 1);
        let eot = eot && !gx_state::mutant::on("entry-copy-lasts-for-good");
        let staged = stage_record(g, rows, at, (me, mv.batch, v), (staging, used), eot)?;
        if staged {
            used += RECORD_WORDS;
            at += 1;
        }
        chain.push(v).ok_or(ReplError::Staging)?;
        if staged {
            let now = with_counters((g, d, pcx), rows, (si, me, &mv), &printed, (&chain, value))?;
            with = after(with, now)?;
            let places = [&mut mi, &mut first, &mut at];
            stage_when((g, pcx.prog), rows, me, (&chain, &printed, value), places)?;
        }
        // The copied card may itself enter as a copy: ask again (CR 707.5, 614.5). The records stay
        // until the last answer, for the [`Chain`] the next question reads.
        if staged && e.copies().is_some() {
            ask_again(rows, at, (mv.batch, me), &with)?;
            return Ok(used);
        }
        e = e.uncopied();
    }
    let lost = value_copied.is_none() && gx_state::mutant::on("entry-copy-declined-loses-tapped");
    let tapped = chain.tapped_after((pcx.prog, g.regions().patches), chain.n) && !lost;
    // Only the last answer is what the object is: the earlier records go.
    while at > first + 1 {
        rows.remove(first);
        at -= 1;
    }
    if gone(g, d, pcx, rows, (si, mi, first, at), chain.last())? {
        return Ok(used);
    }
    // With the controller alone answered, the copy has them already.
    let is_copy = value.is_some() && at > first;
    let asked = chain.asked_by((pcx.prog, g.regions().patches), &printed, chain.n);
    if is_copy
        && let Some(template) = exceptions((g, d, pcx), rows, (mi, me), &asked)?
        && stage_exceptions(g, rows, (mi, first), template, (staging, used))?
    {
        used += PATCH_WORDS;
        (mi, first, at) = (mi + 1, first + 1, at + 1);
    }
    // CR 616.1c: what the put says of "it" as it enters is tested now that the copy is known, before what
    // else replaces the entry reads the object.
    super::when::settle(g, d, pcx, rows, false)?;
    if is_copy {
        entering_counters(
            (g, d, pcx),
            rows,
            (mi, si, me),
            &printed,
            (&chain, &mut with),
        )?;
        let n = stage_no_x(g, rows, (mi, si, &mv))?;
        (mi, first, at) = (mi + n, first + n, at + n);
    }
    own_effects(
        (g, d, pcx),
        rows,
        (mi, first, at),
        (si, me, &mv),
        (e, asked.with.filter(|_| is_copy), tapped, with),
    )?;
    Ok(used)
}

/// Stages at `at` what the object `me` of the move `mv` at row `mi` does itself as it enters with the entry `e`, with
/// the grants of other permanents, or leaves the former to the order ([`can_wait`]). Its copy record is at `first`,
/// if it has one; `tapped`: it enters tapped by what let it copy (CR 616.1c), and `acc` are the counters that adds, `gains` what it has
/// besides by the same text ("if you do, it gains haste").
fn own_effects<G: EmitStore + Source>(
    (g, d, pcx): (&mut G, &mut G::Derived, &mut PullCx<'_>),
    rows: &mut Rows<'_>,
    (mi, first, mut at): (usize, usize, usize),
    (si, me, mv): (usize, u32, &Event),
    (mut e, gains, tapped, mut acc): (Entry, Option<With>, bool, grant::Counters),
) -> Result<(), ReplError>
where
    G::Derived: Buffer,
{
    // The card it is a copy of, which its record names.
    let record = rows.rows().get(first).filter(|_| first < at);
    let copied = record.map(|r| copy_val::card(r.b));
    let waits = first < at && can_wait((g, d, pcx), rows, mi)?;
    if waits && tapped {
        *rows.ev.get_mut(mi).ok_or(ReplError::Staging)? = own::entered_tapped(mv);
    } else if tapped {
        e.flags |= flags::TAPPED;
    }
    let seat = super::entry_seat(g, pcx.prog, si, mv);
    if let Some(w) = gains.filter(|_| !gx_state::mutant::on("entry-copy-gains-nothing")) {
        let row = own::with_row((g, pcx.prog), rows, (me, seat, mv.batch), w)?;
        insert(rows, at, row)?;
        at += 1;
    }
    let mut with = acc;
    let mut a = (
        &mut acc,
        &mut with,
        &mut Some(waits),
        super::late::is_create(mv),
    );
    (at, _) = own::apply_own(g, d, pcx, rows, &mut a, (mi, at, si, me, mv, &e))?;
    if waits
        && rows.result & crate::replace::result::OWN_DEFERRED != 0
        && let Some(r) = rows.ev.get_mut(first)
    {
        *r = r.with_flags(r.flags() | WAITS);
    }
    let own = super::asks::waiting(rows.rows(), me, Some(e));
    at = copy_grants(g, d, pcx, rows, (mv, si, me, at), (&mut acc, with, &e))?;
    at = super::asks::along(rows, (at, mv.batch, me), own, &mut acc)?;
    at = super::stage_counters(rows, (at, mv.batch, me, seat), acc)?;
    echo_and_prepared(g, pcx, rows, (at, si, me, mv), (&e, copied))
}

/// The spell's X that the object of the move `mv` enters with (CR 107.3m), 0 for a token.
fn cast_x<G: EmitStore + ?Sized>(g: &mut G, si: usize, mv: &Event) -> u8 {
    let x = (g.regions().slots.get(si)).map_or(0, |s| s.cast_x);
    if super::late::is_create(mv) {
        return 0;
    }
    u8::try_from(x).unwrap_or(u8::MAX)
}

/// The X in the text that asked for answer `n` (from 1) of an entry: the spell's own for the printed card's, and
/// 0 for that of a card copied before (CR 107.3g).
fn asked_x<G: EmitStore + ?Sized>(g: &mut G, (si, mv): (usize, &Event), n: usize) -> u8 {
    if n > 1 && !keeps_x() {
        return 0;
    }
    cast_x(g, si, mv)
}

/// The template of the exceptions of the copy that `asked` lets the permanent `me`, whose entry is the row `mi`,
/// be; `None` for none. Those under "if it's a creature" are read of it as it enters, without them (CR 707.9f).
fn exceptions<G: EmitStore + Source>(
    (g, d, pcx): (&mut G, &mut G::Derived, &mut PullCx<'_>),
    rows: &Rows<'_>,
    (mi, me): (usize, u32),
    asked: &Entry,
) -> Result<Option<u16>, ReplError>
where
    G::Derived: Buffer,
{
    let (template, _) = asked.copy_extras();
    let (holds, none_when_false) = match asked.copy_tested() {
        Some(c) => (
            super::when::enters_as(g, d, pcx, rows.rows(), (mi, me), &c.filter)?,
            c.cmp == 1,
        ),
        None => (true, false),
    };
    if none_when_false {
        return Ok((template != 0 && holds).then_some(template));
    }
    Ok((template != 0).then_some(template + u16::from(!holds)))
}

/// Asks at `at` what the object `me` copies besides, behind the counters `with` that the answer just made gives
/// it. The mark says in how many rows: the copied object may be gone when nothing more is copied (CR 800.4a).
fn ask_again(
    rows: &mut Rows<'_>,
    at: usize,
    (batch, me): (u16, u32),
    with: &grant::Counters,
) -> Result<(), ReplError> {
    let mut n = 0;
    for &pair in with.iter().filter(|p| p.1 != 0) {
        super::insert_counter(rows, at + n, batch, me, 0, pair)?;
        n += 1;
    }
    let mark = chosen::mark_row(batch, me, ENTRY_COPY_LINK);
    insert(rows, at + n, mark.with_c(n as u32))
}

/// Takes the `n` rows at `at` with the counters that the answer before gave the copy out of `rows`.
fn given_before(rows: &mut Rows<'_>, at: usize, n: u32) -> Result<grant::Counters, ReplError> {
    let mut with: grant::Counters = [(0, 0); grant::KINDS];
    for _ in 0..n {
        let c = rows.rows().get(at).ok_or(ReplError::Staging)?.c();
        grant::add_counter(&mut with, (c & 0xff) as u8, (c >> 8) as u16)?;
        rows.remove(at);
    }
    Ok(with)
}

/// The counters of an entry whose last answer gave `now` and the one before `with`: the last alone (CR 707.9e).
fn after(with: grant::Counters, now: grant::Counters) -> Result<grant::Counters, ReplError> {
    if !both_texts() {
        return Ok(now);
    }
    let mut both = with;
    for (id, n) in now.into_iter().filter(|p| p.1 != 0) {
        grant::add_counter(&mut both, id, n)?;
    }
    Ok(both)
}

/// Engine point (CR 707.9e, wrong): the counters of a text stay when what it copied copies something else.
fn both_texts() -> bool {
    gx_state::mutant::on("entry-copy-counters-of-both-texts")
}

/// The counters that the ability behind the last answer of `chain` adds to the copy, but for those that ask
/// what the object enters as ([`entering_counters`]): whatever it copies, or when the permanent that the answer
/// `value` names passes the test now (CR 614.1c, 614.12).
fn with_counters<G: EmitStore + Source>(
    (g, d, pcx): (&mut G, &mut G::Derived, &mut PullCx<'_>),
    rows: &Rows<'_>,
    (si, me, mv): (usize, u32, &Event),
    printed: &Entry,
    (chain, value): (&Chain, Option<u16>),
) -> Result<grant::Counters, ReplError>
where
    G::Derived: Buffer,
{
    let mut acc: grant::Counters = [(0, 0); grant::KINDS];
    let asked = chain.asked_by((pcx.prog, g.regions().patches), printed, chain.n);
    if value.is_none() || asked.copy_counter(0, 1).is_none() {
        return Ok(acc);
    }
    let x = asked_x(g, (si, mv), chain.n);
    let at = rows.rows().iter().position(|r| r == mv).unwrap_or(0);
    for (id, n, test) in (0..2).filter_map(|k| asked.copy_counter(k, x)) {
        let entering = test.kind != gx_prog::spell::cond::NONE && test.value == 0;
        let holds = match value.and_then(|v| chosen_slot(g, v)) {
            _ if entering => false,
            Some(h) if test.kind != gx_prog::spell::cond::NONE => {
                let ctl = chosen::chooser_in(g, rows.rows(), at + 1, me).unwrap_or(0);
                copied_passes((g, d, pcx), h, (&test.filter, ctl))
            }
            _ => true,
        };
        if id == gx_prog::enter::copy::COUNTERS_OF {
            let copied = value.and_then(|v| chosen_slot(g, v));
            copied.map_or(Ok(()), |h| add_counters_of(g, h, &mut acc))?;
        } else if holds {
            grant::add_counter(&mut acc, id, u16::from(n))?;
        }
    }
    Ok(acc)
}

/// Adds to `acc` as many counters of each kind as the object in slot `h` has now (CR 122.1, 614.12).
#[cold]
#[inline(never)]
fn add_counters_of<G: EmitStore + ?Sized>(
    g: &mut G,
    h: usize,
    acc: &mut grant::Counters,
) -> Result<(), ReplError> {
    use crate::exec::counters::{counters_on, kinds_of};
    // Engine point (CR 122.1, wrong): none of the copied object's counters is added.
    if gx_state::mutant::on("entry-copy-without-its-counters") {
        return Ok(());
    }
    let incarnation = g.regions().slots.get(h).map_or(0, |s| s.incarnation);
    let slot = h as u16;
    let mut kinds = [0u8; 256];
    let n = kinds_of(g, ObjRef { slot, incarnation }.to_u32(), &mut kinds);
    for &id in kinds.iter().take(n) {
        let many = u16::try_from(counters_on(g, h, id)).unwrap_or(u16::MAX);
        grant::add_counter(acc, id, many)?;
    }
    Ok(())
}

/// Stages before the move at the first row of `at` that the object `me` it makes became a copy of what the answer
/// `value` names, when the text that asked says "when you do" (CR 603.12), in place of what an answer before this one staged: the effect
/// of that text doesn't happen once another copy effect applies (CR 707.9e). The rows `at` move with it.
#[cold]
#[inline(never)]
fn stage_when<G: EmitStore + ?Sized>(
    (g, prog): (&mut G, &dyn Program),
    rows: &mut Rows<'_>,
    me: u32,
    (chain, printed, value): (&Chain, &Entry, Option<u16>),
    mut at: [&mut usize; 3],
) -> Result<(), ReplError> {
    let was = |r: &Event| {
        r.event_kind() == Some(K::LinkSet)
            && r.b & 0xFFFF == u32::from(crate::marks::link::COPIED_WHEN)
            && r.c() == me
    };
    // Engine point (CR 707.9e, wrong): what the first text says "when you do" of happens too.
    let both = gx_state::mutant::on("entry-copy-when-of-both-texts");
    if let Some(i) = rows.rows().iter().position(was).filter(|_| !both) {
        rows.remove(i);
        at.iter_mut().for_each(|k| **k -= usize::from(i < **k));
    }
    let mi = *at[0];
    let (template, _) = chain
        .asked_by((prog, g.regions().patches), printed, chain.n)
        .copy_extras();
    let then = prog.copy_except(template).then;
    let Some(h) = value.and_then(|v| chosen_slot(g, v)).filter(|_| then != 0) else {
        return Ok(());
    };
    let batch = rows.ev.get(mi).ok_or(ReplError::Staging)?.batch;
    let seat = chosen::chooser_in(g, rows.rows(), mi + 1, me).unwrap_or(0);
    let incarnation = g.regions().slots.get(h).map_or(0, |s| s.incarnation);
    let slot = h as u16;
    let ev = Event::new(K::LinkSet, batch)
        .with_a(ObjRef { slot, incarnation }.to_u32())
        .with_b(u32::from(crate::marks::link::COPIED_WHEN) | u32::from(then) << 16)
        .with_c(me)
        .with_cause(seat << 1);
    insert(rows, mi, ev)?;
    at.iter_mut().for_each(|k| **k += 1);
    Ok(())
}

/// Engine point (CR 614.1c, wrong): the counters it has as a copy are under no test.
fn copy_counters_untested() -> bool {
    gx_state::mutant::on("entry-copy-counters-untested")
}

/// Whether the permanent in slot `h` passes the filter `f` of an effect of `ctl`.
fn copied_passes<G: EmitStore + Source>(
    (g, d, pcx): (&mut G, &mut G::Derived, &mut PullCx<'_>),
    h: usize,
    (f, ctl): (&gx_prog::filter::Filter, u8),
) -> bool
where
    G::Derived: Buffer,
{
    if copy_counters_untested() {
        return true;
    }
    let v = d.view();
    let (Some(e), Some(s)) = (chars::get(&v, h), g.regions().slots.get(h).copied()) else {
        return false;
    };
    let me = ObjRef {
        slot: h as u16,
        incarnation: s.incarnation,
    };
    let cand = chars::candidate(pcx.prog, &e, me.to_u32(), f, Some(&s));
    let cx = gx_prog::filter::FilterCx {
        controller: ctl,
        ..gx_prog::filter::FilterCx::EMPTY
    };
    gx_prog::filter::test(f, &cand, &cx)
}

/// Adds to `acc` the counters that the ability behind the last answer of `chain` gives the copy when it is of some
/// kind as it enters, with the exceptions it has (CR 614.12, 707.9b): the test is made once all is chosen.
fn entering_counters<G: EmitStore + Source>(
    (g, d, pcx): (&mut G, &mut G::Derived, &mut PullCx<'_>),
    rows: &Rows<'_>,
    (mi, si, me): (usize, usize, u32),
    printed: &Entry,
    (chain, acc): (&Chain, &mut grant::Counters),
) -> Result<(), ReplError>
where
    G::Derived: Buffer,
{
    let mv = *rows.rows().get(mi).ok_or(ReplError::Staging)?;
    // An exception that is an effect of its own doesn't happen once another copy effect applies (CR 707.9e).
    let from = if both_texts() { 1 } else { chain.n };
    for n in from..=chain.n {
        let (asked, x) = (
            chain.asked_by((pcx.prog, g.regions().patches), printed, n),
            asked_x(g, (si, &mv), n),
        );
        for (id, n, test) in (0..2).filter_map(|k| asked.copy_counter(k, x)) {
            if test.kind != gx_prog::spell::cond::NONE
                && test.value == 0
                && (copy_counters_untested()
                    || super::when::enters_as(g, d, pcx, rows.rows(), (mi, me), &test.filter)?)
            {
                grant::add_counter(acc, id, u16::from(n))?;
            }
        }
    }
    Ok(())
}

/// Adds the counters and posed choices the grants of battlefield permanents give the object `me`
/// as the card it copies (CR 616.1c, 614.12), into `acc` and the rows at `at`; returns the next row.
fn copy_grants<G: EmitStore + Source>(
    g: &mut G,
    d: &mut G::Derived,
    pcx: &mut PullCx<'_>,
    rows: &mut Rows<'_>,
    (mv, si, me, at): (&Event, usize, u32, usize),
    (acc, with, own): (&mut grant::Counters, grant::Counters, &Entry),
) -> Result<usize, ReplError>
where
    G::Derived: Buffer,
{
    if !(pcx.prog.has_entry_grants() || super::spell_fact::has_given(&g.regions(), mv))
        || gx_state::mutant::on("entry-copy-meets-no-grants")
    {
        return Ok(at);
    }
    let mut granters = grant::Granters::read(g, d, pcx)?;
    let k = (si, me, at, None, Some(*own), with);
    Ok(own::granted((g, d, pcx), (rows, &mut granters, acc), k, mv)?.0)
}

/// Stages the echo seat row and the prepared rows of the entry `e` of the object `me` at `at`; `copied` is the
/// card it is a copy of.
fn echo_and_prepared<G: EmitStore + Source>(
    g: &mut G,
    pcx: &mut PullCx<'_>,
    rows: &mut Rows<'_>,
    (mut at, si, me, mv): (usize, usize, u32, &Event),
    (e, copied): (&Entry, Option<u16>),
) -> Result<(), ReplError> {
    if e.flags & flags::ECHO != 0
        && let Some(seat) = chosen::chooser_in(g, rows.rows(), at, me)
    {
        insert(rows, at, super::echo::seat_row(me, seat, mv.batch))?;
        at += 1;
    }
    if e.prepared {
        super::prepared::rows_as(g, pcx.prog, rows, (at, si, me, mv), copied)?;
    }
    Ok(())
}
