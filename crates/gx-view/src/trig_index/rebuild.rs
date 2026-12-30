//! 3-form rebuild of the trigger index from permanents, stack/graveyard/
//! command/exile sources, and delayed trigger records (08 "Data", CR 603.2,
//! 603.7, 717.2a, 720.3a, 720.3c):
//!
//! - **Full** (never built or rebuild owed): zero + `0xFF` links, scan only
//!   active zone segments (`battlefield + stack + command`, plus `graveyard`
//!   and `exile` only when enabled) in ascending slot order, then delayed rows.
//! - **Delayed** (only `DELAYED` moved, no slot moved): keep entries `0..k`
//!   (non-delayed slot entries) and rewrite only the delayed tail `k..`.
//! - **Slots** (slot inputs moved on an already-built index): collect previous
//!   source slots from `by_object[0..clear_hi]` (4 slots/word via `u64::MAX`
//!   skip) plus dirty/owed slots, clear only previously-live entries/buckets,
//!   and rebuild entries from that sparse ascending set + delayed rows.
//!
//! All three forms write byte-identical regions without touching unused bucket
//! space (preserving `gx-state::fork` compatibility byte for byte).

pub(crate) mod grant;
mod twins;

use gx_prog::spell::MAX_TRIGGERS;
use gx_state::event::EventKind;
use gx_state::store::ObjRef;
use gx_state::zone::{self, status};

use crate::ce::part::Program;
use crate::derive::{self, DeriveError, Refresh};

use super::{
    ABILITY_RECORD, ID, Layout, NIL, TrigEntry, ZoneClass, bucket, condition, entry_bytes,
    entry_from, entry_of, flags, program_entry, put_u16, stack_rows, stub, u16_at, zq_of_row,
};

/// `Program::trigger_zone` of a trigger that works from its owner's
/// graveyard (CR 113.6b).
const GRAVEYARD: u8 = 2;

/// `Program::trigger_zone` of a trigger that works from the command zone or
/// the battlefield (CR 113.6b, 903.6).
const COMMAND: u8 = 4;

/// `Program::trigger_zone` of a trigger that works from the command zone
/// alone (CR 113.6b, 903.6): a permanent lists none of these.
const COMMAND_ALONE: u8 = 5;

/// `Program::trigger_zone` of a trigger that works from exile (CR 113.6b).
const EXILE: u8 = 6;

/// Where a source sits for listing: the battlefield, an owner's graveyard,
/// the command zone or exile.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Where {
    Battlefield,
    Graveyard,
    Command,
    Exile,
}

impl Where {
    /// Whether a trigger of `Program::trigger_zone` `code` lists from here;
    /// `own` when it hears its own card's discard ([`own_discard`]).
    fn lists(self, code: u8, own: bool) -> bool {
        match self {
            // Engine point (CR 113.6b): a command-zone-alone trigger is listed from the battlefield.
            Self::Battlefield => {
                code == 0
                    || code == COMMAND
                    || (code == COMMAND_ALONE
                        && gx_state::mutant::on("command-alone-trigger-on-battlefield"))
            }
            Self::Graveyard => code == GRAVEYARD,
            Self::Command => code == COMMAND || code == COMMAND_ALONE,
            // Engine point (CR 702.29c, 701.9c): a card that hears its own discard
            // is listed from a graveyard only, so one a replacement exiles is deaf.
            Self::Exile => {
                code == EXILE
                    || (own
                        && code == GRAVEYARD
                        && !gx_state::mutant::on("own-discard-heard-from-graveyard-only"))
            }
        }
    }
}

/// Whether `t` hears its own card's discard, "when you cycle this card", "when
/// you discard this card" (CR 702.29c, 701.9a): it works where the discard put
/// the card, its owner's graveyard or, under a replacement effect, exile (CR
/// 701.9c, 113.6b).
pub(super) fn own_discard(t: &gx_prog::spell::Trigger<'_>) -> bool {
    use gx_prog::spell::{On, this};
    t.on == On::Discard && t.this & this::RELATION_MASK == this::SOURCE
}

struct Build<'b> {
    buf: &'b mut [u8],
    lay: Layout,
    n: usize,
    kinds: u128,
    zq: u16,
    state: u16,
    /// `Program::has_graveyard_triggers`, read once per build.
    yard: bool,
    /// `Program::has_command_triggers`, read once per build.
    command: bool,
    /// [`super::hear::lists_exile`], read once per build: exile may list (CR 113.6b).
    exile: bool,
    /// Engine point (CR 113.6b): a command-zone trigger is listed from a graveyard too.
    anywhere: bool,
}

