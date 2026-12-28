//! `gx-blob::codec::check`: pre-write store validation and L1 mark section
//! helpers (12 "Algorithms", "L1 contents"; F33).

use super::{
    Checked, CodecError, Invalid, LEVEL_L1, Reader, Section, Wire, Writer, put_frame, schema,
    section_range,
};
use gx_state::journal::MarkBuffer;

/// The bytes of section `name` in a checked blob.
pub(super) fn region<'a>(bytes: &'a [u8], sections: &[Section], name: &str) -> &'a [u8] {
    section_range(bytes, sections, name)
        .and_then(|(s, e)| bytes.get(s..e))
        .unwrap_or(&[])
}

/// Reads a record from the start of `bytes`.
pub(super) fn read<T: Wire>(mut v: T, bytes: &[u8]) -> Result<T, CodecError> {
    v.get(&mut Reader::new(bytes))?;
    Ok(v)
}

/// Store facts a blob must agree with, checked from its bytes before any is
/// written (F33): the header's object count is the free map's, the level is
/// L1 exactly when frames or a mark are carried, no card table yet, and
/// every slot and facts word at or past the high-water mark is unused/zero.
pub(crate) fn check_store<const S: usize>(
    bytes: &[u8],
    sections: &[Section],
    c: &Checked,
    empty_slots: &[gx_state::store::d01_store_identity_zones::Slot; S],
    allow_redacted: bool,
) -> Result<(), CodecError> {
    use gx_state::store::d01_store_identity_zones::{Header, Slot};
    use gx_state::store::d04_control_stack::Control;
    let free: u32 = region(bytes, sections, "free")
        .as_chunks::<4>()
        .0
        .iter()
        .map(|w| u32::from_le_bytes(*w).count_ones())
        .sum();
    let live = (S as u32).saturating_sub(free);
    if u32::from(c.header.objects) != live {
        return Err(CodecError::Invalid(Invalid::Objects {
            found: c.header.objects,
            want: live as u16,
        }));
    }
    let ctl = read(Control::ZERO, region(bytes, sections, "control"))?;
    if !allow_redacted && ctl.flags & gx_state::event::emit::REDACTED_RESOLVE != 0 {
        return Err(CodecError::Invalid(Invalid::RedactedResolve));
    }
    let l1 = ctl.depth != 0 || c.mark.is_some();
    if (c.header.level == LEVEL_L1) != l1 {
        return Err(CodecError::Invalid(Invalid::Level));
    }
    if c.header.card_table_len != 0 {
        return Err(CodecError::Invalid(Invalid::CardTable));
    }
    let hi = usize::from(read(Header::ZERO, region(bytes, sections, "header"))?.slot_high);
    let slots = region(bytes, sections, "slots");
    let mut want = [0u8; Slot::SIZE];
    for (k, (got, e)) in slots
        .as_chunks::<{ Slot::SIZE }>()
        .0
        .iter()
        .zip(empty_slots)
        .enumerate()
        .skip(hi)
    {
        e.put(&mut Writer::new(&mut want))?;
        if *got != want {
            return Err(CodecError::SlotHigh { slot: k });
        }
    }
    let facts = region(bytes, sections, "facts");
    for (k, word) in facts.as_chunks::<8>().0.iter().enumerate().skip(hi) {
        if *word != [0u8; 8] {
            return Err(CodecError::SlotHigh { slot: k });
        }
    }
    Ok(())
}

/// The marks and records of an L1 blob's mark section, checked.
pub(crate) fn mark_parts(
    bytes: &[u8],
    at: usize,
) -> Result<
    (
        &[u8],
        [gx_state::journal::Mark; gx_state::journal::MAX_MARKS],
    ),
    CodecError,
> {
    use gx_state::journal::{MAX_MARKS, Mark};
    let n = MAX_MARKS * Mark::SIZE;
    let rest = bytes.get(at..).unwrap_or(&[]);
    let split = rest
        .len()
        .checked_sub(n)
        .ok_or(CodecError::Truncated { at, need: n })?;
    let (used, tail) = rest
        .split_at_checked(split)
        .ok_or(CodecError::Truncated { at, need: n })?;
    let mut marks = [Mark::ZERO; MAX_MARKS];
    marks.get(&mut Reader::new(tail))?;
    Ok((used, marks))
}

/// Writes an open mark buffer as the mark section (12 "L1 contents").
pub(crate) fn put_marks<const L: usize>(
    m: &MarkBuffer<L>,
    sections: usize,
    w: &mut Writer<'_>,
) -> Result<(), CodecError> {
    MarkBuffer::<L>::check_wire(m.used_bytes(), m.marks()).map_err(|_| CodecError::OpenMark)?;
    let s = schema::mark_section(sections);
    let len = m.used_bytes().len() + m.marks().len() * gx_state::journal::Mark::SIZE;
    let s = Section { bytes: len, ..s };
    put_frame(w, &s)?;
    w.bytes(m.used_bytes())?;
    m.marks().put(w)
}
