//! Rollback's side for `region::PENDING` and `region::LKI`.

use super::*;

fn put_word(words: &mut [u32], off: usize, p: &[u8]) -> bool {
    match (words.get_mut(off / 4), <[u8; 4]>::try_from(p)) {
        (Some(w), Ok(v)) if off.is_multiple_of(4) => {
            *w = u32::from_le_bytes(v);
            true
        }
        _ => false,
    }
}

fn row_of(off: usize, len: usize, size: usize) -> Option<usize> {
    (off.is_multiple_of(size) && len == size).then_some(off / size)
}

/// Rollback's side: writes prior bytes `p` at `off` of table `t` in region `reg`.
pub(in crate::event::emit) fn restore<B: MarkOps>(
    r: &mut Regions<'_, B>,
    reg: u8,
    t: u16,
    off: usize,
    p: &[u8],
) -> bool {
    if reg == region::LKI {
        return match t {
            target::LKI => row_of(off, p.len(), Lki::SIZE)
                .and_then(|k| r.lki.get_mut(k))
                .map(|x| *x = lki_from_bytes(p))
                .is_some(),
            target::LKI_SPILL => spill::restore(r, off, p),
            // One row's `refs` byte, which a hold or a release that leaves
            // holders wrote alone (#391): any other offset or length is a
            // bad record.
            target::LKI_REFS => match (p, r.lki.get_mut(off / Lki::SIZE)) {
                (&[v], Some(x)) if off % Lki::SIZE == REFS_AT => {
                    x.refs = v;
                    true
                }
                _ => false,
            },
            _ => put_word(r.lki_free, off, p),
        };
    }
    match t {
        target::PENDING => row_of(off, p.len(), Pending::SIZE)
            .and_then(|k| r.pending.get_mut(k))
            .map(|x| *x = pending_from_bytes(p))
            .is_some(),
        target::DELAYED => row_of(off, p.len(), Delayed::SIZE)
            .and_then(|k| r.delayed.get_mut(k))
            .map(|x| *x = delayed_from_bytes(p))
            .is_some(),
        target::MARKS => row_of(off, p.len(), TrigMark::SIZE)
            .and_then(|k| r.trig_records.get_mut(k))
            .map(|x| *x = mark_from_bytes(p))
            .is_some(),
        target::PENDING_FREE => put_word(r.pending_free, off, p),
        target::DELAYED_FREE => put_word(r.delayed_free, off, p),
        target::MARKS_FREE => put_word(r.trig_free, off, p),
        _ => false,
    }
}