impl Build<'_> {
    fn set_bit(&mut self, at: usize, i: usize) {
        if let Some(x) = self.buf.get_mut(at + i / 8) {
            *x |= 1 << (i % 8);
        }
    }

    /// The `row` of once-each-turn entry `e` of slot `si`: per-grant key when
    /// granted (`grant_ts`), or printed instance count (`NIL` for the first).
    fn once_row(&self, prog: &dyn Program, e: &TrigEntry, si: usize, grant_ts: Option<u16>) -> u16 {
        // Engine point (CR 113.2c): the instances are one ability.
        if gx_state::mutant::on("like-instances-share-a-limit") {
            return NIL;
        }
        match grant_ts {
            Some(ts13) => grant::grant_row(self, prog, e, si, ts13),
            None => self.instance(e, si),
        }
    }

    /// Count-based `row` of printed once-each-turn entry `e` of slot `si`: how
    /// many non-grant entries of the same ability the slot has already, or
    /// [`NIL`] for the first (CR 113.2c).
    fn instance(&self, e: &TrigEntry, si: usize) -> u16 {
        let mut n = 0;
        let mut i = u16_at(self.buf, self.lay.by_object() + 2 * si);
        while i != NIL {
            let at = TrigEntry::SIZE * usize::from(i);
            let o = self.buf.get(at..at + TrigEntry::SIZE).map(entry_from);
            n += u16::from(o.is_some_and(|o| {
                !grant::is_grant_row(o.row)
                    && (o.source, o.ability, o.kind) == (e.source, e.ability, e.kind)
            }));
            i = u16_at(self.buf, self.lay.next() + 2 * usize::from(i));
        }
        if n == 0 { NIL } else { n }
    }

    /// Adds `e` (zone-move classes `zq`) for slot `slot`, or none.
    fn add(&mut self, e: &TrigEntry, zq: u16, slot: Option<usize>) -> Result<(), DeriveError> {
        if self.n >= self.lay.e {
            return Err(DeriveError::Capacity(ID));
        }
        let i = self.n;
        self.n += 1;
        if let Some(x) = self
            .buf
            .get_mut(TrigEntry::SIZE * i..TrigEntry::SIZE * (i + 1))
        {
            x.copy_from_slice(&entry_bytes(e));
        }
        self.set_bit(self.lay.live(), i);
        if e.flags & flags::STATE != 0 {
            self.state += 1;
        }
        if let Some(s) = slot {
            let head = u16_at(self.buf, self.lay.by_object() + 2 * s);
            put_u16(self.buf, self.lay.next() + 2 * i, head);
            put_u16(self.buf, self.lay.by_object() + 2 * s, i as u16);
        }
        let Some(kind) = EventKind::from_u8(e.kind) else {
            return Ok(());
        };
        self.kinds |= kind.mask();
        if matches!(kind, EventKind::ZoneMove) {
            self.zq |= zq;
            for c in 0..ZoneClass::COUNT as u8 {
                if zq & (1 << c) != 0 {
                    let cl = ZoneClass::from_u8(c).unwrap_or(ZoneClass::Other);
                    let b = bucket::id(kind, cl) as usize;
                    self.set_bit(self.lay.bucket(b), i);
                }
            }
        } else {
            let b = bucket::id(kind, ZoneClass::Enter);
            if b != bucket::NONE {
                self.set_bit(self.lay.bucket(b as usize), i);
            }
        }
        Ok(())
    }
}

/// Engine points (CR 113.2c, 603.2, 702.123b, 702.135b), cold: every later
/// trigger of a face, or only a later enters trigger, or only a later dies
/// trigger, is unlisted. Debug builds only.
#[cold]
fn unlisted_second(on: gx_prog::spell::On) -> bool {
    use gx_prog::spell::On;
    gx_state::mutant::on("second-instance-trigger-unlisted")
        || (on == On::Enter && gx_state::mutant::on("second-enter-trigger-unlisted"))
        || (on == On::Die && gx_state::mutant::on("second-die-trigger-unlisted"))
}

/// The word a granted trigger's record keeps of its grant (`gx-view::chars`'s `granted`).
#[derive(Clone, Copy)]
enum Grant {
    /// The low timestamp bits, for a once-each-turn trigger.
    Time(u16),
    /// The slot of the object that gave it, for a trigger that names it: the entry's `row`
    /// (CR 113.10, 201.5a).
    Giver(u16),
}

impl Grant {
    /// What the second word of each pair of a chain entry of `kind` is; `None` for a kind that
    /// holds no pairs of a trigger.
    fn of(kind: u8) -> Option<fn(u16) -> Self> {
        use gx_state::facts::chars_spill_kind as k;
        match kind {
            k::GRANTED_ONCE_TRIGGER => Some(Self::Time),
            k::GRANTED_NAMED_TRIGGER => Some(Self::Giver),
            _ => None,
        }
    }
}

/// Adds the entry of one program trigger `t` of a source at `src`, slot `si`,
/// with its batch flag (08 "Data").
fn add_trigger(
    b: &mut Build<'_>,
    prog: &dyn Program,
    t: &gx_prog::spell::Trigger<'_>,
    src: u32,
    si: usize,
    grant: Option<Grant>,
) -> Result<(), DeriveError> {
    // Engine points (CR 508.1, 510.3a): attack and damage triggers are unlisted.
    if (t.on == gx_prog::spell::On::Damage && gx_state::mutant::on("damage-trigger-unlisted"))
        || (t.on == gx_prog::spell::On::Attacks && gx_state::mutant::on("attack-trigger-unlisted"))
    {
        return Ok(());
    }
    let (mut e, zq) = program_entry(t, src);
    if prog.trigger_batch(t.effect.routine) {
        e.flags |= flags::BATCH;
    }
    if prog.once_ever(t.effect.routine) {
        e.flags |= flags::ONCE;
    }
    if e.flags & flags::ONCE_EACH_TURN != 0 {
        let ts13 = match grant {
            Some(Grant::Time(ts13)) => Some(ts13),
            _ => None,
        };
        e.row = b.once_row(prog, &e, si, ts13);
    } else if let Some(Grant::Giver(slot)) = grant {
        e.row = slot;
    }
    twins::add_row(b, t, &e, zq, Some(si))
}

