//! Counter rules of a replacement: a counter on a permanent replaces what
//! would happen to it (CR 122.1c shield; 122.1h finality is the plain
//! `routine::REDIRECT` to exile, [`super::rewrite`]).
//!
//! `routine::COUNTER_INSTEAD` (`arg` is the counter kind): the row becomes a
//! `RemoveCounters` of one counter of that kind on the event's affected
//! object, so a shield counter takes the place of the damage dealt to the
//! permanent or of its destruction. One counter per event, whatever the count
//! (CR 122.1c: one shield counter replaces the whole event).

use super::{Affected, Event, K, ReplError, Rows, affected, result};

/// Applies counter kind `kind`'s "remove a counter instead" to row `at`
/// (CR 122.1c): the row is replaced by the removal of one counter from the
/// object the row affects. An affected seat (never for this entry: the rules
/// entry's filter is `SELF`, an object) stages nothing and reports the row as
/// modified.
pub(super) fn remove_instead(rows: &mut Rows<'_>, at: usize, kind: u16) -> Result<u8, ReplError> {
    let ev = *rows.ev.get(at).ok_or(ReplError::Staging)?;
    let Affected::Obj(obj) = affected(&ev) else {
        return Ok(result::MODIFIED);
    };
    let counter = Event::new(K::RemoveCounters, ev.batch)
        .with_a(obj)
        .with_c(u32::from(kind as u8) | 1 << 8);
    if let Some(r) = rows.ev.get_mut(at) {
        *r = counter;
    }
    Ok(result::INSTEAD)
}
