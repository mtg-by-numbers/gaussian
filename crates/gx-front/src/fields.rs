//! `gx-front::fields`: the thread-local read ledger that catches card-data
//! members present in a face and never read by the lowering (#3536, #2146).
//!
//! All state lives in one `thread_local!` ledger ([`ledger`]), armed only
//! around one lowering call via [`armed`]. Unarmed, [`Value::get`] pays one
//! thread-local boolean check and allocates nothing.
//!
//! Design: [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

mod ledger;
mod tally;

use crate::json::Value;

pub use ledger::{ConsumeSite, Credit, Ledger, armed, attempt, is_armed};
pub(crate) use ledger::{on_get, on_obj};
pub use tally::{Tally, face, is_tallying, tallied};

/// Whether `v` counts as a present member value: anything other than `null`,
/// `[]` or `{}`. `false`, `0` and `""` are present.
#[inline]
pub fn is_present(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Arr(a) => !a.is_empty(),
        Value::Obj(m) => !m.is_empty(),
        Value::Bool(_) | Value::Int(_) | Value::Uint(_) | Value::Num(_) | Value::Str(_) => true,
    }
}

/// Credits `v` as read by address, for callers that reach a member through
/// [`Value::obj`] instead of [`Value::get`].
#[inline]
pub fn read(v: &Value) {
    ledger::on_read(v);
}

/// Where a lowering starts in the ledger's read log: take it before a lane
/// lowers a rewritten copy, and give it to [`read_rewritten`] after.
#[derive(Clone, Copy, Debug)]
pub struct Mark((usize, usize));

/// The read log's [`Mark`] now (`0` unarmed).
#[inline]
pub fn mark() -> Mark {
    Mark(ledger::reads_len())
}

/// For a lane that lowered `copy`, a rewritten clone of `orig`, in its place
/// since `since` (a [`mark`] taken after `copy` was built): credits a member of
/// `orig` only when that lowering read its counterpart in `copy`, by address
/// (`copy` is alive and unchanged meanwhile, so no other node shares it) or,
/// as the ledger credits any copy, by a read of a clone with the same key and
/// digest (a lowering that clones the copy's member and reads the clone),
/// walking the two together where their members and items line up. A node the
/// rewrite changed that nothing read stays unread, and so does a member the
/// rewrite dropped. Call it only once the copy has lowered.
///
/// `orig` may itself be a copy (a lane that lowers another lane's rewrite):
/// each member is credited as [`Value::get`] credits it, by address and, off
/// the original tree, by `(key, digest)`, so the outer lane's
/// [`read_rewritten`] finds the read by address, and the original's member
/// that the outer copy kept equal is credited too.
pub fn read_rewritten(since: Mark, orig: &Value, copy: &Value) {
    if is_armed() {
        let (addrs, keyed) = ledger::reads_since(since.0);
        rewritten((&addrs, &keyed), None, orig, copy);
    }
}

/// [`read_rewritten`] of `orig`, the member `key` of its parent (`None` for
/// the root or an array item, which are not members and need no credit).
fn rewritten(read: (&[usize], &[(String, u64)]), key: Option<&str>, orig: &Value, copy: &Value) {
    let by_copy = |k: &str| {
        let d = ledger::digest(copy);
        read.1
            .binary_search_by(|(n, e)| (n.as_str(), *e).cmp(&(k, d)))
            .is_ok()
    };
    if let Some(k) = key
        && (read.0.binary_search(&ledger::addr(copy)).is_ok() || by_copy(k))
    {
        ledger::on_get(k, orig);
    }
    match (orig, copy) {
        (Value::Obj(o), Value::Obj(c)) => {
            for (k, v) in o {
                if let Some((_, w)) = c.iter().find(|(n, _)| n == k) {
                    rewritten(read, Some(k), v, w);
                }
            }
        }
        (Value::Arr(o), Value::Arr(c)) if o.len() == c.len() => {
            o.iter()
                .zip(c)
                .for_each(|(v, w)| rewritten(read, None, v, w));
        }
        _ => {}
    }
}

/// Credits `v` and its entire subtree as deliberately dropped for `why`.
///
/// `why` must cite a rule or issue: it must start with `"CR "` or `'#'`.
/// Checked in debug builds and under the `toggles` feature (matching
/// [`crate::toggle`], since Bazel compiles `gx_front` with `-Copt-level=3`
/// and `toggles`).
#[track_caller]
pub fn consume(v: &Value, why: &'static str) {
    #[cfg(any(debug_assertions, feature = "toggles"))]
    assert!(
        why.starts_with("CR ") || why.starts_with('#'),
        "fields::consume reason must start with `CR ` or `#`, got {why:?}"
    );
    let loc = core::panic::Location::caller();
    ledger::on_consume(v, why, loc);
}