/// Adds one entry for each routine of `slot`'s granted chain (06 "Granted
/// abilities"), with the slot's own `ObjRef` as source: the source of a
/// triggered ability is the object that has it, so its controller controls the
/// trigger (CR 113.10, 603.3a) and a `SELF` subject means this object. A
/// routine the program does not serve adds nothing.
fn add_granted(
    b: &mut Build<'_>,
    prog: &dyn Program,
    (spill, hi): (&[u8], usize),
    (si, src): (usize, u32),
    (head, count): (u16, u8),
) -> Result<(), DeriveError> {
    // Engine point (CR 113.10, 702.100d), cold: a triggered ability a layer 6
    // effect granted is not listed, so it is no second instance beside the
    // object's own.
    if gx_state::mutant::on("granted-instance-unlisted") {
        return Ok(());
    }
    use gx_state::facts::chars_spill_kind as k;
    let mut cell = usize::from(head);
    let mut left = usize::from(count);
    // A link outside the pool or an empty entry ends the chain: the walk
    // writes both canonically, so this is a stale entry, not a loop.
    while left != 0 && cell != 0 && cell < hi {
        let at = 16 * cell;
        let Some(e) = spill.get(at..at + 16) else {
            break;
        };
        let byte = |i: usize| e.get(i).copied().unwrap_or(0);
        let kind = byte(2);
        let n = usize::from(byte(3)).min(left);
        let next = usize::from(u16::from_le_bytes([byte(0), byte(1)]));
        let word = |i: usize| {
            e.get(4 + 2 * i..6 + 2 * i)
                .and_then(|x| x.try_into().ok())
                .map(u16::from_le_bytes)
        };
        if kind == k::GRANTED_TRIGGER {
            for i in 0..n {
                if let Some(t) = word(i).and_then(|r| prog.trigger_by_routine(r)) {
                    add_trigger(b, prog, &t, src, si, None)?;
                }
            }
        } else if let Some(of) = Grant::of(kind) {
            for i in (1..n).step_by(2) {
                if let (Some(r), Some(w)) = (word(i - 1), word(i))
                    && let Some(t) = prog.trigger_by_routine(r)
                {
                    add_trigger(b, prog, &t, src, si, Some(of(w)))?;
                }
            }
        }
        if n == 0 {
            break;
        }
        left -= n;
        cell = next;
    }
    Ok(())
}

/// Adds the "when this spell is countered" rows of a spell on the stack
/// (CR 603.10e): its own `ObjRef` is the source.
#[inline]
fn add_stack_rows(
    b: &mut Build<'_>,
    prog: &dyn Program,
    n: usize,
    chars: (&[u8], bool),
    (slot, si): (&gx_state::store::d01_store_identity_zones::Slot, usize),
) -> Result<(), DeriveError> {
    if slot.zone != zone::stack(n) {
        return Ok(());
    }
    let Some(f) = stack_rows::face(prog, chars, slot, si) else {
        return Ok(());
    };
    let src = ObjRef {
        slot: si as u16,
        incarnation: slot.incarnation,
    }
    .to_u32();
    for t in stack_rows::rows(prog, f) {
        add_trigger(b, prog, &t, src, si, None)?;
    }
    Ok(())
}

/// A card in its owner's graveyard lists the triggers that work there (CR
/// 113.6b), its printed face's, as any graveyard card has (CR 400.7).
#[inline]
fn add_yard_rows(
    b: &mut Build<'_>,
    prog: &dyn Program,
    n: usize,
    (slot, si): (&gx_state::store::d01_store_identity_zones::Slot, usize),
) -> Result<(), DeriveError> {
    let z = usize::from(slot.zone);
    // Engine point (CR 113.6b): a trigger of the command zone is listed from a graveyard.
    if !(b.yard || b.anywhere) || z >= 3 * n || z % 3 != 2 {
        return Ok(());
    }
    // Engine point (CR 113.6b): a graveyard card lists no trigger.
    if gx_state::mutant::on("graveyard-trigger-unlisted") {
        return Ok(());
    }
    let src = ObjRef {
        slot: si as u16,
        incarnation: slot.incarnation,
    }
    .to_u32();
    let at = (slot.card, slot.face);
    add_program_triggers(b, prog, (slot.ctl_base, Where::Graveyard), at, src, si)
}

/// A card in the command zone lists the triggers that work there (CR 113.6b,
/// 903.6), its printed face's. An emblem lists its own through the permanent
/// path, so a card here is any other object.
#[inline]
fn add_command_rows(
    b: &mut Build<'_>,
    prog: &dyn Program,
    n: usize,
    (slot, si): (&gx_state::store::d01_store_identity_zones::Slot, usize),
) -> Result<(), DeriveError> {
    if !b.command || slot.zone != zone::command(n) {
        return Ok(());
    }
    // Engine point (CR 113.6b): a command-zone card lists no trigger.
    if gx_state::mutant::on("command-zone-trigger-unlisted") {
        return Ok(());
    }
    let src = ObjRef {
        slot: si as u16,
        incarnation: slot.incarnation,
    }
    .to_u32();
    let at = (slot.card, slot.face);
    add_program_triggers(b, prog, (slot.ctl_base, Where::Command), at, src, si)
}

/// A card in exile lists the triggers that work there (CR 113.6b), its printed
/// face's: only while some card has suspend ([`EXILE`]) or a graveyard trigger,
/// which one on its own discard is ([`own_discard`]).
#[inline]
fn add_exile_rows(
    b: &mut Build<'_>,
    prog: &dyn Program,
    (slot, si): (&gx_state::store::d01_store_identity_zones::Slot, usize),
    exile: u8,
) -> Result<(), DeriveError> {
    if !b.exile || slot.zone != exile || slot.status & status::FACE_DOWN != 0 {
        return Ok(());
    }
    let src = ObjRef {
        slot: si as u16,
        incarnation: slot.incarnation,
    }
    .to_u32();
    let at = (slot.card, slot.face);
    add_program_triggers(b, prog, (slot.ctl_base, Where::Exile), at, src, si)
}

