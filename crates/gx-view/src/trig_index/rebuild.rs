//! Full rebuild of the trigger index from battlefield permanents and delayed
//! trigger records (08 "Data", CR 603.2, 603.7, 717.2a, 720.3a, 720.3c).

use gx_prog::spell::MAX_TRIGGERS;
use gx_state::event::EventKind;
use gx_state::store::ObjRef;
use gx_state::zone::{self, status};

use crate::ce::part::Program;
use crate::derive::{self, DeriveError, Refresh};

use super::{
    ABILITY_RECORD, ID, Layout, NIL, TrigEntry, ZoneClass, bucket, condition, entry_bytes,
    entry_of, flags, program_entry, put_u16, stack_rows, stub, u16_at, zq_of_row,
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

/// `Program::trigger_zone` of a trigger that works from exile (CR 113.6b): a
/// suspend card's only, so `Program::has_suspend` gates the walk.
const EXILE: u8 = 6;

/// `Program::trigger_zone` of a trigger on its own card's discard ("when you
/// cycle this card"; CR 702.29c, 701.9c, 113.6b): it lists where the discard
/// put the card, its owner's graveyard or, under a replacement effect, exile.
pub(super) const DISCARDED: u8 = 7;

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
    /// Whether a trigger of `Program::trigger_zone` `code` lists from here.
    fn lists(self, code: u8) -> bool {
        match self {
            // Engine point (CR 113.6b): a command-zone-alone trigger is listed from the battlefield.
            Self::Battlefield => {
                code == 0
                    || code == COMMAND
                    || (code == COMMAND_ALONE
                        && gx_state::mutant::on("command-alone-trigger-on-battlefield"))
            }
            Self::Graveyard => code == GRAVEYARD || code == DISCARDED,
            Self::Command => code == COMMAND || code == COMMAND_ALONE,
            // Engine point (CR 702.29c, 701.9c): a card that hears its own discard
            // is listed from a graveyard only, so one a replacement exiles is deaf.
            Self::Exile => {
                code == EXILE
                    || (code == DISCARDED
                        && !gx_state::mutant::on("own-discard-heard-from-graveyard-only"))
            }
        }
    }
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
    /// `Program::has_suspend` or `Program::has_graveyard_triggers` (a
    /// [`DISCARDED`] row), read once per build: exile may list (CR 113.6b).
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

/// Adds the entry of one program trigger `t` of a source at `src`, slot `si`,
/// with its batch flag (08 "Data").
fn add_trigger(
    b: &mut Build<'_>,
    prog: &dyn Program,
    t: &gx_prog::spell::Trigger<'_>,
    src: u32,
    si: usize,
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
    b.add(&e, zq, Some(si))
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
        let k = usize::from(byte(3)).min(left);
        let next = usize::from(u16::from_le_bytes([byte(0), byte(1)]));
        for i in 0..k {
            let Some(x) = e.get(4 + 2 * i..6 + 2 * i) else {
                break;
            };
            let routine = x.try_into().map(u16::from_le_bytes).unwrap_or_default();
            if let Some(t) = prog.trigger_by_routine(routine) {
                add_trigger(b, prog, &t, src, si)?;
            }
        }
        if k == 0 {
            break;
        }
        left -= k;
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
        add_trigger(b, prog, &t, src, si)?;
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
/// face's: only while some card has suspend ([`EXILE`]) or a trigger on its own
/// discard ([`DISCARDED`]).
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
        if zones && !at_zone.lists(code) && !(code >= COMMAND && b.anywhere) {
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
        add_trigger(b, prog, &t, src, si)?;
        list_again(b, (&t, code, at_zone), src, si)?;
        // CR 603.10c: "whenever this becomes unattached" also fires on
        // battlefield unattaching (`Unattach`) and host-change `Attach`.
        // Engine point (CR 603.10c): wrong, only leaving the battlefield is heard.
        if t.on == gx_prog::spell::On::Unattached
            && !gx_state::mutant::on("unattach-heard-only-on-leave")
        {
            let e = program_entry(&t, src).0;
            b.add(
                &TrigEntry {
                    kind: EventKind::Unattach as u8,
                    ..e
                },
                0,
                Some(si),
            )?;
            b.add(
                &TrigEntry {
                    kind: EventKind::Attach as u8,
                    ..e
                },
                0,
                Some(si),
            )?;
        }
        // CR 601.2a, 601.2i: a card cast from a graveyard leaves it as the cast
        // is committed (a cast that is undone commits nothing); `gx-core`'s
        // subject test keeps only a cast from a graveyard.
        if t.on == gx_prog::spell::On::LeaveGraveyard {
            let e = program_entry(&t, src).0;
            b.add(
                &TrigEntry {
                    kind: EventKind::CastCommitted as u8,
                    ..e
                },
                0,
                Some(si),
            )?;
        }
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
        || (t.on == On::ControlChange
            && t.seat & gx_prog::spell::seat::TO_MASK == gx_prog::spell::seat::TO_YOU)
}

/// Adds one entry for each used delayed record of the store (CR 603.7; D1:
/// the index is rebuilt from them).
fn add_delayed(
    b: &mut Build<'_>,
    facts: &derive::Facts<'_>,
    prog: &dyn Program,
) -> Result<(), DeriveError> {
    for (row, rec) in facts.delayed.iter().enumerate() {
        if derive::has(facts.delayed_free, row) {
            continue;
        }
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
            b.add(&e, zq, None)?;
            continue;
        }
        // CR 603.10a, 603.10c: a leaves trigger of its own source and a
        // "becomes unattached" trigger see the state before the batch.
        if (rec.kind == EventKind::ZoneMove as u8 && rec.subject_filter & super::filter::SELF != 0)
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
    Ok(())
}

/// Clears an already-built `trig_index` back to its empty built state, touching
/// only what the last build made live (its entries, set buckets and `next` prefix).
fn clear_built(buf: &mut [u8], lay: &Layout, hi: usize) {
    let old_live = live_hi(buf, lay);
    let old_kinds = buf
        .get(lay.kinds()..lay.kinds() + 16)
        .and_then(|b| <[u8; 16]>::try_from(b).ok())
        .map_or(u128::MAX, u128::from_le_bytes);
    let old_zq = u16_at(buf, lay.zq());
    fill(buf, 0, TrigEntry::SIZE * old_live, 0);
    fill(buf, lay.live(), lay.live() + lay.set_bytes(), 0);
    clear_buckets(buf, lay, old_kinds, usize::from(old_zq));
    fill(buf, lay.kinds(), lay.by_object(), 0);
    fill(buf, lay.by_object(), lay.by_object() + 2 * hi, 0xFF);
    fill(buf, lay.next(), lay.next() + 2 * old_live, 0xFF);
    if let Some(x) = buf.get_mut(lay.state()..) {
        x.fill(0);
    }
}

/// `buf[a..b]` set to `v`, when in range.
fn fill(buf: &mut [u8], a: usize, b: usize, v: u8) {
    if let Some(x) = buf.get_mut(a..b) {
        x.fill(v);
    }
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

/// Resets `buf` for a rebuild: every per-object head and entry link starts at
/// NIL (0xFFFF: both bytes 0xFF). When the index was already built (sentinel
/// 0xFF at the tail of `next`), clear only previously-live entries, set
/// buckets, and `next` prefix instead of zeroing the full 12+ KB region.
fn reset(buf: &mut [u8], lay: &Layout, s: usize, hi: usize) {
    const _: () = assert!(NIL == 0xFFFF);
    let already_built = buf.get(lay.next() + 2 * lay.e - 1).copied() == Some(0xFF);
    if already_built {
        clear_built(buf, lay, hi.min(s));
    } else {
        buf.fill(0);
        for (at, n) in [(lay.by_object(), s), (lay.next(), lay.e)] {
            if let Some(x) = buf.get_mut(at..at + 2 * n) {
                x.fill(0xFF);
            }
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
        exile: prog.has_suspend() || prog.has_graveyard_triggers(),
        anywhere: command && gx_state::mutant::on("command-zone-trigger-listed-everywhere"),
    }
}

pub(super) fn rebuild(r: &mut Refresh<'_, '_, '_>, lay: Layout) -> Result<u32, DeriveError> {
    let (facts, prog) = (r.facts, r.prog);
    let s = facts.slots.len();
    let clear_hi = r.parts.dr.high().max(facts.slot_high);
    reset(r.parts.trig_index, &lay, s, clear_hi);
    let mut b = new_build(r.parts.trig_index, lay, prog);
    let hidden = status::PHASED_OUT | status::FACE_DOWN;
    let ch = &*r.parts.chars;
    let spill = &*r.parts.chars_spill;
    let hi = spill.len() / 16;
    let pool = crate::chars::granted_high_water(spill) != 0;
    let copies = crate::chars::copies(r.parts.ce_orders);
    let (bf, exile) = (zone::battlefield(facts.n), zone::exile(facts.n));
    for (si, slot) in facts.slots.iter().take(facts.slot_high).enumerate() {
        if skip_zone(slot.zone, (bf, exile), (b.yard, b.exile), b.anywhere) {
            continue;
        }
        // CR 702.26b: a phased-out permanent has no abilities at all, printed
        // or granted. The functions test is the emblem row's (08 "Data").
        if !crate::emblem::functions(slot, prog, facts.n) || slot.status & status::PHASED_OUT != 0 {
            // CR 603.10e: a spell on the stack lists its own "when this spell is
            // countered" rows, and no other.
            add_stack_rows(&mut b, prog, facts.n, (ch, copies), (slot, si))?;
            add_yard_rows(&mut b, prog, facts.n, (slot, si))?;
            add_command_rows(&mut b, prog, facts.n, (slot, si))?;
            add_exile_rows(&mut b, prog, (slot, si), exile)?;
            continue;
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
                &mut b,
                prog,
                (spill, hi),
                (si, src),
                crate::chars::grants_at(ch, si),
            )?;
        }
        // CR 603.2f: a hidden object's abilities do not trigger.
        let shown = slot.status & status::FACE_DOWN != 0
            && gx_state::mutant::on("face-down-source-triggers");
        if slot.status & hidden != 0 && !shown {
            continue;
        }
        // An object that lost all its abilities in layer 6 has no printed
        // triggered ability (CR 613.1f, 603.2; F10), as in `repl_index`.
        if crate::chars::flags_at(ch, si) & crate::chars::ch_flag::LOST_ALL != 0 {
            continue;
        }
        // The face whose abilities it has: a copy's copiable values (CR
        // 707.2, 613.2a), a transformed permanent's back (712.6d).
        let mut faces = crate::chars::ability_faces(prog, (copies, facts.piles), slot, ch, si);
        if shown {
            faces.show(slot.card, slot.face);
        }
        // A merged permanent has the triggers of every component (CR 702.140e).
        for (card, face) in faces {
            for (k, def) in stub::defs(card).iter().enumerate() {
                b.add(&entry_of(def, src, k as u16), def.zq, Some(si))?;
            }
            add_program_triggers(
                &mut b,
                prog,
                (slot.ctl_base, Where::Battlefield),
                (card, face),
                src,
                si,
            )?;
        }
    }
    add_delayed(&mut b, facts, prog)?;
    let (kinds, zq, state) = (b.kinds, b.zq, b.state);
    put_u16(r.parts.trig_index, lay.state(), state);
    if let Some(x) = r.parts.trig_index.get_mut(lay.kinds()..lay.kinds() + 16) {
        x.copy_from_slice(&kinds.to_le_bytes());
    }
    put_u16(r.parts.trig_index, lay.zq(), zq);
    r.parts.dr.take_slots(r.take_slot);
    Ok(s as u32)
}
