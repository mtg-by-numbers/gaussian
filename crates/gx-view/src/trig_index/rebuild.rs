//! Full rebuild of the trigger index from battlefield permanents and delayed
//! trigger records (08 "Data", CR 603.2, 603.7, 717.2a, 720.3a, 720.3c).

use gx_prog::spell::MAX_TRIGGERS;
use gx_state::event::EventKind;
use gx_state::store::ObjRef;
use gx_state::zone::status;

use crate::ce::part::Program;
use crate::derive::{self, DeriveError, Refresh};

use super::{
    ABILITY_RECORD, ID, Layout, NIL, TrigEntry, ZoneClass, bucket, condition, entry_bytes,
    entry_of, flags, program_entry, put_u16, stub, u16_at, zq_of_row,
};

struct Build<'b> {
    buf: &'b mut [u8],
    lay: Layout,
    n: usize,
    kinds: u128,
    zq: u16,
    state: u16,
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

fn add_program_triggers(
    b: &mut Build<'_>,
    prog: &dyn Program,
    ctl_base: u8,
    (card, face): (u16, u8),
    src: u32,
    si: usize,
) -> Result<(), DeriveError> {
    if !prog.has_triggers() {
        return Ok(());
    }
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
        if level.is_some_and(|l| l < prog.trigger_min_level(card, face, k))
            || solved.is_some_and(|s| {
                !crate::ce::part::case_gate::active(prog.trigger_case_gate(card, face, k), s)
            })
        {
            continue;
        }
        let (mut e, zq) = program_entry(&t, src);
        if prog.trigger_batch(t.effect.routine) {
            e.flags |= flags::BATCH;
        }
        b.add(&e, zq, Some(si))?;
        // CR 603.10c: "whenever this becomes unattached" also fires on
        // battlefield unattaching (`Unattach`) and host-change `Attach`.
        if t.on == gx_prog::spell::On::Unattached {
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
    }
    Ok(())
}

pub(super) fn rebuild(r: &mut Refresh<'_, '_, '_>, lay: Layout) -> Result<u32, DeriveError> {
    let (facts, prog) = (r.facts, r.prog);
    let s = facts.slots.len();
    r.parts.trig_index.fill(0);
    // Every per-object head and entry link starts at NIL (0xFFFF: both bytes
    // 0xFF), filled a range at a time.
    const _: () = assert!(NIL == 0xFFFF);
    for (at, n) in [(lay.by_object(), s), (lay.next(), lay.e)] {
        if let Some(x) = r.parts.trig_index.get_mut(at..at + 2 * n) {
            x.fill(0xFF);
        }
    }
    let mut b = Build {
        buf: r.parts.trig_index,
        lay,
        n: 0,
        kinds: 0,
        zq: 0,
        state: 0,
    };
    let hidden = status::PHASED_OUT | status::FACE_DOWN;
    let ch = &*r.parts.chars;
    let copies = crate::chars::copies(r.parts.ce_orders);
    for (si, slot) in facts.slots.iter().take(facts.slot_high).enumerate() {
        // An object that lost all its abilities in layer 6 has no triggered
        // ability (CR 613.1f, 603.2; F10), as in `repl_index`.
        if !crate::emblem::functions(slot, prog, facts.n) || slot.status & hidden != 0 {
            continue;
        }
        if crate::chars::flags_at(ch, si) & crate::chars::ch_flag::LOST_ALL != 0 {
            continue;
        }
        // The face whose abilities it has: a copy's copiable values (CR
        // 707.2, 613.2a), a transformed permanent's back (712.6d).
        let Some((card, face)) = crate::chars::ability_face(prog, copies, slot, ch, si) else {
            continue;
        };
        let src = ObjRef {
            slot: si as u16,
            incarnation: slot.incarnation,
        }
        .to_u32();
        for (k, def) in stub::defs(card).iter().enumerate() {
            b.add(&entry_of(def, src, k as u16), def.zq, Some(si))?;
        }
        add_program_triggers(&mut b, prog, slot.ctl_base, (card, face), src, si)?;
    }
    for (row, rec) in facts.delayed.iter().enumerate() {
        if derive::has(facts.delayed_free, row) {
            continue;
        }
        let mut f = flags::DELAYED;
        if rec.flags & 1 != 0 {
            f |= flags::ONCE;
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
    let (kinds, zq, state) = (b.kinds, b.zq, b.state);
    put_u16(r.parts.trig_index, lay.state(), state);
    if let Some(x) = r.parts.trig_index.get_mut(lay.kinds()..lay.kinds() + 16) {
        x.copy_from_slice(&kinds.to_le_bytes());
    }
    put_u16(r.parts.trig_index, lay.zq(), zq);
    r.parts.dr.take_slots(r.take_slot);
    Ok(s as u32)
}