/// Engine point (CR 903.6): a permanent lists a trigger of the command zone or
/// the battlefield once for each zone it works in, the second row not batch-keyed.
fn list_again(
    b: &mut Build<'_>,
    (t, code, at_zone): (&gx_prog::spell::Trigger<'_>, u8, Where),
    src: u32,
    si: usize,
) -> Result<(), DeriveError> {
    if code == COMMAND
        && at_zone == Where::Battlefield
        && gx_state::mutant::on("command-zone-trigger-listed-twice")
    {
        let (mut e, zq) = program_entry(t, src);
        e.flags &= !flags::BATCH;
        b.add(&e, zq, Some(si))?;
    }
    Ok(())
}

/// Whether a trigger printed at Class level `min` is switched off for a Class at
/// level `l` (CR 717.2a). The engine points are wrong gates, each named for the
/// rule it breaks (CR 717.3, 107.16, 107.16a).
fn class_gate_shut(l: u8, min: u8) -> bool {
    (l < min && !gx_state::mutant::on("class-trigger-level-gate-dropped"))
        || (min <= 1 && l > 1 && gx_state::mutant::on("class-unbarred-trigger-lapses"))
        || (min >= 2 && l > min && gx_state::mutant::on("class-trigger-ends-above-its-level"))
}

fn add_program_triggers(
    b: &mut Build<'_>,
    prog: &dyn Program,
    (ctl_base, at_zone): (u8, Where),
    (card, face): (u16, u8),
    src: u32,
    si: usize,
) -> Result<(), DeriveError> {
    if !prog.features().triggers {
        return Ok(());
    }
    // CR 113.6b: a trigger works from the battlefield, or from its
    // owner's graveyard or the command zone when it says so; each zone lists
    // only its own, and a permanent also those of the command zone or the
    // battlefield (CR 903.6).
    let zones = b.yard || b.command || b.exile;
    let level = prog
        .has_class_levels()
        .then(|| gx_state::event::emit::class_level(ctl_base));
    let solved = prog
        .has_cases()
        .then(|| gx_state::event::emit::is_solved(ctl_base));
    for k in 0..MAX_TRIGGERS {
        let Some(t) = prog.trigger(card, face, k) else {
            break;
        };
        // Engine point (CR 113.2c, 603.2): a card lists only its first trigger.
        if k > 0 && unlisted_second(t.on) {
            continue;
        }
        let code = prog.trigger_zone(card, face, k);
        if zones && !at_zone.lists(code, own_discard(&t)) && !(code >= COMMAND && b.anywhere) {
            continue;
        }
        if level.is_some_and(|l| class_gate_shut(l, prog.trigger_min_level(card, face, k)))
            || solved.is_some_and(|s| {
                !crate::ce::part::case_gate::active(
                    prog.trigger_case_gate(card, face, k),
                    s || gx_state::mutant::on("solved-gate-ignores-designation"),
                )
            })
        {
            continue;
        }
        add_trigger(b, prog, &t, src, si, None)?;
        list_again(b, (&t, code, at_zone), src, si)?;
        twins::add(b, &t, &program_entry(&t, src).0, si)?;
    }
    Ok(())
}

/// Whether a non-look-back program row should set `LOOK_BACK` under an engine
/// point (CR 603.6c graveyard mutants or CR 603.10/702.26c `PhasesIn` mutant).
pub(super) fn force_look_back(t: &gx_prog::spell::Trigger<'_>) -> bool {
    use gx_prog::spell::On;
    // CR 603.6c: "put into a graveyard from anywhere" is never a leaves trigger.
    let wrong = t.on == On::ToGraveyard && gx_state::mutant::on("to-graveyard-looks-back");
    let own = t.on == On::ToGraveyard
        && t.this & gx_prog::spell::this::RELATION_MASK == gx_prog::spell::this::SOURCE
        && gx_state::mutant::on("to-graveyard-own-looks-back");
    // CR 603.10, 702.26c: a phases-in trigger checks post-event state, never look-back.
    let phases_in = t.on == On::PhasesIn && gx_state::mutant::on("phases-in-looks-back");
    wrong || own || phases_in
}

/// Whether a look-back program row should clear `LOOK_BACK` (CR 603.10b mutant
/// or CR 603.10d non-loss `ControlChange` with `to == YOU`).
pub(super) fn drop_look_back(t: &gx_prog::spell::Trigger<'_>) -> bool {
    use gx_prog::spell::On;
    (t.on == On::PhasesOut && gx_state::mutant::on("phases-out-no-look-back"))
        || (matches!(t.on, On::ToHand(_)) && gx_state::mutant::on("to-hand-no-look-back"))
        || (t.on == On::LeaveToCommand && gx_state::mutant::on("leave-to-command-no-look-back"))
        || (t.on == On::ControlChange
            && t.seat & gx_prog::spell::seat::TO_MASK == gx_prog::spell::seat::TO_YOU)
}

/// Adds one entry for each used delayed record of the store (CR 603.7; D1:
/// the index is rebuilt from them), iterating `!delayed_free` word-wise.
fn add_delayed(
    b: &mut Build<'_>,
    facts: &derive::Facts<'_>,
    prog: &dyn Program,
) -> Result<(), DeriveError> {
    for (w, &free) in facts.delayed_free.iter().enumerate() {
        let mut live = !free;
        while live != 0 {
            let row = w * 32 + live.trailing_zeros() as usize;
            live &= live - 1;
            let Some(rec) = facts.delayed.get(row) else {
                break;
            };
            let mut f = flags::DELAYED;
            if rec.flags & 1 != 0 {
                f |= flags::ONCE;
            }
            // CR 603.7: a compiled card's delayed trigger is keyed and flagged as
            // its program row is (look-back, "one or more"); the row's own filter
            // runs at observe time through `filter::PROGRAM`.
            if rec.subject_filter == super::filter::PROGRAM {
                let Some(t) = prog.trigger_by_routine(rec.routine) else {
                    continue;
                };
                let (mut e, zq) = program_entry(&t, rec.source);
                if prog.trigger_batch(rec.routine) {
                    e.flags |= flags::BATCH;
                }
                e.ability = ABILITY_RECORD | (rec.routine & !ABILITY_RECORD);
                e.flags |= f;
                e.row = row as u16;
                twins::add_row(b, &t, &e, zq, None)?;
                continue;
            }
            // CR 603.10a, 603.10c: a leaves trigger of its own source and a
            // "becomes unattached" trigger see the state before the batch.
            if (rec.kind == EventKind::ZoneMove as u8
                && rec.subject_filter & super::filter::SELF != 0)
                || rec.kind == EventKind::Unattach as u8
            {
                f |= flags::LOOK_BACK;
            }
            let e = TrigEntry {
                source: rec.source,
                ability: ABILITY_RECORD | (rec.routine & !ABILITY_RECORD), // CR 603.7b
                subject_filter: rec.subject_filter,
                condition: condition::NONE,
                kind: rec.kind,
                qualifier: rec.qualifier,
                zones: 0,
                flags: f,
                row: row as u16,
            };
            let zq = if rec.kind == EventKind::ZoneMove as u8 {
                zq_of_row(rec.qualifier)
            } else {
                0
            };
            b.add(&e, zq, None)?;
        }
    }
    Ok(())
}

#[cfg(debug_assertions)]
mod forms {
    use core::sync::atomic::{AtomicU32, Ordering};

    pub(super) static FULL: AtomicU32 = AtomicU32::new(0);
    pub(super) static SLOTS: AtomicU32 = AtomicU32::new(0);
    pub(super) static DELAYED: AtomicU32 = AtomicU32::new(0);

    pub(super) fn bump(c: &AtomicU32) {
        c.fetch_add(1, Ordering::Relaxed);
    }
}

/// Counts of the three rebuild forms since the last reset (`[full, slots,
/// delayed]`); compiled only under `cfg(debug_assertions)` for tests.
#[cfg(debug_assertions)]
#[doc(hidden)]
pub fn form_counts() -> [u32; 3] {
    use core::sync::atomic::Ordering;
    [
        forms::FULL.load(Ordering::Relaxed),
        forms::SLOTS.load(Ordering::Relaxed),
        forms::DELAYED.load(Ordering::Relaxed),
    ]
}

/// Resets [`form_counts`] to zero; compiled only under `cfg(debug_assertions)`.
#[cfg(debug_assertions)]
#[doc(hidden)]
pub fn reset_form_counts() {
    use core::sync::atomic::Ordering;
    forms::FULL.store(0, Ordering::Relaxed);
    forms::SLOTS.store(0, Ordering::Relaxed);
    forms::DELAYED.store(0, Ordering::Relaxed);
}

/// Words of a stack slot bitmap covering up to `n8::S` slots.
const MAX_WORDS: usize = gx_state::store::n8::S.div_ceil(64);

/// Sparse ascending slot set kept on the stack (160 B, zero allocation).
struct SlotSet {
    words: [u64; MAX_WORDS],
    hi: usize,
}

impl SlotSet {
    const fn new() -> Self {
        Self {
            words: [0; MAX_WORDS],
            hi: 0,
        }
    }

    #[inline]
    fn set(&mut self, si: usize) {
        let w = si / 64;
        if let Some(word) = self.words.get_mut(w) {
            *word |= 1u64 << (si % 64);
            if w + 1 > self.hi {
                self.hi = w + 1;
            }
        }
    }

    #[inline]
    fn add_zone(&mut self, facts: &derive::Facts<'_>, z: u8) {
        for &raw in zone::segment(facts.order, facts.zones, facts.index, z) {
            let si = usize::from(raw);
            if si < facts.slot_high {
                self.set(si);
            }
        }
    }

    fn iter(&self) -> impl Iterator<Item = usize> + '_ {
        self.words
            .iter()
            .take(self.hi)
            .enumerate()
            .flat_map(|(w, &v)| {
                let mut m = v;
                core::iter::from_fn(move || {
                    if m == 0 {
                        return None;
                    }
                    let b = m.trailing_zeros() as usize;
                    m &= m - 1;
                    Some(w * 64 + b)
                })
            })
    }
}

/// `buf[a..b]` set to `v`, when in range.
fn fill(buf: &mut [u8], a: usize, b: usize, v: u8) {
    if let Some(x) = buf.get_mut(a..b) {
        x.fill(v);
    }
}

/// Clears bit `i` of the set at byte `at`.
#[inline]
fn clear_bit(buf: &mut [u8], at: usize, i: usize) {
    if let Some(x) = buf.get_mut(at + i / 8) {
        *x &= !(1 << (i % 8));
    }
}

/// Entry `i`'s `kind` byte (offset 10).
#[inline]
fn kind_byte_at(buf: &[u8], i: usize) -> u8 {
    buf.get(TrigEntry::SIZE * i + 10).copied().unwrap_or(0)
}

/// Entry `i`'s `flags` byte (offset 13).
#[inline]
fn flags_byte_at(buf: &[u8], i: usize) -> u8 {
    buf.get(TrigEntry::SIZE * i + 13).copied().unwrap_or(0)
}

/// One past the highest live entry row of a built index (0 when none).
fn live_hi(buf: &[u8], lay: &Layout) -> usize {
    let set = buf
        .get(lay.live()..lay.live() + lay.set_bytes())
        .unwrap_or(&[]);
    for (w, chunk) in set.chunks(8).enumerate().rev() {
        let mut b = [0u8; 8];
        if let Some(d) = b.get_mut(..chunk.len()) {
            d.copy_from_slice(chunk);
        }
        let v = u64::from_le_bytes(b);
        if v != 0 {
            return (w * 64 + 64 - v.leading_zeros() as usize).min(lay.e);
        }
    }
    0
}

/// Zeroes the kind buckets named by `kinds` (and, for zone moves, the class
/// buckets named by `zq`).
fn clear_buckets(buf: &mut [u8], lay: &Layout, mut kinds: u128, zq: usize) {
    let n = lay.set_bytes();
    while kinds != 0 {
        let k = kinds.trailing_zeros() as usize;
        kinds &= kinds - 1;
        let base = usize::from(bucket::BASE.get(k).copied().unwrap_or(bucket::NONE));
        if base == usize::from(bucket::NONE) {
            continue;
        }
        if k != EventKind::ZoneMove as usize {
            let at = lay.bucket(base);
            fill(buf, at, at + n, 0);
            continue;
        }
        for c in (0..ZoneClass::COUNT).filter(|c| zq >> c & 1 != 0) {
            let at = lay.bucket(base + c);
            fill(buf, at, at + n, 0);
        }
    }
}

/// Clears entries `from..to` (delayed tail): their bucket bits, live bits,
/// `next` links, and 16-byte rows.
fn clear_tail(buf: &mut [u8], lay: &Layout, from: usize, to: usize) {
    for i in from..to {
        match EventKind::from_u8(kind_byte_at(buf, i)) {
            Some(kind @ EventKind::ZoneMove) => {
                for c in 0..ZoneClass::COUNT as u8 {
                    let cl = ZoneClass::from_u8(c).unwrap_or(ZoneClass::Other);
                    clear_bit(buf, lay.bucket(bucket::id(kind, cl) as usize), i);
                }
            }
            Some(kind) => {
                let b = bucket::id(kind, ZoneClass::Enter);
                if b != bucket::NONE {
                    clear_bit(buf, lay.bucket(b as usize), i);
                }
            }
            None => {}
        }
        clear_bit(buf, lay.live(), i);
        put_u16(buf, lay.next() + 2 * i, NIL);
        fill(buf, TrigEntry::SIZE * i, TrigEntry::SIZE * (i + 1), 0);
    }
}

/// Scans `by_object[0..hi]` 4 `u16`s at a time (`u64::MAX` skips 4 empty
/// slots in one compare), resets every live head back to `NIL`, and records
/// those previously-listed source slots that are still in an active zone in
/// `set`.
fn collect_and_clear_sources(
    buf: &mut [u8],
    lay: &Layout,
    hi: usize,
    facts: &derive::Facts<'_>,
    zones: (u8, u8),
    flags_z: (bool, bool, bool),
    set: &mut SlotSet,
) {
    let base = lay.by_object();
    let end = base + 2 * hi;
    let Some(slice) = buf.get_mut(base..end) else {
        return;
    };
    let (chunks, rem) = slice.as_chunks_mut::<8>();
    for (ci, chunk) in chunks.iter_mut().enumerate() {
        if u64::from_le_bytes(*chunk) == u64::MAX {
            continue;
        }
        for (j, pair) in chunk.as_chunks::<2>().0.iter().enumerate() {
            if u16::from_le_bytes(*pair) != NIL {
                let si = ci * 4 + j;
                if let Some(slot) = facts.slots.get(si)
                    && si < facts.slot_high
                    && !skip_zone(slot.zone, zones, (flags_z.0, flags_z.1), flags_z.2)
                {
                    set.set(si);
                }
            }
        }
        *chunk = [0xFF; 8];
    }
    let tail_base = chunks.len() * 4;
    for (j, pair) in rem.as_chunks_mut::<2>().0.iter_mut().enumerate() {
        if u16::from_le_bytes(*pair) != NIL {
            let si = tail_base + j;
            if let Some(slot) = facts.slots.get(si)
                && si < facts.slot_high
                && !skip_zone(slot.zone, zones, (flags_z.0, flags_z.1), flags_z.2)
            {
                set.set(si);
            }
            *pair = [0xFF; 2];
        }
    }
}

/// Whether a slot in zone `z` can never contribute a trigger row under the
/// program's `yard` / `exiled` / `anywhere` flags.
#[inline(always)]
fn skip_zone(z: u8, (bf, exile): (u8, u8), (yard, exiled): (bool, bool), anywhere: bool) -> bool {
    z == zone::NONE || (!anywhere && ((z == exile && !exiled) || (z < bf && (!yard || z % 3 != 2))))
}

#[inline(always)]
fn new_build<'b>(buf: &'b mut [u8], lay: Layout, prog: &dyn Program) -> Build<'b> {
    let command = prog.has_command_triggers();
    Build {
        buf,
        lay,
        n: 0,
        kinds: 0,
        zq: 0,
        state: 0,
        yard: prog.has_graveyard_triggers(),
        command,
        exile: super::hear::lists_exile(prog),
        anywhere: command && gx_state::mutant::on("command-zone-trigger-listed-everywhere"),
    }
}

/// Adds every trigger entry sourced by slot `si` (caller already checked
/// `!skip_zone`).
#[inline]
fn add_slot(
    b: &mut Build<'_>,
    (facts, prog): (&derive::Facts<'_>, &dyn Program),
    (ch, spill, hi, pool, copies): (&[u8], &[u8], usize, bool, bool),
    exile: u8,
    (si, slot): (usize, &gx_state::store::d01_store_identity_zones::Slot),
) -> Result<(), DeriveError> {
    // CR 702.26b: a phased-out permanent has no abilities at all, printed
    // or granted. The functions test is the emblem row's (08 "Data").
    if !crate::emblem::functions(slot, prog, facts.n) || slot.status & status::PHASED_OUT != 0 {
        // CR 603.10e: a spell on the stack lists its own "when this spell is
        // countered" rows, and no other.
        add_stack_rows(b, prog, facts.n, (ch, copies), (slot, si))?;
        add_yard_rows(b, prog, facts.n, (slot, si))?;
        add_command_rows(b, prog, facts.n, (slot, si))?;
        add_exile_rows(b, prog, (slot, si), exile)?;
        return Ok(());
    }
    let src = ObjRef {
        slot: si as u16,
        incarnation: slot.incarnation,
    }
    .to_u32();
    // CR 113.10, 613.1f, 708.2: layer 6's grants reach the object before
    // the face-down, lost-all and ability-face skips below, which then
    // strip its printed rows only.
    if pool {
        add_granted(
            b,
            prog,
            (spill, hi),
            (si, src),
            crate::chars::grants_at(ch, si),
        )?;
    }
    // CR 603.2f: a hidden object's abilities do not trigger.
    let hidden = status::PHASED_OUT | status::FACE_DOWN;
    let shown =
        slot.status & status::FACE_DOWN != 0 && gx_state::mutant::on("face-down-source-triggers");
    if slot.status & hidden != 0 && !shown {
        return Ok(());
    }
    // An object that lost all its abilities in layer 6 has no printed
    // triggered ability (CR 613.1f, 603.2; F10), as in `repl_index`.
    if crate::chars::flags_at(ch, si) & crate::chars::ch_flag::LOST_ALL != 0 {
        return Ok(());
    }
    // The face whose abilities it has: a copy's copiable values (CR
    // 707.2, 613.2a), a transformed permanent's back (712.6d).
    let mut faces = crate::chars::ability_faces(prog, (copies, facts.patches), slot, ch, si);
    if shown {
        faces.show(slot.card, slot.face);
    }
    // A merged permanent has the triggers of every component (CR 702.140e).
    for (card, face) in faces {
        for (k, def) in stub::defs(card).iter().enumerate() {
            b.add(&entry_of(def, src, k as u16), def.zq, Some(si))?;
        }
        add_program_triggers(
            b,
            prog,
            (slot.ctl_base, Where::Battlefield),
            (card, face),
            src,
            si,
        )?;
    }
    Ok(())
}

/// Writes `state`, `kinds`, and `zq` from `b` into `b.buf`.
fn finish_buf(b: Build<'_>, lay: Layout) {
    let (kinds, zq, state) = (b.kinds, b.zq, b.state);
    let buf = b.buf;
    put_u16(buf, lay.state(), state);
    if let Some(x) = buf.get_mut(lay.kinds()..lay.kinds() + 16) {
        x.copy_from_slice(&kinds.to_le_bytes());
    }
    put_u16(buf, lay.zq(), zq);
}

/// Delayed-only form: slot entries `0..k` stay; only the delayed tail `k..` is
/// cleared and rewritten from `!delayed_free`.
fn delayed_only(r: &mut Refresh<'_, '_, '_>, lay: Layout) -> Result<u32, DeriveError> {
    #[cfg(debug_assertions)]
    forms::bump(&forms::DELAYED);
    let buf = &mut *r.parts.trig_index;
    let old_live = live_hi(buf, &lay);
    let mut k = old_live;
    while k > 0 && flags_byte_at(buf, k - 1) & flags::DELAYED != 0 {
        k -= 1;
    }
    clear_tail(buf, &lay, k, old_live);
    if let Some(x) = buf.get_mut(lay.state()..) {
        x.fill(0);
    }
    let (mut kinds, mut state) = (0u128, 0u16);
    for i in 0..k {
        if flags_byte_at(buf, i) & flags::STATE != 0 {
            state += 1;
        }
        if let Some(ek) = EventKind::from_u8(kind_byte_at(buf, i)) {
            kinds |= ek.mask();
        }
    }
    let mut zq = 0u16;
    if kinds & EventKind::ZoneMove.mask() != 0 {
        let bytes = k.div_ceil(8).min(lay.set_bytes());
        for c in 0..ZoneClass::COUNT as u8 {
            let cl = ZoneClass::from_u8(c).unwrap_or(ZoneClass::Other);
            let at = lay.bucket(bucket::id(EventKind::ZoneMove, cl) as usize);
            if buf
                .get(at..at + bytes)
                .is_some_and(|s| s.iter().any(|&b| b != 0))
            {
                zq |= 1 << c;
            }
        }
    }
    let mut b = new_build(buf, lay, r.prog);
    b.n = k;
    b.kinds = kinds;
    b.zq = zq;
    b.state = state;
    add_delayed(&mut b, r.facts, r.prog)?;
    finish_buf(b, lay);
    r.parts.dr.take_slots_for(r.take_slot, super::OWED);
    Ok(r.facts.slots.len() as u32)
}

/// Slots incremental form: visits only previous source slots (from `by_object`)
/// union dirty/owed slots that sit in an active zone, in exact ascending slot
/// order, then delayed rows.
fn slots_form(r: &mut Refresh<'_, '_, '_>, lay: Layout) -> Result<u32, DeriveError> {
    #[cfg(debug_assertions)]
    forms::bump(&forms::SLOTS);
    let (facts, prog) = (r.facts, r.prog);
    let clear_hi = r
        .parts
        .dr
        .high()
        .max(facts.slot_high)
        .min(facts.slots.len());
    let zones = (zone::battlefield(facts.n), zone::exile(facts.n));
    let mut b = new_build(r.parts.trig_index, lay, prog);
    let (yard, exiled, anywhere) = (b.yard, b.exile, b.anywhere);
    let mut set = SlotSet::new();
    {
        let buf = &mut *b.buf;
        let old_live = live_hi(buf, &lay);
        let old_kinds = buf
            .get(lay.kinds()..lay.kinds() + 16)
            .and_then(|s| <[u8; 16]>::try_from(s).ok())
            .map_or(u128::MAX, u128::from_le_bytes);
        let old_zq = u16_at(buf, lay.zq());
        collect_and_clear_sources(
            buf,
            &lay,
            clear_hi,
            facts,
            zones,
            (yard, exiled, anywhere),
            &mut set,
        );
        fill(buf, 0, TrigEntry::SIZE * old_live, 0);
        fill(buf, lay.live(), lay.live() + lay.set_bytes(), 0);
        clear_buckets(buf, &lay, old_kinds, usize::from(old_zq));
        fill(buf, lay.kinds(), lay.by_object(), 0);
        fill(buf, lay.next(), lay.next() + 2 * old_live, 0xFF);
        if let Some(x) = buf.get_mut(lay.state()..) {
            x.fill(0);
        }
    }
    derive::any_owed(&r.parts.dr, super::SLOT_INPUTS, super::OWED, |si| {
        if si < facts.slot_high
            && let Some(slot) = facts.slots.get(si)
            && !skip_zone(slot.zone, zones, (yard, exiled), anywhere)
        {
            set.set(si);
        }
        false
    });
    if set.hi != 0 {
        let ch = &*r.parts.chars;
        let spill = &*r.parts.chars_spill;
        let hi = spill.len() / 16;
        let pool = crate::chars::granted_high_water(spill) != 0;
        let copies = crate::chars::copies(r.parts.ce_orders);
        for si in set.iter() {
            if let Some(slot) = facts.slots.get(si) {
                add_slot(
                    &mut b,
                    (facts, prog),
                    (ch, spill, hi, pool, copies),
                    zones.1,
                    (si, slot),
                )?;
            }
        }
    }
    add_delayed(&mut b, facts, prog)?;
    finish_buf(b, lay);
    r.parts.dr.take_slots_for(r.take_slot, super::OWED);
    Ok(facts.slots.len() as u32)
}

/// Full form: zeroes the region, resets all links to `NIL`, and scans slots
/// linearly when `slot_high <= 64` (or `anywhere`), else active zone segments
/// in ascending slot order to skip library/hand cards.
fn full_form(r: &mut Refresh<'_, '_, '_>, lay: Layout) -> Result<u32, DeriveError> {
    #[cfg(debug_assertions)]
    forms::bump(&forms::FULL);
    const _: () = assert!(NIL == 0xFFFF);
    let (facts, prog) = (r.facts, r.prog);
    let s = facts.slots.len();
    r.parts.trig_index.fill(0);
    for (at, n) in [(lay.by_object(), s), (lay.next(), lay.e)] {
        if let Some(x) = r.parts.trig_index.get_mut(at..at + 2 * n) {
            x.fill(0xFF);
        }
    }
    let mut b = new_build(r.parts.trig_index, lay, prog);
    let ch = &*r.parts.chars;
    let spill = &*r.parts.chars_spill;
    let hi = spill.len() / 16;
    let pool = crate::chars::granted_high_water(spill) != 0;
    let copies = crate::chars::copies(r.parts.ce_orders);
    let zones = (zone::battlefield(facts.n), zone::exile(facts.n));
    if b.anywhere || facts.slot_high <= 64 {
        for (si, slot) in facts.slots.iter().take(facts.slot_high).enumerate() {
            if !skip_zone(slot.zone, zones, (b.yard, b.exile), b.anywhere) {
                add_slot(
                    &mut b,
                    (facts, prog),
                    (ch, spill, hi, pool, copies),
                    zones.1,
                    (si, slot),
                )?;
            }
        }
    } else {
        let mut set = SlotSet::new();
        set.add_zone(facts, zones.0);
        set.add_zone(facts, zone::stack(facts.n));
        set.add_zone(facts, zone::command(facts.n));
        if b.yard {
            for seat in 0..facts.n {
                set.add_zone(facts, zone::graveyard(seat));
            }
        }
        if b.exile {
            set.add_zone(facts, zones.1);
        }
        for si in set.iter() {
            if let Some(slot) = facts.slots.get(si)
                && !skip_zone(slot.zone, zones, (b.yard, b.exile), b.anywhere)
            {
                add_slot(
                    &mut b,
                    (facts, prog),
                    (ch, spill, hi, pool, copies),
                    zones.1,
                    (si, slot),
                )?;
            }
        }
    }
    add_delayed(&mut b, facts, prog)?;
    finish_buf(b, lay);
    r.parts.dr.take_slots_for(r.take_slot, super::OWED);
    Ok(facts.slots.len() as u32)
}

pub(super) fn rebuild(
    r: &mut Refresh<'_, '_, '_>,
    lay: Layout,
    moved: bool,
) -> Result<u32, DeriveError> {
    let already_built =
        !r.full && r.parts.trig_index.get(lay.next() + 2 * lay.e - 1).copied() == Some(0xFF);
    if !already_built {
        return full_form(r, lay);
    }
    if moved {
        slots_form(r, lay)
    } else {
        delayed_only(r, lay)
    }
}
